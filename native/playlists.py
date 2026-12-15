"""Read public playlist metadata; never download audio during matching."""
import html
import json
import re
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


def spotify(page):
    data = re.search(r'<script[^>]*id="__NEXT_DATA__"[^>]*>(.*?)</script>', page, re.S)
    entity = json.loads(data[1])["props"]["pageProps"]["state"]["data"]["entity"]
    rows = [song(t["subtitle"], t["title"], t.get("duration", 0)/1000)
            for t in entity["trackList"] if t.get("subtitle") and t.get("title")]
    return entity["name"], rows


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
        key = re.fullmatch(r"(?:(?:intl-[\w-]+|embed)/)?playlist/([a-zA-Z0-9]+)", path)
        if key:
            return spotify(get("https://open.spotify.com/embed/playlist/"+key[1]).text)
    if host in ("music.youtube.com", "www.youtube.com", "youtube.com", "m.youtube.com", "youtu.be"):
        key = parse_qs(p.query).get("list", [""])[0]
        if re.fullmatch(r"[\w-]+", key):
            data = client.get_playlist(key, limit=None)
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
    if not artist or not title or (direct and direct["source"]=="yt"):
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


def run(link, progress):
    client = youtube()
    name,rows = read_playlist(link,client,progress)
    if not rows:
        raise ValueError("empty")
    tracks,missing = [],[]
    for i,row in enumerate(rows):
        progress(i+1,len(rows))
        t = resolve(row,client)
        if t:
            tracks.append(t)
        else:
            missing.append([i," — ".join(filter(None,row[:2])) or "—",row[2]])
    return dict(name=name, tracks=tracks, missing=missing)
