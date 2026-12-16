"""Short-lived YouTube adapter. No HTTP server or browser is launched."""
import json
import os
import tempfile
import re
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "native"))
sys.path.insert(0, str(root))
sys.path.insert(0, str(root / "media_lib"))

def configure_proxy():
    port=os.getenv("KIZ_HTTP_PORT","")
    if port=="direct":
        for key in list(os.environ):
            if key.lower() in ("http_proxy","https_proxy","all_proxy"):
                del os.environ[key]
        os.environ["no_proxy"]=os.environ["NO_PROXY"]="*"
    for key in ("REQUESTS_CA_BUNDLE","CURL_CA_BUNDLE","SSL_CERT_FILE"):
        if os.getenv(key) and not Path(os.environ[key]).exists():
            del os.environ[key]
    if port.isdecimal() and 0<int(port)<65536:
        for key in ("http_proxy","https_proxy","HTTP_PROXY","HTTPS_PROXY"):
            os.environ[key]="http://127.0.0.1:"+port
        os.environ["no_proxy"]=os.environ["NO_PROXY"]="localhost,127.0.0.1"


def soundcloud(action, key, limit=22, quality="best", url=""):
    from music_cache import CACHE, ENCODER, store_audio, browser_session
    from yt_dlp import YoutubeDL
    from yt_dlp.extractor.soundcloud import SoundcloudIE, SoundcloudSearchIE
    def client(options):
        # These requests never need the other site extractors.
        ydl = YoutubeDL(options, auto_init=False)
        for extractor in (SoundcloudSearchIE(),SoundcloudIE()):
            # yt-dlp checks the extension of every "original" image with HEAD.
            # We only display the 500px JPEG, so don't probe unused variants.
            extractor._ARTWORK_MAP = {"t500x500":500}
            ydl.add_info_extractor(extractor)
        return ydl
    opts = {"quiet":True, "noprogress":True, "no_warnings":True, "socket_timeout":10, "retries":1, "extractor_retries":1, "noplaylist":True,
             "ffmpeg_location":str(ENCODER) if ENCODER.exists() else None}
    if os.getenv("KIZ_HTTP_PORT")=="direct":
        opts["proxy"]=""
    if action == "sc-search":
        opts.update(extract_flat=True, playlistend=limit)
        with client(opts) as ydl:
            query=f"scsearch{limit}:"+key
            try:
                entries=ydl.extract_info(query,download=False)["entries"]
            except Exception as exc:
                if not any(s in str(exc) for s in ("401","403","client_id")):
                    raise
                with client(dict(opts,cachedir=False)) as fresh:
                    entries=list(fresh.extract_info(query,download=False)["entries"])
            tracks = []
            for item in entries:
                if not item or not str(item.get("id","")).isdigit():
                    continue
                artist = item.get("artist") or item.get("uploader") or "SoundCloud"
                title = item.get("title") or "Track"
                if title.lower().startswith(artist.lower()+" - "):
                    title = title[len(artist)+3:]
                images = item.get("thumbnails") or []
                urls=[i["url"] for i in images if i and i.get("url")]
                image = next((url for url in urls if "t500x500" in url), urls[-1] if urls else "")
                tracks.append(dict(source="sc", id=str(item["id"]),title=title,artist=artist,
                                   image=image,url=item.get("webpage_url") or "",duration=round(item.get("duration") or 0)))
            return tracks
    if not re.fullmatch("[0-9]{1,20}",key):
        raise ValueError("Invalid track ID")
    if session := browser_session("sc"):
        opts["cookiesfrombrowser"] = session
    cache=CACHE
    cache.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        opts.update(format="bestaudio[ext=m4a]/bestaudio[ext=mp3]/bestaudio",max_filesize=120_000_000,
                    concurrent_fragment_downloads=10,skip_unavailable_fragments=False,fragment_retries=2,
                    outtmpl=str(Path(tmp)/"track.%(ext)s"))
        if quality in ("64","96"):
            opts["format_sort"]=["abr:"+quality]
        links=["https://api.soundcloud.com/tracks/soundcloud%3Atracks%3A"+key]
        if re.fullmatch(r"https://soundcloud\.com/[\w-]+/[\w-]+/?",url):
            links.append(url)
        with client(opts) as ydl:
            for idx,link in enumerate(links):
                try:
                    info=ydl.extract_info(link,download=False)
                    if str(info.get("id"))!=key:
                        raise ValueError("track")
                    ydl.process_info(info)
                    break
                except Exception as error:
                    if idx+1==len(links) or "drm" in str(error).lower():
                        raise
        for ext in ["m4a","mp3","opus","ogg","webm"]:
            p=Path(tmp)/("track."+ext)
            if p.is_file() and p.stat().st_size:
                return str(store_audio(p,"sc-"+key,quality))
    raise ValueError("SoundCloud: нет доступной аудиодорожки")


def check_session(service, kind):
    from music_cache import browser_session
    from yt_dlp import YoutubeDL
    session = browser_session(service, kind)
    if not session:
        return False
    with YoutubeDL(dict(cookiesfrombrowser=session, quiet=True, no_warnings=True,
                        socket_timeout=8, retries=0), auto_init=False) as client:
        if service == "yt":
            from yt_dlp.extractor.youtube import YoutubeIE
            return bool(YoutubeIE(client).is_authenticated)
        from yt_dlp.extractor.soundcloud import SoundcloudIE
        extractor = SoundcloudIE(client)
        extractor.initialize()
        return "Authorization" in extractor._HEADERS


def run():
    configure_proxy()
    action, key = sys.argv[1:3]
    quality=sys.argv[3] if len(sys.argv)>3 else "best"
    if action=="browsers":
        from browsers import installed
        return installed()
    if action=="check-session":
        return check_session(key,quality)
    if action=="spotify-track":
        from playlists import spotify_track
        t=spotify_track(key)
        return [t] if t else []
    if action=="lyric-search":
        from live import lyric_search
        return lyric_search(key,sys.argv[3],int(sys.argv[4]))
    if action in ("combined","bandcamp","resolve","probe"):
        import sources
        if action=="probe":
            return sources.probe()
        if action=="resolve":
            return sources.resolve(json.loads(key),quality,sys.argv[4]=="auto")
        return sources.search(key) if action=="combined" else sources.bandcamp(key)
    if action in ("sc-search","sc-audio"):
        return soundcloud(action,key,quality=quality)
    if action == "audio":
        from music_cache import download
        return str(download(key, quality))
    if action == "search":
        from sources import lookup
        return lookup("yt", key)
    if action == "lyrics":
        from live import lyrics
        return lyrics(key, sys.argv[3], sys.argv[4], int(sys.argv[5]),extended=True,
                      previous=sys.argv[6] if len(sys.argv)>6 and sys.argv[6] else None)
    raise ValueError("Unknown request")


if __name__ == "__main__":
    try:
        print(json.dumps(run()))
    except Exception as error:
        import sources
        print(json.dumps({"error": sources.reason(error)}))
