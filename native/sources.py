"""Short-lived public catalog search, playback failover and connection checks."""
import html
import hashlib
import json
import os
import re
import subprocess
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
from urllib.parse import urlsplit

import requests
import music_cache
from live import search as yt_search
from playlists import norm, score, song
from youtube import soundcloud, tls_reason, transient

BC_SEARCH = "https://bandcamp.com/api/bcsearch_public_api/1/autocomplete_elastic"
BC_LINK = re.compile(r"https://[a-z0-9-]+\.bandcamp\.com/track/[\w-]+/?")
NAMES = {"sc":"SoundCloud", "yt":"YouTube Music", "bc":"Bandcamp"}


def reason(error):
    text = str(error).lower()
    if text=="tls" and error.__cause__:
        return tls_reason(error.__cause__) or "tls"
    if "требует входа" in text or "sign in" in text:
        return "login"
    if code := tls_reason(error):
        return code
    if "proxy" in text:
        return "proxy"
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
        return music_cache.store_audio(path,"bc-"+key,quality,track.get("duration",0))


VERSION = re.compile(r"\b(?:remix|rework|remake|edit|live|cover|slowed|sped up|nightcore|"
                     r"instrumental|acoustic|karaoke|mashup|bootleg|кавер|ремикс|караоке)\b",re.I)


def audius_matches(query):
    # Only public, ungated streams. A cover can have exactly the original title.
    r = requests.get("https://api.audius.co/v1/tracks/search",
                     params={"query":query,"limit":32},timeout=(4,6))
    r.raise_for_status()
    return [dict(source="au",id=t["id"],artist=t["user"]["name"],title=t["title"],
                 duration=t["duration"]) for t in r.json()["data"]
            if t.get("is_streamable") and not t.get("is_stream_gated") and t.get("duration")
            and not VERSION.search(t.get("tags") or "") and not (t.get("remix_of") or {}).get("tracks")]


def audius_audio(track,quality):
    key = track["id"]
    if not re.fullmatch(r"[a-zA-Z0-9]+",key):
        raise ValueError("track")
    with tempfile.TemporaryDirectory(dir=music_cache.CACHE) as tmp:
        path = Path(tmp)/"track.mp3"
        with requests.get(f"https://api.audius.co/v1/tracks/{key}/stream",
                          stream=True,timeout=(4,10)) as r, path.open("wb") as out:
            r.raise_for_status()
            if not r.headers.get("Content-Type","").startswith("audio/"):
                raise ValueError("audio")
            for block in r.iter_content(65536):
                if out.tell()+len(block)>120_000_000:
                    raise ValueError("size")
                out.write(block)
        return music_cache.store_audio(path,"au-"+key,quality,track["duration"])


def lookup(source, query, *, interactive=False):
    if source=="au":
        return audius_matches(query)
    if source=="yt":
        try:
            rows=yt_search("yt",query,100 if interactive else 20)
            if rows or query.startswith(("https://","http://")):
                return rows
        except Exception as exc:
            if (reason(exc).startswith(("proxy","tls")) and not transient(exc)) or query.startswith(("https://","http://")):
                raise
            try:
                return video_search(query)
            except Exception:
                raise exc
        return video_search(query)
    if source=="sc":
        return soundcloud("sc-search",query,200 if interactive and "://" not in query else 22)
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
    opts=dict(quiet=True, no_warnings=True, extract_flat=True, socket_timeout=6,
              retries=0, extractor_retries=0)
    if os.getenv("KIZ_HTTP_PORT")=="direct":
        opts["proxy"]=""
    with YoutubeDL(opts) as ydl:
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


# Different catalog credits for the same artist. Never rewrite display metadata.
ARTIST_NAMES = {"плм":"полматери"}


def artist_name(value):
    name = norm(value)
    return ARTIST_NAMES.get(name,name)


