"""Точки входа адаптера каталогов KiZplayer."""

from .matching import search
from .playback import resolve
from .providers import bandcamp, lookup, probe, reason

__all__ = ["bandcamp", "lookup", "probe", "reason", "resolve", "search"]
