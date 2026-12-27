import html
import json
import re
from urllib.parse import parse_qs, unquote, urlsplit

from live import youtube, track, requests
from sources import spotify
from sources.records import best_match, closest, norm, score, song
from sources.soundcloud import request as soundcloud


def get(url):
    response = requests.get(
        url,
        timeout=16,
        headers={
            "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
        },
    )
    response.raise_for_status()
    return response


def spotify_track(query):
    return spotify.track(query, get)


def vk(page):
    rows = []
    for encoded in re.findall(r"""data-audio=["']([^"']+)["']""", page):
        try:
            item = json.loads(html.unescape(encoded))
            rows.append(song(html.unescape(item[4]), html.unescape(item[3]), item[5]))
        except (ValueError, IndexError, TypeError, KeyError, AttributeError):
            continue
    if not rows:

        def plain(s):
            return html.unescape(re.sub("<[^>]+>", "", s)).strip()

        for part in re.split(r'class="[^"]*\b(?:audio_row|audio_item)\b[^"]*"', page)[1:]:
            artist = re.search(
                r"(?:audio_row__performers|audio_item__artist)[^>]*>(.*?)</div>", part, re.S
            )
            title = re.search(
                r"(?:audio_row__title_inner|audio_item__title)[^>]*>(.*?)</(?:span|div|a)>", part, re.S
            )
            if artist and title:
                rows.append(song(plain(artist[1]), plain(title[1])))
    name = re.search(r"<title>(.*?)</title>", page, re.S)
    return html.unescape(name[1]).split(" | ")[0] if name else "VK Music", rows


def sc_song(t):
    artist = t.get("artist") or t.get("uploader") or "SoundCloud"
    title = t.get("track") or t["title"]
    if " - " in title:
        artist, title = title.split(" - ", 1)
    data = dict(
        source="sc",
        id=str(t["id"]),
        title=title,
        artist=artist,
        duration=round(t.get("duration") or 0),
        image=t.get("thumbnail") or "",
        url=t.get("webpage_url") or "",
    )
    return song(artist, title, data["duration"], data)


def read_playlist(link, client, progress=lambda *_: None):
    link = link.strip()
    p = urlsplit(link)
    host = p.hostname or ""
    if link.startswith("spotify:") or (
        p.scheme in ("https", "http") and host in ("open.spotify.com", "play.spotify.com")
    ):
        return spotify.read(link, get, progress)
    if p.scheme not in ("https", "http"):
        raise ValueError("link")
    path = unquote(p.path).strip("/")
    if host in ("spotify.link", "spotify.app.link", "on.soundcloud.com", "vk.cc") and re.fullmatch(
        r"[\w-]+", path
    ):
        target = requests.get(
            "https://" + host + "/" + path, allow_redirects=False, timeout=12
        ).headers.get("Location", "")
        if urlsplit(target).hostname in (
            "open.spotify.com",
            "soundcloud.com",
            "m.soundcloud.com",
            "vk.com",
            "vk.ru",
        ):
            return read_playlist(target, client, progress)
    if host in ("music.youtube.com", "www.youtube.com", "youtube.com", "m.youtube.com", "youtu.be"):
        key = parse_qs(p.query).get("list", [""])[0]
        if re.fullmatch(r"[\w-]+", key):
            data = (client or youtube()).get_playlist(key, limit=None)
            rows = []
            for t in data["tracks"]:
                if t.get("artists") and t.get("title"):
                    direct = track(t) if t.get("videoId") and t.get("isAvailable", True) else None
                    rows.append(
                        song(t["artists"][0]["name"], t["title"], t.get("duration_seconds"), direct)
                    )
            return data["title"], rows
    if re.fullmatch(r"music\.yandex\.(ru|com|kz|by|uz)", host):
        old = re.fullmatch(r"users/([\w.@-]+)/playlists/(\d+)", path)
        new = re.fullmatch(r"playlists/([a-fA-F0-9-]{36})", path)
        if old or new:
            api = f"users/{old[1]}/playlists/{old[2]}" if old else "playlist/" + new[1]
            data = get("https://api.music.yandex.net/" + api).json()["result"]
            rows = []
            for entry in data["tracks"]:
                t = entry.get("track") or {}
                if t.get("artists") and t.get("title"):
                    rows.append(
                        song(t["artists"][0]["name"], t["title"], (t.get("durationMs") or 0) / 1000)
                    )
            return data["title"], rows
    if host in ("vk.com", "m.vk.com", "vk.ru", "m.vk.ru", "music.vk.com", "music.vk.ru"):
        key = re.search(
            r"(?:audio_playlist|playlist/)(-?\d+)_(\d+)(?:_([\w-]+))?", path + "?" + unquote(p.query)
        )
        if key:
            owner, number, access = key.groups()
            access = access or parse_qs(p.query).get("access_key", [""])[0]
            if not re.fullmatch(r"[\w-]*", access):
                raise ValueError("link")
            widget = f"https://vk.com/widget_playlist.php?oid={owner}&playlist_id={number}&hash={access}"
            canonical = f"https://vk.com/music/playlist/{owner}_{number}" + (
                "_" + access if access else ""
            )
            for url in [widget, canonical]:
                try:
                    name, rows = vk(get(url).text)
                    if rows:
                        return name, rows
                except requests.RequestException:
                    continue
            raise ValueError("vk")
    if host in ("soundcloud.com", "www.soundcloud.com", "m.soundcloud.com") and re.fullmatch(
        r"[\w-]+/sets/[\w-]+", path
    ):
        from yt_dlp import YoutubeDL

        with YoutubeDL(
            {
                "quiet": True,
                "no_warnings": True,
                "extract_flat": True,
                "socket_timeout": 12,
                "retries": 1,
            }
        ) as ydl:
            data = ydl.extract_info("https://soundcloud.com/" + path, download=False)

            def entries():
                entries = list(data["entries"])
                for index, t in enumerate(entries, 1):
                    progress(index, len(entries), "read")
                    try:
                        if not t.get("title"):
                            t = ydl.extract_info(t["url"], download=False, process=False)
                        yield sc_song(t)
                    except Exception:
                        yield song("", "")

            return data["title"], list(entries())
    raise ValueError("link")


