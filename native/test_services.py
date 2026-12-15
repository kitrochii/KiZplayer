import os
import tempfile
import unittest
from unittest.mock import AsyncMock, Mock, patch
from pathlib import Path

import playlists
import live

os.environ.setdefault("KIZ_DATA", tempfile.gettempdir())
import cloud


class ServiceTests(unittest.TestCase):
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

    def test_audio_fallback(self):
        import sources
        track = dict(source="sc",id="1",artist="greyrock",title="фобии",duration=107)
        options = [track,dict(track,id="2",title="фобии (remix)"),dict(track,id="3")]
        with patch.object(sources,"collect",return_value=options) as search, \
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

    def test_local_files_rejected(self):
        with self.assertRaises(ValueError):
            cloud.validate(dict(liked=[dict(source="file",id="/private/song")],lists=[]))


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
        doc=dict(lists=[],liked=[dict(source="yt",id="A")])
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
