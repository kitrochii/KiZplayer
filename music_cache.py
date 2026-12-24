"""Shared on-demand audio for both local players."""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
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


def check_audio(path, expected=0):
    """Verify the actual recording, not just the duration in search results."""
    from mutagen import File, MutagenError
    try:
        audio = File(path)
        length = audio.info.length if audio else 0
    except MutagenError as exc:
        raise Unavailable("invalid audio") from exc
    if not length or (expected and abs(length-expected) > max(8, expected*.045)):
        raise Unavailable("duration")
    if expected > 40 and length <= 31:
        raise Unavailable("preview")


def store_audio(path, stem, quality, expected=0):
    """Keep compatible originals; convert Opus and cap new cache entries when requested."""
    if path.suffix not in (".m4a",".mp3") or quality in ("64","96"):
        encoded=path.parent/"converted.m4a"
        subprocess.run([str(ENCODER) if ENCODER.is_file() else "ffmpeg", "-nostdin","-v","error",
                        "-i",str(path),"-vn","-c:a","aac","-b:a",
                        (quality if quality in ("64","96") else "192")+"k",str(encoded)],
                       capture_output=True,check=True,timeout=120,
                       creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
        path=encoded
    check_audio(path, expected)
    dest=CACHE/(stem+path.suffix)
    if not dest.exists() or not dest.stat().st_size:
        path.replace(dest)
    return dest


def run_downloader(args, tmp, env):
    """Keep both attempts within one timeout and on the selected route."""
    port=env.get("KIZ_HTTP_PORT","")
    if port=="direct":
        args[4:4]=["--proxy",""]
    elif port.isdecimal() and 0<int(port)<65536:
        args[4:4]=["--proxy","http://127.0.0.1:"+port]
    deadline=time.monotonic()+55
    def run(command):
        return subprocess.run(command,cwd=tmp,env=env,capture_output=True,
                              timeout=max(1,deadline-time.monotonic()),
                              creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
    result=run(args)
    if not result.returncode or deadline-time.monotonic()<5:
        return result
    details=result.stderr.decode("utf8","replace").lower()
    if any(s in details for s in ("http error 403","http error 429","sign in","login_required")):
        return result
    from native.youtube import tls_reason, transient
    error=ValueError(details)
    retry=args.copy()
    if tls_reason(error)=="tls-trust":
        # Isolate the bundled CA store from native SSL hooks. Verification stays on.
        retry[3]="import yt_dlp; yt_dlp.main()"
    elif transient(error):
        retry[4:4]=["--force-ipv4","--compat-options","prefer-legacy-http-handler"]
    else:
        return result
    retry[retry.index("-N")+1]="1"
    return run(retry)


def download(video, quality=None, expected=0):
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
                        return store_audio(Path(shutil.copy(path,tmp)),video,quality,expected)
                return path
        with SLOTS, tempfile.TemporaryDirectory(dir=CACHE) as tmp:
            env = dict(os.environ, PYTHONPATH=str(ROOT / "media_lib"), PYTHONIOENCODING="utf-8")
            args = [sys.executable, "-B", "-c",
                    "import truststore; truststore.inject_into_ssl(); import yt_dlp; yt_dlp.main()",
                    "--ignore-config", "--no-playlist", "--quiet", "--no-warnings",
                      "--socket-timeout", "7", "--retries", "1", "--extractor-retries", "0",
                     "-N", "4", "--fragment-retries", "2", "--abort-on-unavailable-fragments",
                    "--js-runtimes", "node:"+str(NODE) if NODE.is_file() else "node", "--max-filesize", "100M",
                    "-f", "bestaudio[ext=m4a]/bestaudio[ext=webm]",
                    "-o", "track.%(ext)s", "https://www.youtube.com/watch?v=" + video]
            if ENCODER.is_file():
                args[4:4]=["--ffmpeg-location",str(ENCODER)]
            if quality in ("64","96"):
                args[4:4]=["-S","abr:"+quality]
            result = run_downloader(args,tmp,env)
            if result.returncode:
                details = result.stderr.lower()
                if any(key in details for key in (b"certificate", b"ssl:", b"sslerror", b"tlsv1")):
                    raise Unavailable("tls") from ValueError(details.decode("utf8","replace"))
                if b"proxy" in details and b"connect" in details:
                    raise Unavailable("proxy")
                if b"timed out" in details:
                    raise Unavailable("timeout")
                if b"http error 403" in details:
                    raise Unavailable("403")
                if b"http error 429" in details:
                    raise Unavailable("429")
                if any(key in result.stderr.lower() for key in (b"sign in",b"login_required",b"login required",b"requires authentication")):
                    raise Unavailable("YouTube требует входа для этой записи.")
                raise Unavailable("YouTube не отдал аудиодорожку.")
            for ext in TYPES:
                audio = Path(tmp) / f"track.{ext}"
                if audio.is_file() and audio.stat().st_size:
                    if quality:
                        return store_audio(audio,video,quality,expected)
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
