"""Short-lived local transport for one KiZplayer browser playback tab.

The site handles login and audio. The only inbound data is playback state.
"""
import json
import math
import os
import queue
import secrets
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def valid(self):
        return (self.headers.get("Host") == self.server.host
                and secrets.compare_digest(self.path.encode(), self.server.path.encode()))

    def reply(self, body, mime="application/json"):
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Content-Security-Policy", "default-src 'none'; frame-ancestors 'none'")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if not self.valid():
            return self.send_error(404)
        self.reply(("<!doctype html><meta charset=utf-8><title>KiZplayer</title>"
                    "<meta name=kizplayer content=playback-v1><h2>KiZplayer</h2>"
                    "<p>Если вкладка не переключилась, включите расширение KiZplayer "
                    "и повторите запуск из плеера.</p><p>If this tab stays open, "
                    "enable the KiZplayer extension and retry from the player.</p>").encode(),
                   "text/html; charset=utf-8")

    def do_POST(self):
        if not self.valid() or self.headers.get("X-KiZplayer") != "1":
            return self.send_error(403)
        try:
            length = int(self.headers["Content-Length"])
            if not 0 < length <= 256:
                raise ValueError()
            state = json.loads(self.rfile.read(length))
            status = state["status"]
            if status not in ("ready","waiting","playing","paused","ended","error"):
                raise ValueError()
            pos, duration = (float(state.get(k, 0)) for k in ("pos","duration"))
            if not all(math.isfinite(n) and 0 <= n <= 604800 for n in (pos,duration)):
                raise ValueError()
        except (ValueError, KeyError, TypeError, OverflowError):
            return self.send_error(400)
        server = self.server
        if status == "ready":
            print('{"status":"attached"}', flush=True)
            self.reply(json.dumps({"target":server.target}).encode())
            return
        if status != "waiting":
            server.deadline = time.monotonic() + 15
            print(json.dumps(dict(status=status,pos=pos,duration=duration)), flush=True)
        if status in ("error","ended"):
            server.commands["stop"] = True
        self.reply(json.dumps(server.commands).encode())
        if server.commands.get("stop"):
            server.done = True
        elif status != "waiting":
            server.commands.clear()


class Bridge(HTTPServer):
    def __init__(self, target):
        super().__init__(("127.0.0.1", 0), Handler)
        self.timeout = .15
        self.host = "127.0.0.1:"+str(self.server_port)
        self.path = "/kizplayer/"+secrets.token_hex(24)
        self.target = target
        self.commands = {"play":True}
        self.deadline = time.monotonic()+35
        self.done = False

    def get_request(self):
        conn, address = super().get_request()
        conn.settimeout(1)
        return conn, address

    def handle_error(self, *args):
        pass


def main():
    commands = queue.Queue()

    def read():
        try:
            with os.fdopen(os.dup(0), "rb") as pipe:
                for line in pipe:
                    commands.put(json.loads(line))
        finally:
            commands.put({"stop":True})

    with Bridge(sys.argv[1]) as server:
        threading.Thread(target=read, daemon=True).start()
        print(json.dumps(dict(url="http://"+server.host+server.path)), flush=True)
        while not server.done and time.monotonic() < server.deadline:
            while not commands.empty():
                server.commands.update(commands.get_nowait())
            if server.commands.get("stop"):
                server.deadline = min(server.deadline, time.monotonic()+2)
            server.handle_request()


if __name__ == "__main__":
    main()
