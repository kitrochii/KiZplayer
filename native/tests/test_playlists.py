import json
import os
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

import playlists
from sources import spotify


def spotify_page(**entity):
    data = dict(props=dict(pageProps=dict(state=dict(data=dict(entity=entity)))))
    return '<script id="__NEXT_DATA__">' + json.dumps(data) + "</script>"


class PlaylistTests(unittest.TestCase):
    def test_spotify_only_uses_portable_engine(self):
        calls = Mock()
        with patch.dict(
            os.environ, KIZ_DATA="test", KIZ_SPOTIFY_BROWSER="personal-browser"
        ), patch.object(spotify, "portable_shell", return_value="engine") as engine, patch.object(
            spotify, "browser_playlist", return_value=("list", [])
        ) as read:
            self.assertEqual(spotify.full_playlist("key", calls), ("list", []))
            engine.assert_called_once_with(calls)
            read.assert_called_once_with("key", calls, "engine")

    def test_spotify_track_never_starts_browser(self):
        page = spotify_page(title="Song", artists=[dict(name="A"), dict(name="Б")], duration=159000)
        with patch.object(playlists, "get", return_value=Mock(text=page)), patch.object(
            spotify, "browser_playlist"
        ) as browser:
            track = playlists.spotify_track(
                "https://open.spotify.com/intl-ru/track/" + "a" * 22 + "?si=xyz"
            )
            self.assertEqual((track["artist"], track["duration"]), ("A, Б", 159))
            browser.assert_not_called()

    def test_spotify_browser_uses_bundled_node_and_script(self):
        root = Path(__file__).resolve().parents[2]
        node = root / "tools" / ("node.exe" if os.name == "nt" else "node")
        progress = Mock()
        with patch.object(spotify.subprocess, "Popen") as start:
            start.return_value.__enter__.return_value.stdout = [
                b'{"progress":[1,2]}',
                b'{"name":"list","tracks":[{"title":"Song","artist":"A"},null]}',
            ]
            name, rows = spotify.browser_playlist("key", progress, "engine")
        self.assertEqual(start.call_args.args[0], [node, root / "native/spotify.cjs", "key", "engine"])
        progress.assert_called_once_with(1, 2, "read")
        self.assertEqual((name, rows[0][3]["source"], rows[1][3]), ("list", "sp", None))

    def test_spotify_short_playlist_accepts_url_and_uri_without_browser(self):
        key = "a" * 22
        page = spotify_page(
            name="list", trackList=[dict(title="Song", subtitle="Artist", duration=81000)]
        )
        with patch.object(playlists, "get", return_value=Mock(text=page)) as get, patch.object(
            spotify, "full_playlist"
        ) as browser:
            for link in [
                "spotify:playlist:" + key,
                "https://open.spotify.com/intl-ru/playlist/" + key + "?si=abc",
                "https://play.spotify.com/user/artist/playlist/" + key,
            ]:
                preview = playlists.run(link, Mock())
                get.assert_called_with("https://open.spotify.com/embed/playlist/" + key)
                self.assertEqual(preview["tracks"][0]["duration"], 81)
            browser.assert_not_called()

    def test_spotify_preview_limit_and_order(self):
        key = "a" * 22
        page = spotify_page(name="list", trackList=[dict(title="Song", subtitle="Artist")] * 100)
        rows = [spotify.row(dict(title=str(i % 77), artist="А, Б")) for i in range(1001)]
        rows[500] = playlists.song("", "")
        with patch.object(playlists, "get", return_value=Mock(text=page)), patch.object(
            spotify, "full_playlist", return_value=("list", rows)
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

    def test_bulk_replacements_reuse_matches_but_respect_duration(self):
        short = dict(source="sc", artist="A", title="B", duration=100, id="first")
        tracks = [short, dict(short, id="tie"), dict(short, duration=200, id="long")]
        missing = [[1, "A — B", 100], [3, "A — B", 200], [7, "A — B", 100]]
        selected = {}
        with patch.object(playlists, "soundcloud", return_value=tracks) as search, patch.object(
            playlists, "closest", wraps=playlists.closest
        ) as closest:
            playlists.replace_missing(missing, Mock(), selected.__setitem__)
        self.assertEqual(
            [(i, t["id"]) for i, t in selected.items()], [(1, "first"), (3, "long"), (7, "first")]
        )
        search.assert_called_once_with("sc-search", "A B", 15)
        self.assertEqual(closest.call_count, len(tracks) * 2)

    def test_equal_fallback_scores_keep_youtube_first_without_rescoring(self):
        client = Mock()
        client.search.return_value = [
            dict(videoId="first", artists=[dict(name="A")], title="B", duration_seconds=100),
            dict(videoId="second", artists=[dict(name="A")], title="B", duration_seconds=100),
        ]
        alternative = dict(artist="A", title="B", source="sc", duration=100)
        with patch.object(playlists, "soundcloud", return_value=[alternative]), patch.object(
            playlists, "score", return_value=0.85
        ) as score:
            best = playlists.resolve(playlists.song("A", "B", 100), client)
        self.assertEqual(best["id"], "first")
        self.assertEqual(score.call_count, 3)

    def test_direct_track_precedes_soundcloud_unless_youtube_match_is_strong(self):
        client = Mock()
        client.search.return_value = [dict(videoId="yt", artists=[dict(name="A")], title="B")]
        original = dict(artist="A", title="B", source="sc", duration=100)
        row = playlists.song("A", "B", 100, original)
        with patch.object(playlists, "soundcloud") as search, patch.object(
            playlists, "score", side_effect=[0.919, 0.92]
        ):
            self.assertIs(playlists.resolve(row, client), original)
            self.assertEqual(playlists.resolve(row, client)["source"], "yt")
            search.assert_not_called()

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
