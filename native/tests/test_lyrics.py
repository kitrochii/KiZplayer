import unittest
from unittest.mock import Mock, patch

import live


class LyricsTests(unittest.TestCase):
    def test_soundcloud_credits_in_title(self):
        song = dict(
            trackName="Осколки",
            artistName="pyatno",
            duration=132,
            plainLyrics="plain",
            syncedLyrics="[00:01]timed",
        )

        def search(url, params, **kwargs):
            valid = (params.get("artist_name"), params["track_name"]) == ("pyatno", "осколки")
            return Mock(json=lambda: [song] if valid else [])

        with patch.object(live.requests, "get", side_effect=search):
            for title in ("осколки - pyatno", "pyatno — осколки (official audio)"):
                result = live.lyrics.__wrapped__("", title, "uploader", 133)
                self.assertEqual(result["lrc"], song["syncedLyrics"])
            self.assertEqual(live.lyrics.__wrapped__("", title, "uploader", 150)["text"], "plain")

    def test_lyrics_collaboration_and_manual_selection(self):
        song = dict(trackName="Песня", artistName="Имя", duration=180, syncedLyrics="[00:02]line")
        with patch.object(live, "lyric_rows", return_value=[song, dict(song, artistName="Другой")]):
            self.assertIn("lrc", live.lrclib("Песня (feat. Друг)", "Имя, Друг", 181))
            self.assertEqual(live.lrclib("Песня (live)", "Имя, Друг", 181), {})
            self.assertEqual(live.lrclib("Песня", None, 181), {})
            self.assertEqual(len(live.lyric_search("Песня", "", 181)), 2)

    def test_title_only_requires_unique_artist(self):
        song = dict(trackName="Осколки", artistName="pyatno", duration=132, syncedLyrics="sync")
        rows = [song]
        with patch.object(
            live.requests,
            "get",
            side_effect=lambda url, params, **kw: Mock(
                json=lambda: [] if "artist_name" in params else rows
            ),
        ):
            lookup = lambda duration: live.lyrics.__wrapped__("", "осколки", "uploader", duration)
            self.assertEqual(lookup(132)["lrc"], "sync")
            self.assertEqual(lookup(160), {})
            rows.append(dict(song, artistName="other", duration=240))
            self.assertEqual(lookup(132), {})
            rows[:] = [song] * 20
            self.assertEqual(lookup(132), {})

    def test_auto_lyrics_credits_reversed_and_versions(self):
        song = dict(trackName="Песня", artistName="B & A", duration=180, syncedLyrics="[00:02]line")
        for title in ("Песня (feat. B) [Official Audio]", "Песня - Remastered 2021"):
            self.assertIn("lrc", live.lrclib(title, "A, B", 180, [song]))
        for title in ("Песня (feat. B) (Live)", "Песня - Slowed", "Песня (Remix)"):
            self.assertFalse(live.lrclib(title, "A, B", 180, [song]))
        self.assertIn("lrc", live.lrclib("Песня", "A, B", 0, [song]))
        self.assertFalse(live.lrclib("Песня", "A, B", 194, [song]))
        self.assertIn("lrc", live.lrclib("Песня", "B", 180, [dict(song, trackName="B — Песня")]))

    def test_auto_retry_skips_duplicate_and_uses_verified_music_match(self):
        song = dict(trackName="One", artistName="Artist", duration=180, syncedLyrics="[00:02]line")
        first = live.lrclib("One", "Artist", 180, [song])
        client = Mock()
        item = dict(title="One", artists=[dict(name="Artist")], duration_seconds=180, videoId="correct")
        client.search.return_value = [
            dict(item, title="One (Live)", videoId="live"),
            dict(item, artists=[dict(name="Other")], videoId="other"),
            dict(item, duration_seconds=207, videoId="long"),
            item,
        ]
        client.get_watch_playlist.return_value = {"lyrics": "key"}
        client.get_lyrics.return_value = {
            "hasTimestamps": True,
            "lyrics": [Mock(start_time=2500, text="new")],
        }
        with patch.object(live, "lyric_rows", return_value=[song, song]), patch.object(
            live, "youtube", return_value=client
        ):
            more = live.lyrics.__wrapped__("", "One", "Artist", 180, True, first["fingerprint"])
        client.get_watch_playlist.assert_called_once_with("correct", limit=1)
        self.assertEqual(more["lines"], [[2.5, "new"]])
