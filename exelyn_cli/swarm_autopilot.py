"""Run an auto-routed swarm turn inside the interactive CLI.

The normal chat path calls this module when :mod:`exelyn_cli.swarm_router` decides a
message needs several specialists.  It reuses the same orchestrator, cat sprites and
event bus as ``exelyn swarm``; only the rendering is line-oriented so it can live
inside the prompt_toolkit transcript.
"""

from __future__ import annotations

import os
from pathlib import Path
from typing import Any

from agent.swarm import SwarmOrchestrator, load_role_models
from exelyn_cli.swarm_router import SwarmDecision


def _cprint(text: str = "") -> None:
    try:
        from cli import _cprint as _print

        _print(text)
    except Exception:
        print(text)


def _agent_runtime(agent: Any) -> dict[str, Any]:
    return {
        "model": str(getattr(agent, "model", "") or ""),
        "provider": getattr(agent, "provider", None),
        "base_url": getattr(agent, "base_url", None),
        "api_key": getattr(agent, "api_key", None),
    }


def _swarm_config() -> dict[str, Any]:
    try:
        from exelyn_cli.config import load_config

        cfg = load_config()
        return cfg.get("swarm") if isinstance(cfg.get("swarm"), dict) else {}
    except Exception:
        return {}


def _workspace(cli: Any) -> Path:
    agent = getattr(cli, "agent", None)
    candidate = getattr(agent, "cwd", None) or getattr(cli, "cwd", None) or os.getcwd()
    return Path(str(candidate)).expanduser().resolve()


def _append_assistant_history(cli: Any, text: str) -> list[dict[str, Any]] | None:
    history = getattr(cli, "conversation_history", None)
    if isinstance(history, list):
        history.append({"role": "assistant", "content": text})
        return history
    messages = getattr(getattr(cli, "agent", None), "_session_messages", None)
    if isinstance(messages, list):
        messages.append({"role": "assistant", "content": text})
        return messages
    return None


def run_swarm_turn(cli: Any, task: str, decision: SwarmDecision) -> dict[str, Any]:
    """Execute one auto-routed swarm and return a ``run_conversation``-shaped result."""
    from agent.swarm import AIAgentRunner
    from exelyn_cli.swarm_tui import run_plain

    config = _swarm_config()
    max_parallel = max(1, int(config.get("max_parallel", 4) or 4))
    step_delay = max(0.0, float(config.get("step_delay", 0.12) or 0.0))
    workspace = _workspace(cli)
    runtime = _agent_runtime(getattr(cli, "agent", None))
    role_models = load_role_models()
    runner = AIAgentRunner(runtime, role_models) if runtime.get("model") else None
    orchestrator = SwarmOrchestrator(
        workspace,
        runner=runner,
        max_parallel=max_parallel,
        role_models=role_models,
        step_delay=step_delay,
    )

    _cprint("")
    _cprint(f"  ◆ Multi-agent detected — {decision.reason}")
    _cprint(f"  ◆ Launching specialist cats in {workspace}")

    result = run_plain(orchestrator, task, simulate=False, sprites=True, show_summary=False)
    if not result:
        message = "Swarm did not return a result."
        _cprint(f"  ✗ {message}")
        return {"final_response": message, "messages": [], "api_calls": 0, "completed": False, "failed": True, "error": message}

    summary = str(result.get("summary") or "Swarm completed.")
    report = str(result.get("report_path") or "")
    run_dir = str(result.get("run_dir") or "")
    if result.get("simulated"):
        summary += " (simulation — configure a model for real work)"
    final = summary
    if report:
        final += f"\n\nReport: `{report}`"
    if run_dir:
        final += f"\nRun directory: `{run_dir}`"

    history = _append_assistant_history(cli, final)
    payload: dict[str, Any] = {
        "final_response": final,
        "api_calls": 0,
        "completed": True,
        "swarm_run_id": result.get("run_id", ""),
        "swarm_report": report,
    }
    if history is not None:
        payload["messages"] = history
    return payload
