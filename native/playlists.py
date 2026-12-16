"""Read public playlist metadata; never download audio during matching."""
import html
import csv
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import zipfile
import unicodedata
from difflib import SequenceMatcher
from urllib.parse import parse_qs, unquote, urlsplit

from youtube import soundcloud
from live import youtube, track, requests


def get(url):
    response = requests.get(url, timeout=16, headers={"User-Agent":"Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"})
    response.raise_for_status()
    return response


def song(artist, title, seconds=0, direct=None):
    return (artist.strip(), title.strip(), round(seconds or 0), direct)


def spotify_row(t):
    if not t:
        return song("", "")
    title = (t.get("title") or "").strip()
    artist = (t.get("artist") or "").replace("\xa0"," ").strip()
    if not title or not artist:
        return song(artist,title)
    key = (t.get("id") or "").split(":")[-1]
    if not re.fullmatch("[a-zA-Z0-9]{22}",key):
        key = hashlib.sha256(json.dumps([artist,title,t.get("duration")]).encode()).hexdigest()[:32]
    image = t.get("image") or ""
    if not image.startswith("https://i.scdn.co/"):
        image = ""
    duration = max(0,round(t.get("duration") or 0))
    direct = dict(source="sp",id=key,title=title,artist=artist,duration=duration,image=image)
    return song(artist,title,duration,direct)


def spotify_entity(page):
    data = re.search(r"""<script[^>]*id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>""", page, re.S)
    if not data:
        raise ValueError("spotify")
    return json.loads(data[1])["props"]["pageProps"]["state"]["data"]["entity"]


def spotify(page):
    entity = spotify_entity(page)
    rows = [spotify_row(dict(id=t.get("uri"),artist=t.get("subtitle"),title=t.get("title"),
                             duration=(t.get("duration") or 0)/1000)) if t else song("","")
            for t in entity["trackList"]]
    return entity["name"], rows


def spotify_track(query):
    match = re.fullmatch(r"(?:spotify:track:|https?://open\.spotify\.com/(?:(?:intl-[\w-]+|embed)/)?track/)([a-zA-Z0-9]{22})/?(?:[?#].*)?",query.strip())
    if not match:
        return None
    entity = spotify_entity(get("https://open.spotify.com/embed/track/"+match[1]).text)
    artists = ", ".join(a["name"] for a in entity.get("artists",[]) if a.get("name"))
    row = spotify_row(dict(id=match[1],artist=artists,title=entity.get("title") or entity.get("name"),
                           duration=(entity.get("duration") or 0)/1000))
    if not row[3]:
        raise ValueError("spotify")
    return row[3]


# The matching Playwright build uses this exact Chrome for Testing release.
SHELL_VERSION = "160.0.8195.19"
SHELLS = {
    "win64": (132248409,"4dec27f774b4f0dd935c81fcddd480ec8bba5f80acc3d57331164966d7dd9e25"),
    "linux64": (137509322,"0809928b7d89fff5fbb0f135afd93b950be8d4260631eda83f9ab7bda23e5e2b"),
}


def portable_shell(progress):
    platform = "win64" if os.name=="nt" else "linux64"
    size,digest = SHELLS[platform]
    name = "chrome-headless-shell-"+platform
    folder = Path(os.environ["KIZ_DATA"])/"spotify-engine"
    target = folder/SHELL_VERSION
    exe = target/("chrome-headless-shell.exe" if os.name=="nt" else "chrome-headless-shell")
    if exe.is_file():
        return exe
    folder.mkdir(parents=True,exist_ok=True)
    url = f"https://storage.googleapis.com/chrome-for-testing-public/{SHELL_VERSION}/{platform}/{name}.zip"
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        archive = Path(tmp)/"shell.zip"
        sha = hashlib.sha256()
        progress(0,100,"engine")
        with requests.get(url,stream=True,timeout=(8,30)) as response, archive.open("wb") as stream:
            response.raise_for_status()
            last = 0
            for block in response.iter_content(256*1024):
                stream.write(block)
                sha.update(block)
                if stream.tell()>size:
                    raise ValueError("engine")
                percent = stream.tell()*100//size
                if percent!=last:
                    progress(percent,100,"engine")
                    last=percent
        if sha.hexdigest()!=digest:
            raise ValueError("engine")
        with zipfile.ZipFile(archive) as z:
            z.extractall(tmp)
        unpacked = Path(tmp)/name
        (unpacked/exe.name).chmod(0o755)
        try:
            unpacked.rename(target)
        except OSError:
            if not exe.is_file():
                raise
    return exe


