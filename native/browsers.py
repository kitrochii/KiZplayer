"""Discover browser executables, never the user's browsing profiles."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess


def describe(exe):
    name = exe.stem.lower()
    if name.startswith(("zen", "firefox", "waterfox", "librewolf", "floorp")):
        return ("zen" if name.startswith("zen") else "firefox", exe.stem.title())
    if name.startswith("brave"):
        return ("braveorigin", "Brave Origin") if "origin" in str(exe).lower() else ("brave", "Brave")
    if name.startswith(("msedge", "microsoft-edge")):
        return "edge", "Microsoft Edge"
    if name.startswith(("vivaldi", "opera")):
        return name.split("-")[0], exe.stem.title()
    if "helium" in str(exe).lower():
        return "chromium", "Helium"
    if name == "chrome" or name.startswith("google-chrome"):
        return "chrome", "Google Chrome"
    if name.startswith(("chromium", "yandex", "thorium", "ungoogled-chromium")) or (
            name == "browser" and "yandex" in str(exe).lower()):
        return "chromium", exe.stem.title()
    return None


def windows_paths():
    import winreg as reg

    def command(root, key):
        try:
            with reg.OpenKey(root, key+r"\shell\open\command") as handle:
                cmd = os.path.expandvars(reg.QueryValueEx(handle, None)[0])
            match = re.match(r'\s*"?([^"]+?\.exe)(?:"|\s|$)', cmd, re.I)
            if match:
                yield Path(match[1])
        except OSError:
            pass

    try:
        with reg.OpenKey(reg.HKEY_CURRENT_USER,
                r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice") as key:
            default = reg.QueryValueEx(key, "ProgId")[0]
        yield from command(reg.HKEY_CLASSES_ROOT, default)
    except OSError:
        pass
    for root in (reg.HKEY_CURRENT_USER, reg.HKEY_LOCAL_MACHINE):
        for key in (r"Software\Clients\StartMenuInternet", r"Software\WOW6432Node\Clients\StartMenuInternet"):
            try:
                with reg.OpenKey(root, key) as handle:
                    for i in range(reg.QueryInfoKey(handle)[0]):
                        yield from command(root, key+"\\"+reg.EnumKey(handle, i))
            except OSError:
                pass
    for var in ("LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"):
        if not os.getenv(var):
            continue
        for relative in (
            "BraveSoftware/Brave-Origin/Application/brave.exe",
            "BraveSoftware/Brave-Browser/Application/brave.exe",
            "Microsoft/Edge/Application/msedge.exe", "Google/Chrome/Application/chrome.exe",
            "Zen Browser/zen.exe", "Zen/zen.exe", "Programs/Zen Browser/zen.exe",
            "Mozilla Firefox/firefox.exe", "Programs/Mozilla Firefox/firefox.exe",
            "imput/Helium/Application/chrome.exe", "Helium/Application/chrome.exe",
            "Chromium/Application/chrome.exe", "Vivaldi/Application/vivaldi.exe",
            "Yandex/YandexBrowser/Application/browser.exe",
        ):
            yield Path(os.environ[var])/relative


def linux_paths():
    names = ("firefox", "zen-browser", "zen", "librewolf", "waterfox", "floorp",
             "brave-browser", "brave", "brave-origin", "google-chrome", "google-chrome-stable",
             "chromium", "chromium-browser", "microsoft-edge", "microsoft-edge-stable",
             "helium", "vivaldi", "vivaldi-stable", "opera", "yandex-browser")
    try:
        default = subprocess.check_output(["xdg-settings", "get", "default-web-browser"],
                    timeout=2, stderr=subprocess.DEVNULL, text=True).strip().lower()
        names = sorted(names, key=lambda n: n.split("-")[0] not in default)
    except (OSError, subprocess.SubprocessError):
        pass
    for name in names:
        if found := shutil.which(name):
            yield Path(found)
    for file in ("/opt/helium/chrome", "/opt/zen/zen", "/opt/zen-browser/zen",
                 "/opt/firefox/firefox", "/snap/bin/chromium", "/snap/bin/firefox"):
        yield Path(file)


def installed():
    result = []
    seen = set()
    for exe in windows_paths() if os.name == "nt" else linux_paths():
        if not exe.is_absolute() or exe in seen or not exe.is_file():
            continue
        seen.add(exe)
        if info := describe(exe):
            kind, name = info
            result.append(dict(kind=kind, name=name, path=str(exe)))
    return result


def spotify_paths():
    paths = []
    custom = os.getenv("KIZ_SPOTIFY_BROWSER")
    if custom:
        paths.append((Path(custom), None))
    try:
        choice = json.loads((Path(os.environ["KIZ_DATA"])/"browser-choice.json").read_text("utf8"))
        paths.append((Path(choice["path"]), choice["kind"]))
    except (OSError, ValueError, KeyError, TypeError):
        pass
    paths.extend((Path(b["path"]), b["kind"]) for b in installed())
    seen = set()
    for exe, kind in paths:
        if not kind:
            kind = (describe(exe) or ("chromium",))[0]
        if kind in ("firefox", "zen") or exe in seen or not exe.is_absolute() or not exe.is_file():
            continue
        seen.add(exe)
        yield exe
