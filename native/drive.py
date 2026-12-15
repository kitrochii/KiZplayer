"""Browser sign-in (PKCE) and three-way sync in My Drive/KiZplayer."""
import base64
import ctypes
import hashlib
import json
import os
import re
import secrets
import subprocess
import time
import webbrowser
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlencode, urlsplit

import requests

DATA = Path(os.environ["KIZ_DATA"])
TOKEN = DATA / "drive.bin"
BASE = DATA / "drive-base.json"
SCOPE = "https://www.googleapis.com/auth/drive.file"
API = "https://www.googleapis.com/drive/v3/files"
UPLOAD = "https://www.googleapis.com/upload/drive/v3/files"
NAME = "playlists.json"
FOLDER = "application/vnd.google-apps.folder"


def protect(raw, encrypt):
    class Blob(ctypes.Structure):
        _fields_ = [("size", ctypes.c_uint32), ("data", ctypes.c_void_p)]
    buf = ctypes.create_string_buffer(raw)
    source = Blob(len(raw), ctypes.addressof(buf))
    dest = Blob()
    api = ctypes.windll.crypt32
    fn = api.CryptProtectData if encrypt else api.CryptUnprotectData
    if not fn(ctypes.byref(source), None, None, None, None, 1, ctypes.byref(dest)):
        raise OSError("DPAPI")
    try:
        return ctypes.string_at(dest.data, dest.size)
    finally:
        ctypes.windll.kernel32.LocalFree(ctypes.c_void_p(dest.data))


def vault(action, value=None):
    if os.name == "nt":
        if action == "lookup":
            return json.loads(protect(TOKEN.read_bytes(), False))
        if action == "store":
            TOKEN.write_bytes(protect(json.dumps(value).encode(), True))
    else:
        args = ["secret-tool", action]
        if action == "store":
            args.append("--label=KiZplayer Google Drive")
        result = subprocess.run(args+["application","KiZplayer","service","drive"],
                                input=json.dumps(value).encode() if value else None,
                                capture_output=True, timeout=60, check=action!="clear")
        if action == "lookup":
            return json.loads(result.stdout)
        if action == "store":
            TOKEN.touch()
    if action == "clear":
        TOKEN.unlink(missing_ok=True)
        BASE.unlink(missing_ok=True)


def token(client, **args):
    response = requests.post("https://oauth2.googleapis.com/token", timeout=18,
                             data={**client, **args})
    response.raise_for_status()
    return response.json()


def desktop_client():
    # Installed client metadata belongs to the application, not the user's library.
    for path in (DATA/"google-desktop.json", Path(__file__).with_name("google-desktop.json")):
        if path.is_file():
            raw = json.loads(path.read_text("utf-8-sig"))["installed"]
            return {key:raw[key] for key in ("client_id","client_secret")}
    if os.getenv("KIZ_GOOGLE_CLIENT_ID") and os.getenv("KIZ_GOOGLE_CLIENT_SECRET"):
        return dict(client_id=os.environ["KIZ_GOOGLE_CLIENT_ID"],client_secret=os.environ["KIZ_GOOGLE_CLIENT_SECRET"])
    if TOKEN.exists():
        return vault("lookup")["client"]
    raise ValueError("client")


