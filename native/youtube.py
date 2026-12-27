"""Short-lived YouTube adapter. No HTTP server or browser is launched."""
import json
import hashlib
import time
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
    # Install before importing requests/yt-dlp, only in this short-lived adapter.
    # On Windows the OS can fetch missing intermediates, unlike a PEM snapshot.
    import truststore
    truststore.inject_into_ssl()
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


def tls_reason(error):
    text = str(error).lower()
    if "wrong_version_number" in text or "wrong version number" in text:
        return "tls-protocol"
    if "сертификат" in text or "certificateverifyerror" in text:
        if "срок" in text:
            return "tls-date"
        if "имя" in text:
            return "tls-host"
    if "hostname mismatch" in text or "not valid for" in text or "ip address mismatch" in text:
        return "tls-host"
    if "certificate has expired" in text or "certificate is not yet valid" in text:
        return "tls-date"
    if any(s in text for s in ("certificate_verify_failed","certificate verify failed",
                               "self-signed certificate","unable to get local issuer","certificate bundle",
                               "certificateverifyerror","sslcertverificationerror","сертификат")):
        return "tls-trust"
    if any(s in text for s in ("unexpected_eof","eof occurred in violation","tlsv1 alert",
                               "ssl_error_syscall","handshake operation timed out","connection reset by peer",
                               "winerror 10054")):
        return "tls-reset"
    if "certificate" in text or "tls" in text or "ssl:" in text or "sslerror" in text:
        return "tls"


def transient(error):
    code=tls_reason(error)
    if code:
        return code in ("tls","tls-reset")
    text=str(error).lower()
    return isinstance(error,(TimeoutError,ConnectionError)) or any(s in text for s in (
        "timed out","timeout","connection reset","connection aborted","remote end closed",
        "getaddrinfo","name resolution","network is unreachable","winerror 10054","unable to extract client id",
        "winerror 10060","http error 502","http error 503","http error 504"))


def soundcloud(action, key, limit=22, quality="best", url="", expected=0, *, diagnostic=None):
    # Bounded local search cache. Do not retain links or cache diagnostics.
    cache=stale=None
    if action=="sc-search" and diagnostic is None and "://" not in key and os.getenv("KIZ_DATA"):
        token=hashlib.sha256(json.dumps([os.getenv("KIZ_HTTP_PORT"),key,limit]).encode()).hexdigest()
        cache=Path(os.environ["KIZ_DATA"])/"sc-search"/(token[:2]+".json")
        try:
            age=time.time()-cache.stat().st_mtime
            entry=json.loads(cache.read_bytes())
            if 0<=age<86400 and entry["key"]==token and isinstance(entry["rows"],list) and entry["rows"]:
                stale=entry["rows"]
                if age<120:
                    return stale
        except (OSError,ValueError,TypeError,KeyError):
            pass
    args = action,key,limit,quality,url,expected
    try:
        result=_soundcloud(*args,compat=())
    except Exception as exc:
        code = tls_reason(exc)
        if stale and "http error 429" in str(exc).lower():
            return stale
        if code!="tls-trust" and not transient(exc):
            raise
        # TUN may route IPv4 while IPv6 handshakes stall. Preserve proxies.
        ipv4=code!="tls-trust"
        compat=("prefer-legacy-http-handler","no-certifi") if ipv4 else ("no-certifi",)
        if diagnostic is not None:
            from sources import reason
            diagnostic["SoundCloud · 1"]=reason(exc)
        try:
            result=_soundcloud(*args,compat=compat,ipv4=ipv4)
        except Exception as retry:
            if stale and transient(retry):
                return stale
            raise
        if diagnostic is not None:
            diagnostic["SoundCloud · IPv4" if ipv4 else "SoundCloud · CA"]="OK"
    if cache and result:
        try:
            cache.parent.mkdir(parents=True,exist_ok=True)
            with tempfile.TemporaryDirectory(dir=cache.parent) as tmp:
                new=Path(tmp)/"result"
                new.write_text(json.dumps(dict(key=token,rows=result)),encoding="utf8")
                new.replace(cache)
        except OSError:
            pass
    return result