def search(query, partial=None, exclude=None):
    if urlsplit(query).hostname in ("soundcloud.com","www.soundcloud.com","m.soundcloud.com"):
        return lookup("sc",query)
    if urlsplit(query).hostname in ("youtube.com","youtu.be","www.youtube.com","music.youtube.com","m.youtube.com"):
        return lookup("yt",query)
    phrase = norm(query)
    words = set(phrase.split())
    versions = set(VERSION.findall(query.casefold()))
    def relevance(t):
        artist,title = norm(t["artist"]),norm(t["title"])
        tokens = set((artist+" "+title).split())
        common = len(words & tokens)
        names = {artist,artist_name(artist)}
        names.update(k for k,v in ARTIST_NAMES.items() if v in names)
        credited = any(phrase in (name+" "+title,title+" "+name) for name in names)
        exact = 2 if credited else int(phrase==title)
        version = set(VERSION.findall(t["title"].casefold()))==versions
        return (exact,common,version,common/max(1,len(tokens)),t["source"]=="sc")
    def distinct(rows):
        # Keep independent sources, but not identical releases from the same
        # provider. Resolution and manual per-catalog search retain all IDs.
        seen=set()
        for t in rows:
            signature=(t["source"],norm(t["artist"]),norm(t["title"]),t.get("duration"))
            if signature not in seen:
                seen.add(signature)
                yield t
    errors, items, pinned = [], {}, []
    with ThreadPoolExecutor(3) as pool:
        jobs = [pool.submit(lookup,s,query,interactive=True) for s in NAMES if s!=exclude]
        for index,job in enumerate(as_completed(jobs)):
            try:
                rows = job.result()
            except Exception as exc:
                errors.append(exc)
                continue
            for item in rows:
                items.setdefault((item["source"],item["id"]),item)
            if partial and rows and not pinned and index+1<len(jobs):
                # Only expose strong early hits. Keep them under the pointer
                # when slower catalogs arrive, regardless of completion order.
                best = max(items.values(),key=relevance)
                pinned = [best] if relevance(best)[0] else []
                if pinned:
                    partial(pinned)
    if not items and errors:
        raise next((e for e in errors if reason(e).startswith("tls")),errors[0])
    return list(distinct(pinned+sorted(items.values(),key=relevance,reverse=True)))


def fetch(track, quality):
    source, key = track["source"], track["id"]
    if (source not in NAMES and source!="au") or not re.fullmatch(r"[a-zA-Z0-9_-]{1,64}",key):
        raise ValueError("track")
    stem = key if source=="yt" else source+"-"+key
    for ext in (".m4a",".mp3"):
        path = music_cache.CACHE/(stem+ext)
        if path.is_file() and path.stat().st_size:
            music_cache.check_audio(path,track.get("duration",0))
            return path
    if source=="au":
        return audius_audio(track,quality)
    if source=="yt":
        return music_cache.download(key,quality,track.get("duration",0))
    if source=="sc":
        return Path(soundcloud("sc-audio",key,quality=quality,url=track.get("url",""),
                               expected=track.get("duration",0)))
    return bc_audio(track,quality)


def clean_title(title):
    return re.sub(r"\s*[-–—(\[]\s*(?:(?:\d{4} )?remaster(?:ed)?(?: \d{4})?|official (?:music )?(?:video|audio)|lyrics?|(?:prod|feat|ft)\.? [^)\]]+)[)\]]?\s*$",
                  "", title, flags=re.I).strip()


def match_import(row, candidate):
    artist, title, duration, _ = row
    if set(VERSION.findall(title.casefold())) != set(VERSION.findall(candidate["title"].casefold())):
        return 0
    seconds = candidate.get("duration") or 0
    if seconds and (seconds <= 31 and (not duration or duration > 40) or duration and abs(seconds-duration)>max(8,duration*.045)):
        return 0
    name = clean_title(candidate["title"])
    credits = [(candidate["artist"], name)]
    # A hyphen inside the title or artist may precede the actual separator.
    for sep in re.finditer(r"[-–—|]",name):
        left,right = name[:sep.start()].strip(),name[sep.end():].strip()
        credits.extend([(left,right),(right,left)])
    wanted = artist_name(artist)
    best = 0
    for who, what in credits:
        if norm(clean_title(what)) != norm(title):
            continue
        primary = re.split(r",\s*|\s+&\s+",who)[0]
        if who != candidate["artist"] and artist_name(primary)!=wanted:
            continue
        for credit in [who,primary]:
            if artist_name(credit)==wanted:
                credit=artist
            value = score(row,dict(candidate,title=title,artist=credit))
            if value >= .86:
                best = max(best,value)
    return best


