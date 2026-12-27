import json
import re

from .errors import transient


def page_artwork(page, key):
    """A permalink can be reassigned. Only trust metadata for the requested ID."""
    marker = re.search(r"window\.__sc_hydration\s*=\s*", page)
    if not marker:
        return
    records, _ = json.JSONDecoder().raw_decode(page, marker.end())
    for record in records:
        if not isinstance(record, dict) or record.get("hydratable") != "sound":
            continue
        data = record.get("data") or {}
        if isinstance(data, dict) and str(data.get("id")) == key:
            return data.get("artwork_url") or (data.get("user") or {}).get("avatar_url")


def sc_cover(key, image, permalink="", *, resolved=None):
    """Fetch only public artwork; old playlists may have just a numeric ID."""
    import requests
    from urllib3.exceptions import HTTPError

    if not re.fullmatch(r"[0-9]{1,20}", key):
        raise ValueError("track")
    seen = set()
    with requests.Session() as session:

        def fetch(url):
            url = re.sub(r"^(?:http:)?//", "https://", url or "")
            if not re.fullmatch(r"https://[ia][0-9]+\.sndcdn\.com/[\w./%-]+(?:\?[^\s]*)?", url):
                return
            if "/images/default_avatar" in url:
                return
            hd = re.sub(r"-(?:large|t300x300|small|badge|crop)(?=\.)", "-t500x500", url)
            for candidate in (hd, url, hd.replace("-t500x500.", "-large.")):
                if candidate in seen:
                    continue
                seen.add(candidate)
                try:
                    with session.get(candidate, timeout=(3, 5), stream=True, allow_redirects=False) as r:
                        if r.status_code == 200 and r.headers.get("Content-Type", "").startswith(
                            "image/"
                        ):
                            data = r.raw.read(6_000_001, decode_content=True)
                            if 0 < len(data) <= 6_000_000:
                                if resolved is not None:
                                    resolved.append(candidate)
                                return data
                except requests.exceptions.SSLError as exc:
                    if not transient(exc):
                        raise
                except (requests.RequestException, OSError, HTTPError):
                    continue

        data = fetch(image)
        if data:
            return data
        link = re.fullmatch(
            r"https://(?:(?:www|m)\.)?soundcloud\.com/([\w-]+/[\w-]+)/?(?:[?#].*)?", permalink
        )
        if link:
            try:
                # The public track page can contain artwork even when oEmbed
                # returns no thumbnail. Keep both host and response size bounded.
                with session.get(
                    "https://soundcloud.com/" + link[1],
                    timeout=(3, 5),
                    stream=True,
                    allow_redirects=False,
                ) as page:
                    if page.status_code == 200:
                        body = page.raw.read(2_000_000, decode_content=True).decode("utf8", "replace")
                        data = fetch(page_artwork(body, key))
                        if data:
                            return data
            except (ValueError, TypeError, OSError, requests.RequestException, HTTPError):
                pass
        r = session.get(
            "https://soundcloud.com/oembed",
            timeout=(3, 5),
            allow_redirects=False,
            params={"format": "json", "url": "https://api.soundcloud.com/tracks/" + key},
        )
        r.raise_for_status()
        return fetch(r.json().get("thumbnail_url"))
