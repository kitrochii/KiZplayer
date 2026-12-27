"""Подбор источника с учётом ручных замен и недавних результатов."""

import hashlib
import json
import os
import re
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

import music_cache
from playlists import song
from .matching import clean_title, match_import
from .providers import fetch, lookup, reason, youtube_uploads


def resolve(track, quality, auto):
    """Reconnect imports to already verified recordings even when IDs differ."""
    cache = music_cache.CACHE
    cache.mkdir(parents=True, exist_ok=True)
    if not auto or not track.get("artist") or not track.get("title") or not track.get("duration"):
        return resolve_online(track, quality, auto)
    identity = [track["artist"].strip().casefold(), track["title"].strip().casefold(), track["duration"]]
    key = hashlib.sha256(json.dumps(identity).encode()).hexdigest()
    alias = cache / ("match-" + key + ".alt")
    if track["source"] == "sp" and not track.get("recording"):
        try:
            name = alias.read_text("ascii")
            if re.fullmatch(r"[\w-]{1,68}\.(mp3|m4a)", name, re.ASCII):
                music_cache.check_audio(cache / name, track["duration"])
                return str(cache / name)
        except (OSError, ValueError, music_cache.Unavailable):
            pass
    path = Path(resolve_online(track, quality, auto))
    if path.parent == cache and path.is_file():
        try:
            alias.write_text(path.name, "ascii")
        except OSError:
            pass
    return str(path)


def candidate_batches(source, query, searcher, kind):
    """Reuse public search metadata briefly. Never persist stream URLs."""
    if not os.getenv("KIZ_DATA") or source not in ("yt", "au") or "://" in query:
        yield searcher(source, query)
        return
    token = hashlib.sha256(
        json.dumps([source, kind, query, os.getenv("KIZ_HTTP_PORT")]).encode()
    ).hexdigest()
    path = music_cache.CACHE / (".candidates-" + token[:2] + ".json")
    try:
        if 0 <= time.time() - path.stat().st_mtime < 90:
            data = json.loads(path.read_bytes())
            if (
                data["key"] == token
                and isinstance(data["rows"], list)
                and all(
                    isinstance(t, dict)
                    and t.get("source") == source
                    and all(isinstance(t.get(k), str) for k in ("id", "artist", "title"))
                    and isinstance(t.get("duration"), (int, float))
                    for t in data["rows"]
                )
            ):
                yield data["rows"]
    except (OSError, ValueError, TypeError, KeyError):
        pass

    # Выполняем живой поиск, только если вызывающий код не принял кэшированные результаты.
    rows = searcher(source, query)
    if rows:
        public = [
            {k: t.get(k) for k in ("id", "source", "artist", "title", "duration")} for t in rows[:40]
        ]
        try:
            with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
                new = Path(tmp) / "rows"
                new.write_text(json.dumps(dict(key=token, rows=public)), encoding="utf8")
                new.replace(path)
        except OSError:
            pass
    yield rows


