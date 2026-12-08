"""Resolve EXELYN_HOME for standalone skill scripts.

Skill scripts may run outside the Exelyn process (system Python, nix env,
CI) where ``exelyn_constants`` is not importable.  This module provides the
same ``get_exelyn_home()`` contract without requiring it on ``sys.path``.

When ``exelyn_constants`` IS available it is used directly so profile
resolution and any future enhancements are picked up automatically.
"""

from __future__ import annotations

import os
from pathlib import Path

try:
    from exelyn_constants import get_exelyn_home
except (ModuleNotFoundError, ImportError):

    def get_exelyn_home() -> Path:
        """Return the Exelyn home directory (default: ``~/.exelyn``)."""
        val = os.environ.get("EXELYN_HOME", "").strip()
        return Path(val) if val else Path.home() / ".exelyn"