def resolve(track, quality, auto):
    """Reconnect imports to already verified recordings even when IDs differ."""
    cache = music_cache.CACHE
    cache.mkdir(parents=True,exist_ok=True)
    if not auto or not track.get("artist") or not track.get("title") or not track.get("duration"):
        return resolve_online(track,quality,auto)
    identity = [track["artist"].strip().casefold(),track["title"].strip().casefold(),track["duration"]]
    key = hashlib.sha256(json.dumps(identity).encode()).hexdigest()
    alias = cache/("match-"+key+".alt")
    if track["source"]=="sp" and not track.get("recording"):
        try:
            name = alias.read_text("ascii")
            if re.fullmatch(r"[\w-]{1,68}\.(mp3|m4a)",name,re.ASCII):
                music_cache.check_audio(cache/name,track["duration"])
                return str(cache/name)
        except (OSError,ValueError,music_cache.Unavailable):
            pass
    path = Path(resolve_online(track,quality,auto))
    if path.parent==cache and path.is_file():
        try:
            alias.write_text(path.name,"ascii")
        except OSError:
            pass
    return str(path)


def candidate_batches(source, query, searcher, kind):
    """Reuse public search metadata briefly. Never persist stream URLs."""
    if not os.getenv("KIZ_DATA") or source not in ("yt","au") or "://" in query:
        yield searcher(source,query)
        return
    token=hashlib.sha256(json.dumps([source,kind,query,os.getenv("KIZ_HTTP_PORT")]).encode()).hexdigest()
    path=music_cache.CACHE/(".candidates-"+token[:2]+".json")
    try:
        if 0 <= time.time()-path.stat().st_mtime < 90:
            data=json.loads(path.read_bytes())
            if data["key"]==token and isinstance(data["rows"],list) and all(
                isinstance(t,dict) and t.get("source")==source and
                all(isinstance(t.get(k),str) for k in ("id","artist","title")) and
                isinstance(t.get("duration"),(int,float)) for t in data["rows"]
            ):
                yield data["rows"]
    except (OSError,ValueError,TypeError,KeyError):
        pass
    # Only reached on a miss or when the cached candidates failed.
    rows=searcher(source,query)
    if rows:
        public=[{k:t.get(k) for k in ("id","source","artist","title","duration")} for t in rows[:40]]
        try:
            with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
                new=Path(tmp)/"rows"
                new.write_text(json.dumps(dict(key=token,rows=public)),encoding="utf8")
                new.replace(path)
        except OSError:
            pass
    yield rows


