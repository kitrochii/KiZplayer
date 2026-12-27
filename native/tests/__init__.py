import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import youtube  # Адаптер настраивает пути к корню приложения и media_lib.
import music_cache


class AdapterTests(unittest.TestCase):
    def setUp(self):
        self.data = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.cache = self.data / "Music"
        self.cache.mkdir()
        self.enterContext(patch.dict(os.environ, KIZ_DATA=str(self.data), KIZ_HTTP_PORT="direct"))
        self.enterContext(patch.multiple(music_cache, DATA=self.data, CACHE=self.cache))
