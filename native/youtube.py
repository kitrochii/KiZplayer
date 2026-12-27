"""Short-lived YouTube adapter. No HTTP server or browser is launched."""

import json
import os
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "native"))
sys.path.insert(0, str(root))
sys.path.insert(0, str(root / "media_lib"))


def configure_proxy():
    # Install before importing requests/yt-dlp, only in this short-lived adapter.
    # On Windows the OS can fetch missing intermediates, unlike a PEM snapshot.
    import truststore

    truststore.inject_into_ssl()
    port = os.getenv("KIZ_HTTP_PORT", "")
    if port == "direct":
        for key in list(os.environ):
            if key.lower() in ("http_proxy", "https_proxy", "all_proxy"):
                del os.environ[key]
        os.environ["no_proxy"] = os.environ["NO_PROXY"] = "*"
    for key in ("REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE", "SSL_CERT_FILE"):
        if os.getenv(key) and not Path(os.environ[key]).exists():
            del os.environ[key]
    if port.isdecimal() and 0 < int(port) < 65536:
        for key in ("http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"):
            os.environ[key] = "http://127.0.0.1:" + port
        os.environ["no_proxy"] = os.environ["NO_PROXY"] = "localhost,127.0.0.1"


def emit_partial(rows):
    print(json.dumps({"partial": rows}), flush=True)


def run():
    configure_proxy()
    action, key = sys.argv[1:3]
    if action in ("search", "sc-search", "bandcamp"):
        from sources.matching import lookup, search_preferred

        source = {"search": "yt", "sc-search": "sc", "bandcamp": "bc"}[action]
        if "--fallback" in sys.argv[3:]:
            return search_preferred(source, key, emit_partial)
        return lookup(source, key, interactive=True)
    quality = sys.argv[3] if len(sys.argv) > 3 else "best"
    if action in ("sc-cover", "sc-cover-url"):
        from sources.artwork import sc_cover

        resolved = []
        data = sc_cover(key, quality, sys.argv[4] if len(sys.argv) > 4 else "", resolved=resolved)
        if action == "sc-cover-url":
            return resolved[0] if resolved else ""
        if resolved and data:
            header = json.dumps({"url": resolved[0], "size": len(data)})
            sys.stdout.buffer.write(header.encode("ascii") + b"\n")
            sys.stdout.buffer.write(data)
        raise SystemExit(0)
    if action == "spotify-track":
        from playlists import spotify_track

        t = spotify_track(key)
        return [t] if t else []
    if action == "lyric-search":
        from live import lyric_search

        return lyric_search(key, sys.argv[3], int(sys.argv[4]))
    if action in ("combined", "combined-live", "resolve", "probe"):
        import sources

        if action == "combined-live":
            return sources.search(key, emit_partial, sys.argv[3] if len(sys.argv) > 3 else None)
        if action == "probe":
            return sources.probe()
        if action == "resolve":
            track = json.loads(key)
            if len(sys.argv) > 5:
                track["recording"] = sys.argv[5]
            return sources.resolve(track, quality, sys.argv[4] == "auto")
        return sources.search(key)
    if action == "sc-audio":
        from sources.soundcloud import request

        return request(action, key, quality=quality)
    if action == "audio":
        from music_cache import download

        return str(download(key, quality))
    if action == "lyrics":
        from live import lyrics

        return lyrics(
            key,
            sys.argv[3],
            sys.argv[4],
            int(sys.argv[5]),
            extended=True,
            previous=sys.argv[6] if len(sys.argv) > 6 and sys.argv[6] else None,
        )
    raise ValueError("Unknown request")


if __name__ == "__main__":
    try:
        print(json.dumps(run()), flush=True)
    except Exception as error:
        import sources

        print(json.dumps({"error": sources.reason(error)}))
