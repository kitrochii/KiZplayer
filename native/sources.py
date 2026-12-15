"""Short-lived public catalog search, playback failover and connection checks."""
import html
import json
import re
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor, wait, FIRST_COMPLETED
from pathlib import Path
from urllib.parse import urlsplit

import requests
import music_cache
from live import search as yt_search
from playlists import norm, score, song
from youtube import soundcloud

BC_SEARCH = "https://bandcamp.com/api/bcsearch_public_api/1/autocomplete_elastic"
BC_LINK = re.compile(r"https://[a-z0-9-]+\.bandcamp\.com/track/[\w-]+/?")
NAMES = {"sc":"SoundCloud", "yt":"YouTube Music", "bc":"Bandcamp"}


def reason(error):
    text = str(error).lower()
    if "требует входа" in text or "sign in" in text:
        return "login"
    if "proxy" in text:
        return "proxy"
    if "certificate" in text or "tls" in text or "ssl:" in text:
        return "tls"
    if any(s in text for s in ("getaddrinfo", "name resolution", "resolve host")):
        return "dns"
    if "timed out" in text or "timeout" in text or isinstance(error, subprocess.TimeoutExpired):
        return "timeout"
    if "429" in text:
        return "429"
    if "403" in text or "not available in your country" in text:
        return "403"
    if isinstance(error, PermissionError):
        return "disk"
    if isinstance(error, subprocess.CalledProcessError) or "ffmpeg" in text:
        return "ffmpeg"
    return "unavailable"


def bandcamp(query):
    response = requests.post(BC_SEARCH, json={"search_text":query, "search_filter":"t",
                                            "full_page":True}, timeout=(5,10))
    response.raise_for_status()
    items = []
    for row in response.json()["auto"]["results"]:
        url = row.get("item_url_path") or ""
        if row.get("type")!="t" or not BC_LINK.fullmatch(url):
            continue
        image = row.get("img") or ""
        items.append(dict(source="bc", id=str(row["id"]), artist=row["band_name"],
                          title=row["name"], url=url, duration=0,
                          image=image if image.startswith("https://") else ""))
    return items


def bc_audio(track, quality):
    key, url = track["id"], track["url"]
    if not re.fullmatch(r"[0-9]{1,20}",key) or not BC_LINK.fullmatch(url):
        raise ValueError("track")
    response = requests.get(url, timeout=(5,12))
    response.raise_for_status()
    match = re.search(r'data-tralbum="([^"]+)"', response.text)
    if not match:
        raise ValueError("stream")
    tracks = json.loads(html.unescape(match[1]))["trackinfo"]
    entry = next(t for t in tracks if str(t["track_id"])==key)
    media = (entry.get("file") or {}).get("mp3-128","")
    if not media.startswith("https://") or not (urlsplit(media).hostname or "").endswith(".bcbits.com"):
        raise ValueError("stream")
    with tempfile.TemporaryDirectory(dir=music_cache.CACHE) as tmp:
        path = Path(tmp)/"track.mp3"
        with requests.get(media, stream=True, timeout=(5,15)) as audio, path.open("wb") as dest:
            audio.raise_for_status()
            if not audio.headers.get("Content-Type","").startswith("audio/"):
                raise ValueError("audio")
            for block in audio.iter_content(65536):
                if dest.tell()+len(block)>120_000_000:
                    raise ValueError("size")
                dest.write(block)
            if not dest.tell():
                raise ValueError("empty")
        return music_cache.store_audio(path,"bc-"+key,quality)


def lookup(source, query):
    if source=="yt":
        try:
            rows=yt_search("yt",query)
            if rows or query.startswith(("https://","http://")):
                return rows
        except Exception as exc:
            if reason(exc) in ("proxy","tls") or query.startswith(("https://","http://")):
                raise
            try:
                return video_search(query)
            except Exception:
                raise exc
        return video_search(query)
    if source=="sc":
        return soundcloud("sc-search",query)
    return bandcamp(query)


def video_search(query):
    seen=set()
    tracks=[]
    for item in youtube_uploads(query):
        if item["id"] not in seen:
            seen.add(item["id"])
            tracks.append(item)
    return tracks


