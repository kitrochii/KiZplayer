import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import zipfile
from urllib.parse import unquote, urlsplit

import requests

from .records import song

SHELL_VERSION = "160.0.8195.19"
SHELLS = {
    "win64": (132248409, "4dec27f774b4f0dd935c81fcddd480ec8bba5f80acc3d57331164966d7dd9e25"),
    "linux64": (137509322, "0809928b7d89fff5fbb0f135afd93b950be8d4260631eda83f9ab7bda23e5e2b"),
}


def row(t):
    if not t:
        return song("", "")
    title = (t.get("title") or "").strip()
    artist = (t.get("artist") or "").replace("\xa0", " ").strip()
    if not title or not artist:
        return song(artist, title)
    key = (t.get("id") or "").split(":")[-1]
    if not re.fullmatch("[a-zA-Z0-9]{22}", key):
        key = hashlib.sha256(json.dumps([artist, title, t.get("duration")]).encode()).hexdigest()[:32]
    image = t.get("image") or ""
    if not image.startswith("https://i.scdn.co/"):
        image = ""
    duration = max(0, round(t.get("duration") or 0))
    direct = dict(source="sp", id=key, title=title, artist=artist, duration=duration, image=image)
    return song(artist, title, duration, direct)


def page_entity(page):
    data = re.search(r"""<script[^>]*id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>""", page, re.S)
    if not data:
        raise ValueError("spotify")
    return json.loads(data[1])["props"]["pageProps"]["state"]["data"]["entity"]


def preview(page):
    entity = page_entity(page)
    rows = []
    for entry in entity["trackList"]:
        item = entry or {}
        record = dict(
            id=item.get("uri"),
            artist=item.get("subtitle"),
            title=item.get("title"),
            duration=(item.get("duration") or 0) / 1000,
        )
        rows.append(row(record))
    return entity["name"], rows


def track(query, get):
    match = re.fullmatch(
        r"(?:spotify:track:|https?://open\.spotify\.com/(?:(?:intl-[\w-]+|embed)/)?track/)([a-zA-Z0-9]{22})/?(?:[?#].*)?",
        query.strip(),
    )
    if not match:
        return None
    entity = page_entity(get("https://open.spotify.com/embed/track/" + match[1]).text)
    artists = ", ".join(a["name"] for a in entity.get("artists", []) if a.get("name"))
    record = row(
        dict(
            id=match[1],
            artist=artists,
            title=entity.get("title") or entity.get("name"),
            duration=(entity.get("duration") or 0) / 1000,
        )
    )
    if not record[3]:
        raise ValueError("spotify")
    return record[3]


def read(link, get, progress):
    item = track(link, get)
    if item:
        return item["title"], [song(item["artist"], item["title"], item["duration"], item)]
    if link.startswith("spotify:"):
        key = re.fullmatch(r"spotify:playlist:([a-zA-Z0-9]{22})", link)
    else:
        path = unquote(urlsplit(link).path).strip("/")
        key = re.fullmatch(r"(?:(?:intl-[\w-]+|embed|user/[^/]+)/)*playlist/([a-zA-Z0-9]{22})", path)
    if not key:
        raise ValueError("link")
    try:
        name, rows = preview(get("https://open.spotify.com/embed/playlist/" + key[1]).text)
        if 0 < len(rows) < 100 and all(r[3] for r in rows):
            return name, rows
    except (requests.RequestException, KeyError, ValueError, TypeError, AttributeError):
        pass
    return full_playlist(key[1], progress)


def portable_shell(progress):
    platform = "win64" if os.name == "nt" else "linux64"
    size, digest = SHELLS[platform]
    name = "chrome-headless-shell-" + platform
    folder = Path(os.environ["KIZ_DATA"]) / "spotify-engine"
    target = folder / SHELL_VERSION
    exe = target / ("chrome-headless-shell.exe" if os.name == "nt" else "chrome-headless-shell")
    if exe.is_file():
        return exe
    folder.mkdir(parents=True, exist_ok=True)
    url = (
        f"https://storage.googleapis.com/chrome-for-testing-public/{SHELL_VERSION}/{platform}/{name}.zip"
    )
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        archive = Path(tmp) / "shell.zip"
        sha = hashlib.sha256()
        progress(0, 100, "engine")
        with requests.get(url, stream=True, timeout=(8, 30)) as response, archive.open("wb") as stream:
            response.raise_for_status()
            last = 0
            for block in response.iter_content(256 * 1024):
                stream.write(block)
                sha.update(block)
                if stream.tell() > size:
                    raise ValueError("engine")
                percent = stream.tell() * 100 // size
                if percent != last:
                    progress(percent, 100, "engine")
                    last = percent
        if sha.hexdigest() != digest:
            raise ValueError("engine")
        with zipfile.ZipFile(archive) as z:
            z.extractall(tmp)
        unpacked = Path(tmp) / name
        (unpacked / exe.name).chmod(0o755)
        try:
            unpacked.rename(target)
        except OSError:
            if not exe.is_file():
                raise
    return exe


def full_playlist(key, progress):
    try:
        shell = portable_shell(progress)
    except (OSError, ValueError, requests.RequestException, zipfile.BadZipFile) as exc:
        raise ValueError("engine") from exc
    progress(0, 1, "read")
    return browser_playlist(key, progress, shell)


def browser_playlist(key, progress, shell):
    root = Path(__file__).resolve().parents[2]
    node = root / "tools" / ("node.exe" if os.name == "nt" else "node")
    try:
        args = [node, root / "native/spotify.cjs", key, shell]
        child = subprocess.Popen(
            args,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except OSError as exc:
        raise ValueError("adapter") from exc
    with child as proc:
        for line in proc.stdout:
            data = json.loads(line)
            if "progress" in data:
                progress(*data["progress"], "read")
            elif "tracks" in data:
                return data["name"], [row(t) for t in data["tracks"]]
            else:
                raise ValueError(data.get("error", "spotify"))
    raise ValueError("launch")
