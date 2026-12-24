"""Private Telegram group for KiZplayer playlists. No SQLite session files."""
import asyncio
import ctypes
import io
import json
import os
import re
import subprocess
from pathlib import Path
from telethon import TelegramClient, errors, functions, types
from telethon.sessions import StringSession
DATA = Path(os.environ["KIZ_DATA"])
TOKEN = DATA / "telegram.bin"
BASE = DATA / "telegram-base.json"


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
            tmp = TOKEN.with_suffix(".part")
            tmp.write_bytes(protect(json.dumps(value).encode(), True))
            tmp.replace(TOKEN)
    else:
        args = ["secret-tool", action]
        if action == "store":
            args.append("--label=KiZplayer Telegram")
        result = subprocess.run(args+["application","KiZplayer","service","telegram"],
                                input=json.dumps(value).encode() if value else None,
                                capture_output=True, timeout=60, check=action!="clear")
        if action == "lookup":
            return json.loads(result.stdout)
        if action == "store":
            TOKEN.touch()
    if action == "clear":
        TOKEN.unlink(missing_ok=True)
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
    result = dict(lists=lists,liked=merge_tracks(base["liked"],local["liked"],remote["liked"]))
    # Merge each original ID separately, including a return to the original.
    for field in ("replacements","recordings"):
        old,left,right = (doc.get(field,{}) for doc in (base,local,remote))
        choices = {}
        for key in left.keys() | right.keys():
            choice = right.get(key) if left.get(key)==old.get(key) else left.get(key)
            if choice is not None:
                choices[key]=choice
        if choices:
            result[field]=choices
    return result


def validate(doc):
    for key,target in doc.get("recordings",{}).items():
        if not re.fullmatch(r"(?:yt|sc|bc|sp):[\w-]{1,100}",key,re.ASCII) or not re.fullmatch(r"(?:yt|sc|bc|au):[\w-]{1,64}",target,re.ASCII):
            raise ValueError("recording")
    choices=doc.get("replacements",{})
    if not isinstance(choices,dict) or any(not re.fullmatch(r"(?:yt|sc|bc|sp|au|it|dz):[\w-]{1,100}",k,re.ASCII) for k in choices):
        raise ValueError("replacement")
    for group in [doc["liked"],choices.values()]+[item["tracks"] for item in doc["lists"]]:
        for t in group:
            if t["source"] not in ("sc","yt","bc","sp","au","it","dz","demo") or not re.fullmatch(r"[\w-]{1,100}",t["id"],re.ASCII):
                raise ValueError("track")
            if t.get("image") and not t["image"].startswith("https://"):
                raise ValueError("image")
    return doc


TITLE = "KiZplayer Cloud"
MARK = "KiZplayer · playlists v1"
LIMIT = 16 * 1024 * 1024


def credentials():
    for path in (DATA/"telegram-api.json", Path(__file__).with_name("telegram-api.json")):
        if path.is_file():
            config = json.loads(path.read_text("utf-8-sig"))
            if int(config["api_id"]) > 0 and re.fullmatch("[a-fA-F0-9]{32}", config["api_hash"]):
                return int(config["api_id"]), config["api_hash"]
    raise ValueError("client")


async def prompt(field):
    print(json.dumps(dict(prompt=field)), flush=True)
    return json.loads(await asyncio.to_thread(input))


async def login(client, phone):
    phone = re.sub(r"[\s()-]", "", phone)
    if not re.fullmatch(r"\+[0-9]{7,15}", phone):
        raise ValueError("phone")
    sent = await client.send_code_request(phone)
    for _ in range(3):
        code = await prompt("code")
        try:
            await client.sign_in(phone=phone, code=code.strip(), phone_code_hash=sent.phone_code_hash)
            return
        except errors.PhoneCodeInvalidError:
            continue
        except errors.SessionPasswordNeededError:
            await client.sign_in(password=await prompt("password"))
            return
    raise ValueError("code")


async def check_group(client, group):
    if not (group.creator and group.megagroup and not group.username):
        raise ValueError("private")
    full = (await client(functions.channels.GetFullChannelRequest(group))).full_chat
    if full.about != MARK or full.participants_count != 1 or full.linked_chat_id:
        raise ValueError("private")


async def find_group(client):
    async for dialog in client.iter_dialogs():
        group = dialog.entity
        if isinstance(group, types.Channel) and group.creator and group.megagroup and group.title == TITLE:
            await check_group(client, group)
            return group
    created = await client(functions.channels.CreateChannelRequest(TITLE, MARK, megagroup=True))
    group = created.chats[0]
    await check_group(client, group)
    return group


async def sync(client, group, local):
    validate(local)
    empty = dict(liked=[], lists=[])
    remote = base = empty
    async def latest():
        async for msg in client.iter_messages(group, filter=types.InputMessagesFilterDocument()):
            if msg.raw_text == MARK and msg.file.name == "playlists.json":
                return msg
    msg = await latest()
    if msg:
        if not msg.out or msg.file.size > LIMIT:
            raise ValueError("private")
        remote = validate(json.loads(await client.download_media(msg, file=bytes)))
        if BASE.exists():
            base = validate(json.loads(BASE.read_bytes()))
    result = merge(base, local, remote)
    if not msg or remote != result:
        buf = io.BytesIO(json.dumps(result, ensure_ascii=False).encode())
        if buf.getbuffer().nbytes > LIMIT:
            raise ValueError("size")
        buf.name = "playlists.json"
        await check_group(client, group)
        if getattr(await latest(), "id", None) != getattr(msg, "id", None):
            raise ValueError("conflict")
        await client.send_file(group, buf, caption=MARK, silent=True, force_document=True)
        await client.edit_folder(group, 1)
    return result


async def run(action, data):
    api_id, api_hash = credentials()
    state = {} if action == "link" else vault("lookup")
    client = TelegramClient(StringSession(state.get("session")), api_id, api_hash,
                            device_model="KiZplayer", app_version="1.7.3a",
                            receive_updates=False, flood_sleep_threshold=0, connection_retries=2)
    try:
        await client.connect()
        if action == "unlink":
            if await client.is_user_authorized() and not await client.log_out():
                raise ValueError("logout")
            vault("clear")
            return True
        if action == "link":
            await login(client, data)
            try:
                BASE.unlink(missing_ok=True)
                state = dict(session=client.session.save())
                vault("store", state)
            except Exception:
                await client.log_out()
                raise
            return True
        if not await client.is_user_authorized():
            raise ValueError("relogin")
        if "group" not in state:
            group = await find_group(client)
            await client.edit_folder(group, 1)
            state.update(group=group.id, access=group.access_hash)
            vault("store", state)
        else:
            group = await client.get_entity(types.InputPeerChannel(state["group"], state["access"]))
            await check_group(client, group)
        return await sync(client, group, data)
    except errors.FloodWaitError:
        raise ValueError("wait")
    except errors.PhoneNumberInvalidError:
        raise ValueError("phone")
    except (errors.PhoneCodeExpiredError, errors.PasswordHashInvalidError):
        raise ValueError("code")
    except errors.UnauthorizedError:
        if action == "unlink":
            vault("clear")
            return True
        raise ValueError("relogin")
    finally:
        await client.disconnect()