def youtube_uploads(query):
    """Search public videos, not the Music songs index, for alternate uploads."""
    from yt_dlp import YoutubeDL
    with YoutubeDL(dict(quiet=True, no_warnings=True, extract_flat=True, socket_timeout=6,
                        retries=0, extractor_retries=0)) as ydl:
        rows = ydl.extract_info("ytsearch8:"+query, download=False)["entries"]
        tracks = []
        for item in rows:
            if not item or not item.get("duration") or item.get("live_status") == "is_live":
                continue
            artist = (item.get("channel") or item.get("uploader") or "").removesuffix(" - Topic")
            title = re.sub(r"\s*[\[(]official (?:music )?(?:video|audio)[\])]\s*$", "",
                           item.get("title") or "", flags=re.I)
            credits = [(artist, title)]
            parts = re.split(r"\s+[-–—]\s+", title, maxsplit=1)
            if len(parts) == 2:
                credits.extend([parts, parts[::-1]])
            for artist, title in credits:
                tracks.append(dict(source="yt",id=item["id"],artist=artist,title=title,
                                   duration=round(item["duration"])))
        return tracks


def collect(query, exclude=None):
    errors, items = [], []
    with ThreadPoolExecutor(3) as pool:
        jobs = [pool.submit(lookup,s,query) for s in NAMES if s!=exclude]
        if exclude == "yt":
            jobs.append(pool.submit(youtube_uploads,query))
        for job in jobs:
            try:
                items.extend(job.result())
            except Exception as exc:
                errors.append(exc)
    if not items and errors:
        raise errors[0]
    return items


def search(query):
    if urlsplit(query).hostname in ("youtube.com","youtu.be","www.youtube.com","music.youtube.com","m.youtube.com"):
        return lookup("yt",query)
    words = set(norm(query).split())
    def relevance(t):
        tokens = set(norm(t["artist"]+" "+t["title"]).split())
        common = len(words & tokens)
        return (common, common/max(1,len(tokens)), t["source"]=="sc")
    return sorted(collect(query), key=relevance, reverse=True)[:80]


def fetch(track, quality):
    source, key = track["source"], track["id"]
    if source not in NAMES or not re.fullmatch(r"[a-zA-Z0-9_-]{1,64}",key):
        raise ValueError("track")
    stem = key if source=="yt" else source+"-"+key
    for ext in (".m4a",".mp3"):
        path = music_cache.CACHE/(stem+ext)
        if path.is_file() and path.stat().st_size:
            return path
    if source=="yt":
        return music_cache.download(key,quality)
    if source=="sc":
        return Path(soundcloud("sc-audio",key,quality=quality,url=track.get("url","")))
    return bc_audio(track,quality)


def clean_title(title):
    return re.sub(r"\s*[-–—(\[]\s*(?:(?:\d{4} )?remaster(?:ed)?(?: \d{4})?|official (?:music )?(?:video|audio)|lyrics?|(?:prod|feat|ft)\.? [^)\]]+)[)\]]?\s*$",
                  "", title, flags=re.I).strip()


def match_import(row, candidate):
    artist, title, duration, _ = row
    seconds = candidate.get("duration") or 0
    if seconds and (seconds <= 31 and (not duration or duration > 40) or duration and abs(seconds-duration)>max(8,duration*.045)):
        return 0
    name = clean_title(candidate["title"])
    credits = [(candidate["artist"], name)]
    parts = re.split(r"\s*[-–—|]\s*", name, maxsplit=1)
    if len(parts)==2:
        credits.extend([parts,parts[::-1]])
    best = 0
    for who, what in credits:
        if norm(clean_title(what)) != norm(title):
            continue
        primary = re.split(r",\s*|\s+&\s+",who)[0]
        for credit in [who,primary]:
            value = score(row,dict(candidate,title=title,artist=credit))
            if value >= .86:
                best = max(best,value)
    return best


