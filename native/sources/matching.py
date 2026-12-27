import re
from concurrent.futures import ThreadPoolExecutor, as_completed
from urllib.parse import urlsplit

from .errors import reason
from .providers import NAMES, VERSION, lookup
from .records import norm, score

ARTIST_NAMES = {"плм": "полматери"}


def artist_name(value):
    name = norm(value)
    return ARTIST_NAMES.get(name, name)


def search_preferred(source, query, partial):
    try:
        rows = lookup(source, query, interactive=True)
    except Exception as primary:
        try:
            alternatives = search(query, partial, exclude=source)
        except Exception:
            raise primary from None
        if not alternatives:
            raise
        return alternatives
    return rows or search(query, partial, exclude=source)


def search(query, partial=None, exclude=None):
    host = urlsplit(query).hostname
    if host in ("soundcloud.com", "www.soundcloud.com", "m.soundcloud.com"):
        return lookup("sc", query)
    if host in ("youtube.com", "youtu.be", "www.youtube.com", "music.youtube.com", "m.youtube.com"):
        return lookup("yt", query)
    phrase = norm(query)
    words = set(phrase.split())
    versions = set(VERSION.findall(query.casefold()))

    def relevance(t):
        artist, title = norm(t["artist"]), norm(t["title"])
        tokens = set((artist + " " + title).split())
        common = len(words & tokens)
        names = {artist, ARTIST_NAMES.get(artist, artist)}
        names.update(k for k, v in ARTIST_NAMES.items() if v in names)
        credited = any(phrase in (name + " " + title, title + " " + name) for name in names)
        exact = 2 if credited else int(phrase == title)
        version = set(VERSION.findall(t["title"].casefold())) == versions
        return (exact, common, version, common / max(1, len(tokens)), t["source"] == "sc")

    def distinct(rows):
        seen = set()
        for t in rows:
            signature = (t["source"], norm(t["artist"]), norm(t["title"]), t.get("duration"))
            if signature not in seen:
                seen.add(signature)
                yield t

    errors, items, pinned = [], {}, []
    with ThreadPoolExecutor(3) as pool:
        jobs = [pool.submit(lookup, s, query, interactive=True) for s in NAMES if s != exclude]
        for index, job in enumerate(as_completed(jobs)):
            try:
                rows = job.result()
            except Exception as exc:
                errors.append(exc)
                continue
            for item in rows:
                items.setdefault((item["source"], item["id"]), item)
            if partial and rows and not pinned and index + 1 < len(jobs):
                best = max(items.values(), key=relevance)
                pinned = [best] if relevance(best)[0] else []
                if pinned:
                    partial(pinned)
    if not items and errors:
        raise next((e for e in errors if reason(e).startswith("tls")), errors[0])
    return list(distinct(pinned + sorted(items.values(), key=relevance, reverse=True)))


def clean_title(title):
    return re.sub(
        r"\s*[-–—(\[]\s*(?:(?:\d{4} )?remaster(?:ed)?(?: \d{4})?|official (?:music )?(?:video|audio)|lyrics?|(?:prod|feat|ft)\.? [^)\]]+)[)\]]?\s*$",
        "",
        title,
        flags=re.I,
    ).strip()


def match_import(row, candidate):
    artist, title, duration, _ = row
    if set(VERSION.findall(title.casefold())) != set(VERSION.findall(candidate["title"].casefold())):
        return 0
    seconds = candidate.get("duration") or 0
    if seconds and (
        seconds <= 31
        and (not duration or duration > 40)
        or duration
        and abs(seconds - duration) > max(8, duration * 0.045)
    ):
        return 0
    name = clean_title(candidate["title"])
    credits = [(candidate["artist"], name)]

    for sep in re.finditer(r"[-–—|]", name):
        left, right = name[: sep.start()].strip(), name[sep.end() :].strip()
        credits.extend([(left, right), (right, left)])
    wanted = artist_name(artist)
    best = 0
    target = norm(title)
    for who, what in credits:
        if norm(clean_title(what)) != target:
            continue
        primary = re.split(r",\s*|\s+&\s+", who)[0]
        if who != candidate["artist"] and artist_name(primary) != wanted:
            continue
        for credit in [who, primary]:
            if artist_name(credit) == wanted:
                credit = artist
            value = score(row, dict(candidate, title=title, artist=credit))
            if value >= 0.86:
                best = max(best, value)
    return best
