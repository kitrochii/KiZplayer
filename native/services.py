"""One request on stdin, progress messages and one final JSON response on stdout."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import youtube  # initialise bundled module paths


def progress(done, total, phase="match"):
    print(json.dumps(dict(progress=[done,total],phase=phase)),flush=True)


if __name__ == "__main__":
    action = sys.argv[1]
    try:
        data = json.loads(sys.stdin.readline())
        if action in ("import","replace"):
            youtube.configure_proxy()
            import playlists
            if action == "replace":
                def accept(position,track):
                    print(json.dumps(dict(position=position,track=track)),flush=True)
                playlists.replace_missing(data,progress,accept)
                result = True
            else:
                result = playlists.run(data,progress)
        else:
            import asyncio
            import cloud
            result = asyncio.run(cloud.run(action,data))
        print(json.dumps(dict(result=result)))
    except Exception as exc:
        code=str(exc)
        print(json.dumps(dict(error=code if code in ("vk","client","relogin","private","phone","code","wait","browser","launch","adapter","engine","spotify","changed","incomplete","file","empty") else action)))
