import hashlib
import re
import sys
import unicodedata
from functools import lru_cache
from urllib.parse import parse_qs, urlsplit

import requests


class Session(requests.Session):
    def request(self, *args, **kwargs):
        kwargs["timeout"] = (5, 12)
        return super().request(*args, **kwargs)


def youtube():
    from ytmusicapi import YTMusic
    return YTMusic(requests_session=Session())


def track(t):
    pic = (t.get("thumbnails") or [{}])[-1].get("url") or ""
    return dict(id=t["videoId"], source="yt", title=t["title"],
                artist=t["artists"][0].get("name") or "YouTube", duration=round(t.get("duration_seconds") or 0),
                image=re.sub(r"=w\d+-h\d+", "=w480-h480", pic))


def search(query, limit=20):
    url = urlsplit(query)
    if url.hostname in ("youtu.be", "youtube.com", "www.youtube.com", "music.youtube.com", "m.youtube.com"):
        params = parse_qs(url.query)
        video = url.path.strip("/") if url.hostname == "youtu.be" else params.get("v", [""])[0]
        if re.fullmatch(r"[\w-]{11}", video):
            t = youtube().get_song(video)["videoDetails"]
            return [dict(id=video, source="yt", title=t["title"], artist=t["author"].removesuffix(" - Topic"),
                         duration=int(t["lengthSeconds"]), image=t["thumbnail"]["thumbnails"][-1]["url"])]
        playlist = params.get("list", [""])[0]
        if re.fullmatch(r"[\w-]+", playlist):
            return [track(t) for t in youtube().get_playlist(playlist, limit=100)["tracks"][:100]
                    if t.get("videoId") and t.get("artists")]
        return []
    return [track(t) for t in youtube().search(query, filter="songs", limit=limit)
             if t and t.get("videoId") and t.get("title") and t.get("artists") and t.get("isAvailable", True)]


def norm(s):
    return re.sub(r"[\W_]", "", unicodedata.normalize("NFKC",s).casefold().replace("ё", "е"))


def lyric_title(s):
    s = re.sub(r"\.(?:mp3|wav|flac|m4a|ogg)$", "", s.strip(), flags=re.I)
    # Strip credits and upload labels individually. Never eat a trailing
    # (live), (remix), sped-up or other version together with a guest credit.
    tag = (r"(?:feat(?:uring)?\.?|ft\.?|prod\.?|при уч\.?)\s+[^()\[\]]+|"
           r"(?:\d{4} )?remaster(?:ed)?(?: \d{4})?|official (?:music )?(?:video|audio|visualizer)|"
           r"lyrics?(?: video)?|текст(?: песни)?|официальный клип|(?:full )?hd|4k")
    s = re.sub(rf"\s*[\[(]\s*(?:{tag})\s*[\])]", " ", s, flags=re.I).strip()
    s = re.sub(rf"(?:\s+[-–—|]\s+|\s+(?=feat|ft\.?|prod\.?))(?:{tag})$", "", s, flags=re.I)
    return " ".join(s.split()).strip(" «»\"“”")


def credits(s):
    return [v.strip() for v in re.split(r"[,;]|\s+(?:&|x|×|feat(?:uring)?\.?|ft\.?|и|with)\s+",s,flags=re.I) if norm(v)]


def lyric_key(s):
    # Strip Latin accents without changing distinct Cyrillic letters (й/и).
    return norm("".join(unicodedata.normalize("NFD",ch)[0] if "LATIN" in unicodedata.name(ch,"") else ch
                        for ch in s))


def split_credit(s):
    parts=re.split(r"\s+[-–—|:]\s*|[-–—|]\s+|[–—|]",s,maxsplit=1)
    if len(parts)==2 and all(norm(part) for part in parts):
        return tuple(v.strip() for v in parts)


def lyric_queries(title, artist):
    # A SoundCloud uploader may put both credits in the title, in either order.
    title = re.sub(r"\s*[\[(](?:official (?:music )?(?:video|audio)|lyrics?|текст)[\])]\s*$",
                   "", title.strip(), flags=re.I).strip()
    artist = re.sub(r"(?:\s*-\s*Topic|VEVO)$","",artist.strip(),flags=re.I).strip()
    if not norm(title):
        return
    clean=lyric_title(title) or title
    artists=credits(artist)
    parts=split_credit(clean)
    if parts and not re.search(r"\b(?:live|remix|sped up|slowed|acoustic|инструментал|кавер)\b",clean,re.I):
        left,right=parts
        yield right,left
        yield left,right
    if artists:
        yield clean,artist
        yield clean,artists[0]
        if len(artists)>1:
            yield clean,artists[1]
        if not parts and len(norm(artist))>=3:
            yield artist,clean
    if len(norm(clean)) >= 4:
        yield clean, None


def lyric_rows(title, artist, broad=False):
    params = {"q":f"{artist or ''} {title}".strip()} if broad else {"track_name":title}
    if artist and not broad:
        params["artist_name"] = artist
    response = requests.get("https://lrclib.net/api/search", params=params,
                            headers={"User-Agent":"KiZplayer/1.7.3a (local player)"}, timeout=(4, 7))
    response.raise_for_status()
    return [row for row in response.json() if isinstance(row,dict)]


