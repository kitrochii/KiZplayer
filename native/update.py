"""GitHub release updates. Run only from a portable build or an AppImage."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile

REPO = "kitrochii/KiZplayer"
API = f"https://api.github.com/repos/{REPO}/releases/latest"
LIMIT = 400 * 1024 * 1024
ROOT = Path(__file__).resolve().parents[1]


def version(tag):
    match = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)([a-z]?)", tag)
    if not match:
        raise ValueError("version")
    return (*map(int, match.groups()[:3]), match[4])


def release_asset(release, current, windows):
    tag = release["tag_name"]
    if release["draft"] or release["prerelease"] or version(tag) <= version(current):
        return None
    name = f"KiZplayer-{tag.removeprefix('v')}-windows-x64.zip" if windows else "KiZplayer-x86_64.AppImage"
    asset = next(a for a in release["assets"] if a["name"] == name)
    url = f"https://github.com/{REPO}/releases/download/{tag}/{name}"
    if asset["browser_download_url"] != url or not 0 < asset["size"] <= LIMIT:
        raise ValueError("asset")
    if not re.fullmatch("sha256:[0-9a-f]{64}", asset.get("digest") or ""):
        raise ValueError("digest")
    return tag, url, asset["size"], asset["digest"][7:]


def verify(path, digest):
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
            raise ValueError("checksum")


def download(session, url, size, digest, path):
    with session.get(url, stream=True, timeout=(8, 30)) as response:
        response.raise_for_status()
        if not response.url.startswith("https://"):
            raise ValueError("transport")
        with path.open("wb") as out:
            for block in response.iter_content(256 * 1024):
                if out.tell() + len(block) > size:
                    raise ValueError("size")
                out.write(block)
            if out.tell() != size:
                raise ValueError("truncated")
            out.flush()
            os.fsync(out.fileno())
    verify(path, digest)


def install_image(target, staged):
    with staged.open("rb") as stream:
        head = stream.read(20)
    if head[:5] != b"\x7fELF\x02" or head[8:11] != b"AI\x02" or head[18:20] != b"\x3e\x00":
        raise ValueError("AppImage")
    staged.chmod(0o755)
    staged.replace(target)


def extract(package, work):
    with zipfile.ZipFile(package) as archive:
        if sum(item.file_size for item in archive.infolist()) > 1200 * 1024 * 1024:
            raise ValueError("size")
        for item in archive.infolist():
            path = item.filename
            if (not path.startswith("KiZplayer/") or "\\" in path or ":" in path
                    or any(p in (".", "..") or p.endswith((" ", ".")) for p in path.split("/"))):
                raise ValueError("archive path")
        archive.extractall(work)
    staged = work / "KiZplayer"
    for name in ("KiZplayer.exe", "native/update.py", "runtime/python.exe",
                 "tools/ffmpeg.exe", "tools/node.exe", "media_lib/yt_dlp/__init__.py"):
        if not (staged / name).is_file():
            raise ValueError("incomplete")
    return staged


def swap(root, staged, backup):
    # Keep unrelated files at the top level, including the user's music.
    # Replace the executable last. Roll back earlier moves on sharing errors.
    names = [p.name for p in staged.iterdir() if p.name != "KiZplayer.exe"]
    names.append("KiZplayer.exe")
    moved = []
    backup.mkdir()
    try:
        for name in names:
            old, new = root / name, staged / name
            if old.exists():
                old.rename(backup / name)
            moved.append(name)
            new.rename(old)
    except Exception:
        for name in reversed(moved):
            old = root / name
            if old.exists():
                old.rename(staged / name)
            if (backup / name).exists():
                (backup / name).rename(old)
        raise


def apply_windows(work, digest):
    # Executed by a private copy of Python: no loaded DLLs in the install tree.
    root = work.parent
    package = work / "release.zip"
    verify(package, digest)
    staged = extract(package, work)
    if not (root/"portable.txt").is_file() or (root/".git").exists():
        raise ValueError("not portable")
    if not (staged/"portable.txt").is_file():
        raise ValueError("missing version")
    if version((staged/"portable.txt").read_text().strip()) <= version((root/"portable.txt").read_text().strip()):
        raise ValueError("stale")
    config = root/"native/telegram-api.json"
    if config.is_file():
        shutil.copyfile(config,staged/"native/telegram-api.json")
    backup = work / "previous"
    for attempt in range(10):
        try:
            swap(root, staged, backup)
            break
        except PermissionError:
            if attempt == 9 or any(backup.iterdir()):
                raise
            backup.rmdir()
            time.sleep(1)
    (work / "complete").touch()
    package.unlink()
    shutil.rmtree(backup)


def check(current):
    sys.path.insert(0,str(ROOT/"media_lib"))
    import requests
    windows = sys.platform == "win32"
    if windows:
        if not (ROOT / "portable.txt").is_file() or (ROOT / ".git").exists():
            return {"status":"manual"}
        folder = ROOT
    else:
        if not os.getenv("APPIMAGE"):
            return {"status":"manual"}
        image = Path(os.environ["APPIMAGE"]).resolve(strict=True)
        with image.open("rb") as stream:
            if stream.read(11)[8:] != b"AI\x02":
                raise ValueError("not AppImage")
        folder = image.parent
    for work in folder.glob(".kiz-update-*"):
        marker = work/"staging"
        if work.is_symlink() or not marker.is_file():
            continue
        if ((work/"complete").is_file() or
                (time.time()-marker.stat().st_mtime > 86400 and not (work/"previous").exists())):
            shutil.rmtree(work, ignore_errors=True)
    with requests.Session() as session:
        session.headers.update({"User-Agent":f"KiZplayer/{current}"})
        response = session.get(API, timeout=(6, 12))
        response.raise_for_status()
        asset = release_asset(response.json(), current, windows)
        if not asset:
            return {"status":"current"}
        tag, url, size, digest = asset
        work = Path(tempfile.mkdtemp(prefix=".kiz-update-", dir=folder))
        try:
            (work/"staging").touch()
            package = work / "release.zip"
            download(session, url, size, digest, package)
            if windows:
                shutil.copytree(ROOT / "runtime", work / "runtime")
                shutil.copyfile(__file__, work / "update.py")
            result = {"status":"ready", "tag":tag, "work":str(work), "digest":digest}
            work = None
            return result
        finally:
            if work:
                shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        if sys.argv[1] == "apply":
            import ctypes
            kernel = ctypes.WinDLL("kernel32",use_last_error=True)
            kernel.OpenProcess.restype = ctypes.c_void_p
            handle = kernel.OpenProcess(0x100000, False, int(sys.argv[3]))
            if handle:
                try:
                    if kernel.WaitForSingleObject(ctypes.c_void_p(handle), 30000) != 0:
                        raise TimeoutError("player exit")
                finally:
                    kernel.CloseHandle(ctypes.c_void_p(handle))
            work = Path(__file__).resolve().parent
            apply_windows(work, sys.argv[2])
            subprocess.Popen([work.parent/"KiZplayer.exe"],cwd=work.parent)
        elif sys.argv[1]=="image":
            image=Path(os.environ["APPIMAGE"]).resolve(strict=True)
            work=Path(sys.argv[2]).resolve(strict=True)
            if work.parent!=image.parent or not work.name.startswith(".kiz-update-"):
                raise ValueError("invalid staging directory")
            verify(work/"release.zip",sys.argv[3])
            install_image(image,work/"release.zip")
            (work/"complete").touch()
        else:
            result = check(sys.argv[1])
            print(json.dumps(result))
    except Exception as exc:
        print(json.dumps({"status":"error","reason":type(exc).__name__}))
        if sys.argv[1]=="apply":
            (Path(__file__).parent/"install-error.txt").write_text(type(exc).__name__)
        sys.exit(1)