def connect():
    client = desktop_client()
    if not client["client_id"].endswith(".apps.googleusercontent.com"):
        raise ValueError("client")
    state, verifier = secrets.token_urlsafe(32), secrets.token_urlsafe(64)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    class Callback(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            query = parse_qs(urlsplit(self.path).query)
            if query.get("state") != [state]:
                self.send_error(400)
                return
            self.server.code = query.get("code", [""])[0]
            self.send_response(200)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.end_headers()
            self.wfile.write(b"KiZplayer: return to the player. You can close this tab.")

    with HTTPServer(("127.0.0.1",0),Callback) as server:
        server.code = None
        server.timeout = 1
        redirect = f"http://127.0.0.1:{server.server_port}/"
        query = urlencode(dict(client_id=client["client_id"],response_type="code",
                               redirect_uri=redirect, scope=SCOPE, access_type="offline",
                               prompt="select_account consent",state=state,code_challenge=challenge,code_challenge_method="S256"))
        if not webbrowser.open("https://accounts.google.com/o/oauth2/v2/auth?"+query):
            raise RuntimeError("browser")
        deadline = time.monotonic()+180
        while server.code is None and time.monotonic()<deadline:
            server.handle_request()
        if not server.code:
            raise ValueError("cancelled")
    result = token(client,code=server.code,code_verifier=verifier,redirect_uri=redirect,
                   grant_type="authorization_code")
    vault("store",dict(client=client,refresh=result["refresh_token"],scope=SCOPE))
    BASE.unlink(missing_ok=True)


def keyed(items):
    return {(t["source"],t["id"]):t for t in items}


def merge_tracks(base, local, remote):
    if local == base:
        return remote
    if remote == base or local == remote:
        return local
    old, left, right = map(keyed,(base,local,remote))
    # Deletions relative to the last successful sync win over unchanged items.
    return [v for k,v in {**right,**left}.items() if k not in old or (k in left and k in right)]


def merge(base, local, remote):
    def index(doc):
        result = {}
        counts = {}
        for item in doc["lists"]:
            name = item["name"]
            counts[name] = counts.get(name,0)+1
            result[name,counts[name]] = item["tracks"]
        return result
    old,left,right = map(index,(base,local,remote))
    lists = []
    for k in {**right,**left}:
        if k in old and (k not in left or k not in right):
            other = left.get(k,right.get(k))
            if other == old[k]:
                continue
            tracks = other
        else:
            tracks = merge_tracks(old.get(k,[]),left.get(k,[]),right.get(k,[]))
        lists.append(dict(name=k[0],tracks=tracks))
    return dict(lists=lists,liked=merge_tracks(base["liked"],local["liked"],remote["liked"]))


def validate(doc):
    for group in [doc["liked"]]+[item["tracks"] for item in doc["lists"]]:
        for t in group:
            if t["source"] not in ("sc","yt","au","it","dz","demo") or not re.fullmatch(r"[\w-]{1,100}",t["id"],re.ASCII):
                raise ValueError("track")
            if t.get("image") and not t["image"].startswith("https://"):
                raise ValueError("image")
    return doc


def folder_id(session):
    query=f"name='KiZplayer' and mimeType='{FOLDER}' and trashed=false"
    response=session.get(API,params=dict(spaces="drive",q=query,fields="files(id)",pageSize=2),timeout=15)
    response.raise_for_status()
    folders=response.json()["files"]
    if len(folders)>1:
        raise ValueError("duplicate")
    if folders:
        return folders[0]["id"]
    response=session.post(API,json={"name":"KiZplayer","mimeType":FOLDER},params={"fields":"id"},timeout=20)
    response.raise_for_status()
    return response.json()["id"]


def sync(local):
    validate(local)
    credentials = vault("lookup")
    if credentials.get("scope")!=SCOPE:
        raise ValueError("relogin")
    result = token(credentials["client"],refresh_token=credentials["refresh"],grant_type="refresh_token")
    session = requests.Session()
    session.headers["Authorization"] = "Bearer "+result["access_token"]
    folder=folder_id(session)
    response = session.get(API,params=dict(spaces="drive",q=f"'{folder}' in parents and name='{NAME}' and trashed=false",
                                           fields="files(id)",pageSize=2),timeout=15)
    response.raise_for_status()
    files = response.json()["files"]
    if len(files)>1:
        raise ValueError("duplicate")
    if not files:
        meta = dict(name=NAME, parents=[folder])
        body = json.dumps(local).encode()
        boundary = secrets.token_hex(20)
        payload = b"".join(f"--{boundary}\r\nContent-Type: application/json\r\n\r\n".encode()+part+b"\r\n"
                           for part in [json.dumps(meta).encode(),body])+f"--{boundary}--\r\n".encode()
        response = session.post(UPLOAD,params={"uploadType":"multipart"},data=payload,timeout=30,
                                headers={"Content-Type":"multipart/related; boundary="+boundary})
        response.raise_for_status()
        return local
    key = "/"+files[0]["id"]
    response = session.get(API+key,params={"alt":"media"},timeout=20)
    response.raise_for_status()
    remote = validate(response.json())
    base = json.loads(BASE.read_bytes()) if BASE.exists() else dict(lists=[],liked=[])
    merged = merge(base,local,remote)
    if merged != remote:
        etag = response.headers.get("ETag")
        response = session.patch(UPLOAD+key,params={"uploadType":"media"},json=merged,
                                 headers={"If-Match":etag} if etag else {},timeout=30)
        response.raise_for_status()
    return merged


def run(action, data):
    if action == "link":
        connect()
    elif action == "unlink":
        vault("clear")
    elif action == "sync":
        return sync(data)
    else:
        raise ValueError("action")
