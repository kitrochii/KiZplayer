import re
import unicodedata
from difflib import SequenceMatcher

VERSIONS = {"remix", "live", "cover", "slowed", "instrumental", "караоке", "nightcore"}


def song(artist, title, seconds=0, direct=None):
    return artist.strip(), title.strip(), round(seconds or 0), direct


def norm(s):
    s = unicodedata.normalize("NFKC", s).casefold().replace("ё", "е")
    s = re.split(r"\b(?:ft|feat|featuring)\b", s)[0]
    return " ".join(re.findall(r"\w+", s))


def similarity(left, right):
    return SequenceMatcher(None, left, right).ratio()


def score(row, item):
    artist, title, duration, _ = row
    a, b = norm(artist.split(",")[0]), norm(item["artist"])
    x, y = norm(title), norm(item["title"])
    if not all((a, b, x, y)):
        return 0
    if VERSIONS.intersection(x.split()) != VERSIONS.intersection(y.split()):
        return 0
    delta = abs(duration - item["duration"]) if duration and item.get("duration") else 0
    if delta > max(15, duration * 0.09):
        return 0
    artist_match = similarity(a, b)
    if artist_match < 0.76:
        return 0
    title_match = similarity(x, y)
    if title_match < 0.78:
        return 0
    return 0.45 * artist_match + 0.55 * title_match - min(delta * 0.004, 0.06)


def closest(row, item):
    artist, title, duration, _ = row
    name = norm(item["title"])
    wanted = norm(title)
    if not name or not wanted:
        return 0
    combined = norm(item["artist"] + " " + item["title"])
    target = norm(artist + " " + title)
    title_match = similarity(wanted, name)
    full = max(
        similarity(target, combined),
        similarity(target, name),
        similarity(norm(title + " " + artist), name),
    )
    delta = abs(duration - item["duration"]) if duration and item.get("duration") else 0
    match = max(score(row, item), 0.75 * full + 0.25 * title_match, 0.8 * title_match)
    return match - min(max(0, delta - 3) * 0.005, 0.25)


def best_match(row, items, evaluate, previous=(0, None)):
    rating, best = previous
    for item in items:
        value = evaluate(row, item)
        if value > rating:
            rating, best = value, item
    return rating, best
