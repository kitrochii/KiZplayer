import os
import tempfile
import unittest
import zipfile
from pathlib import Path

import update


class UpdateTests(unittest.TestCase):
    def test_only_newer_official_assets(self):
        tag = "v1.5.10"
        name = "KiZplayer-1.5.10-windows-x64.zip"
        asset = dict(
            name=name,
            size=1024,
            digest="sha256:" + "a" * 64,
            browser_download_url=f"https://github.com/kitrochii/KiZplayer/releases/download/{tag}/{name}",
        )
        release = dict(tag_name=tag, draft=False, prerelease=False, assets=[asset])
        self.assertEqual(update.release_asset(release, "1.5.9a", True)[0], tag)
        self.assertIsNone(update.release_asset(release, "1.5.10", True))
        self.assertIsNone(update.release_asset(dict(release, prerelease=True), "1.5.9", True))
        with self.assertRaises(ValueError):
            update.release_asset(
                dict(release, assets=[dict(asset, browser_download_url="https://example.com")]),
                "1.0.0",
                True,
            )
        with self.assertRaises(ValueError):
            update.release_asset(dict(release, assets=[dict(asset, digest=None)]), "1.0.0", True)

    def test_corrupt_or_escaping_archive(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "archive.zip"
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("KiZplayer/../unrelated", "bad")
            with self.assertRaises(ValueError):
                update.verify(path, "0" * 64)
            with self.assertRaises(ValueError):
                update.extract(path, Path(folder))
            self.assertFalse((Path(folder) / "unrelated").exists())

    def test_rollback_after_partial_install(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            staged = root / "staged"
            staged.mkdir()
            (root / "live.py").write_text("old")
            (staged / "live.py").write_text("new")
            (root / "KiZplayer.exe").write_text("old")
            with self.assertRaises(OSError):
                update.swap(root, staged, root / "backup")
            self.assertEqual((root / "live.py").read_text(), "old")
            self.assertEqual((root / "KiZplayer.exe").read_text(), "old")

    def test_appimage_replacement(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / "KiZplayer.AppImage"
            staged = Path(folder) / "staged"
            target.write_bytes(b"old")
            staged.write_bytes(b"not an AppImage")
            with self.assertRaises(ValueError):
                update.install_image(target, staged)
            self.assertEqual(target.read_bytes(), b"old")
            image = b"\x7fELF\x02" + bytes(3) + b"AI\x02" + bytes(7) + b"\x3e\x00"
            staged.write_bytes(image)
            update.install_image(target, staged)
            self.assertEqual(target.read_bytes(), image)
            self.assertTrue(os.name == "nt" or os.access(target, os.X_OK))
