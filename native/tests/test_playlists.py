import json
import os
import unittest
from unittest.mock import Mock, patch

import playlists


class PlaylistTests(unittest.TestCase):
    def test_spotify_only_uses_portable_engine(self):
        calls = Mock()
        with patch.dict(os.environ, KIZ_DATA="test", KIZ_SPOTIFY_BROWSER="personal-browser"), patch.object(
            playlists, "portable_shell", return_value="engine"
        ) as engine, patch.object(playlists, "browser_playlist", return_value=("list", [])) as read:
            self.assertEqual(playlists.full_spotify("key", calls), ("list", []))
            engine.assert_called_once_with(calls)
            read.assert_called_once_with("key", calls, "engine")

    def test_spotify_track_never_starts_browser(self):
        entity = dict(title="Song", artists=[dict(name="A"), dict(name="Б")], duration=159000)
        page = (
            '<script id="__NEXT_DATA__">'
            + json.dumps(dict(props=dict(pageProps=dict(state=dict(data=dict(entity=entity))))))
            + "</script>"
        )
        with patch.object(playlists, "get", return_value=Mock(text=page)), patch.object(
            playlists, "browser_playlist"
        ) as browser:
            track = playlists.spotify_track(
                "https://open.spotify.com/intl-ru/track/" + "a" * 22 + "?si=xyz"
            )
            self.assertEqual((track["artist"], track["duration"]), ("A, Б", 159))
            browser.assert_not_called()

    def test_spotify_preview_limit_and_order(self):
        key = "a" * 22
        entity = dict(name="list", trackList=[dict(title="Song", subtitle="Artist")] * 100)
        page = (
            '<script id="__NEXT_DATA__">'
            + json.dumps(dict(props=dict(pageProps=dict(state=dict(data=dict(entity=entity))))))
            + "</script>"
        )
        rows = [playlists.spotify_row(dict(title=str(i % 77), artist="А, Б")) for i in range(1001)]
        rows[500] = playlists.song("", "")
        with patch.object(playlists, "get", return_value=Mock(text=page)), patch.object(
            playlists, "full_spotify", return_value=("list", rows)
        ) as browser, patch.object(playlists, "youtube") as client:
            result = playlists.run("spotify:playlist:" + key, print)
            browser.assert_called_once_with(key, print)
            client.assert_not_called()
        self.assertEqual(result["missing"], [[500, "—", 0]])
        self.assertEqual(
            [t["title"] for t in result["tracks"]], [str(i % 77) for i in range(1001) if i != 500]
        )

    def test_bulk_replacements_keep_positions_and_continue_after_errors(self):
        song = dict(source="sc", artist="uploader", title="pyatno — Осколки", duration=132)
        other = dict(song, title="other song")
        missing = [[1, "bad — song", 120], [3, "pyatno — Осколки", 132], [6, "pyatno — Осколки", 132]]
        selected = {}
        progress = Mock()
        with patch.object(playlists, "soundcloud", side_effect=[TimeoutError(), [other, song]]) as sc:
            playlists.replace_missing(missing, progress, selected.__setitem__)
            self.assertEqual(selected, {3: song, 6: song})
            self.assertEqual(sc.call_count, 2)
            progress.assert_called_with(3, 3)

    def test_vk_public_audio(self):
        html = '<div data-audio="[1,2,3,&quot;Song&quot;,&quot;Artist&quot;,145]"></div>'
        self.assertEqual(playlists.vk(html)[1][0][:3], ("Artist", "Song", 145))

    def test_mismatch_falls_back(self):
        client = Mock()
        row = playlists.song("greyrock", "фобии", 107)
        client.search.return_value = [
            dict(
                videoId="wrong",
                artists=[dict(name="greyrock")],
                title="фобии (remix)",
                duration_seconds=107,
            )
        ]
        sc = dict(artist="greyrock", title="фобии", source="sc", duration=105)
        with patch.object(playlists, "soundcloud", return_value=[sc]) as search:
            self.assertEqual(playlists.resolve(row, client), sc)
            client.search.return_value[0]["title"] = "Фобии"
            self.assertEqual(playlists.resolve(row, client)["source"], "yt")
            self.assertEqual(search.call_count, 1)
