import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import update


ROOT = Path(__file__).resolve().parents[2]
copy_adapters = runpy.run_path(str(ROOT / "packaging" / "portable.py"))["copy_adapters"]


class DistributionTests(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.player = self.work / "player"
        (self.player / "native").mkdir(parents=True)
        self.legacy = self.player / "native/sources.py"
        self.legacy.write_text("raise RuntimeError('old adapter')", encoding="utf-8")

    def check_package(self):
        self.assertFalse(self.legacy.exists())
        source = ROOT / "native/sources"
        installed = self.player / "native/sources"
        for file in source.glob("*.py"):
            self.assertEqual((installed / file.name).read_bytes(), file.read_bytes())
        subprocess.run(
            [
                sys.executable,
                "-B",
                "-c",
                "import runpy, sys; from pathlib import Path; "
                "runpy.run_path('youtube.py'); import sources, playlists; "
                "assert 'youtube' not in sys.modules; "
                "assert Path(sources.__file__).resolve() == Path('sources/__init__.py').resolve(); "
                "from sources import bandcamp, lookup, probe, reason, resolve, search",
            ],
            cwd=self.player / "native",
            check=True,
            timeout=30,
        )

    def test_reuse_replaces_legacy_module(self):
        copy_adapters(self.player)
        copy_adapters(self.player)
        self.check_package()

    def test_update_replaces_legacy_module(self):
        staged = self.work / "staged"
        copy_adapters(staged)
        (staged / "KiZplayer.exe").touch()
        update.swap(self.player, staged, self.work / "backup")
        self.check_package()
