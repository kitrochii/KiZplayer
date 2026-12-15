import json
import re
import sys
import webbrowser
import unicodedata
import music_cache
from functools import lru_cache
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / "lib"))
import requests

ADDRESS = ("127.0.0.1", 18761)
HOST = "%s:%d" % ADDRESS
URL = "http://" + HOST


class Session(requests.Session):
    def request(self, *args, **kwargs):
        kwargs["timeout"] = (5, 12)
        return super().request(*args, **kwargs)


def youtube():
    from ytmusicapi import YTMusic
    return YTMusic(requests_session=Session())


def track(t):
    pic = (t.get("thumbnails") or [{}])[-1].get("url") or ""
    return dict(id=t["videoId"], source="yt", title=t["title"],
                artist=t["artists"][0].get("name") or "YouTube", duration=round(t.get("duration_seconds") or 0),
                image=re.sub(r"=w\d+-h\d+", "=w480-h480", pic))


@lru_cache(60)
def search(source, query):
    url = urlsplit(query)
    if url.hostname in ("youtu.be", "youtube.com", "www.youtube.com", "music.youtube.com", "m.youtube.com"):
        params = parse_qs(url.query)
        video = url.path.strip("/") if url.hostname == "youtu.be" else params.get("v", [""])[0]
        if re.fullmatch(r"[\w-]{11}", video):
            t = youtube().get_song(video)["videoDetails"]
            return [dict(id=video, source="yt", title=t["title"], artist=t["author"].removesuffix(" - Topic"),
                         duration=int(t["lengthSeconds"]), image=t["thumbnail"]["thumbnails"][-1]["url"])]
        playlist = params.get("list", [""])[0]
        if re.fullmatch(r"[\w-]+", playlist):
            return [track(t) for t in youtube().get_playlist(playlist, limit=100)["tracks"][:100]
                    if t.get("videoId") and t.get("artists")]
        return []
    if source == "yt":
        return [track(t) for t in youtube().search(query, filter="songs", limit=20)
                 if t and t.get("videoId") and t.get("title") and t.get("artists") and t.get("isAvailable", True)]
    response = requests.get("https://api.audius.co/v1/tracks/search", params={"query":query, "limit":25}, timeout=12)
    response.raise_for_status()
    return [dict(id=t["id"], source="au", title=t["title"], artist=t["user"]["name"],
                 duration=t["duration"], image=(t.get("artwork") or {}).get("480x480", ""))
            for t in response.json()["data"] if t.get("is_streamable") and not t.get("is_stream_gated")]


def norm(s):
    return re.sub(r"[\W_]", "", unicodedata.normalize("NFKC",s).casefold().replace("ё", "е"))


def lyric_title(s):
    return re.sub(r"\s*(?:\(|\[|[-–—]\s+|\s+(?=feat\.?|ft\.?))"
                  r"(?:feat(?:uring)?\.?\s+.+|ft\.?\s+.+|prod\.?\s+.+|(?:\d{4} )?remaster(?:ed)?(?: \d{4})?|official (?:music )?(?:video|audio)|lyrics?|текст)[)\]]?\s*$",
                  "",s.strip(),flags=re.I).strip()


def credits(s):
    return [v.strip() for v in re.split(r"[,;]|\s+(?:&|x|feat(?:uring)?\.?|ft\.?|и)\s+",s,flags=re.I) if norm(v)]


def lyric_queries(title, artist):
    # A SoundCloud uploader may put both credits in the title, in either order.
    title = re.sub(r"\s*[\[(](?:official (?:music )?(?:video|audio)|lyrics?|текст)[\])]\s*$",
                   "", title.strip(), flags=re.I).strip()
    artist = artist.removesuffix(" - Topic").strip()
    if not norm(title):
        return
    if norm(artist):
        yield title, artist
    clean=lyric_title(title) or title
    artists=credits(artist)
    if artists and (clean!=title or artist!=artists[0]):
        yield clean,artists[0]
    parts = re.split(r"\s+[-–—]\s*|[-–—]\s+|[–—]", clean, maxsplit=1)
    if len(parts) == 2 and all(norm(part) for part in parts):
        left, right = parts
        yield left, right
        yield right, left
    if len(norm(clean)) >= 4:
        yield clean, None


def lyric_rows(title, artist):
    params = {"track_name": title}
    if artist:
        params["artist_name"] = artist
    response = requests.get("https://lrclib.net/api/search", params=params,
                            headers={"User-Agent":"KiZplayer/1.6.1 (local player)"}, timeout=(4, 7))
    response.raise_for_status()
    return response.json()