def _soundcloud(action, key, limit, quality, url, expected, compat, ipv4=False):
    from music_cache import CACHE, ENCODER, store_audio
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
    opts = {"compat_opts":compat, "quiet":True, "noprogress":True, "no_warnings":True, "socket_timeout":8, "retries":1, "extractor_retries":1, "noplaylist":True,
             "ffmpeg_location":str(ENCODER) if ENCODER.exists() else None}
    port=os.getenv("KIZ_HTTP_PORT","")
    if port=="direct":
        opts["proxy"]=""
    elif port.isdecimal() and 0<int(port)<65536:
        opts["proxy"]="http://127.0.0.1:"+port
    if ipv4:
        opts["source_address"]="0.0.0.0"
    if action == "sc-search":
        opts.update(extract_flat=True, playlistend=limit,socket_timeout=5,extractor_retries=0)
        with client(opts) as ydl:
            query=f"scsearch{limit}:"+key
            link = re.fullmatch(r"https?://(?:(?:www|m)\.)?soundcloud\.com/([\w-]+/[\w-]+)/?(?:[?#].*)?",key)
            if link:
                # Resolve metadata only: a search must not request the audio formats.
                ie = ydl.get_info_extractor(SoundcloudIE.ie_key())
                ie.initialize()
                info = ie._call_api(ie._resolv_url("https://soundcloud.com/"+link[1]),
                                    link[1],headers=ie._HEADERS)
                entries = [ie._extract_info_dict(info,extract_flat=True)] if info.get("kind")=="track" else []
            else:
                # The bundled extractor already refreshes client_id on 401/403.
                # Repeating it with caching disabled doubles the requests on VPNs.
                entries=ydl.extract_info(query,download=False)["entries"]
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
                image = next((url for url in urls if "t500x500" in url),
                             item.get("thumbnail") or (urls[-1] if urls else ""))
                tracks.append(dict(source="sc", id=str(item["id"]),title=title,artist=artist,
                                   image=image,url=item.get("webpage_url") or "",duration=round(item.get("duration") or 0)))
            return tracks
    if not re.fullmatch("[0-9]{1,20}",key):
        raise ValueError("Invalid track ID")
    cache=CACHE
    cache.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        opts.update(format="bestaudio[ext=m4a][format_id!*=preview]/bestaudio[ext=mp3][format_id!*=preview]/bestaudio[format_id!*=preview]",max_filesize=120_000_000,
                    concurrent_fragment_downloads=1 if compat else 4,skip_unavailable_fragments=False,fragment_retries=2,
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
                    if (idx+1==len(links) or "drm" in str(error).lower() or tls_reason(error)
                            or transient(error) or "HTTP Error 429" in str(error)):
                        raise
        for ext in ["m4a","mp3","opus","ogg","webm"]:
            p=Path(tmp)/("track."+ext)
            if p.is_file() and p.stat().st_size:
                return str(store_audio(p,"sc-"+key,quality,expected or info.get("duration") or 0))
    raise ValueError("SoundCloud: нет доступной аудиодорожки")


def page_artwork(page, key):
    """A permalink can be reassigned. Only trust metadata for the requested ID."""
    marker = re.search(r"window\.__sc_hydration\s*=\s*",page)
    if not marker:
        return
    records,_ = json.JSONDecoder().raw_decode(page,marker.end())
    for record in records:
        if not isinstance(record,dict) or record.get("hydratable")!="sound":
            continue
        data=record.get("data") or {}
        if isinstance(data,dict) and str(data.get("id"))==key:
            return data.get("artwork_url") or (data.get("user") or {}).get("avatar_url")


def sc_cover(key, image, permalink="", *, resolved=None):
    """Fetch only public artwork; old playlists may have just a numeric ID."""
    import requests
    from urllib3.exceptions import HTTPError
    if not re.fullmatch(r"[0-9]{1,20}",key):
        raise ValueError("track")
    seen=set()
    with requests.Session() as session:
        def fetch(url):
            url=re.sub(r"^(?:http:)?//","https://",url or "")
            if not re.fullmatch(r"https://[ia][0-9]+\.sndcdn\.com/[\w./%-]+(?:\?[^\s]*)?",url):
                return
            if "/images/default_avatar" in url:
                return
            hd=re.sub(r"-(?:large|t300x300|small|badge|crop)(?=\.)","-t500x500",url)
            for candidate in (hd,url,hd.replace("-t500x500.","-large.")):
                if candidate in seen:
                    continue
                seen.add(candidate)
                try:
                    with session.get(candidate,timeout=(3,5),stream=True,allow_redirects=False) as r:
                        if r.status_code==200 and r.headers.get("Content-Type","").startswith("image/"):
                            data=r.raw.read(6_000_001,decode_content=True)
                            if 0<len(data)<=6_000_000:
                                if resolved is not None:
                                    resolved.append(candidate)
                                return data
                except requests.exceptions.SSLError as exc:
                    if not transient(exc):
                        raise
                except (requests.RequestException,OSError,HTTPError):
                    continue
        data=fetch(image)
        if data:
            return data
        link=re.fullmatch(r"https://(?:(?:www|m)\.)?soundcloud\.com/([\w-]+/[\w-]+)/?(?:[?#].*)?",permalink)
        if link:
            try:
                # The public track page can contain artwork even when oEmbed
                # returns no thumbnail. Keep both host and response size bounded.
                with session.get("https://soundcloud.com/"+link[1],timeout=(3,5),
                                 stream=True,allow_redirects=False) as page:
                    if page.status_code==200:
                        body=page.raw.read(2_000_000,decode_content=True).decode("utf8","replace")
                        data=fetch(page_artwork(body,key))
                        if data:
                            return data
            except (ValueError,TypeError,OSError,requests.RequestException,HTTPError):
                pass
        r=session.get("https://soundcloud.com/oembed",timeout=(3,5),allow_redirects=False,
                      params={"format":"json","url":"https://api.soundcloud.com/tracks/"+key})
        r.raise_for_status()
        return fetch(r.json().get("thumbnail_url"))


def run():
    configure_proxy()
    action, key = sys.argv[1:3]
    quality=sys.argv[3] if len(sys.argv)>3 else "best"
    if action in ("sc-cover","sc-cover-url"):
        resolved=[]
        data=sc_cover(key,quality,sys.argv[4] if len(sys.argv)>4 else "",resolved=resolved)
        if action=="sc-cover-url":
            return resolved[0] if resolved else ""
        if resolved and data:
            header = json.dumps({"url": resolved[0], "size": len(data)})
            sys.stdout.buffer.write(header.encode("ascii") + b"\n")
            sys.stdout.buffer.write(data)
        raise SystemExit(0)
    if action=="spotify-track":
        from playlists import spotify_track
        t=spotify_track(key)
        return [t] if t else []
    if action=="lyric-search":
        from live import lyric_search
        return lyric_search(key,sys.argv[3],int(sys.argv[4]))
    if action in ("combined","combined-live","bandcamp","resolve","probe"):
        import sources
        if action=="combined-live":
            def partial(rows):
                print(json.dumps({"partial":rows}),flush=True)
            return sources.search(key,partial,quality)
        if action=="probe":
            return sources.probe()
        if action=="resolve":
            track=json.loads(key)
            if len(sys.argv)>5:
                track["recording"]=sys.argv[5]
            return sources.resolve(track,quality,sys.argv[4]=="auto")
        return sources.search(key) if action=="combined" else sources.bandcamp(key)
    if action=="sc-audio":
        return soundcloud(action,key,quality=quality)
    if action == "audio":
        from music_cache import download
        return str(download(key, quality))
    if action in ("search","sc-search"):
        from sources import lookup
        return lookup("sc" if action=="sc-search" else "yt", key, interactive=True)
    if action == "lyrics":
        from live import lyrics
        return lyrics(key, sys.argv[3], sys.argv[4], int(sys.argv[5]),extended=True,
                      previous=sys.argv[6] if len(sys.argv)>6 and sys.argv[6] else None)
    raise ValueError("Unknown request")


if __name__ == "__main__":
    try:
        print(json.dumps(run()),flush=True)
    except Exception as error:
        import sources
        print(json.dumps({"error": sources.reason(error)}))
