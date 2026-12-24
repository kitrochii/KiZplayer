import os
import tempfile
import unittest
from unittest.mock import AsyncMock, Mock, patch
from pathlib import Path

import playlists
import live
import update
import zipfile

os.environ.setdefault("KIZ_DATA", tempfile.gettempdir())
import cloud


class ServiceTests(unittest.TestCase):
    def test_candidate_metadata_expires_and_is_scoped_to_route(self):
        import sources,time
        rows=[dict(source="yt",id="first",artist="a",title="b",duration=120,url="private")]
        search=Mock(return_value=rows)
        with tempfile.TemporaryDirectory() as tmp,patch.dict(os.environ,KIZ_DATA=tmp,KIZ_HTTP_PORT="direct"), \
                patch.object(sources.music_cache,"CACHE",Path(tmp)):
            def batches():
                return sources.candidate_batches("yt","a b",search,"catalog")
            self.assertEqual(next(batches()),rows)
            cached=batches()
            self.assertNotIn("url",next(cached)[0])
            self.assertEqual(search.call_count,1)
            self.assertEqual(next(cached),rows)
            self.assertEqual(search.call_count,2)
            path=next(Path(tmp).glob(".candidates-*.json"))
            os.utime(path,(time.time()-120,)*2)
            self.assertEqual(next(batches()),rows)
            os.environ["KIZ_HTTP_PORT"]="1234"
            self.assertEqual(next(batches()),rows)
            self.assertEqual(search.call_count,4)

    def test_downloader_retries_keep_route_and_validate_tls(self):
        import music_cache
        args=["python","-B","-c","native trust","-N","4","url"]
        for error,retry in [(b"SSL: UNEXPECTED_EOF_WHILE_READING",True),
                            (b"WinError 10054",True),(b"certificate verify failed",True),
                            (b"certificate has expired",False),(b"hostname mismatch",False),
                            (b"HTTP Error 429",False),(b"HTTP Error 403",False)]:
            with self.subTest(error=error), patch.object(music_cache.subprocess,"run",
                    side_effect=[Mock(returncode=1,stderr=error),Mock(returncode=0)]) as run:
                result=music_cache.run_downloader(args.copy(),".",{"KIZ_HTTP_PORT":"8888"})
                self.assertEqual(result.returncode,0 if retry else 1)
                self.assertEqual(run.call_count,1+retry)
                for call in run.call_args_list:
                    command=call.args[0]
                    self.assertEqual(command[command.index("--proxy")+1],"http://127.0.0.1:8888")
                    self.assertNotIn("--no-check-certificates",command)
                if retry:
                    self.assertEqual(command[command.index("-N")+1],"1")
                    self.assertEqual("--force-ipv4" in command,b"certificate" not in error)

    def test_cover_recovers_by_id_and_tries_smaller_art(self):
        import youtube,requests
        from unittest.mock import MagicMock
        url="https://i1.sndcdn.com/artworks-test-t500x500.jpg"
        meta=Mock()
        meta.json.return_value={"thumbnail_url":url}
        missing,ok=MagicMock(),MagicMock()
        missing.__enter__.return_value.status_code=404
        reply=ok.__enter__.return_value
        reply.status_code=200
        reply.headers={"Content-Type":"image/jpeg"}
        reply.raw.read.return_value=b"image"
        with patch.object(requests,"Session") as session:
            get=session.return_value.__enter__.return_value.get
            get.side_effect=[meta,missing,ok]
            self.assertEqual(youtube.sc_cover("123","https://i1.sndcdn.com.evil/test"),b"image")
            self.assertEqual(get.call_args_list[0].kwargs["params"]["url"],"https://api.soundcloud.com/tracks/123")
            self.assertEqual(get.call_args.args[0],url.replace("t500x500","large"))

    def test_sc_page_art_matches_original_id(self):
        import youtube,requests,json
        from unittest.mock import MagicMock
        url="https://i1.sndcdn.com/artworks-current-large.jpg"
        records=[dict(hydratable="sound",data=dict(id=42,artwork_url=url))]
        html="<script>window.__sc_hydration = "+json.dumps(records)+";</script>"
        self.assertIsNone(youtube.page_artwork(html,"43"))
        page,pic=MagicMock(),MagicMock()
        page.__enter__.return_value.status_code=200
        page.__enter__.return_value.raw.read.return_value=html.encode()
        response=pic.__enter__.return_value
        response.status_code=200
        response.headers={"Content-Type":"image/jpeg"}
        response.raw.read.return_value=b"image"
        with patch.object(requests,"Session") as session:
            get=session.return_value.__enter__.return_value.get
            get.side_effect=[page,pic]
            self.assertEqual(youtube.sc_cover("42","","https://soundcloud.com/u/track?si=x"),b"image")
            self.assertEqual(get.call_args_list[0].args[0],"https://soundcloud.com/u/track")
            self.assertEqual(get.call_args.args[0],url.replace("large","t500x500"))

    def test_secondary_tls_does_not_mask_primary_denial(self):
        import sources
        t=dict(source="sc",id="1",artist="Singer",title="Song",duration=180)
        with patch.object(sources,"fetch",side_effect=ValueError("403")), \
             patch.object(sources,"lookup",side_effect=ValueError("certificate has expired")):
            with self.assertRaisesRegex(ValueError,"403"):
                sources.resolve_online(t,"best",True)

    def test_sc_tun_retry_cache_and_diagnostics(self):
        import youtube,time
        rows=[dict(id="123",artist="Singer",title="Song",source="sc")]
        with tempfile.TemporaryDirectory() as tmp,patch.dict(os.environ,KIZ_DATA=tmp,KIZ_HTTP_PORT="direct"):
            with patch.object(youtube,"_soundcloud",side_effect=[TimeoutError(),rows]) as run:
                self.assertEqual(youtube.soundcloud("sc-search","song"),rows)
                self.assertTrue(run.call_args.kwargs["ipv4"])
                self.assertEqual(youtube.soundcloud("sc-search","song"),rows)
                self.assertEqual(run.call_count,2)
            path=next((Path(tmp)/"sc-search").glob("*.json"))
            os.utime(path,(time.time()-3600,)*2)
            with patch.object(youtube,"_soundcloud",side_effect=TimeoutError()):
                self.assertEqual(youtube.soundcloud("sc-search","song"),rows)
                with self.assertRaises(TimeoutError):
                    youtube.soundcloud("sc-search","song",diagnostic={})
                with self.assertRaises(TimeoutError):
                    youtube.soundcloud("sc-search","other")
            with patch.object(youtube,"_soundcloud",side_effect=Exception("certificate has expired")):
                with self.assertRaisesRegex(Exception,"expired"):
                    youtube.soundcloud("sc-search","song")

    def test_cloud_recording_first_and_fallback_if_gone(self):
        import sources
        t=dict(source="sp",id="original",artist="Singer",title="Song",duration=180,recording="sc:123")
        with tempfile.TemporaryDirectory() as tmp,patch.object(sources.music_cache,"CACHE",Path(tmp)), \
                patch.object(sources,"lookup",return_value=[dict(t,source="sc",id="456")]), \
                patch.object(sources,"youtube_uploads",return_value=[]), \
                patch.object(sources,"fetch",side_effect=["saved.m4a",ValueError("403"),"other.m4a"]) as fetch:
            self.assertEqual(sources.resolve(t,"best",True),"saved.m4a")
            self.assertEqual(sources.resolve(t,"best",True),"other.m4a")
            self.assertEqual([x.args[0]["id"] for x in fetch.call_args_list],["123","123","456"])

    def test_denied_upload_uses_different_verified_recording(self):
        import sources
        original=dict(source="yt",id="first",artist="Singer",title="Song",duration=180)
        choices=[original,dict(original,id="remix",title="Song (remix)"),dict(original,id="other")]
        with tempfile.TemporaryDirectory() as tmp, patch.object(sources.music_cache,"CACHE",Path(tmp)), \
                patch.object(sources,"lookup",return_value=[]),patch.object(sources,"youtube_uploads",return_value=choices), \
                patch.object(sources,"fetch",side_effect=[ValueError("403"),"other.m4a"]) as fetch:
            self.assertEqual(sources.resolve(original,"best",True),"other.m4a")
            self.assertEqual([x.args[0]["id"] for x in fetch.call_args_list],["first","other"])

    def test_tls_diagnostics(self):
        import sources
        for error,code in [("ProxyError [SSL: WRONG_VERSION_NUMBER]","tls-protocol"),
                           ("[SSL: UNEXPECTED_EOF_WHILE_READING]","tls-reset"),
                           ("SSLCertVerificationError: CN-имя сертификата не совпадает","tls-host"),
                           ("SSLCertVerificationError: истек срок действия сертификата","tls-date")]:
            self.assertEqual(sources.reason(Exception(error)),code)

    def test_sc_trust_retry_and_terminal_certificate_errors(self):
        import youtube, sources
        prefix="[SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed: "
        with patch.object(youtube,"_soundcloud",side_effect=[Exception(prefix+"unable to get local issuer certificate"),["ok"]]) as run:
            self.assertEqual(youtube.soundcloud("sc-search","song",diagnostic={}),["ok"])
            self.assertEqual([x.kwargs["compat"] for x in run.call_args_list],[(),("no-certifi",)])
        for text,code in [("hostname mismatch","tls-host"),("certificate has expired","tls-date"),
                          ("certificate is not yet valid","tls-date")]:
            error=Exception(prefix+text)
            self.assertEqual(sources.reason(error),code)
            with patch.object(youtube,"_soundcloud",side_effect=error) as run:
                with self.assertRaises(Exception):
                    youtube.soundcloud("sc-audio","123")
                self.assertEqual(run.call_count,1)

    def test_sc_hyphenated_title_and_artist_alias(self):
        import sources
        row=("плм","кхм-кхм",123,None)
        for who,title in [("ПОЛМАТЕРИ","кхм-кхм"),("Арабка","Кхм-кхм- ПОЛМАТЕРИ"),
                          ("uploader","ПОЛМАТЕРИ — Кхм-кхм")]:
            self.assertGreater(sources.match_import(row,dict(artist=who,title=title,duration=122)),.95)
        for who,title in [("другой","кхм-кхм"),("плм","кхм-кхм (slowed)")]:
            self.assertFalse(sources.match_import(row,dict(artist=who,title=title,duration=122)))

    def test_search_partial_stays_first_and_failed_catalog_not_repeated(self):
        import sources,threading
        released=threading.Event()
        hit=dict(source="yt",id="id",artist="Singer",title="Song")
        def lookup(source,query,*,interactive):
            self.assertTrue(interactive)
            if source=="yt":
                return [hit,hit,dict(hit,id="duplicate-release")]
            self.assertTrue(released.wait(2))
            return [dict(hit,source="sc"),dict(hit,id="live",title="Song (live)")]
        partial=[]
        with patch.object(sources,"lookup",side_effect=lookup) as search:
            rows=sources.search("Singer Song",lambda r:(partial.extend(r),released.set()),"bc")
            self.assertEqual({x.args[0] for x in search.call_args_list},{"yt","sc"})
            self.assertEqual(partial,[hit])
            self.assertEqual(rows[0],hit)
            self.assertEqual(len(rows),3)

    def test_soundcloud_link_is_not_a_keyword_search(self):
        import sources
        url="https://soundcloud.com/artist/song?si=test"
        with patch.object(sources,"lookup",return_value=[]) as search:
            sources.search(url)
            search.assert_called_once_with("sc",url)

    def test_large_search_is_only_for_interactive_queries(self):
        import sources
        rows=[dict(source="sc",id=str(i),artist="тёмный принц",title=str(i)) for i in range(200)]
        with patch.object(sources,"soundcloud",return_value=rows) as sc, \
             patch.object(sources,"yt_search",return_value=[rows[0]]),patch.object(sources,"bandcamp",return_value=[]):
            self.assertEqual(len(sources.search("тёмный принц")),200)
            sc.assert_called_once_with("sc-search","тёмный принц",200)
            sources.lookup("sc","song")
            sc.assert_called_with("sc-search","song",22)

    def test_manual_choice_precedes_fallback_even_with_youtube_backoff(self):
        import sources
        track=dict(source="yt",id="chosen",recording="yt:chosen",artist="Singer",title="Song",duration=180)
        with patch.object(sources,"fetch",return_value="chosen.m4a") as fetch, \
             patch.object(sources,"lookup",side_effect=AssertionError):
            self.assertEqual(sources.resolve_online(track,"best",True),"chosen.m4a")
            fetch.assert_called_once_with(track,"best")

    def test_slow_catalog_does_not_hold_playback(self):
        import sources, threading
        track = dict(source="sp",artist="Radiohead",title="Creep",duration=238,id="orig")
        waiting, release, finished = threading.Event(),threading.Event(),threading.Event()
        def lookup(source,query):
            if source=="sc":
                raise TimeoutError()
            if source=="bc":
                waiting.set()
                release.wait(5)
                finished.set()
            if source=="au":
                waiting.wait(2)
                return [dict(track,source="au",id="hit")]
            return []
        with patch.object(sources,"lookup",side_effect=lookup), \
             patch.object(sources,"youtube_uploads",return_value=[]), \
             patch.object(sources,"fetch",return_value="full.mp3"):
            try:
                self.assertEqual(sources.resolve(track,"best",True),"full.mp3")
                self.assertTrue(waiting.is_set())
                self.assertFalse(finished.is_set())
            finally:
                release.set()
                finished.wait(2)

    def test_wrong_versions_and_ambiguous_uploads(self):
        import sources
        row=("Radiohead","Creep",238,None)
        for title in ("Creep - Radiohead (Drum & Bass Cover)", "Creep - Radiohead Remix",
                      "Creep (feat. Someone) [live]", "Creep - Radioheadd"):
            self.assertFalse(sources.match_import(row,dict(artist="uploader",title=title,duration=238)))
        self.assertTrue(sources.match_import(row,dict(artist="uploader",title="Radiohead — Creep",duration=236)))

    def test_audius_skips_gated_and_tagged_covers(self):
        import sources
        hit=dict(id="full",title="Song",user={"name":"Artist"},duration=133,is_streamable=True)
        with patch.object(sources.requests,"get") as get:
            get.return_value.json.return_value={"data":[dict(hit,is_stream_gated=True),
                dict(hit,tags="house,cover"),dict(hit,is_streamable=False),hit]}
            self.assertEqual([x["id"] for x in sources.audius_matches("Artist Song")],["full"])

    def test_short_audio_never_published(self):
        import music_cache
        with tempfile.TemporaryDirectory() as d,patch.object(music_cache,"CACHE",Path(d)), \
             patch.dict("sys.modules",mutagen=Mock()) as modules:
            audio=Path(d)/"track.mp3"
            audio.write_bytes(b"partial")
            modules["mutagen"].File.return_value.info.length=30
            with self.assertRaises(music_cache.Unavailable):
                music_cache.store_audio(audio,"sc-123","best",185)
            self.assertFalse((Path(d)/"sc-123.mp3").exists())

    def test_playback_bridge(self):
        import json, http.client
        from bridge import Bridge
        with Bridge("https://www.youtube.com/watch?v=abcdefghijk") as server:
            def post(state, path=None, headers=None):
                conn = http.client.HTTPConnection(server.host, timeout=3)
                conn.request("POST",path or server.path,json.dumps(state),
                             headers if headers is not None else {"X-KiZplayer":"1"})
                server.handle_request()
                response = conn.getresponse()
                body = response.read()
                conn.close()
                return response.status,body
            ready = {"status":"ready"}
            self.assertEqual(post(ready,headers={})[0],403)
            self.assertEqual(post(ready,path="/kizplayer/wrong")[0],403)
            self.assertEqual(post(ready,headers={"X-KiZplayer":"1","Host":"invalid.test"})[0],403)
            self.assertEqual(json.loads(post(ready)[1]),{"target":server.target})
            self.assertEqual(post({"status":"playing","pos":float("inf")})[0],400)
            server.commands.update(seek=14,volume=.42)
            with patch("builtins.print") as output:
                status,body = post({"status":"paused","pos":0,"duration":50,"extra":"private"})
                self.assertEqual(status,200)
                self.assertEqual(json.loads(body),{"play":True,"seek":14,"volume":.42})
                self.assertNotIn("private",output.call_args.args[0])
                self.assertEqual(json.loads(post({"status":"playing","pos":14})[1]),{})
                self.assertEqual(json.loads(post({"status":"ended"})[1]),{"stop":True})
            self.assertTrue(server.done)

    def test_spotify_only_uses_portable_engine(self):
        calls=Mock()
        with patch.dict(os.environ,KIZ_DATA="test",KIZ_SPOTIFY_BROWSER="personal-browser"), \
             patch.object(playlists,"portable_shell",return_value="engine") as engine, \
             patch.object(playlists,"browser_playlist",return_value=("list",[])) as read:
            self.assertEqual(playlists.full_spotify("key",calls),("list",[]))
            engine.assert_called_once_with(calls)
            read.assert_called_once_with("key",calls,"engine")

    def test_spotify_track_never_starts_browser(self):
        import json
        entity = dict(title="Song",artists=[dict(name="A"),dict(name="Б")],duration=159000)
        page='<script id="__NEXT_DATA__">'+json.dumps(
            dict(props=dict(pageProps=dict(state=dict(data=dict(entity=entity))))))+'</script>'
        with patch.object(playlists,"get",return_value=Mock(text=page)),patch.object(playlists,"browser_playlist") as browser:
            track=playlists.spotify_track("https://open.spotify.com/intl-ru/track/"+"a"*22+"?si=xyz")
            self.assertEqual((track["artist"],track["duration"]),("A, Б",159))
            browser.assert_not_called()

    def test_broken_music_search_uses_public_video_results(self):
        import sources
        song=dict(id="id",title="Song",artist="A")
        with patch.object(sources,"yt_search",side_effect=ValueError("response")), \
             patch.object(sources,"youtube_uploads",return_value=[song,dict(song,artist="other")]):
            self.assertEqual(sources.lookup("yt","A Song"),[song])

    def test_spotify_preview_limit_and_order(self):
        import json
        key = "a"*22
        entity = dict(name="list",trackList=[dict(title="Song",subtitle="Artist")]*100)
        page = '<script id="__NEXT_DATA__">'+json.dumps(
            dict(props=dict(pageProps=dict(state=dict(data=dict(entity=entity))))))+'</script>'
        rows = [playlists.spotify_row(dict(title=str(i%77),artist="А, Б")) for i in range(1001)]
        rows[500] = playlists.song("","")
        with patch.object(playlists,"get",return_value=Mock(text=page)), \
             patch.object(playlists,"full_spotify",return_value=("list",rows)) as browser, \
             patch.object(playlists,"youtube") as client:
            result = playlists.run("spotify:playlist:"+key,print)
            browser.assert_called_once_with(key,print)
            client.assert_not_called()
        self.assertEqual(result["missing"],[[500,"—",0]])
        self.assertEqual([t["title"] for t in result["tracks"]],[str(i%77) for i in range(1001) if i!=500])

    def test_spotify_files(self):
        csv = '\ufeffTrack Name,Artist Name(s),Duration (ms)\n"One, Two",Artist,123400\n'
        self.assertEqual(playlists.run(dict(text=csv),print)["tracks"][0]["duration"],123)
        text = '{"playlists":[{"name":"A","items":[]},{"name":"Б","items":[{"track":{"artistName":"В","trackName":"Г"}}]}]}'
        self.assertEqual(playlists.run(dict(text=text),print)["choices"],[["A",0],["Б",1]])
        self.assertEqual(playlists.run(dict(text=text,index=1),print)["tracks"][0]["title"],"Г")

    def test_spotify_audio_fallback(self):
        import sources
        song = dict(source="sp",artist="pyatno",title="Осколки",duration=132,id="orig")
        options = [dict(song,source="sc",id="preview",duration=30),
                   dict(song,source="sc",id="mix",title="Осколки (remix)"),
                   dict(song,source="sc",id="drm"),
                   dict(song,source="sc",id="ok",artist="uploader",title="осколки- pyatno")]
        with patch.object(sources,"lookup",return_value=options), patch.object(sources,"youtube_uploads",return_value=[]), \
             patch.object(sources,"fetch",side_effect=[ValueError("DRM"),"song.m4a"]) as fetch:
            self.assertEqual(sources.resolve(song,"best",True),"song.m4a")
            self.assertEqual([c.args[0]["id"] for c in fetch.call_args_list],["drm","ok"])

    def test_bulk_replacements_keep_positions_and_continue_after_errors(self):
        song = dict(source="sc", artist="uploader",title="pyatno — Осколки",duration=132)
        other = dict(song,title="other song")
        missing = [[1,"bad — song",120],[3,"pyatno — Осколки",132],[6,"pyatno — Осколки",132]]
        selected = {}
        progress = Mock()
        with patch.object(playlists,"soundcloud",side_effect=[TimeoutError(),[other,song]]) as sc:
            playlists.replace_missing(missing,progress,selected.__setitem__)
            self.assertEqual(selected,{3:song,6:song})
            self.assertEqual(sc.call_count,2)
            progress.assert_called_with(3,3)

    def test_alternate_video_preserves_music_metadata(self):
        import sources
        original = dict(source="yt",id="original",artist="greyrock",title="фобии",duration=108,image="cover")
        other = dict(original,id="alternate",duration=107)
        choices = [dict(other,id="wrong",duration=120),dict(other,id="remix",title="фобии remix"),other]
        with patch.object(sources,"youtube_uploads",return_value=choices),patch.object(sources,"lookup",return_value=[]), \
             patch.object(sources,"fetch",side_effect=[ValueError("not available"),"file"]) as fetch:
            self.assertEqual(sources.resolve(original,"best",True),"file")
            self.assertEqual(fetch.call_args.args[0]["id"],other["id"])
            self.assertEqual((original["id"],original["image"]),("original","cover"))

    def test_soundcloud_credits_in_title(self):
        song = dict(trackName="Осколки", artistName="pyatno", duration=132,
                    plainLyrics="plain", syncedLyrics="[00:01]timed")
        def search(url, params, **kwargs):
            valid = (params.get("artist_name"), params["track_name"]) == ("pyatno", "осколки")
            return Mock(json=lambda: [song] if valid else [])
        with patch.object(live.requests, "get", side_effect=search):
            for title in ("осколки - pyatno", "pyatno — осколки (official audio)"):
                result = live.lyrics.__wrapped__("", title, "uploader", 133)
                self.assertEqual(result["lrc"], song["syncedLyrics"])
            self.assertEqual(live.lyrics.__wrapped__("", title, "uploader", 150)["text"], "plain")

    def test_lyrics_collaboration_and_manual_selection(self):
        song=dict(trackName="Песня",artistName="Имя",duration=180,syncedLyrics="[00:02]line")
        with patch.object(live,"lyric_rows",return_value=[song,dict(song,artistName="Другой")]):
            self.assertIn("lrc",live.lrclib("Песня (feat. Друг)", "Имя, Друг",181))
            self.assertEqual(live.lrclib("Песня (live)", "Имя, Друг",181),{})
            self.assertEqual(live.lrclib("Песня",None,181),{})
            self.assertEqual(len(live.lyric_search("Песня","",181)),2)

    def test_title_only_requires_unique_artist(self):
        song = dict(trackName="Осколки", artistName="pyatno", duration=132, syncedLyrics="sync")
        rows = [song]
        with patch.object(live.requests, "get", side_effect=lambda url, params, **kw:
                          Mock(json=lambda: [] if "artist_name" in params else rows)):
            lookup = lambda duration: live.lyrics.__wrapped__("", "осколки", "uploader", duration)
            self.assertEqual(lookup(132)["lrc"], "sync")
            self.assertEqual(lookup(160), {})
            rows.append(dict(song, artistName="other", duration=240))
            self.assertEqual(lookup(132), {})
            rows[:] = [song] * 20
            self.assertEqual(lookup(132), {})

    def test_auto_lyrics_credits_reversed_and_versions(self):
        song=dict(trackName="Песня",artistName="B & A",duration=180,syncedLyrics="[00:02]line")
        for title in ("Песня (feat. B) [Official Audio]", "Песня - Remastered 2021"):
            self.assertIn("lrc",live.lrclib(title,"A, B",180,[song]))
        for title in ("Песня (feat. B) (Live)", "Песня - Slowed", "Песня (Remix)"):
            self.assertFalse(live.lrclib(title,"A, B",180,[song]))
        self.assertIn("lrc",live.lrclib("Песня","A, B",0,[song]))
        self.assertFalse(live.lrclib("Песня","A, B",194,[song]))
        self.assertIn("lrc",live.lrclib("Песня","B",180,[dict(song,trackName="B — Песня")]))

    def test_auto_retry_skips_duplicate_and_uses_verified_music_match(self):
        song=dict(trackName="One",artistName="Artist",duration=180,syncedLyrics="[00:02]line")
        first=live.lrclib("One","Artist",180,[song])
        client=Mock()
        item=dict(title="One",artists=[dict(name="Artist")],duration_seconds=180,videoId="correct")
        client.search.return_value=[dict(item,title="One (Live)",videoId="live"),
                                    dict(item,artists=[dict(name="Other")],videoId="other"),
                                    dict(item,duration_seconds=207,videoId="long"),item]
        client.get_watch_playlist.return_value={"lyrics":"key"}
        client.get_lyrics.return_value={"hasTimestamps":True,"lyrics":[Mock(start_time=2500,text="new")]}
        with patch.object(live,"lyric_rows",return_value=[song,song]),patch.object(live,"youtube",return_value=client):
            more=live.lyrics.__wrapped__("","One","Artist",180,True,first["fingerprint"])
        client.get_watch_playlist.assert_called_once_with("correct",limit=1)
        self.assertEqual(more["lines"],[[2.5,"new"]])

    def test_audio_fallback(self):
        import sources
        track = dict(source="sc",id="1",artist="greyrock",title="фобии",duration=107)
        options = [track,dict(track,id="2",title="фобии (remix)"),dict(track,id="3")]
        with patch.object(sources,"lookup",return_value=options) as search, patch.object(sources,"youtube_uploads",return_value=[]), \
             patch.object(sources,"fetch",side_effect=[ValueError("403"),ValueError("403"),"audio"]) as fetch:
            with self.assertRaises(ValueError):
                sources.resolve(track,"best",False)
            search.assert_not_called()
            self.assertEqual(sources.resolve(track,"best",True),"audio")
            self.assertEqual([call.args[0]["id"] for call in fetch.call_args_list],["1","1","3"])

    def test_vk_public_audio(self):
        html = '<div data-audio="[1,2,3,&quot;Song&quot;,&quot;Artist&quot;,145]"></div>'
        self.assertEqual(playlists.vk(html)[1][0][:3], ("Artist","Song",145))

    def test_mismatch_falls_back(self):
        client = Mock()
        row = playlists.song("greyrock","фобии",107)
        client.search.return_value = [dict(videoId="wrong", artists=[dict(name="greyrock")],
                                           title="фобии (remix)",duration_seconds=107)]
        sc = dict(artist="greyrock",title="фобии",source="sc",duration=105)
        with patch.object(playlists,"soundcloud",return_value=[sc]) as search:
            self.assertEqual(playlists.resolve(row,client),sc)
            client.search.return_value[0]["title"]="Фобии"
            self.assertEqual(playlists.resolve(row,client)["source"],"yt")
            self.assertEqual(search.call_count,1)

    def test_merge(self):
        a,b,c,d = [dict(source="yt",id=n) for n in "abcd"]
        def doc(items):
            return dict(liked=items,lists=[dict(name="Mix",tracks=items)])
        self.assertEqual(cloud.merge(doc([a,b]),doc([a,c]),doc([b,d])),doc([d,c]))

    def test_replacements_merge_per_id_and_reset(self):
        empty=dict(lists=[],liked=[])
        a,b,c=[dict(source="sc",id=str(i)) for i in range(3)]
        base=dict(empty,replacements={"yt:first":a,"yt:second":b})
        local=dict(empty,replacements={"yt:second":b,"sp:third":a})
        remote=dict(empty,replacements={"yt:first":a,"yt:second":c})
        self.assertEqual(cloud.merge(base,local,remote)["replacements"],{"yt:second":c,"sp:third":a})
        for doc in [dict(empty,replacements={"file:private":a}),
                    dict(empty,replacements={"yt:first":dict(source="file",id="path")}),
                    dict(empty,recordings={"sp:first":"sc:../private"})]:
            with self.assertRaises(ValueError):
                cloud.validate(doc)

    def test_local_files_rejected(self):
        with self.assertRaises(ValueError):
            cloud.validate(dict(liked=[dict(source="file",id="/private/song")],lists=[]))


