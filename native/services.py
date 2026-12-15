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
        print(json.dumps(dict(error="vk" if str(exc)=="vk" else action)))
