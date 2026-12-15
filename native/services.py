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
        data = json.load(sys.stdin)
        if action == "import":
            import playlists
            result = playlists.run(data,progress)
        else:
            import drive
            result = drive.run(action,data)
        print(json.dumps(dict(result=result)))
    except Exception as exc:
        code=str(exc)
        if action=="sync" and getattr(getattr(exc,"response",None),"status_code",None) in (400,401):
            code="relogin"
        print(json.dumps(dict(error=code if code in ("vk","client","relogin") else action)))