def resolve_online(track, quality, auto):
    """Race staggered provider lanes, never two downloads from the same lane."""
    original = track["source"]
    if not auto and original != "sp":
        return str(fetch(track, quality))
    artist = re.split("[,;]", track["artist"])[0].strip()
    title = clean_title(track["title"]) or track["title"]
    row = song(artist, title, track["duration"])
    query = f"{artist} {title}"
    first = ("sc" if auto else "yt") if original == "sp" else original

    restricted = music_cache.CACHE / ".youtube-restricted"
    try:
        recent_block = 0 <= time.time() - restricted.stat().st_mtime < 180
    except OSError:
        recent_block = False
    if auto and original == "yt" and recent_block and artist and title:
        first = "sc"
    preferred = track.get("recording", "") if auto else ""
    provider, _, saved_id = preferred.partition(":")
    if provider in ("sc", "yt", "au", "bc") and re.fullmatch(r"[\w-]{1,64}", saved_id, re.ASCII):
        first = provider
    else:
        preferred = ""
    done, fallback = threading.Event(), threading.Event()
    transfers = threading.BoundedSemaphore(2)
    started = time.monotonic()
    errors = {}

    # Ручная замена получает первую попытку без одновременного запуска других источников.
    manual = preferred == f"{original}:{track['id']}"
    if manual:
        try:
            return str(fetch(track, quality))
        except Exception as exc:
            if reason(exc) in ("disk", "ffmpeg"):
                raise
            errors[original] = exc
            preferred = ""
            fallback.set()

    def lane(source, delay):
        if delay:
            fallback.wait(delay)
        if done.is_set():
            return
        tried = {track["id"]} if manual and source == original else set()
        limit = (3 if source == "sc" else 2) if auto else 1

        def attempt(item):
            tried.add(item["id"])
            try:
                with transfers:
                    if done.is_set():
                        return
                    result = str(fetch(item, quality))
                    done.set()
                    fallback.set()
                if source == "yt" and recent_block:
                    try:
                        restricted.unlink(missing_ok=True)
                    except OSError:
                        pass
                return result
            except Exception as exc:
                errors.setdefault(source, exc)
                code = reason(exc)
                if code in (
                    "disk",
                    "proxy",
                    "ffmpeg",
                    "tls-date",
                    "tls-host",
                    "tls-trust",
                    "tls-protocol",
                ) or (code == "429" and source != "yt"):
                    raise
                if source == "yt" and code in ("login", "403", "429"):
                    try:
                        restricted.touch()
                    except OSError:
                        pass

                    if code != "403" or recent_block or not auto:
                        raise
                if source == "yt" and code == "timeout":
                    raise
                if source == first:
                    fallback.set()

        if preferred and source == provider and source != "bc":
            result = attempt(dict(track, source=source, id=saved_id, url=""))
            if result:
                return result
            fallback.set()
        if source == original and track["id"] not in tried:
            result = attempt(track)
            if result or not auto:
                return result
        if not artist or not title:
            return
        searches = [lookup] if source != original or source == "sc" else []
        if source == "yt" and auto:
            searches.append(lambda _, q: youtube_uploads(q))

        def batches():
            for searcher in searches:
                if done.is_set() or len(tried) >= limit:
                    return
                try:
                    kind = "catalog" if searcher is lookup else "uploads"
                    for items in candidate_batches(source, query, searcher, kind):
                        yield items
                        if done.is_set() or len(tried) >= limit:
                            return
                except Exception as exc:
                    errors.setdefault(source, exc)
                    if reason(exc) in (
                        "429",
                        "login",
                        "proxy",
                        "disk",
                        "tls-host",
                        "tls-trust",
                        "tls-date",
                        "tls-protocol",
                    ):
                        raise
                    if source == first:
                        fallback.set()

        for items in batches():
            if done.is_set() or len(tried) >= limit:
                break
            ranked = sorted(
                ((match_import(row, t), t) for t in items if t["source"] == source),
                key=lambda pair: (source == provider and pair[1]["id"] == saved_id, pair[0]),
                reverse=True,
            )
            for similarity, item in ranked:
                if done.is_set() or len(tried) >= limit:
                    return
                if not similarity or item["id"] in tried:
                    continue

                if source != first:
                    fallback.wait(max(0, started + 3 - time.monotonic()))
                    if done.is_set():
                        return
                result = attempt(dict(item, duration=row[2] or item.get("duration", 0)))
                if result:
                    return result

    pool = ThreadPoolExecutor(4)
    jobs = {pool.submit(lane, first, 0): first}
    try:
        if auto:
            for source, delay in (
                ("sc", 0.45),
                ("yt", 4.5 if recent_block else 1.3),
                ("bc", 3.5),
                ("au", 3.5),
            ):
                if source != first:
                    jobs[pool.submit(lane, source, delay)] = source
        for job in as_completed(jobs):
            source = jobs[job]
            try:
                result = job.result()
            except Exception as exc:
                if reason(exc) in ("disk", "ffmpeg"):
                    raise
                errors.setdefault(source, exc)
            else:
                if result:
                    return result
            if source == first:
                fallback.set()

        primary = errors.get(original) or errors.get(first)
        if primary and reason(primary) != "unavailable":
            raise primary
        for error in errors.values():
            if reason(error).startswith("tls"):
                raise error
        raise errors.get(original) or errors.get("yt") or errors.get(first) or ValueError("unavailable")
    finally:
        done.set()
        fallback.set()
        pool.shutdown(wait=False, cancel_futures=True)
