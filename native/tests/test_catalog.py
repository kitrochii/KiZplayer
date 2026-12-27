import sys
import threading
from unittest.mock import patch

import sources
import youtube
from sources import matching, providers
from . import AdapterTests


class CatalogTests(AdapterTests):
    def test_selected_catalog_stops_on_a_hit_and_only_retries_on_request(self):
        for action, source in [("search", "yt"), ("sc-search", "sc"), ("bandcamp", "bc")]:
            with (
                self.subTest(source=source),
                patch.object(youtube, "configure_proxy"),
                patch.object(sys, "argv", ["youtube.py", action, "example", "--fallback"]),
                patch.object(matching, "lookup", return_value=[{"id": "one"}]) as primary,
                patch.object(matching, "search", return_value=[{"id": "two"}]) as other,
            ):
                self.assertEqual(youtube.run(), [{"id": "one"}])
                primary.assert_called_once_with(source, "example", interactive=True)
                other.assert_not_called()
                primary.return_value = []
                self.assertEqual(youtube.run(), [{"id": "two"}])
                other.assert_called_once_with("example", youtube.emit_partial, exclude=source)
                sys.argv.pop()
                self.assertEqual(youtube.run(), [])
                other.assert_called_once()

    def test_search_reports_original_error_if_alternatives_fail(self):
        error = TimeoutError("first request")
        hit = dict(source="yt", id="song", artist="Singer", title="Song")
        with (
            patch.object(matching, "lookup", side_effect=error),
            patch.object(matching, "search", side_effect=[[hit], [], ValueError("other")]),
        ):
            self.assertEqual(matching.search_preferred("sc", "Singer Song", None), [hit])
            for _ in range(2):
                with self.assertRaises(TimeoutError) as failure:
                    matching.search_preferred("sc", "Singer Song", None)
                self.assertIs(failure.exception, error)

    def test_sc_hyphenated_title_and_artist_alias(self):
        row = ("плм", "кхм-кхм", 123, None)
        for who, title in [
            ("ПОЛМАТЕРИ", "кхм-кхм"),
            ("Арабка", "Кхм-кхм- ПОЛМАТЕРИ"),
            ("uploader", "ПОЛМАТЕРИ — Кхм-кхм"),
        ]:
            self.assertGreater(
                matching.match_import(row, dict(artist=who, title=title, duration=122)), 0.95
            )
        for who, title in [("другой", "кхм-кхм"), ("плм", "кхм-кхм (slowed)")]:
            self.assertFalse(matching.match_import(row, dict(artist=who, title=title, duration=122)))

    def test_search_partial_stays_first_and_failed_catalog_not_repeated(self):
        released = threading.Event()
        hit = dict(source="yt", id="id", artist="Singer", title="Song")

        def lookup(source, query, *, interactive):
            self.assertTrue(interactive)
            if source == "yt":
                return [hit, hit, dict(hit, id="duplicate-release")]
            self.assertTrue(released.wait(2))
            return [dict(hit, source="sc"), dict(hit, id="live", title="Song (live)")]

        partial = []
        with patch.object(matching, "lookup", side_effect=lookup) as search:
            rows = sources.search("Singer Song", lambda r: (partial.extend(r), released.set()), "bc")
            self.assertEqual({x.args[0] for x in search.call_args_list}, {"yt", "sc"})
            self.assertEqual(partial, [hit])
            self.assertEqual(rows[0], hit)
            self.assertEqual(len(rows), 3)

    def test_soundcloud_link_is_not_a_keyword_search(self):
        url = "https://soundcloud.com/artist/song?si=test"
        with patch.object(matching, "lookup", return_value=[]) as search:
            sources.search(url)
            search.assert_called_once_with("sc", url)

    def test_large_search_is_only_for_interactive_queries(self):
        rows = [dict(source="sc", id=str(i), artist="тёмный принц", title=str(i)) for i in range(200)]
        with (
            patch.object(providers, "soundcloud", return_value=rows) as sc,
            patch.object(providers, "yt_search", return_value=[rows[0]]),
            patch.object(providers, "bandcamp", return_value=[]),
        ):
            self.assertEqual(len(sources.search("тёмный принц")), 200)
            sc.assert_called_once_with("sc-search", "тёмный принц", 200)
            sources.lookup("sc", "song")
            sc.assert_called_with("sc-search", "song", 22)

    def test_wrong_versions_and_ambiguous_uploads(self):
        row = ("Radiohead", "Creep", 238, None)
        for title in (
            "Creep - Radiohead (Drum & Bass Cover)",
            "Creep - Radiohead Remix",
            "Creep (feat. Someone) [live]",
            "Creep - Radioheadd",
        ):
            self.assertFalse(
                matching.match_import(row, dict(artist="uploader", title=title, duration=238))
            )
        self.assertTrue(
            matching.match_import(row, dict(artist="uploader", title="Radiohead — Creep", duration=236))
        )

    def test_audius_skips_gated_and_tagged_covers(self):
        hit = dict(id="full", title="Song", user={"name": "Artist"}, duration=133, is_streamable=True)
        with patch.object(providers.requests, "get") as get:
            get.return_value.json.return_value = {
                "data": [
                    dict(hit, is_stream_gated=True),
                    dict(hit, tags="house,cover"),
                    dict(hit, is_streamable=False),
                    hit,
                ]
            }
            self.assertEqual([x["id"] for x in providers.audius_matches("Artist Song")], ["full"])

    def test_broken_music_search_uses_public_video_results(self):
        song = dict(id="id", title="Song", artist="A")
        with (
            patch.object(providers, "yt_search", side_effect=ValueError("response")),
            patch.object(providers, "youtube_uploads", return_value=[song, dict(song, artist="other")]),
        ):
            self.assertEqual(sources.lookup("yt", "A Song"), [song])

    def test_probe_uses_a_temporary_cache_and_restores_it(self):
        import music_cache

        def fake_fetch(track, quality):
            self.assertNotEqual(music_cache.CACHE, self.cache)
            self.assertTrue(music_cache.CACHE.is_dir())

        with (
            patch.object(providers, "soundcloud", return_value=[{}]),
            patch.object(providers, "lookup", return_value=[{}]),
            patch.object(providers, "fetch", side_effect=fake_fetch),
            patch.object(providers.subprocess, "run"),
        ):
            report = providers.probe()
        self.assertEqual(music_cache.CACHE, self.cache)
        for name in providers.NAMES.values():
            self.assertEqual(report[f"audio:{name}"], "OK")
