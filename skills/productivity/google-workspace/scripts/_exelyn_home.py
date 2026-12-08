"""Resolve EXELYN_HOME for standalone skill scripts.

Skill scripts may run outside the Exelyn process (e.g. system Python,
nix env, CI) where ``exelyn_constants`` is not importable.  This module
provides the same ``get_exelyn_home()`` and ``display_exelyn_home()``
contracts as ``exelyn_constants`` without requiring it on ``sys.path``.

When ``exelyn_constants`` IS available it is used directly so that any
future enhancements (profile resolution, Docker detection, etc.) are
picked up automatically.  The fallback path replicates the core logic
from ``exelyn_constants.py`` using only the stdlib.

All scripts under ``google-workspace/scripts/`` should import from here
instead of duplicating the ``EXELYN_HOME = Path(os.getenv(...))`` pattern.
"""

from __future__ import annotations

import os
from pathlib import Path

try:
    from exelyn_constants import display_exelyn_home
    from exelyn_constants import get_exelyn_home
except (ModuleNotFoundError, ImportError):

    def get_exelyn_home() -> Path:
        """Return the Exelyn home directory (default: ~/.exelyn).

        Mirrors ``exelyn_constants.get_exelyn_home()``."""
        val = os.environ.get("EXELYN_HOME", "").strip()
        return Path(val) if val else Path.home() / ".exelyn"

    def display_exelyn_home() -> str:
        """Return a user-friendly ``~/``-shortened display string.

        Mirrors ``exelyn_constants.display_exelyn_home()``."""
        home = get_exelyn_home()
        try:
            return "~/" + home.relative_to(Path.home()).as_posix()
        except ValueError:
            return str(home)