def lyric_search(title,artist,duration):
    # Manual selection may include different versions; show the user the credits.
    rows=lyric_rows(title.strip(),artist.strip())
    def rank(t):
        return (norm(t.get("trackName") or "")!=norm(title),not t.get("syncedLyrics"),
                abs((t.get("duration") or 0)-duration) if duration else 0)
    return [dict(title=t["trackName"],artist=t.get("artistName") or "",duration=round(t.get("duration") or 0),
                 timed=bool(t.get("syncedLyrics")),text=t.get("syncedLyrics") or t["plainLyrics"])
            for t in sorted(rows,key=rank) if t.get("trackName") and (t.get("syncedLyrics") or t.get("plainLyrics"))][:20]


def lrclib(title, artist, duration):
    rows = lyric_rows(title,artist)
    matches = [t for t in rows if norm(lyric_title(t.get("trackName") or "")) == norm(lyric_title(title))]
    if artist:
        def relevant(t):
            name=t.get("artistName") or ""
            if norm(name)==norm(artist):
                return True
            # A shared primary credit alone isn't enough for a different version.
            a,b=credits(artist),credits(name)
            return bool(a and b and norm(a[0])==norm(b[0]) and duration
                        and abs((t.get("duration") or 0)-duration)<=3)
        matches = [t for t in matches if relevant(t)]
    else:
        # Count artists before filtering on duration or lyrics availability:
        # a namesake with no lyrics still makes a title ambiguous.
        artists = {norm(t.get("artistName") or "") for t in matches}
        if len(rows) >= 20 or len(matches) > 5 or len(artists) != 1 or "" in artists:
            return {}
    def distance(t):
        return abs((t.get("duration") or 0) - duration)
    plain = None
    for t in sorted(matches, key=distance):
        aligned = duration > 0 and distance(t) <= 3
        if not artist and duration and not aligned:
            continue
        if aligned and (t.get("syncedLyrics") or "").strip():
            return dict(source="LRCLIB", lrc=t["syncedLyrics"])
        if not plain and (t.get("plainLyrics") or "").strip():
            plain = dict(source="LRCLIB", text=t["plainLyrics"])
    return plain or {}


@lru_cache(150)
def lyrics(video, title, artist, duration):
    plain = None
    if re.fullmatch(r"[\w-]{11}", video):
        try:
            yt = youtube()
            key = yt.get_watch_playlist(video, limit=1).get("lyrics")
            data = key and yt.get_lyrics(key, timestamps=True)
            if data and data["lyrics"]:
                if data["hasTimestamps"]:
                    return dict(source="YouTube Music", lines=[[l.start_time/1000, l.text] for l in data["lyrics"]])
                plain = dict(source="YouTube Music", text=data["lyrics"])
        except Exception as exc:
            print("YouTube lyrics:", exc)
    for name, credit in dict.fromkeys(lyric_queries(title, artist)):
        if not credit and plain:
            break
        try:
            found = lrclib(name, credit, duration)
        except requests.RequestException:
            if not plain:
                raise
            break
        if "lrc" in found:
            return found
        if found and not plain:
            plain=found
    return plain or {}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, body, mime="application/json", status=200):
        self.send_response(status)
        self.send_header("Content-Type", mime+"; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.headers.get("Host") != HOST or self.headers.get("Sec-Fetch-Site") == "cross-site":
            return self.send_error(403)
        u = urlsplit(self.path)
        q = {k:v[0][:500] for k,v in parse_qs(u.query).items()}
        files = {"/":("index.html","text/html"), "/style.css":("style.css","text/css"),
                 "/app.js":("app.js","text/javascript")}
        try:
            if u.path in files:
                file, mime = files[u.path]
                return self.send((ROOT/file).read_bytes(), mime)
            if u.path == "/yt-audio":
                return music_cache.serve(self, q.get("id", ""))
            if u.path == "/search":
                value = search(q["source"], q["q"])
            elif u.path == "/lyrics":
                args = (q.get("id",""), q["title"], q.get("artist",""), int(q["duration"]))
                value = lyrics.__wrapped__(*args) if q.get("refresh") else lyrics(*args)
            elif u.path == "/health":
                value = "KiZplayer Live"
            else:
                return self.send_error(404)
            self.send(json.dumps(value).encode())
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass
        except Exception as exc:
            print(type(exc).__name__, str(exc)[:200])
            self.send(b"{}",status=502)


if __name__ == "__main__":
    try:
        server = ThreadingHTTPServer(ADDRESS,Handler)
    except OSError:
        if requests.get(URL+"/health", timeout=2).json() != "KiZplayer Live":
            raise
        webbrowser.open(URL)
    else:
        print("KiZplayer •", URL, "\nЧтобы остановить сервер, закройте это окно.")
        if "--no-browser" not in sys.argv:
            webbrowser.open(URL)
        server.serve_forever()
