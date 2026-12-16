"""Shared on-demand audio for both local players."""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent
BASE = Path(os.environ.get("LOCALAPPDATA") or os.environ.get("XDG_DATA_HOME") or Path.home()/".local/share")
DATA = Path(os.environ.get("KIZ_DATA", BASE/"KiZplayer"))
CACHE = DATA / "Music"
ENCODER = ROOT / "tools" / ("ffmpeg.exe" if os.name == "nt" else "ffmpeg")
NODE = ROOT / "tools" / ("node.exe" if os.name == "nt" else "node")
TYPES = {"webm": "audio/webm", "m4a": "audio/mp4"}
LOCKS = [threading.Lock() for _ in range(32)]
SLOTS = threading.BoundedSemaphore(2)


class Unavailable(Exception):
    pass


def browser_session(service, checking=None):
    """Only use dedicated KiZplayer profiles. Never fall back to a personal profile."""
    accounts = DATA / "accounts"
    if service not in ("yt", "sc"):
        return None
    kind = checking
    if kind is None:
        try:
            kind = (accounts / (service+".enabled")).read_text("ascii")
        except FileNotFoundError:
            if not (accounts / service / "kiz-enabled").is_file():
                return None
            kind = "firefox"  # 1.6.3
        except (OSError, UnicodeError):
            return None
    if kind not in ("firefox","zen","chrome","chromium","edge","brave","braveorigin","vivaldi","opera"):
        return None
    profile = accounts / (service if kind=="firefox" else service+"-"+kind)
    if kind in ("firefox","zen"):
        if not (profile / "cookies.sqlite").is_file():
            return None
        kind = "firefox"
    else:
        if kind == "braveorigin":
            kind = "brave"
        if not (profile / "Local State").is_file():
            return None
        # yt-dlp expects a Chromium profile directory, not the user-data root.
        if kind != "opera":
            profile = profile / "Default"
            if not profile.is_dir():
                return None
    return kind, str(profile.absolute())


def store_audio(path, stem, quality):
    """Keep compatible originals; convert Opus and cap new cache entries when requested."""
    if path.suffix not in (".m4a",".mp3") or quality in ("64","96"):
        encoded=path.parent/"converted.m4a"
        subprocess.run([str(ENCODER) if ENCODER.is_file() else "ffmpeg", "-nostdin","-v","error",
                        "-i",str(path),"-vn","-c:a","aac","-b:a",
                        (quality if quality in ("64","96") else "192")+"k",str(encoded)],
                       capture_output=True,check=True,timeout=120,
                       creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
        path=encoded
    dest=CACHE/(stem+path.suffix)
    if not dest.exists():
        path.replace(dest)
    return dest


def download(video, quality=None):
    if not re.fullmatch(r"[a-zA-Z0-9_-]{11}", video):
        raise Unavailable("YouTube: неверный ID")
    # The original project already includes the demo recording.
    demo = ROOT / "web" / "api" / "media" / "Barry_Dylan.m4a"
    if video == "thIdYTuAr0M" and demo.is_file():
        return demo
    CACHE.mkdir(parents=True, exist_ok=True)
    with LOCKS[hash(video) % len(LOCKS)]:
        for ext in TYPES:
            path = CACHE / f"{video}.{ext}"
            if path.is_file() and path.stat().st_size:
                if quality and ext=="webm":
                    if path.with_suffix(".m4a").is_file():
                        return path.with_suffix(".m4a")
                    with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
                        return store_audio(Path(shutil.copy(path,tmp)),video,quality)
                return path
        with SLOTS, tempfile.TemporaryDirectory(dir=CACHE) as tmp:
            env = dict(os.environ, PYTHONPATH=str(ROOT / "media_lib"), PYTHONIOENCODING="utf-8")
            args = [sys.executable, "-B", "-m", "yt_dlp",
                    "--ignore-config", "--no-playlist", "--quiet", "--no-warnings",
                     "--socket-timeout", "10", "--retries", "1", "--extractor-retries", "1",
                     "-N", "10", "--fragment-retries", "2", "--abort-on-unavailable-fragments",
                    "--js-runtimes", "node:"+str(NODE) if NODE.is_file() else "node", "--max-filesize", "100M",
                    "-f", "bestaudio[ext=m4a]/bestaudio[ext=webm]",
                    "-o", "track.%(ext)s", "https://www.youtube.com/watch?v=" + video]
            if ENCODER.is_file():
                args[4:4]=["--ffmpeg-location",str(ENCODER)]
            if session := browser_session("yt"):
                args[4:4]=["--cookies-from-browser", ":".join(session)]
            if quality in ("64","96"):
                args[4:4]=["-S","abr:"+quality]
            result = subprocess.run(args, cwd=tmp, env=env, capture_output=True, timeout=85,
                                    creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
            if result.returncode:
                details = result.stderr.lower()
                if b"certificate_verify_failed" in details:
                    raise Unavailable("tls")
                if b"proxy" in details and b"connect" in details:
                    raise Unavailable("proxy")
                if b"timed out" in details:
                    raise Unavailable("timeout")
                if b"http error 403" in details:
                    raise Unavailable("403")
                if any(key in result.stderr.lower() for key in (b"sign in",b"login_required",b"login required",b"requires authentication")):
                    raise Unavailable("YouTube требует входа для этой записи.")
                raise Unavailable("YouTube не отдал аудиодорожку.")
            for ext in TYPES:
                audio = Path(tmp) / f"track.{ext}"
                if audio.is_file() and audio.stat().st_size:
                    if quality:
                        return store_audio(audio,video,quality)
                    dest = CACHE / f"{video}.{ext}"
                    audio.replace(dest)
                    return dest
            raise Unavailable("Нет подходящего аудио до 100 МБ.")


def serve(handler, video):
    if not re.fullmatch(r"[a-zA-Z0-9_-]{11}", video):
        return handler.send_error(400)
    try:
        file = download(video)
    except (Unavailable, subprocess.TimeoutExpired, OSError) as exc:
        error = str(exc) if isinstance(exc, Unavailable) else "Не удалось загрузить трек."
        data = error.encode()
        handler.send_response(502)
        handler.send_header("Content-Type", "text/plain; charset=utf-8")
        handler.send_header("Content-Length", str(len(data)))
        handler.end_headers()
        handler.wfile.write(data)
        return
    with file.open("rb") as stream:
        handler.send_response(200)
        handler.send_header("Content-Type", TYPES[file.suffix[1:]])
        handler.send_header("Content-Length", str(file.stat().st_size))
        handler.send_header("Cache-Control", "private, no-store")
        handler.end_headers()
        shutil.copyfileobj(stream, handler.wfile, 256 * 1024)
