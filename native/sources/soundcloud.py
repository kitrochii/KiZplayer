import hashlib
import json
import os
import re
import tempfile
from pathlib import Path

from .errors import reason, tls_reason, transient


def request(action, key, limit=22, quality="best", url="", expected=0, *, diagnostic=None):
    cache = stale = None
    if action == "sc-search" and diagnostic is None and "://" not in key and os.getenv("KIZ_DATA"):
        from music_cache import age_seconds

        token = hashlib.sha256(json.dumps([os.getenv("KIZ_HTTP_PORT"), key, limit]).encode()).hexdigest()
        cache = Path(os.environ["KIZ_DATA"]) / "sc-search" / (token[:2] + ".json")
        try:
            age = age_seconds(cache)
            entry = json.loads(cache.read_bytes())
            if (
                0 <= age < 86400
                and entry["key"] == token
                and isinstance(entry["rows"], list)
                and entry["rows"]
            ):
                stale = entry["rows"]
                if age < 120:
                    return stale
        except (OSError, ValueError, TypeError, KeyError):
            pass
    args = action, key, limit, quality, url, expected
    try:
        result = _request(*args, compat=())
    except Exception as exc:
        code = tls_reason(exc)
        if stale and "http error 429" in str(exc).lower():
            return stale
        if code != "tls-trust" and not transient(exc):
            raise
        # TUN may route IPv4 while IPv6 handshakes stall. Preserve proxies.
        ipv4 = code != "tls-trust"
        compat = ("prefer-legacy-http-handler", "no-certifi") if ipv4 else ("no-certifi",)
        if diagnostic is not None:
            diagnostic["SoundCloud · 1"] = reason(exc)
        try:
            result = _request(*args, compat=compat, ipv4=ipv4)
        except Exception as retry:
            if stale and transient(retry):
                return stale
            raise
        if diagnostic is not None:
            diagnostic["SoundCloud · IPv4" if ipv4 else "SoundCloud · CA"] = "OK"
    if cache and result:
        try:
            cache.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=cache.parent) as tmp:
                new = Path(tmp) / "result"
                new.write_text(json.dumps(dict(key=token, rows=result)), encoding="utf8")
                new.replace(cache)
        except OSError:
            pass
    return result


def _request(action, key, limit, quality, url, expected, compat, ipv4=False):
    from music_cache import CACHE, ENCODER, store_audio
    from yt_dlp import YoutubeDL
    from yt_dlp.extractor.soundcloud import SoundcloudIE, SoundcloudSearchIE

    def client(options):
        # These requests never need the other site extractors.
        ydl = YoutubeDL(options, auto_init=False)
        for extractor in (SoundcloudSearchIE(), SoundcloudIE()):
            # yt-dlp checks the extension of every "original" image with HEAD.
            # We only display the 500px JPEG, so don't probe unused variants.
            extractor._ARTWORK_MAP = {"t500x500": 500}
            ydl.add_info_extractor(extractor)
        return ydl

    opts = {
        "compat_opts": compat,
        "quiet": True,
        "noprogress": True,
        "no_warnings": True,
        "socket_timeout": 8,
        "retries": 1,
        "extractor_retries": 1,
        "noplaylist": True,
        "ffmpeg_location": str(ENCODER) if ENCODER.exists() else None,
    }
    port = os.getenv("KIZ_HTTP_PORT", "")
    if port == "direct":
        opts["proxy"] = ""
    elif port.isdecimal() and 0 < int(port) < 65536:
        opts["proxy"] = "http://127.0.0.1:" + port
    if ipv4:
        opts["source_address"] = "0.0.0.0"
    if action == "sc-search":
        opts.update(extract_flat=True, playlistend=limit, socket_timeout=5, extractor_retries=0)
        with client(opts) as ydl:
            query = f"scsearch{limit}:" + key
            link = re.fullmatch(
                r"https?://(?:(?:www|m)\.)?soundcloud\.com/([\w-]+/[\w-]+)/?(?:[?#].*)?", key
            )
            if link:
                # Resolve metadata only: a search must not request the audio formats.
                ie = ydl.get_info_extractor(SoundcloudIE.ie_key())
                ie.initialize()
                info = ie._call_api(
                    ie._resolv_url("https://soundcloud.com/" + link[1]), link[1], headers=ie._HEADERS
                )
                entries = (
                    [ie._extract_info_dict(info, extract_flat=True)]
                    if info.get("kind") == "track"
                    else []
                )
            else:
                # The bundled extractor already refreshes client_id on 401/403.
                # Repeating it with caching disabled doubles the requests on VPNs.
                entries = ydl.extract_info(query, download=False)["entries"]
            tracks = []
            for item in entries:
                if not item or not str(item.get("id", "")).isdigit():
                    continue
                artist = item.get("artist") or item.get("uploader") or "SoundCloud"
                title = item.get("title") or "Track"
                if title.lower().startswith(artist.lower() + " - "):
                    title = title[len(artist) + 3 :]
                images = item.get("thumbnails") or []
                urls = [i["url"] for i in images if i and i.get("url")]
                image = next(
                    (url for url in urls if "t500x500" in url),
                    item.get("thumbnail") or (urls[-1] if urls else ""),
                )
                tracks.append(
                    dict(
                        source="sc",
                        id=str(item["id"]),
                        title=title,
                        artist=artist,
                        image=image,
                        url=item.get("webpage_url") or "",
                        duration=round(item.get("duration") or 0),
                    )
                )
            return tracks
    if not re.fullmatch("[0-9]{1,20}", key):
        raise ValueError("Invalid track ID")
    cache = CACHE
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        opts.update(
            format="bestaudio[ext=m4a][format_id!*=preview]/bestaudio[ext=mp3][format_id!*=preview]/bestaudio[format_id!*=preview]",
            max_filesize=120_000_000,
            concurrent_fragment_downloads=1 if compat else 4,
            skip_unavailable_fragments=False,
            fragment_retries=2,
            outtmpl=str(Path(tmp) / "track.%(ext)s"),
        )
        if quality in ("64", "96"):
            opts["format_sort"] = ["abr:" + quality]
        links = ["https://api.soundcloud.com/tracks/soundcloud%3Atracks%3A" + key]
        if re.fullmatch(r"https://soundcloud\.com/[\w-]+/[\w-]+/?", url):
            links.append(url)
        with client(opts) as ydl:
            for idx, link in enumerate(links):
                try:
                    info = ydl.extract_info(link, download=False)
                    if str(info.get("id")) != key:
                        raise ValueError("track")
                    ydl.process_info(info)
                    break
                except Exception as error:
                    if (
                        idx + 1 == len(links)
                        or "drm" in str(error).lower()
                        or tls_reason(error)
                        or transient(error)
                        or "HTTP Error 429" in str(error)
                    ):
                        raise
        for ext in ["m4a", "mp3", "opus", "ogg", "webm"]:
            p = Path(tmp) / ("track." + ext)
            if p.is_file() and p.stat().st_size:
                return str(store_audio(p, "sc-" + key, quality, expected or info.get("duration") or 0))
    raise ValueError("unavailable")
