"""Build a Windows portable archive from a prebuilt release binary and clean dependencies."""
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import tarfile
import urllib.request
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
dist = root / "dist"
base = dist / "KiZplayer"
cache = dist / "downloads"
archive = dist / "KiZplayer-1.7.3a-windows-x64.zip"


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def fetch(url, name, checksum):
    path = cache / name
    if not path.exists() or digest(path) != checksum:
        urllib.request.urlretrieve(url, path)
    if digest(path) != checksum:
        raise ValueError("Unexpected checksum for " + name)
    return path


def pip_install(folder, *packages):
    subprocess.run([sys.executable, "-m", "pip", "install", "--no-compile", "--only-binary=:all:",
                    "--disable-pip-version-check", "-q", "-t", str(folder), *packages], check=True)
    shutil.rmtree(folder / "bin", ignore_errors=True)
    shutil.rmtree(folder / "share", ignore_errors=True)


def prepare():
    if sys.version_info[:2] != (3,12) or sys.platform != "win32":
        raise SystemExit("Use CPython 3.12 on Windows x64")
    cache.mkdir(parents=True, exist_ok=True)
    runtime = fetch("https://www.python.org/ftp/python/3.12.10/python-3.12.10-embed-amd64.zip",
                    "python.zip","4acbed6dd1c744b0376e3b1cf57ce906f9dc9e95e68824584c8099a63025a3c3")
    gpl = fetch("https://raw.githubusercontent.com/FFmpeg/FFmpeg/master/COPYING.GPLv3",
                "COPYING.GPLv3","8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903")
    if base.exists():
        shutil.rmtree(base)
    (base / "tools").mkdir(parents=True)
    (base / "native").mkdir()
    with zipfile.ZipFile(runtime) as z:
        z.extractall(base / "runtime")
    (base / "runtime/python312._pth").write_text("python312.zip\n.\n../media_lib\n..\n",encoding="ascii")
    pip_install(base / "media_lib", "--no-binary=pyaes", "-r", str(root / "packaging/requirements.txt"))
    with tempfile.TemporaryDirectory() as tmp:
        pip_install(Path(tmp), "imageio-ffmpeg==0.8.2")
        binary = next((Path(tmp)/"imageio_ffmpeg/binaries").glob("*.exe"))
        if digest(binary) != "3256173f3f8bffd7df12227c68adf68025edb1832273a9530688a7bb1ed8edec":
            raise ValueError("Unexpected FFmpeg build")
        shutil.copyfile(binary,base / "tools/ffmpeg.exe")
    shutil.copy(gpl,base / "tools")


def copy_adapters(destination):
    native = destination / "native"
    sources = native / "sources"
    sources.mkdir(parents=True, exist_ok=True)
    for old in ("drive.py", "google-desktop.json", "browsers.py", "bridge.py", "sources.py"):
        (native / old).unlink(missing_ok=True)
    for name in ("live.py", "music_cache.py"):
        shutil.copyfile(root / name, destination / name)
    for name in ("spotify.cjs", "youtube.py", "services.py", "playlists.py", "cloud.py", "update.py"):
        shutil.copyfile(root / "native" / name, native / name)
    for path in (root / "native/sources").glob("*.py"):
        shutil.copyfile(path, sources / path.name)


def package():
    cache.mkdir(parents=True,exist_ok=True)
    browser = fetch("https://registry.npmjs.org/playwright-core/-/playwright-core-1.66.0.tgz",
                    "playwright-core-1.66.0.tgz","48c71e982a7bfa578df2dd534f26aab915d19e85ea7aa931ea550da25ef30890")
    with tempfile.TemporaryDirectory() as tmp, tarfile.open(browser) as tar:
        tar.extractall(tmp,filter="data")
        dest=base/"tools/playwright-core"
        shutil.rmtree(dest,ignore_errors=True)
        shutil.copytree(Path(tmp)/"package",dest)
    node=fetch("https://nodejs.org/dist/v22.24.0/win-x64/node.exe","node-v22.24.0.exe",
               "f691be7921d1e32d13307f3ed4ef16958d2ea36b69586c5a51043cbd220ca825")
    license_file=fetch("https://raw.githubusercontent.com/nodejs/node/v22.24.0/LICENSE","node-v22.24.0-LICENSE",
                       "c738ae413cf561f174e34f6961f8ca458aae2369a73640dda6234c629b98bcc4")
    shutil.copyfile(node,base/"tools/node.exe")
    shutil.copyfile(license_file,base/"tools/NODE-LICENSE.txt")
    subprocess.run([base/"tools/node.exe","--version"],check=True)
    binary = Path(sys.argv[sys.argv.index("--exe")+1]) if "--exe" in sys.argv else root / "KiZplayer.exe"
    exe = binary.read_bytes().lower()
    if any(dll in exe for dll in (b"vcruntime140.dll\0",b"vcruntime140_1.dll\0",b"msvcp140.dll\0")):
        raise SystemExit("Build KiZplayer.exe with native/build.ps1 (static MSVC runtime)")
    for dll in ("vcruntime140.dll","vcruntime140_1.dll","python312.dll"):
        if not (base/"runtime"/dll).is_file():
            raise SystemExit("Incomplete Python runtime: "+dll)
    (base/"KiZplayer-DX12.cmd").write_text(
        (root/"packaging/KiZplayer-DX12.cmd").read_text("ascii"), encoding="ascii", newline="\r\n")
    shutil.rmtree(base / "media_lib/bin", ignore_errors=True)
    copy_adapters(base)
    desktop = root / "native/telegram-api.json"
    target = base / "native/telegram-api.json"
    if desktop.is_file():
        shutil.copyfile(desktop,target)
    else:
        target.unlink(missing_ok=True)
    (base/"portable.txt").write_text("1.7.3a",encoding="ascii")
    shutil.copyfile(binary, base / "KiZplayer.exe")
    shutil.copyfile(root / "RELEASE.md", base / "RELEASE.md")
    shutil.copyfile(root / "packaging/NOTICE.txt", base / "NOTICE.txt")
    with zipfile.ZipFile(archive,"w",compression=zipfile.ZIP_DEFLATED,compresslevel=6) as z:
        for p in sorted(base.rglob("*")):
            if p.is_file() and "__pycache__" not in p.parts and not p.relative_to(base).parts[0].startswith(".kiz-update-"):
                z.write(p,p.relative_to(dist))
    checksum = digest(archive)
    (dist/"SHA256SUMS.txt").write_text(checksum+"  "+archive.name+"\n",encoding="ascii")
    print(archive, archive.stat().st_size,checksum)


if __name__=="__main__":
    if "--reuse" not in sys.argv:
        prepare()
    if "--prepare" not in sys.argv:
        package()