def full_spotify(key, progress):
    try:
        return browser_playlist(key,progress)
    except ValueError as exc:
        if str(exc) not in ("browser","launch","spotify","incomplete") or not os.getenv("KIZ_DATA"):
            raise
        prior = str(exc)
    try:
        shell=portable_shell(progress)
    except (OSError,ValueError,requests.RequestException,zipfile.BadZipFile) as exc:
        if prior in ("spotify","incomplete"):
            raise ValueError(prior) from exc
        raise ValueError("engine") from exc
    progress(0,1,"read")
    return browser_playlist(key,progress,shell)


def browser_playlist(key, progress, shell=None):
    # Embeds expose only a preview for long playlists; offset repeats page one.
    root = Path(__file__).resolve().parents[1]
    node = root/"tools"/("node.exe" if os.name=="nt" else "node")
    try:
        args=[node,root/"native/spotify.cjs",key]
        from browsers import spotify_paths
        paths = [shell] if shell else list(spotify_paths())
        if not paths:
            raise ValueError("browser")
        args.extend(paths)
        child = subprocess.Popen(args, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
    except OSError as exc:
        raise ValueError("adapter") from exc
    with child as proc:
        for line in proc.stdout:
            data = json.loads(line)
            if "progress" in data:
                progress(*data["progress"],"read")
            elif "tracks" in data:
                return data["name"], [spotify_row(t) for t in data["tracks"]]
            else:
                raise ValueError(data.get("error","spotify"))
    raise ValueError("launch")


def spotify_file(text):
    text = text.lstrip("\ufeff \r\n")
    if text.startswith("{"):
        lists = json.loads(text).get("playlists") or []
        if not lists:
            raise ValueError("file")
        # Spotify's account export can contain several named playlists.
        return [(p.get("name") or "Spotify", [spotify_row(dict(
            id=t.get("trackUri"),title=t.get("trackName"),artist=t.get("artistName")))
            if (t:=item.get("track")) else song("","") for item in p["items"]]) for p in lists]
    delimiter = max(",;\t",key=text.splitlines()[0].count)
    reader = csv.DictReader(io.StringIO(text),delimiter=delimiter)
    rows = []
    for row in reader:
        fields = {k.strip().lower():v for k,v in row.items() if k and v}
        title = fields.get("track name") or fields.get("title") or fields.get("track")
        artist = fields.get("artist name(s)") or fields.get("artist") or fields.get("artists") or fields.get("artist name")
        ms = fields.get("duration (ms)") or fields.get("duration_ms") or "0"
        rows.append(spotify_row(dict(id=fields.get("track uri") or fields.get("spotify uri"),
                                     title=title,artist=artist,duration=int(ms)/1000 if ms.isdigit() else 0)))
    if not any(r[3] for r in rows):
        raise ValueError("file")
    return [("Spotify",rows)]


def vk(page):
    # Public VK pages expose audio tuples, or just rendered artist/title pairs.
    rows = []
    for encoded in re.findall(r'''data-audio=["']([^"']+)["']''', page):
        try:
            item = json.loads(html.unescape(encoded))
            rows.append(song(html.unescape(item[4]), html.unescape(item[3]), item[5]))
        except (ValueError, IndexError, TypeError, KeyError, AttributeError):
            continue
    if not rows:
        def plain(s):
            return html.unescape(re.sub("<[^>]+>", "", s)).strip()
        for part in re.split(r'class="[^"]*\b(?:audio_row|audio_item)\b[^"]*"', page)[1:]:
            artist = re.search(r'(?:audio_row__performers|audio_item__artist)[^>]*>(.*?)</div>', part, re.S)
            title = re.search(r'(?:audio_row__title_inner|audio_item__title)[^>]*>(.*?)</(?:span|div|a)>', part, re.S)
            if artist and title:
                rows.append(song(plain(artist[1]), plain(title[1])))
    name = re.search(r'<title>(.*?)</title>', page, re.S)
    return html.unescape(name[1]).split(" | ")[0] if name else "VK Music", rows


def sc_song(t):
    artist = t.get("artist") or t.get("uploader") or "SoundCloud"
    title = t.get("track") or t["title"]
    if " - " in title:
        artist, title = title.split(" - ", 1)
    data = dict(source="sc", id=str(t["id"]), title=title, artist=artist,
                duration=round(t.get("duration") or 0), image=t.get("thumbnail") or "",
                url=t.get("webpage_url") or "")
    return song(artist, title, data["duration"], data)


def read_playlist(link, client, progress=lambda *_:None):
    if link.strip().startswith("spotify:track:"):
        t=spotify_track(link)
        if t:
            return t["title"],[song(t["artist"],t["title"],t["duration"],t)]
    if re.fullmatch(r"spotify:playlist:[a-zA-Z0-9]{22}",link.strip()):
        link = "https://open.spotify.com/playlist/"+link.strip().split(":")[-1]
    p = urlsplit(link.strip())
    host = p.hostname or ""
    if p.scheme not in ("https", "http"):
        raise ValueError("link")
    path = unquote(p.path).strip("/")
    if host in ("spotify.link","spotify.app.link","on.soundcloud.com","vk.cc") and re.fullmatch(r"[\w-]+",path):
        target = requests.get("https://"+host+"/"+path,allow_redirects=False,timeout=12).headers.get("Location","")
        if urlsplit(target).hostname in ("open.spotify.com","soundcloud.com","m.soundcloud.com","vk.com","vk.ru"):
            return read_playlist(target,client,progress)
    if host in ("open.spotify.com", "play.spotify.com"):
        if "/track/" in p.path:
            t=spotify_track(link)
            if t:
                return t["title"],[song(t["artist"],t["title"],t["duration"],t)]
        key = re.fullmatch(r"(?:(?:intl-[\w-]+|embed|user/[^/]+)/)*playlist/([a-zA-Z0-9]{22})", path)
        if key:
            try:
                name,rows = spotify(get("https://open.spotify.com/embed/playlist/"+key[1]).text)
                if 0 < len(rows) < 100 and all(r[3] for r in rows):
                    return name,rows
            except (requests.RequestException,KeyError,ValueError,TypeError,AttributeError):
                pass
            return full_spotify(key[1],progress)
    if host in ("music.youtube.com", "www.youtube.com", "youtube.com", "m.youtube.com", "youtu.be"):
        key = parse_qs(p.query).get("list", [""])[0]
        if re.fullmatch(r"[\w-]+", key):
            data = (client or youtube()).get_playlist(key, limit=None)
            rows = []
            for t in data["tracks"]:
                if t.get("artists") and t.get("title"):
                    direct = track(t) if t.get("videoId") and t.get("isAvailable", True) else None
                    rows.append(song(t["artists"][0]["name"], t["title"], t.get("duration_seconds"), direct))
            return data["title"], rows
    if re.fullmatch(r"music\.yandex\.(ru|com|kz|by|uz)", host):
        old = re.fullmatch(r"users/([\w.@-]+)/playlists/(\d+)", path)
        new = re.fullmatch(r"playlists/([a-fA-F0-9-]{36})", path)
        if old or new:
            api = f"users/{old[1]}/playlists/{old[2]}" if old else "playlist/"+new[1]
            data = get("https://api.music.yandex.net/"+api).json()["result"]
            rows = []
            for entry in data["tracks"]:
                t = entry.get("track") or {}
                if t.get("artists") and t.get("title"):
                    rows.append(song(t["artists"][0]["name"], t["title"], (t.get("durationMs") or 0)/1000))
            return data["title"], rows
    if host in ("vk.com","m.vk.com","vk.ru","m.vk.ru","music.vk.com","music.vk.ru"):
        key = re.search(r"(?:audio_playlist|playlist/)(-?\d+)_(\d+)(?:_([\w-]+))?", path+"?"+unquote(p.query))
        if key:
            owner,number,access = key.groups()
            access = access or parse_qs(p.query).get("access_key",[""])[0]
            if not re.fullmatch(r"[\w-]*",access):
                raise ValueError("link")
            widget=f"https://vk.com/widget_playlist.php?oid={owner}&playlist_id={number}&hash={access}"
            canonical=f"https://vk.com/music/playlist/{owner}_{number}"+("_"+access if access else "")
            for url in [widget,canonical]:
                try:
                    name,rows=vk(get(url).text)
                    if rows:
                        return name,rows
                except requests.RequestException:
                    continue
            raise ValueError("vk")
    if host in ("soundcloud.com","www.soundcloud.com","m.soundcloud.com") and re.fullmatch(r"[\w-]+/sets/[\w-]+", path):
        from yt_dlp import YoutubeDL
        with YoutubeDL({"quiet":True,"no_warnings":True,"extract_flat":True,"socket_timeout":12,"retries":1}) as ydl:
            data = ydl.extract_info("https://soundcloud.com/"+path, download=False)
            def entries():
                entries = list(data["entries"])
                for index,t in enumerate(entries,1):
                    progress(index,len(entries),"read")
                    try:
                        if not t.get("title"):
                            t = ydl.extract_info(t["url"], download=False, process=False)
                        yield sc_song(t)
                    except Exception:
                        yield song("", "")
            return data["title"], list(entries())
    raise ValueError("link")


def norm(s):
    s = unicodedata.normalize("NFKC", s).casefold().replace("ё","е")
    s = re.split(r"\b(?:ft|feat|featuring)\b", s)[0]
    return " ".join(re.findall(r"\w+", s))


def score(row, t):
    artist, title, duration, _ = row
    a, b = norm(artist.split(",")[0]), norm(t["artist"])
    x, y = norm(title), norm(t["title"])
    if not all((a,b,x,y)):
        return 0
    if any((v in x.split()) != (v in y.split()) for v in ("remix","live","cover","slowed","instrumental","караоке","nightcore")):
        return 0
    sa = SequenceMatcher(None,a,b).ratio()
    st = SequenceMatcher(None,x,y).ratio()
    delta = abs(duration-t["duration"]) if duration and t.get("duration") else 0
    if sa < .76 or st < .78 or delta > max(15, duration*.09):
        return 0
    return .45*sa+.55*st-min(delta*.004,.06)


def resolve(row, client):
    artist,title,_,direct = row
    if not artist or not title or (direct and direct["source"] in ("yt","sp")):
        return direct
    query = f"{artist} {title}"
    try:
        songs = [track(t) for t in client.search(query,filter="songs",limit=6)
                 if t.get("videoId") and t.get("artists") and t.get("isAvailable",True)]
    except Exception:
        songs = []
    best = max(songs,key=lambda t:score(row,t),default=None)
    if best and score(row,best)>=.92:
        return best
    if direct:
        return direct
    try:
        songs.extend(soundcloud("sc-search",query,6))
    except Exception:
        pass
    best = max(songs,key=lambda t:score(row,t),default=None)
    if best and score(row,best)>=.85:
        return best


def closest(row, item):
    artist, title, duration, _ = row
    name = norm(item["title"])
    if not name or not norm(title):
        return 0
    combined = norm(item["artist"]+" "+item["title"])
    target = norm(artist+" "+title)
    title_match = SequenceMatcher(None,norm(title),name).ratio()
    full = max(SequenceMatcher(None,target,combined).ratio(),
               SequenceMatcher(None,target,name).ratio(),
               SequenceMatcher(None,norm(title+" "+artist),name).ratio())
    delta = abs(duration-item["duration"]) if duration and item.get("duration") else 0
    # Uploaders often put the artist in the title instead of the account name.
    # Treat a few seconds of silence as a tie and respect catalog relevance.
    return max(score(row,item), .75*full+.25*title_match, .8*title_match) - min(max(0,delta-3)*.005,.25)


def replace_missing(missing, progress, accept):
    cache = {}
    for i,(position,label,duration) in enumerate(missing):
        artist, _, title = label.partition(" — ")
        if not title:
            artist,title = "",artist
        query = f"{artist} {title}".strip()
        if norm(query) and query not in cache:
            try:
                cache[query] = soundcloud("sc-search",query,15)
            except Exception:
                cache[query] = []
        row = song(artist,title,duration)
        best = max(cache.get(query,()),key=lambda t:closest(row,t),default=None)
        if best and closest(row,best) >= .45:
            accept(position,best)
        progress(i+1,len(missing))


def preview(name,rows,progress):
    if not rows:
        raise ValueError("empty")
    tracks,missing = [],[]
    client = None
    for i,row in enumerate(rows):
        if not all(row[:2]) or (row[3] and row[3]["source"] in ("sp","yt")):
            t = row[3]
        else:
            progress(i+1,len(rows))
            if client is None:
                try:
                    client = youtube()
                except Exception:
                    client = False
            t = resolve(row,client)
        if t:
            tracks.append(t)
        else:
            missing.append([i," — ".join(filter(None,row[:2])) or "—",row[2]])
    return dict(name=name, tracks=tracks, missing=missing)


def run(link, progress):
    if isinstance(link,dict):
        try:
            lists = spotify_file(link["text"])
            if "index" not in link and len(lists)>1:
                return dict(choices=[[name,len(rows)] for name,rows in lists])
            name,rows = lists[link.get("index",0)]
        except (ValueError,IndexError,TypeError,KeyError,csv.Error,AttributeError):
            raise ValueError("file")
    else:
        name,rows = read_playlist(link,None,progress)
    return preview(name,rows,progress)
