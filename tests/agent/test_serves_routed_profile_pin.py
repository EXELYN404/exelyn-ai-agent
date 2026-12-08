"""A host that mirrors the served profile into EXELYN_HOME must not flip launch-home identity.

Exelyn WebUI serves several profiles from one process and, for legacy readers, mirrors the active
turn's profile into ``os.environ["EXELYN_HOME"]`` while also installing the context-local override.
Every "is this task routed / is this the launch home" decision that compared the override with the
live env var then saw the served home as the launch home: MCP connections were keyed by bare name
(shared across profiles), the launch residue was never stripped from the served profile's child env,
the launch profile's bridged allow-all grant was seeded into the served profile's secret scope, and
the served profile's ``terminal.*`` config was bridged into the shared process env.
``exelyn_constants.pin_process_exelyn_home`` gives such hosts one stable anchor for all of them.
"""
from __future__ import annotations

from pathlib import Path

import pytest

import exelyn_constants
from agent.secret_scope import _is_process_home, serves_routed_profile
from exelyn_cli.env_loader import _process_exelyn_home
from terminal_backends.local import _is_routed_home
from tools.mcp.models import _server_key


def _under(home, fn):
    """Run *fn* with *home* installed as the task's Exelyn-home override."""
    token = exelyn_constants.set_exelyn_home_override(home)
    try:
        return fn()
    finally:
        exelyn_constants.reset_exelyn_home_override(token)


# name -> "does this decision treat *home* as a routed (non-launch) profile?"
ROUTED = {
    "secret_scope.serves_routed_profile": lambda home: _under(home, serves_routed_profile),
    "secret_scope._is_process_home": lambda home: not _is_process_home(home),
    "environments.local._is_routed_home": lambda home: _is_routed_home(home),
    "env_loader._process_exelyn_home": lambda home: _process_exelyn_home().resolve() != Path(home).resolve(),
    "mcp_tool_scope._server_key": lambda home: _under(home, lambda: _server_key("atlassian")) != "atlassian",
}


@pytest.fixture
def homes(tmp_path, monkeypatch):
    launch = tmp_path / "launch"
    served = tmp_path / "profiles" / "served"
    launch.mkdir()
    served.mkdir(parents=True)
    monkeypatch.setenv("EXELYN_HOME", str(launch))
    monkeypatch.setattr(exelyn_constants, "_PINNED_PROCESS_EXELYN_HOME", None)
    return launch, served


@pytest.mark.parametrize("decision", sorted(ROUTED))
def test_pinned_launch_home_survives_a_mirrored_exelyn_home(homes, monkeypatch, decision):
    launch, served = homes
    routed = ROUTED[decision]
    exelyn_constants.pin_process_exelyn_home(launch)
    monkeypatch.setenv("EXELYN_HOME", str(served))  # the host's per-turn mirror

    assert routed(served) is True
    assert routed(launch) is False
    # The served profile's MCP connection is its own, keyed by its home, not a bare shared name.
    assert _under(served, lambda: _server_key("atlassian")) == (exelyn_constants.exelyn_home_key(served), "atlassian")
    # Process-asset readers keep following the env var: only routing decisions use the pin.
    assert exelyn_constants.get_process_exelyn_home() == served
    assert exelyn_constants.get_routing_process_exelyn_home() == launch


@pytest.mark.parametrize("decision", sorted(ROUTED))
def test_unpinned_or_cleared_pin_keeps_exelyn_home_semantics(homes, monkeypatch, decision):
    launch, served = homes
    routed = ROUTED[decision]
    for _ in ("never pinned", "pinned then cleared"):
        monkeypatch.setenv("EXELYN_HOME", str(launch))
        assert routed(served) is True
        assert routed(launch) is False
        monkeypatch.setenv("EXELYN_HOME", str(served))  # mirrored: the env var IS the launch home
        assert routed(served) is False
        exelyn_constants.pin_process_exelyn_home(launch)
        exelyn_constants.pin_process_exelyn_home(None)
