"""``exelyn swarm`` — parallel multi-agent cat board."""

from __future__ import annotations

import json
import queue
import sys
import threading
from pathlib import Path
from typing import Any


def build_swarm_parser(subparsers) -> None:
    parser = subparsers.add_parser(
        "swarm",
        help="Run a task across a parallel team of specialist cat agents",
        description=(
            "Split a mission across five specialist agents (Architect, Frontend, Backend, "
            "Researcher, QA) in parallel, with a live cat board in the terminal and a "
            "machine-readable event stream with --json."
        ),
    )
    parser.add_argument("task", nargs="+", help="Mission to decompose and run")
    parser.add_argument("--simulate", action="store_true", help="Run the deterministic demo instead of calling models")
    parser.add_argument("--json", action="store_true", help="Print one JSON event per line")
    parser.add_argument("--plain", "--no-tui", dest="plain", action="store_true", help="Disable the rich live board")
    parser.add_argument("--max-parallel", type=int, default=4, help="Maximum cats working at once (default 4)")
    parser.add_argument("--workspace", default=".", help="Workspace root for the swarm (default: current directory)")
    parser.set_defaults(func=cmd_swarm)


def cmd_swarm(args) -> int:
    from agent.swarm import SwarmOrchestrator
    from agent.swarm_events import get_swarm_bus
    from exelyn_cli.swarm_tui import run_live, run_plain

    task = " ".join(getattr(args, "task", []) or []).strip()
    if not task:
        print("A swarm mission is required.", file=sys.stderr)
        return 2
    workspace = Path(getattr(args, "workspace", ".") or ".").expanduser().resolve()
    bus = get_swarm_bus()
    bus.clear()
    orchestrator = SwarmOrchestrator(
        workspace,
        bus=bus,
        max_parallel=max(1, int(getattr(args, "max_parallel", 4) or 4)),
        step_delay=0.05 if getattr(args, "simulate", False) else 0.12,
    )
    simulate = bool(getattr(args, "simulate", False))
    if getattr(args, "json", False):
        result = run_json(orchestrator, task, simulate=simulate)
    elif getattr(args, "plain", False) or not sys.stdout.isatty():
        result = run_plain(orchestrator, task, simulate=simulate)
    else:
        result = run_live(orchestrator, task, simulate=simulate)
    return 0 if result.get("status") == "done" else 1


def run_json(orchestrator, task: str, *, simulate: bool = False) -> dict[str, Any]:
    """Run while printing every bus event as a JSON line."""
    bus = orchestrator.bus
    subscriber, history = bus.subscribe(replay=True)
    result: dict[str, Any] = {}
    done = threading.Event()

    def _worker() -> None:
        import asyncio

        try:
            result.update(asyncio.run(orchestrator.run(task, simulate=simulate)) or {})
        except Exception as exc:
            bus.publish({"type": "run.error", "message": f"{type(exc).__name__}: {exc}"})
        finally:
            done.set()

    threading.Thread(target=_worker, name="exelyn-swarm-json", daemon=True).start()
    try:
        while not done.is_set() or not subscriber.empty():
            try:
                event = subscriber.get(timeout=0.25)
            except queue.Empty:
                continue
            print(json.dumps(event, ensure_ascii=False), flush=True)
    finally:
        bus.unsubscribe(subscriber)
    return result
