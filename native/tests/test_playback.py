import os
import threading
import time
from unittest.mock import Mock, patch

import music_cache
from sources import playback, providers
from . import AdapterTests


class PlaybackTests(AdapterTests):
    def test_downloader_reports_codes_for_the_interface(self):
        for stderr, code in [
            (b"Sign in to confirm", "login"),
            (b"login_required", "login"),
            (b"HTTP Error 429", "429"),
            (b"unknown", "unavailable"),
        ]:
            with (
                self.subTest(stderr=stderr),
                patch.object(
                    music_cache, "run_downloader", return_value=Mock(returncode=1, stderr=stderr)
                ),
            ):
                with self.assertRaises(music_cache.Unavailable) as error:
                    music_cache.download("A1234567890", "best")
                self.assertEqual(playback.reason(error.exception), code)

    def test_streams_are_checked_before_publishing(self):
        track = dict(id="abc", duration=123)
        with (
            patch.object(providers.requests, "get") as get,
            patch.object(providers, "MAX_AUDIO_BYTES", 4),
            patch.object(music_cache, "store_audio") as publish,
        ):
            response = get.return_value.__enter__.return_value
            for kind, chunks, error in [
                ("text/html", [b"a"], "audio"),
                ("audio/mpeg", [], "empty"),
                ("audio/mpeg", [b"1234", b"5"], "size"),
            ]:
                response.headers = {"Content-Type": kind}
                response.iter_content.return_value = chunks
                with self.assertRaisesRegex(ValueError, error):
                    providers.audius_audio(track, "best")
                publish.assert_not_called()
                self.assertEqual(list(self.cache.iterdir()), [])
            response.iter_content.return_value = [b"12", b"34"]
            publish.side_effect = lambda path, *args: (path.read_bytes(), args)
            self.assertEqual(providers.audius_audio(track, "96"), (b"1234", ("au-abc", "96", 123)))

    def test_cache_age_handles_identical_timestamps_and_expiry_boundaries(self):
        written = 1_800_000_000_123_456_700
        path = Mock()
        path.stat.return_value.st_mtime_ns = written
        for delta, seconds in [(-1, -1), (0, 0), (89_999_999_999, 89), (90_000_000_000, 90)]:
            with patch.object(time, "time_ns", return_value=written + delta):
                self.assertEqual(music_cache.age_seconds(path), seconds)

    def test_candidate_metadata_expires_and_is_scoped_to_route(self):
        rows = [dict(source="yt", id="first", artist="a", title="b", duration=120, url="private")]
        search = Mock(return_value=rows)

        def batches():
            return playback.candidate_batches("yt", "a b", search, "catalog")

        self.assertEqual(next(batches()), rows)
        cached = batches()
        self.assertNotIn("url", next(cached)[0])
        self.assertEqual(search.call_count, 1)
        self.assertEqual(next(cached), rows)
        self.assertEqual(search.call_count, 2)
        path = next(self.cache.glob(".candidates-*.json"))
        os.utime(path, (time.time() - 120,) * 2)
        self.assertEqual(next(batches()), rows)
        os.environ["KIZ_HTTP_PORT"] = "1234"
        self.assertEqual(next(batches()), rows)
        self.assertEqual(search.call_count, 4)

    def test_downloader_retries_keep_route_and_validate_tls(self):
        args = ["python", "-B", "-c", "native trust", "-N", "4", "url"]
        for error, retry in [
            (b"SSL: UNEXPECTED_EOF_WHILE_READING", True),
            (b"WinError 10054", True),
            (b"certificate verify failed", True),
            (b"certificate has expired", False),
            (b"hostname mismatch", False),
            (b"HTTP Error 429", False),
            (b"HTTP Error 403", False),
        ]:
            with (
                self.subTest(error=error),
                patch.object(
                    music_cache.subprocess,
                    "run",
                    side_effect=[Mock(returncode=1, stderr=error), Mock(returncode=0)],
                ) as run,
            ):
                result = music_cache.run_downloader(args.copy(), ".", {"KIZ_HTTP_PORT": "8888"})
                self.assertEqual(result.returncode, 0 if retry else 1)
                self.assertEqual(run.call_count, 1 + retry)
                for call in run.call_args_list:
                    command = call.args[0]
                    self.assertEqual(command[command.index("--proxy") + 1], "http://127.0.0.1:8888")
                    self.assertNotIn("--no-check-certificates", command)
                if retry:
                    self.assertEqual(command[command.index("-N") + 1], "1")
                    self.assertEqual("--force-ipv4" in command, b"certificate" not in error)

    def test_secondary_tls_does_not_mask_primary_denial(self):
        t = dict(source="sc", id="1", artist="Singer", title="Song", duration=180)
        with (
            patch.object(playback, "fetch", side_effect=ValueError("403")),
            patch.object(playback, "lookup", side_effect=ValueError("certificate has expired")),
        ):
            with self.assertRaisesRegex(ValueError, "403"):
                playback.resolve_online(t, "best", True)

    def test_cloud_recording_first_and_fallback_if_gone(self):
        t = dict(
            source="sp", id="original", artist="Singer", title="Song", duration=180, recording="sc:123"
        )
        with (
            patch.object(playback, "lookup", return_value=[dict(t, source="sc", id="456")]),
            patch.object(playback, "youtube_uploads", return_value=[]),
            patch.object(
                playback, "fetch", side_effect=["saved.m4a", ValueError("403"), "other.m4a"]
            ) as fetch,
        ):
            self.assertEqual(playback.resolve(t, "best", True), "saved.m4a")
            self.assertEqual(playback.resolve(t, "best", True), "other.m4a")
            self.assertEqual([x.args[0]["id"] for x in fetch.call_args_list], ["123", "123", "456"])

    def test_denied_upload_uses_different_verified_recording(self):
        original = dict(source="yt", id="first", artist="Singer", title="Song", duration=180)
        choices = [
            original,
            dict(original, id="remix", title="Song (remix)"),
            dict(original, id="other"),
        ]
        with (
            patch.object(playback, "lookup", return_value=[]),
            patch.object(playback, "youtube_uploads", return_value=choices),
            patch.object(playback, "fetch", side_effect=[ValueError("403"), "other.m4a"]) as fetch,
        ):
            self.assertEqual(playback.resolve(original, "best", True), "other.m4a")
            self.assertEqual([x.args[0]["id"] for x in fetch.call_args_list], ["first", "other"])

    def test_manual_choice_precedes_fallback_even_with_youtube_backoff(self):
        track = dict(
            source="yt", id="chosen", recording="yt:chosen", artist="Singer", title="Song", duration=180
        )
        with (
            patch.object(playback, "fetch", return_value="chosen.m4a") as fetch,
            patch.object(playback, "lookup", side_effect=AssertionError),
        ):
            self.assertEqual(playback.resolve_online(track, "best", True), "chosen.m4a")
            fetch.assert_called_once_with(track, "best")

    def test_slow_catalog_does_not_hold_playback(self):
        track = dict(source="sp", artist="Radiohead", title="Creep", duration=238, id="orig")
        waiting, release, finished = threading.Event(), threading.Event(), threading.Event()

        def lookup(source, query):
            if source == "sc":
                raise TimeoutError()
            if source == "bc":
                waiting.set()
                release.wait(5)
                finished.set()
            if source == "au":
                waiting.wait(2)
                return [dict(track, source="au", id="hit")]
            return []

        with (
            patch.object(playback, "lookup", side_effect=lookup),
            patch.object(playback, "youtube_uploads", return_value=[]),
            patch.object(playback, "fetch", return_value="full.mp3"),
        ):
            try:
                self.assertEqual(playback.resolve(track, "best", True), "full.mp3")
                self.assertTrue(waiting.is_set())
                self.assertFalse(finished.is_set())
            finally:
                release.set()
                finished.wait(2)

    def test_short_audio_never_published(self):
        with patch.dict("sys.modules", mutagen=Mock()) as modules:
            audio = self.cache / "track.mp3"
            audio.write_bytes(b"partial")
            modules["mutagen"].File.return_value.info.length = 30
            with self.assertRaises(music_cache.Unavailable):
                music_cache.store_audio(audio, "sc-123", "best", 185)
            self.assertFalse((self.cache / "sc-123.mp3").exists())

    def test_spotify_audio_fallback(self):
        song = dict(source="sp", artist="pyatno", title="Осколки", duration=132, id="orig")
        options = [
            dict(song, source="sc", id="preview", duration=30),
            dict(song, source="sc", id="mix", title="Осколки (remix)"),
            dict(song, source="sc", id="drm"),
            dict(song, source="sc", id="ok", artist="uploader", title="осколки- pyatno"),
        ]
        with (
            patch.object(playback, "lookup", return_value=options),
            patch.object(playback, "youtube_uploads", return_value=[]),
            patch.object(playback, "fetch", side_effect=[ValueError("DRM"), "song.m4a"]) as fetch,
        ):
            self.assertEqual(playback.resolve(song, "best", True), "song.m4a")
            self.assertEqual([c.args[0]["id"] for c in fetch.call_args_list], ["drm", "ok"])

    def test_alternate_video_preserves_music_metadata(self):
        original = dict(
            source="yt", id="original", artist="greyrock", title="фобии", duration=108, image="cover"
        )
        other = dict(original, id="alternate", duration=107)
        choices = [
            dict(other, id="wrong", duration=120),
            dict(other, id="remix", title="фобии remix"),
            other,
        ]
        with (
            patch.object(playback, "youtube_uploads", return_value=choices),
            patch.object(playback, "lookup", return_value=[]),
            patch.object(playback, "fetch", side_effect=[ValueError("not available"), "file"]) as fetch,
        ):
            self.assertEqual(playback.resolve(original, "best", True), "file")
            self.assertEqual(fetch.call_args.args[0]["id"], other["id"])
            self.assertEqual((original["id"], original["image"]), ("original", "cover"))

    def test_audio_fallback(self):
        track = dict(source="sc", id="1", artist="greyrock", title="фобии", duration=107)
        options = [track, dict(track, id="2", title="фобии (remix)"), dict(track, id="3")]
        with (
            patch.object(playback, "lookup", return_value=options) as search,
            patch.object(playback, "youtube_uploads", return_value=[]),
            patch.object(
                playback, "fetch", side_effect=[ValueError("403"), ValueError("403"), "audio"]
            ) as fetch,
        ):
            with self.assertRaises(ValueError):
                playback.resolve(track, "best", False)
            search.assert_not_called()
            self.assertEqual(playback.resolve(track, "best", True), "audio")
            self.assertEqual([call.args[0]["id"] for call in fetch.call_args_list], ["1", "1", "3"])