def resolve_online(track, quality, auto):
    """Race staggered provider lanes, never two downloads from the same lane."""
    original = track["source"]
    if not auto and original!="sp":
        return str(fetch(track,quality))
    artist = re.split("[,;]",track["artist"])[0].strip()
    title = clean_title(track["title"]) or track["title"]
    row = song(artist,title,track["duration"])
    query = f"{artist} {title}"
    first = ("sc" if auto else "yt") if original=="sp" else original
    # Share a short backoff across the queue's short-lived adapters. This
    # changes priority only: still try YouTube if other sources can't play.
    restricted = music_cache.CACHE/".youtube-restricted"
    try:
        recent_block = 0 <= time.time()-restricted.stat().st_mtime < 180
    except OSError:
        recent_block = False
    if auto and original=="yt" and recent_block and artist and title:
        first = "sc"
    preferred = track.get("recording","") if auto else ""
    provider,_,saved_id=preferred.partition(":")
    if provider in ("sc","yt","au","bc") and re.fullmatch(r"[\w-]{1,64}",saved_id,re.ASCII):
        first=provider
    else:
        preferred=""
    done, fallback = threading.Event(), threading.Event()
    transfers=threading.BoundedSemaphore(2)
    started = time.monotonic()
    errors = {}
    # A user-picked upload is not a suggestion: only race alternatives
    # after that exact ID fails. Preserve the URL for Bandcamp.
    manual = preferred == f"{original}:{track['id']}"
    if manual:
        try:
            return str(fetch(track,quality))
        except Exception as exc:
            if reason(exc) in ("disk","ffmpeg"):
                raise
            errors[original]=exc
            preferred=""
            fallback.set()
    # A failed primary wakes the next lane immediately. A merely slow one
    # gets a head start; the user needn't wait for its network timeout.
    def lane(source, delay):
        if delay:
            fallback.wait(delay)
        if done.is_set():
            return
        tried = {track["id"]} if manual and source==original else set()
        limit = (3 if source=="sc" else 2) if auto else 1

        def attempt(item):
            tried.add(item["id"])
            try:
                with transfers:
                    if done.is_set():
                        return
                    result = str(fetch(item,quality))
                    done.set()
                    fallback.set()
                if source=="yt" and recent_block:
                    try:
                        restricted.unlink(missing_ok=True)
                    except OSError:
                        pass
                return result
            except Exception as exc:
                errors.setdefault(source,exc)
                code=reason(exc)
                if code in ("disk","proxy","ffmpeg","tls-date","tls-host","tls-trust","tls-protocol") or (code=="429" and source!="yt"):
                    raise
                if source=="yt" and code in ("login","403","429"):
                    try:
                        restricted.touch()
                    except OSError:
                        pass
                    # A forbidden media URL may be specific to this upload.
                    # Wake other providers immediately and allow one distinct
                    # matched recording, but don't retry login/rate limits.
                    if code!="403" or recent_block or not auto:
                        raise
                if source=="yt" and code=="timeout":
                    raise
                if source==first:
                    fallback.set()

        if preferred and source==provider and source!="bc":
            result=attempt(dict(track,source=source,id=saved_id,url=""))
            if result:
                return result
            fallback.set()
        if source==original and track["id"] not in tried:
            result = attempt(track)
            if result or not auto:
                return result
        if not artist or not title:
            return
        searches = [lookup] if source!=original or source=="sc" else []
        if source=="yt" and auto:
            searches.append(lambda _,q:youtube_uploads(q))
        def batches():
            for searcher in searches:
                if done.is_set() or len(tried)>=limit:
                    return
                try:
                    kind="catalog" if searcher is lookup else "uploads"
                    for items in candidate_batches(source,query,searcher,kind):
                        yield items
                        if done.is_set() or len(tried)>=limit:
                            return
                except Exception as exc:
                    errors.setdefault(source,exc)
                    if reason(exc) in ("429","login","proxy","disk","tls-host","tls-trust","tls-date","tls-protocol"):
                        raise
                    if source==first:
                        fallback.set()
        for items in batches():
            if done.is_set() or len(tried)>=limit:
                break
            ranked = sorted(((match_import(row,t),t) for t in items if t["source"]==source),
                            key=lambda pair:(source==provider and pair[1]["id"]==saved_id,pair[0]),reverse=True)
            for similarity,item in ranked:
                if done.is_set() or len(tried)>=limit:
                    return
                if not similarity or item["id"] in tried:
                    continue
                # Don't start a second large download while the preferred
                # provider is still within its normal startup window.
                if source!=first:
                    fallback.wait(max(0,started+3-time.monotonic()))
                    if done.is_set():
                        return
                result = attempt(dict(item,duration=row[2] or item.get("duration",0)))
                if result:
                    return result

    pool = ThreadPoolExecutor(4)
    jobs = {pool.submit(lane,first,0):first}
    try:
        if auto:
            for source,delay in (("sc",.45),("yt",4.5 if recent_block else 1.3),("bc",3.5),("au",3.5)):
                if source!=first:
                    jobs[pool.submit(lane,source,delay)] = source
        for job in as_completed(jobs):
            source = jobs[job]
            try:
                result = job.result()
            except Exception as exc:
                if reason(exc) in ("disk","ffmpeg"):
                    raise
                errors.setdefault(source,exc)
            else:
                if result:
                    return result
            if source==first:
                fallback.set()
        # A secondary provider's TLS error says nothing about the requested ID.
        primary=errors.get(original) or errors.get(first)
        if primary and reason(primary)!="unavailable":
            raise primary
        for error in errors.values():
            if reason(error).startswith("tls"):
                raise error
        raise errors.get(original) or errors.get("yt") or errors.get(first) or ValueError("unavailable")
    finally:
        done.set()
        fallback.set()
        pool.shutdown(wait=False,cancel_futures=True)


def probe():
    import os,urllib.request
    port=os.getenv("KIZ_HTTP_PORT","0")
    mode="direct" if port=="direct" else "manual-proxy" if port not in ("","0") else (
        "system-proxy" if any(urllib.request.getproxies().get(k) for k in ("https","all")) else "system")
    network={"HTTPS":mode}
    # This process handles only this request. Never count an existing cache hit as a network success.
    def check(source):
        try:
            items = (soundcloud("sc-search","greyrock фобии",diagnostic=network) if source=="sc"
                     else lookup(source,"Пилот Фобии" if source=="bc" else "greyrock фобии"))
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
    results.update(network)
    return results
