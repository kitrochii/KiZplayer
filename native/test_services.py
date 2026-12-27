import sys
import unittest
from pathlib import Path


if __name__ == "__main__":
    root = Path(__file__).resolve().parent
    unittest.main(
        module=None,
        argv=[__file__, "discover", "-s", str(root / "tests"), "-t", str(root), *sys.argv[1:]],
    )
