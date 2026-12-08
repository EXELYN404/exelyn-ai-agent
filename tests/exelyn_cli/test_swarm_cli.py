"""CLI contract tests for ``exelyn swarm``."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from types import SimpleNamespace

from exelyn_cli.subcommands.swarm import build_swarm_parser, cmd_swarm


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command")
    build_swarm_parser(subparsers)
    return parser


def test_swarm_parser_accepts_multiword_mission():
    args = _parser().parse_args(["swarm", "build", "a", "tiny", "API", "--simulate", "--max-parallel", "3"])
    assert args.command == "swarm"
    assert args.task == ["build", "a", "tiny", "API"]
    assert args.simulate is True
    assert args.max_parallel == 3


def test_cmd_swarm_json_emits_agent_and_run_events(tmp_path: Path, capsys):
    args = SimpleNamespace(
        task=["demo", "REST", "API"],
        simulate=True,
        json=True,
        plain=True,
        max_parallel=2,
        workspace=str(tmp_path),
    )
    rc = cmd_swarm(args)
    assert rc == 0
    lines = [json.loads(line) for line in capsys.readouterr().out.splitlines() if line.strip()]
    types = {line.get("type") for line in lines}
    assert "run.started" in types
    assert "agent" in types
    assert "run.done" in types
    agent = next(line for line in lines if line.get("type") == "agent")
    assert agent["agent_id"] in {"lead", "architect", "frontend", "backend", "researcher", "qa"}
    assert "current_action" in agent and "progress" in agent
    assert (tmp_path / ".exelyn" / "swarm").is_dir()