def resolve(row, client):
    artist, title, _, direct = row
    if not artist or not title or (direct and direct["source"] in ("yt", "sp")):
        return direct
    query = f"{artist} {title}"
    try:
        songs = [
            track(t)
            for t in client.search(query, filter="songs", limit=6)
            if t.get("videoId") and t.get("artists") and t.get("isAvailable", True)
        ]
    except Exception:
        songs = []
    rating, best = best_match(row, songs, score)
    if rating >= 0.92:
        return best
    if direct:
        return direct
    try:
        alternatives = soundcloud("sc-search", query, 6)
    except Exception:
        alternatives = []
    rating, best = best_match(row, alternatives or (), score, (rating, best))
    if rating >= 0.85:
        return best


def replace_missing(missing, progress, accept):
    results = {}
    matches = {}
    for i, (position, label, duration) in enumerate(missing, 1):
        artist, _, title = label.partition(" — ")
        if not title:
            artist, title = "", artist
        query = f"{artist} {title}".strip()
        row = song(artist, title, duration)
        key = (query, row)
        if key not in matches:
            if query not in results:
                try:
                    results[query] = soundcloud("sc-search", query, 15) if norm(query) else []
                except Exception:
                    results[query] = []
            matches[key] = best_match(row, results[query], closest)
        rating, best = matches[key]
        if rating >= 0.45:
            accept(position, best)
        progress(i, len(missing))


def preview(name, rows, progress):
    if not rows:
        raise ValueError("empty")
    tracks, missing = [], []
    client = None
    for i, row in enumerate(rows):
        if not all(row[:2]) or (row[3] and row[3]["source"] in ("sp", "yt")):
            t = row[3]
        else:
            progress(i + 1, len(rows))
            if client is None:
                try:
                    client = youtube()
                except Exception:
                    client = False
            t = resolve(row, client)
        if t:
            tracks.append(t)
        else:
            missing.append([i, " — ".join(filter(None, row[:2])) or "—", row[2]])
    return dict(name=name, tracks=tracks, missing=missing)


def run(link, progress):
    name, rows = read_playlist(link, None, progress)
    return preview(name, rows, progress)