def lyric_search(title,artist,duration):
    # Manual selection may include different versions; show the user the credits.
    title,artist=title.strip(),artist.strip()
    rows=lyric_rows(title,artist)
    if not rows:
        rows=lyric_rows(lyric_title(title),artist,broad=True)
    def rank(t):
        return (norm(t.get("trackName") or "")!=norm(title),not t.get("syncedLyrics"),
                abs((t.get("duration") or 0)-duration) if duration else 0)
    return [dict(title=t["trackName"],artist=t.get("artistName") or "",duration=round(t.get("duration") or 0),
                 timed=bool(t.get("syncedLyrics")),text=t.get("syncedLyrics") or t["plainLyrics"])
            for t in sorted(rows,key=rank) if t.get("trackName") and (t.get("syncedLyrics") or t.get("plainLyrics"))][:20]


def lyric_match(title,artist,duration,t):
    """Higher is better. Fuzzy credits require corroboration from the recording length."""
    wanted=lyric_key(lyric_title(title))
    name=lyric_title(t.get("trackName") or "")
    who=t.get("artistName") or ""
    distance=abs((t.get("duration") or 0)-duration)
    aligned=duration and distance<=3
    if not wanted or lyric_key(name)!=wanted:
        pair=split_credit(name)
        if not pair or not artist or not aligned:
            return 0
        if not any(lyric_key(n)==wanted and lyric_key(a) in {lyric_key(v) for v in credits(artist)}
                   for a,n in (pair,pair[::-1])):
            return 0
        return 2
    if not artist:
        return 1
    if lyric_key(who)==lyric_key(artist):
        return 5
    a,b=({lyric_key(v) for v in credits(s)} for s in (artist,who))
    if a and a==b:
        return 4
    if aligned and a & b and (a<=b or b<=a):
        return 3
    return 0


def lrclib(title, artist, duration, rows=None, previous=None):
    if rows is None:
        rows=lyric_rows(title,artist)
    matches=[(lyric_match(title,artist,duration,t),t) for t in rows]
    matches=[(score,t) for score,t in matches if score]
    if artist:
        if not matches:
            return {}
    else:
        # Count artists before filtering on duration or lyrics availability:
        # a namesake with no lyrics still makes a title ambiguous.
        artists = {norm(t.get("artistName") or "") for _,t in matches}
        if len(rows) >= 20 or len(matches) > 5 or len(artists) != 1 or "" in artists:
            return {}
    def distance(t):
        return abs((t.get("duration") or 0) - duration)
    plain = None
    for score,t in sorted(matches,key=lambda item:(-item[0],distance(item[1]))):
        aligned = (duration>0 and distance(t)<=3) or (not duration and score>=4)
        if not artist and duration and not aligned:
            continue
        if aligned and (t.get("syncedLyrics") or "").strip():
            fingerprint=hashlib.sha256(t["syncedLyrics"].strip().encode()).hexdigest()
            if fingerprint!=previous:
                return dict(source="LRCLIB",lrc=t["syncedLyrics"],fingerprint=fingerprint)
        if not plain and (t.get("plainLyrics") or "").strip():
            plain = dict(source="LRCLIB", text=t["plainLyrics"])
    return plain or {}


def youtube_words(yt,video):
    key=yt.get_watch_playlist(video,limit=1).get("lyrics")
    data=key and yt.get_lyrics(key,timestamps=True)
    if not data or not data.get("lyrics"):
        return {}
    if data.get("hasTimestamps"):
        return dict(source="YouTube Music",lines=[[l.start_time/1000,l.text] for l in data["lyrics"]])
    return dict(source="YouTube Music",text=data["lyrics"])


def catalog_words(queries,duration,video):
    yt=youtube()
    name,credit=queries[0]
    rows=yt.search(f"{credit or ''} {name}".strip(),filter="songs",limit=8)
    choices=[]
    for r in rows:
        if not r.get("videoId") or r["videoId"]==video:
            continue
        seconds=r.get("duration_seconds") or 0
        if duration and abs(seconds-duration)>3:
            continue
        song=dict(trackName=r.get("title"),artistName=", ".join(a["name"] for a in r.get("artists") or []),duration=seconds)
        score=max((lyric_match(n,a,duration,song) for n,a in queries if a),default=0)
        if score>=3:
            choices.append((score,-abs(seconds-duration),r["videoId"]))
    if choices:
        return youtube_words(yt,max(choices)[2])
    return {}


@lru_cache(150)
def lyrics(video, title, artist, duration, extended=False, previous=None):
    plain = None
    if re.fullmatch(r"[\w-]{11}",video) and previous!="youtube":
        try:
            plain=youtube_words(youtube(),video)
            if "lines" in plain:
                return plain
        except Exception as exc:
            print("YouTube lyrics:", exc)
    queries=list(dict.fromkeys(lyric_queries(title,artist)))
    if not queries:
        return plain or {}
    error=None
    for name,credit in queries:
        if not credit:
            continue
        try:
            found=lrclib(name,credit,duration,previous=previous)
        except requests.RequestException as exc:
            error=exc
            break
        if "lrc" in found:
            return found
        if found and not plain:
            plain=found
    if not error:
        try:
            if extended and queries[0][1]:
                rows=lyric_rows(*queries[0],broad=True)
                for name,credit in queries:
                    if credit:
                        found=lrclib(name,credit,duration,rows,previous)
                        if "lrc" in found:
                            return found
                        plain=plain or found
            if not queries[-1][1]:
                found=lrclib(*queries[-1],duration,previous=previous)
                if "lrc" in found and not plain and duration and not previous:
                    return found
                if "text" in found and duration:
                    plain=plain or found
        except requests.RequestException as exc:
            error=exc
    if extended and previous!="youtube":
        try:
            found=catalog_words(queries,duration,video)
            if "lines" in found or found and not plain:
                return found
        except Exception as exc:
            print("YouTube Music lookup:",exc,file=sys.stderr)
    if error and not plain:
        raise error
    return plain or {}
