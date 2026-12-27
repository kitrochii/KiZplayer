import io
import json
import os
import time
from unittest.mock import MagicMock, Mock, patch

import requests
import sources
import youtube
from sources import artwork, soundcloud
from . import AdapterTests


class SoundCloudTests(AdapterTests):
    def test_cover_recovers_by_id_and_tries_smaller_art(self):
        url = "https://i1.sndcdn.com/artworks-test-t500x500.jpg"
        meta = Mock()
        meta.json.return_value = {"thumbnail_url": url}
        missing, ok = MagicMock(), MagicMock()
        missing.__enter__.return_value.status_code = 404
        reply = ok.__enter__.return_value
        reply.status_code = 200
        reply.headers = {"Content-Type": "image/jpeg"}
        reply.raw.read.return_value = b"image"
        with patch.object(requests, "Session") as session:
            get = session.return_value.__enter__.return_value.get
            get.side_effect = [meta, missing, ok]
            self.assertEqual(artwork.sc_cover("123", "https://i1.sndcdn.com.evil/test"), b"image")
            self.assertEqual(
                get.call_args_list[0].kwargs["params"]["url"], "https://api.soundcloud.com/tracks/123"
            )
            self.assertEqual(get.call_args.args[0], url.replace("t500x500", "large"))

    def test_cover_packet_separates_metadata_from_image_bytes(self):
        url = "https://i1.sndcdn.com/art.jpg"

        def cover(*args, resolved):
            resolved.append(url)
            return b"\xff\n\0"

        output = io.BytesIO()
        with (
            patch.object(youtube, "configure_proxy"),
            patch.object(artwork, "sc_cover", cover),
            patch.object(youtube.sys, "argv", ["youtube.py", "sc-cover", "42", url]),
            patch.object(youtube.sys, "stdout", Mock(buffer=output)),
            self.assertRaises(SystemExit),
        ):
            youtube.run()
        header, data = output.getvalue().split(b"\n", 1)
        self.assertEqual(json.loads(header), {"url": url, "size": 3})
        self.assertEqual(data, b"\xff\n\0")

    def test_sc_page_art_matches_original_id(self):
        url = "https://i1.sndcdn.com/artworks-current-large.jpg"
        records = [dict(hydratable="sound", data=dict(id=42, artwork_url=url))]
        html = "<script>window.__sc_hydration = " + json.dumps(records) + ";</script>"
        self.assertIsNone(artwork.page_artwork(html, "43"))
        page, pic = MagicMock(), MagicMock()
        page.__enter__.return_value.status_code = 200
        page.__enter__.return_value.raw.read.return_value = html.encode()
        response = pic.__enter__.return_value
        response.status_code = 200
        response.headers = {"Content-Type": "image/jpeg"}
        response.raw.read.return_value = b"image"
        with patch.object(requests, "Session") as session:
            get = session.return_value.__enter__.return_value.get
            get.side_effect = [page, pic]
            self.assertEqual(artwork.sc_cover("42", "", "https://soundcloud.com/u/track?si=x"), b"image")
            self.assertEqual(get.call_args_list[0].args[0], "https://soundcloud.com/u/track")
            self.assertEqual(get.call_args.args[0], url.replace("large", "t500x500"))

    def test_sc_tun_retry_cache_and_diagnostics(self):
        rows = [dict(id="123", artist="Singer", title="Song", source="sc")]
        with patch.object(soundcloud, "_request", side_effect=[TimeoutError(), rows]) as run:
            self.assertEqual(soundcloud.request("sc-search", "song"), rows)
            self.assertTrue(run.call_args.kwargs["ipv4"])
            self.assertEqual(soundcloud.request("sc-search", "song"), rows)
            self.assertEqual(run.call_count, 2)
        path = next((self.data / "sc-search").glob("*.json"))
        os.utime(path, (time.time() - 3600,) * 2)
        with patch.object(soundcloud, "_request", side_effect=TimeoutError()):
            self.assertEqual(soundcloud.request("sc-search", "song"), rows)
            with self.assertRaises(TimeoutError):
                soundcloud.request("sc-search", "song", diagnostic={})
            with self.assertRaises(TimeoutError):
                soundcloud.request("sc-search", "other")
        with patch.object(soundcloud, "_request", side_effect=Exception("certificate has expired")):
            with self.assertRaisesRegex(Exception, "expired"):
                soundcloud.request("sc-search", "song")

    def test_tls_diagnostics(self):
        for error, code in [
            ("ProxyError [SSL: WRONG_VERSION_NUMBER]", "tls-protocol"),
            ("[SSL: UNEXPECTED_EOF_WHILE_READING]", "tls-reset"),
            ("SSLCertVerificationError: CN-имя сертификата не совпадает", "tls-host"),
            ("SSLCertVerificationError: истек срок действия сертификата", "tls-date"),
        ]:
            self.assertEqual(sources.reason(Exception(error)), code)

    def test_sc_trust_retry_and_terminal_certificate_errors(self):
        prefix = "[SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed: "
        with patch.object(
            soundcloud,
            "_request",
            side_effect=[Exception(prefix + "unable to get local issuer certificate"), ["ok"]],
        ) as run:
            self.assertEqual(soundcloud.request("sc-search", "song", diagnostic={}), ["ok"])
            self.assertEqual([x.kwargs["compat"] for x in run.call_args_list], [(), ("no-certifi",)])
        for text, code in [
            ("hostname mismatch", "tls-host"),
            ("certificate has expired", "tls-date"),
            ("certificate is not yet valid", "tls-date"),
        ]:
            error = Exception(prefix + text)
            self.assertEqual(sources.reason(error), code)
            with patch.object(soundcloud, "_request", side_effect=error) as run:
                with self.assertRaises(Exception):
                    soundcloud.request("sc-audio", "123")
                self.assertEqual(run.call_count, 1)