def imported_audio(track, quality, auto):
    # Spotify supplies metadata, never the audio. Resolve only on play/cache.
    artist = re.split("[,;]",track["artist"])[0].strip()
    title = clean_title(track["title"]) or track["title"]
    row = song(artist,title,track["duration"])
    query = f"{artist} {title}"
    tried = set()
    errors = []
    def attempt(items, limit):
        ranked = sorted(((match_import(row,t),t) for t in items),key=lambda p:p[0],reverse=True)
        for similarity, t in ranked:
            key = t["source"],t["id"]
            if not similarity or key in tried:
                continue
            tried.add(key)
            try:
                return str(fetch(t,quality))
            except Exception as exc:
                if reason(exc) in ("disk","proxy","ffmpeg"):
                    raise
                errors.append(exc)
                limit -= 1
                if limit == 0 or (t["source"]=="yt" and reason(exc)=="login"):
                    break
    with ThreadPoolExecutor(2) as pool:
        jobs = [pool.submit(lookup,source,query) for source in (("sc","yt") if auto else ("yt",))]
        # Prefer SoundCloud when both catalogs respond promptly; a stalled
        # SoundCloud lookup must not block an already available YouTube match.
        if auto:
            wait(jobs,return_when=FIRST_COMPLETED)
            if not jobs[0].done() and not wait(jobs[:1],timeout=1.5).done:
                jobs.reverse()
        for job in jobs:
            try:
                items = job.result()
            except Exception as exc:
                errors.append(exc)
                continue
            result = attempt(items,3 if auto else 1)
            if result:
                return result
    if auto and not any(reason(e) in ("login","proxy") for e in errors):
        try:
            uploads = youtube_uploads(query)
        except Exception as exc:
            errors.append(exc)
        else:
            result = attempt(uploads,2)
            if result:
                return result
    if errors:
        raise errors[-1]
    raise ValueError("unavailable")


def resolve(track, quality, auto):
    music_cache.CACHE.mkdir(parents=True,exist_ok=True)
    if track["source"]=="sp":
        return imported_audio(track,quality,auto)
    try:
        return str(fetch(track,quality))
    except Exception as original:
        if not auto or reason(original) in ("disk","proxy","ffmpeg"):
            raise
        row = song(track["artist"],track["title"],track["duration"])
        try:
            options = collect(f"{row[0]} {row[1]}",None if track["source"]=="sc" else track["source"])
        except Exception:
            raise original
        tried = {(track["source"],track["id"])}
        challenge = reason(original)=="login"
        def rank(t):
            # An account challenge often affects all videos on this connection.
            return (t["source"]=="yt" and not challenge, score(row,t))
        for candidate in sorted(options,key=rank,reverse=True):
            key = candidate["source"],candidate["id"]
            if key in tried:
                continue
            if candidate["source"]=="yt" and row[2] and abs(candidate["duration"]-row[2])>5:
                continue
            if score(row,candidate)<0.93 or norm(candidate["title"])!=norm(row[1]):
                continue
            if len(tried) >= 4:
                break
            tried.add(key)
            try:
                return str(fetch(candidate,quality))
            except Exception:
                continue
        raise original


def probe():
    # This process handles only this request. Never count an existing cache hit as a network success.
    def check(source):
        try:
            items = lookup(source,"Пилот Фобии" if source=="bc" else "greyrock фобии")
            if not items:
                return "empty",None
        except Exception as exc:
            return reason(exc),None
        try:
            fetch(items[0],"best")
            return "OK","OK"
        except Exception as exc:
            return "OK",reason(exc)
    with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(3) as pool:
        music_cache.CACHE = Path(tmp)
        results = {}
        for name,(search_status,audio_status) in zip(NAMES.values(),pool.map(check,NAMES)):
            results["search:"+name]=search_status
            if audio_status:
                results["audio:"+name]=audio_status
    for name,binary,flag in (("Node.js",music_cache.NODE,"--version"),("FFmpeg",music_cache.ENCODER,"-version")):
        try:
            subprocess.run([binary,flag],capture_output=True,timeout=6,check=True,
                           creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
            results[name]="OK"
        except (OSError,subprocess.SubprocessError):
            results[name]="missing"
    return results
