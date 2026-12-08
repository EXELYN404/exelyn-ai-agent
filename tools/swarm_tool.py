"""The ``delegate_swarm`` model tool: run a parallel specialist cat team."""

from __future__ import annotations

import asyncio
import json
from typing import Any

from tools.registry import registry, tool_error


def check_swarm_requirements() -> bool:
    """Swarm has no external requirements; unconfigured installs run the simulation."""
    return True


DELEGATE_SWARM_SCHEMA: dict[str, Any] = {
    "name": "delegate_swarm",
    "description": (
        "Split a complex mission across five specialist agents that work in parallel: "
        "Architect, Frontend, Backend, Researcher, and QA. A lead agent merges their "
        "results into a report. Use this for independent workstreams that benefit from "
        "separate contexts; use delegate_task for a single focused subtask."
    ),
    "parameters": {
        "type": "object",
        "properties": {
            "task": {"type": "string", "description": "The mission to decompose and run."},
            "roles": {
                "type": "array",
                "items": {"type": "string", "enum": ["architect", "frontend", "backend", "researcher", "qa"]},
                "description": "Optional subset of specialist roles. Omit to run all five.",
            },
            "simulate": {
                "type": "boolean",
                "description": "Run the deterministic demo instead of calling models. Defaults to false.",
            },
            "max_parallel": {
                "type": "integer",
                "description": "Maximum cats working at once (1-5). Defaults to 4.",
            },
        },
        "required": ["task"],
    },
}


def _delegate_swarm(args: dict[str, Any], **kwargs: Any) -> str:
    from agent.swarm import ROLE_BY_ID, WORKER_ROLES, SwarmOrchestrator, is_swarm_child
    from agent.swarm_events import SwarmEventBus

    if is_swarm_child():
        return tool_error("delegate_swarm cannot be called from inside a swarm worker.")
    task = str(args.get("task") or "").strip()
    if not task:
        return tool_error("delegate_swarm requires a task.")
    requested = args.get("roles") or [role.id for role in WORKER_ROLES]
    if not isinstance(requested, list):
        return tool_error("roles must be an array of specialist ids.")
    unknown = [role for role in requested if role not in ROLE_BY_ID or role == "lead"]
    if unknown:
        return tool_error(f"Unknown swarm role(s): {', '.join(map(str, unknown))}")
    try:
        max_parallel = max(1, min(5, int(args.get("max_parallel") or 4)))
    except (TypeError, ValueError):
        max_parallel = 4
    parent = kwargs.get("parent_agent")
    workspace = getattr(parent, "cwd", None) or "."
    bus = SwarmEventBus()
    orchestrator = SwarmOrchestrator(workspace, bus=bus, max_parallel=max_parallel)
    try:
        result = asyncio.run(orchestrator.run(task, simulate=bool(args.get("simulate"))))
    except Exception as exc:
        return tool_error(f"Swarm failed: {type(exc).__name__}: {exc}")
    return json.dumps({
        "ok": True,
        "run_id": result.get("run_id"),
        "summary": result.get("summary"),
        "report_path": result.get("report_path"),
        "run_dir": result.get("run_dir"),
        "simulated": result.get("simulated"),
        "results": result.get("results") or [],
    }, ensure_ascii=False)


registry.register(
    name="delegate_swarm",
    toolset="delegation",
    schema=DELEGATE_SWARM_SCHEMA,
    handler=_delegate_swarm,
    check_fn=check_swarm_requirements,
    emoji="🐈",
)