class UpdateTests(unittest.TestCase):
    def test_only_newer_official_assets(self):
        tag="v1.5.10"
        name="KiZplayer-1.5.10-windows-x64.zip"
        asset=dict(name=name,size=1024,digest="sha256:"+"a"*64,
                   browser_download_url=f"https://github.com/kitrochii/KiZplayer/releases/download/{tag}/{name}")
        release=dict(tag_name=tag,draft=False,prerelease=False,assets=[asset])
        self.assertEqual(update.release_asset(release,"1.5.9a",True)[0],tag)
        self.assertIsNone(update.release_asset(release,"1.5.10",True))
        self.assertIsNone(update.release_asset(dict(release,prerelease=True),"1.5.9",True))
        with self.assertRaises(ValueError):
            update.release_asset(dict(release,assets=[dict(asset,browser_download_url="https://example.com")]),"1.0.0",True)
        with self.assertRaises(ValueError):
            update.release_asset(dict(release,assets=[dict(asset,digest=None)]),"1.0.0",True)

    def test_corrupt_or_escaping_archive(self):
        with tempfile.TemporaryDirectory() as folder:
            path=Path(folder)/"archive.zip"
            with zipfile.ZipFile(path,"w") as archive:
                archive.writestr("KiZplayer/../unrelated","bad")
            with self.assertRaises(ValueError):
                update.verify(path,"0"*64)
            with self.assertRaises(ValueError):
                update.extract(path,Path(folder))
            self.assertFalse((Path(folder)/"unrelated").exists())

    def test_rollback_after_partial_install(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            staged=root/"staged"
            staged.mkdir()
            (root/"live.py").write_text("old")
            (staged/"live.py").write_text("new")
            (root/"KiZplayer.exe").write_text("old")
            with self.assertRaises(OSError):
                update.swap(root,staged,root/"backup")
            self.assertEqual((root/"live.py").read_text(),"old")
            self.assertEqual((root/"KiZplayer.exe").read_text(),"old")

    def test_appimage_replacement(self):
        with tempfile.TemporaryDirectory() as folder:
            target=Path(folder)/"KiZplayer.AppImage"
            staged=Path(folder)/"staged"
            target.write_bytes(b"old")
            staged.write_bytes(b"not an AppImage")
            with self.assertRaises(ValueError):
                update.install_image(target,staged)
            self.assertEqual(target.read_bytes(),b"old")
            image=b"\x7fELF\x02"+bytes(3)+b"AI\x02"+bytes(7)+b"\x3e\x00"
            staged.write_bytes(image)
            update.install_image(target,staged)
            self.assertEqual(target.read_bytes(),image)
            self.assertTrue(os.name=="nt" or os.access(target,os.X_OK))


class TelegramTests(unittest.IsolatedAsyncioTestCase):
    async def test_code_then_two_factor(self):
        client=AsyncMock()
        client.send_code_request.return_value.phone_code_hash="fixture"
        client.sign_in.side_effect=[cloud.errors.SessionPasswordNeededError(None),True]
        with patch.object(cloud,"prompt",side_effect=["12345","fixture-password"]) as ask:
            await cloud.login(client,"+1 202 555 0100")
        self.assertEqual([c.args[0] for c in ask.await_args_list],["code","password"])
        client.sign_in.assert_awaited_with(password="fixture-password")

    async def test_create_archive_and_reuse(self):
        client=AsyncMock()
        client.iter_dialogs=Mock(return_value=Mock(__aiter__=Mock(return_value=self.empty())))
        client.iter_messages=Mock(side_effect=lambda *a,**kw:self.empty())
        group=Mock(creator=True,megagroup=True,username=None)
        full=Mock(full_chat=Mock(about=cloud.MARK,participants_count=1,linked_chat_id=None))
        client.side_effect=[Mock(chats=[group]),full,full]
        self.assertIs(await cloud.find_group(client),group)
        self.assertTrue(client.await_args_list[0].args[0].megagroup)
        doc=dict(lists=[],liked=[dict(source="yt",id="A")],
                 replacements={"yt:A":dict(source="sc",id="123",artist="Singer",title="Song")},
                 recordings={"sc:123":"yt:other"})
        await cloud.sync(client,group,doc)
        client.edit_folder.assert_awaited_with(group,1)
        media=client.send_file.await_args.args[1]
        self.assertEqual(cloud.json.loads(media.getvalue()),doc)
        msg=Mock(raw_text=cloud.MARK,out=True,id=1)
        msg.file.name=media.name
        msg.file.size=len(media.getvalue())
        async def history(*a,**kw):
            yield msg
        client.iter_messages=history
        client.download_media.return_value=media.getvalue()
        with tempfile.TemporaryDirectory() as tmp,patch.object(cloud,"BASE",Path(tmp)/"base"):
            self.assertEqual(await cloud.sync(client,group,dict(liked=[],lists=[])),doc)
        client.send_file.assert_awaited_once()

    async def empty(self):
        for value in []:
            yield value

    async def test_stop_if_members_added(self):
        client=AsyncMock()
        client.return_value.full_chat=Mock(about=cloud.MARK,participants_count=2,linked_chat_id=None)
        with self.assertRaisesRegex(ValueError,"private"):
            await cloud.check_group(client,Mock(creator=True,megagroup=True,username=None))


if __name__=="__main__":
    unittest.main()
