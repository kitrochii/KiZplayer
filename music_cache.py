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
CACHE = Path(os.environ.get("KIZ_DATA", BASE/"KiZplayer")) / "Music"
ENCODER = ROOT / "tools" / ("ffmpeg.exe" if os.name == "nt" else "ffmpeg")
TYPES = {"webm": "audio/webm", "m4a": "audio/mp4"}
LOCKS = [threading.Lock() for _ in range(32)]
SLOTS = threading.BoundedSemaphore(2)


class Unavailable(Exception):
    pass


def download(video):
    # The original project already includes the demo recording.
    demo = ROOT / "web" / "api" / "media" / "Barry_Dylan.m4a"
    if video == "thIdYTuAr0M" and demo.is_file():
        return demo
    CACHE.mkdir(parents=True, exist_ok=True)
    with LOCKS[hash(video) % len(LOCKS)]:
        for ext in TYPES:
            path = CACHE / f"{video}.{ext}"
            if path.is_file() and path.stat().st_size:
                return path
        with SLOTS, tempfile.TemporaryDirectory(dir=CACHE) as tmp:
            env = dict(os.environ, PYTHONPATH=str(ROOT / "media_lib"), PYTHONIOENCODING="utf-8")
            args = [sys.executable, "-B", "-m", "yt_dlp",
                    "--ignore-config", "--no-playlist", "--quiet", "--no-warnings",
                    "--socket-timeout", "10", "--retries", "1", "--extractor-retries", "1",
                    "--js-runtimes", "node", "--max-filesize", "100M",
                    "-f", "bestaudio[ext=m4a]/bestaudio[ext=webm]",
                    "-o", "track.%(ext)s", "https://music.youtube.com/watch?v=" + video]
            if ENCODER.is_file():
                args[4:4]=["--ffmpeg-location",str(ENCODER)]
            result = subprocess.run(args, cwd=tmp, env=env, capture_output=True, timeout=85,
                                    creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0))
            if result.returncode:
                if b"sign in" in result.stderr.lower():
                    raise Unavailable("YouTube требует входа для этой записи.")
                raise Unavailable("YouTube не отдал аудиодорожку.")
            for ext in TYPES:
                audio = Path(tmp) / f"track.{ext}"
                if audio.is_file() and audio.stat().st_size:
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
