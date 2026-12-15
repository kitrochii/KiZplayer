"""Short-lived YouTube adapter. No HTTP server or browser is launched."""
import json
import tempfile
import re
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root))
sys.path.insert(0, str(root / "media_lib"))

def soundcloud(action, key, limit=22, quality="best"):
    from music_cache import CACHE, ENCODER, store_audio
    from yt_dlp import YoutubeDL
    opts = {"quiet":True, "noprogress":True, "no_warnings":True, "socket_timeout":12, "retries":1, "noplaylist":True,
            "ffmpeg_location":str(ENCODER) if ENCODER.exists() else None}
    if action == "sc-search":
        opts.update(extract_flat=True, playlistend=limit)
        with YoutubeDL(opts) as ydl:
            entries = ydl.extract_info(f"scsearch{limit}:"+key, download=False)["entries"]
            tracks = []
            for item in entries:
                if not item or not str(item.get("id","")).isdigit():
                    continue
                artist = item.get("artist") or item.get("uploader") or "SoundCloud"
                title = item.get("title") or "Track"
                if title.lower().startswith(artist.lower()+" - "):
                    title = title[len(artist)+3:]
                images = item.get("thumbnails") or []
                image = next((i["url"] for i in images if "t500x500" in i["url"]), images[-1]["url"] if images else "")
                tracks.append(dict(source="sc", id=str(item["id"]),title=title,artist=artist,
                                   image=image,url=item.get("webpage_url") or "",duration=round(item.get("duration") or 0)))
            return tracks
    if not re.fullmatch("[0-9]{1,20}",key):
        raise ValueError("Invalid track ID")
    cache=CACHE
    cache.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        opts.update(format="bestaudio[ext=m4a]/bestaudio[ext=mp3]",max_filesize=120_000_000,
                    outtmpl=str(Path(tmp)/"track.%(ext)s"))
        if quality in ("64","96"):
            opts["format_sort"]=["abr:"+quality]
        with YoutubeDL(opts) as ydl:
            ydl.download(["https://api.soundcloud.com/tracks/soundcloud%3Atracks%3A"+key])
        for ext in ["m4a","mp3"]:
            p=Path(tmp)/("track."+ext)
            if p.is_file() and p.stat().st_size:
                return str(store_audio(p,"sc-"+key,quality))
    raise ValueError("SoundCloud: нет доступной аудиодорожки")


def run():
    action, key = sys.argv[1:3]
    quality=sys.argv[3] if len(sys.argv)>3 else "best"
    if action in ("sc-search","sc-audio"):
        return soundcloud(action,key,quality=quality)
    if action == "audio":
        from music_cache import download
        return str(download(key, quality))
    from live import lyrics, search
    if action == "search":
        return search("yt", key)
    if action == "lyrics":
        return lyrics(key, sys.argv[3], sys.argv[4], int(sys.argv[5]))
    raise ValueError("Unknown request")


if __name__ == "__main__":
    try:
        print(json.dumps(run()))
    except Exception as error:
        print(json.dumps({"error": str(error)}))
