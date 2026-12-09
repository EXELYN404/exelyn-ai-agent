"""Login shells in the image keep EXELYN' own dirs on PATH.

Debian's ``/etc/profile`` resets PATH for every login shell, so without
``/etc/profile.d/exelyn.sh`` a ``bash -l`` (``docker exec <c> bash -l``, ssh, the
terminal tool's background ``bash -lic``) lost ``/opt/exelyn/bin`` and bare
``exelyn`` exited 127 (#56634).
"""
from __future__ import annotations

import subprocess


def test_login_shell_resolves_exelyn_to_the_image_shim(built_image: str) -> None:
    r = subprocess.run(
        ["docker", "run", "--rm", "-u", "exelyn", "--entrypoint", "bash", built_image,
         "-lc", 'echo "exelyn=$(command -v exelyn)"; echo "path=$PATH"'],
        capture_output=True, text=True, timeout=60, check=False,
    )
    assert r.returncode == 0, r.stderr
    lines = dict(line.split("=", 1) for line in r.stdout.splitlines() if "=" in line)
    assert lines["exelyn"] == "/opt/exelyn/bin/exelyn"
    entries = lines["path"].split(":")
    assert entries.index("/opt/exelyn/bin") < entries.index("/opt/exelyn/.venv/bin")
    assert entries.count("/opt/exelyn/bin") == 1
