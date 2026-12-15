import os
import tempfile
import threading
from urllib.parse import parse_qs,urlsplit
import unittest
from unittest.mock import Mock, patch
from pathlib import Path

import playlists

os.environ.setdefault("KIZ_DATA", tempfile.gettempdir())
import drive


class ServiceTests(unittest.TestCase):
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

    def test_sync_merges_edits_and_uses_remote_revision(self):
        a,b,c,d = [dict(source="yt",id=n) for n in "abcd"]
        def doc(items):
            return dict(liked=items,lists=[dict(name="Mix",tracks=items)])
        with tempfile.TemporaryDirectory() as tmp, patch.object(drive,"BASE",Path(tmp)/"base"), \
             patch.object(drive,"vault",return_value={"client":{},"refresh":"mock","scope":drive.SCOPE}), \
             patch.object(drive,"token",return_value={"access_token":"mock"}), \
             patch.object(drive.requests,"Session") as session:
            drive.BASE.write_text(drive.json.dumps(doc([a,b])))
            listing = Mock()
            listing.json.return_value={"files":[{"id":"test"}]}
            remote = Mock(headers={"ETag":"version"})
            remote.json.return_value=doc([b,d])
            session.return_value.get.side_effect=[listing,listing,remote]
            result=drive.sync(doc([a,c]))
            self.assertEqual(result,doc([d,c]))
            request=session.return_value.patch.call_args.kwargs
            self.assertEqual(request["headers"],{"If-Match":"version"})
            self.assertEqual(request["json"],result)

    def test_browser_sign_in(self):
        def browser(url):
            query=parse_qs(urlsplit(url).query)
            self.assertEqual(urlsplit(url).hostname,"accounts.google.com")
            self.assertEqual(query["scope"],["https://www.googleapis.com/auth/drive.file"])
            self.assertEqual(query["code_challenge_method"],["S256"])
            threading.Thread(target=drive.requests.get,args=(query["redirect_uri"][0],),
                             kwargs=dict(params=dict(state=query["state"][0],code="fixture"),timeout=4)).start()
            return True
        with tempfile.TemporaryDirectory() as tmp, patch.object(drive,"BASE",Path(tmp)/"base"), \
             patch.object(drive,"desktop_client",return_value={"client_id":"test.apps.googleusercontent.com"}), \
             patch.object(drive.webbrowser,"open",side_effect=browser), \
             patch.object(drive,"token",return_value={"refresh_token":"mock"}) as token, \
             patch.object(drive,"vault") as vault:
            drive.connect()
            self.assertEqual(token.call_args.kwargs["code"],"fixture")
            self.assertEqual(vault.call_args.args[1]["refresh"],"mock")

    def test_first_sync_creates_visible_folder_and_file(self):
        with patch.object(drive,"vault",return_value={"client":{},"refresh":"mock","scope":drive.SCOPE}), \
             patch.object(drive,"token",return_value={"access_token":"mock"}), \
             patch.object(drive.requests,"Session") as session:
            conn=session.return_value
            conn.get.return_value.json.return_value={"files":[]}
            conn.post.return_value.json.return_value={"id":"folder-id"}
            drive.sync(dict(liked=[],lists=[]))
            folder,upload=conn.post.call_args_list
            self.assertEqual(folder.kwargs["json"],{"name":"KiZplayer","mimeType":drive.FOLDER})
            self.assertIn(b'"parents": ["folder-id"]',upload.kwargs["data"])
            self.assertIn(b"playlists.json",upload.kwargs["data"])

    def test_no_local_files(self):
        with self.assertRaises(ValueError):
            drive.validate(dict(liked=[dict(source="file",id="/my/private/audio.wav")],lists=[]))


if __name__ == "__main__":
    unittest.main()
