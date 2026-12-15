import os
import tempfile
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
             patch.object(drive,"vault",return_value={"client":{},"refresh":"mock"}), \
             patch.object(drive,"token",return_value={"access_token":"mock"}), \
             patch.object(drive.requests,"Session") as session:
            drive.BASE.write_text(drive.json.dumps(doc([a,b])))
            listing = Mock()
            listing.json.return_value={"files":[{"id":"test"}]}
            remote = Mock(headers={"ETag":"version"})
            remote.json.return_value=doc([b,d])
            session.return_value.get.side_effect=[listing,remote]
            result=drive.sync(doc([a,c]))
            self.assertEqual(result,doc([d,c]))
            request=session.return_value.patch.call_args.kwargs
            self.assertEqual(request["headers"],{"If-Match":"version"})
            self.assertEqual(request["json"],result)

    def test_no_local_files(self):
        with self.assertRaises(ValueError):
            drive.validate(dict(liked=[dict(source="file",id="/my/private/audio.wav")],lists=[]))


if __name__ == "__main__":
    unittest.main()
