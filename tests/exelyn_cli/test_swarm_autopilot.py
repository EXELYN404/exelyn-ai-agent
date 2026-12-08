"""Tests for the auto-routed CLI swarm turn."""

from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace

from exelyn_cli.swarm_autopilot import run_swarm_turn
from exelyn_cli.swarm_router import classify_task


class _Agent:
    def __init__(self, cwd: Path) -> None:
        self.cwd = str(cwd)
        self.model = ""
        self.provider = None
        self.base_url = None
        self.api_key = None


def test_auto_swarm_turn_writes_report_and_history(tmp_path, monkeypatch, capsys):
    monkeypatch.setattr(
        "exelyn_cli.swarm_autopilot._swarm_config",
        lambda: {"step_delay": 0, "max_parallel": 2},
    )
    cli = SimpleNamespace(agent=_Agent(tmp_path), conversation_history=[{"role": "user", "content": "build it"}])
    task = "build a full REST API with frontend, backend, tests, and docs"

    result = run_swarm_turn(cli, task, classify_task(task))

    assert result["completed"] is True
    report = Path(result["swarm_report"])
    assert report.is_file()
    assert (tmp_path / ".exelyn" / "swarm").is_dir()
    assert cli.conversation_history[-1]["role"] == "assistant"
    assert result["messages"][0]["role"] == "user"
    assert result["messages"][-1]["role"] == "assistant"
    assert "Swarm completed" in cli.conversation_history[-1]["content"]
    out = capsys.readouterr().out
    assert "Multi-agent detected" in out
    assert "Exelyn Tuxedo Cat" in out
