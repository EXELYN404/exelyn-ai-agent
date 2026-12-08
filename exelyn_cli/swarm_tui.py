"""Rich live board for ``exelyn swarm``.

The layout is intentionally close to OpenCode: a thin status bar, rounded
hairline cards, muted metadata, and one bright accent per role.  Cat sprites
come from :mod:`exelyn_cli.cat_sprites`; this module only decides placement,
color, and the live update loop.
"""

from __future__ import annotations

import asyncio
import queue
import threading
import time
from dataclasses import dataclass, field
from typing import Any

from exelyn_cli.cat_sprites import (
    accessory_for,
    breed_name,
    breed_personality,
    breed_short,
    breed_role,
    render_sprite,
    status_color,
    status_label,
)

_ACTIVE = {"thinking", "coding", "running_tool", "waiting"}


@dataclass
class BoardState:
    task: str = ""
    run_id: str = ""
    started: float = field(default_factory=time.monotonic)
    total: int = 0
    completed: int = 0
    progress: int = 0
    agents: dict[str, dict[str, Any]] = field(default_factory=dict)
    order: list[str] = field(default_factory=list)
    summary: str = ""
    error: str = ""
    simulated: bool = False
    done: bool = False


def _truncate(text: str, width: int) -> str:
    text = str(text or "").replace("\n", " ")
    if width <= 1:
        return ""
    return text if len(text) <= width else text[: max(0, width - 1)] + "…"


def _elapsed(state: BoardState) -> float:
    return max((float(agent.get("elapsed_sec") or 0) for agent in state.agents.values()), default=0.0)


def _apply(state: BoardState, event: dict[str, Any]) -> None:
    kind = event.get("type")
    if kind == "run.started":
        state.task = str(event.get("task") or "")
        state.run_id = str(event.get("run_id") or "")
        state.total = int(event.get("total_agents") or 0)
        state.started = time.monotonic()
        state.simulated = bool(event.get("simulated"))
        state.done = False
        state.error = ""
        state.agents.clear()
        state.order.clear()
    elif kind == "agent":
        agent_id = str(event.get("agent_id") or event.get("role") or "")
        if not agent_id:
            return
        if agent_id not in state.agents:
            state.order.append(agent_id)
        state.agents[agent_id] = dict(event)
    elif kind == "run.progress":
        state.completed = int(event.get("completed") or 0)
        state.total = int(event.get("total") or state.total)
        state.progress = int(event.get("progress") or 0)
    elif kind == "run.done":
        state.done = True
        state.summary = str(event.get("summary") or "")
        state.progress = 100
    elif kind == "run.error":
        state.done = True
        state.error = str(event.get("message") or event.get("error") or "Swarm failed.")


def _role_order(state: BoardState) -> list[str]:
    preferred = ["lead", "architect", "frontend", "backend", "researcher", "qa"]
    present = set(state.agents)
    return [role for role in preferred if role in present] + [role for role in state.order if role not in preferred]


def _render_card(agent: dict[str, Any], *, width: int):
    from rich import box
    from rich.console import Group
    from rich.panel import Panel
    from rich.progress_bar import ProgressBar
    from rich.text import Text

    role_id = str(agent.get("role") or agent.get("agent_id") or "")
    badge = str(agent.get("badge") or f"[{role_id.upper()}]")
    status = str(agent.get("status") or "idle")
    color = str(agent.get("color") or status_color(status))
    accent = status_color(status) if status in _ACTIVE else color
    active = status in _ACTIVE
    elapsed = float(agent.get("elapsed_sec") or 0)
    action = _truncate(str(agent.get("current_action") or "Waiting…"), max(12, width - 4))
    thought = _truncate(str(agent.get("thought_snippet") or ""), max(12, width - 4))
    log = [str(item) for item in (agent.get("log") or [])][-2:]
    progress = max(0, min(100, int(agent.get("progress") or 0)))

    frame = int(time.monotonic() * 2) % 2 if active else 0
    head = Text()
    head.append(f"{accessory_for(role_id)} {badge} ", style=f"bold {color}")
    head.append(breed_short(role_id), style="bold #E5E7EB")
    head.append(f"  {elapsed:.1f}s", style="#6B7280")
    head.append("  ● LIVE" if active else f"  ○ {status_label(status)}", style=f"bold {accent}" if active else "#52525B")

    body = Text()
    body.append(f"{breed_role(role_id)} · {breed_personality(role_id)}\n", style="#6B7280")
    body.append_text(render_sprite(role_id, status, frame=frame))
    body.append("\n")
    body.append(f"⚡ {action}\n", style="#E5E7EB")
    target = _truncate(str(agent.get("target_file") or ""), max(12, width - 6))
    if target:
        body.append(f"  ▸ {target}\n", style="#A1A1AA")
    tool = str(agent.get("tool_name") or "")
    if tool:
        body.append(f"  ⚙ {tool}\n", style="#6B7280")
    if thought and thought != action:
        body.append(f"  {thought}\n", style="#6B7280")
    for line in log:
        body.append(f"  › {_truncate(line, max(12, width - 6))}\n", style="#52525B")

    bar = ProgressBar(total=100, completed=progress, width=max(8, width - 6), complete_style=accent, finished_style="#10B981")
    footer = Text()
    footer.append(f"{status_label(status):<12}", style=f"bold {accent}")
    footer.append(f" {progress:>3}%", style="#A1A1AA")
    return Panel(
        Group(body, bar),
        title=head,
        title_align="left",
        subtitle=footer,
        border_style=accent if active else "#27272A",
        box=box.ROUNDED,
        padding=(0, 1),
        width=width,
    )


def render_board(state: BoardState, *, width: int = 100):
    from rich import box
    from rich.columns import Columns
    from rich.console import Group
    from rich.panel import Panel
    from rich.text import Text

    cols = 3 if width >= 150 else 2 if width >= 80 else 1
    card_width = max(34, (width - (cols - 1) * 2) // cols)
    agents = [_render_card(state.agents[role], width=card_width) for role in _role_order(state) if role in state.agents]
    if not agents:
        agents = [Panel(Text("Waiting for the first cat…", style="#6B7280"), border_style="#27272A", box=box.ROUNDED)]

    active = sum(1 for agent in state.agents.values() if agent.get("status") in _ACTIVE)
    header = Text()
    header.append("EXELYN ", style="bold #E5E7EB")
    header.append("SWARM", style="bold #22D3EE")
    header.append(f"  {state.task}", style="#A1A1AA")
    header.append(f"  ·  {active} cats working", style="#6B7280")
    header.append(f"  ·  {state.completed}/{state.total or len(agents)} done", style="#6B7280")
    header.append(f"  ·  {_elapsed(state):.1f}s", style="#6B7280")
    if state.simulated:
        header.append("  ·  SIMULATION", style="bold #F59E0B")
    if state.done:
        header.append("  ·  COMPLETE", style="bold #10B981")
    if state.error:
        header.append(f"  ·  {state.error}", style="bold #F87171")

    mission = Panel(
        Text(state.summary or "Lead is splitting the mission across the cat swarm.", style="#A1A1AA"),
        title=header,
        title_align="left",
        border_style="#27272A",
        box=box.ROUNDED,
        padding=(0, 1),
    )
    grid = Columns(agents, expand=True, equal=True, padding=(0, 1))
    hint = Text("Ctrl+C to stop  ·  cards update as each cat reports", style="#3F3F46")
    return Group(mission, grid, hint)


def run_live(orchestrator, task: str, *, simulate: bool = False) -> dict[str, Any]:
    """Run *orchestrator* while rendering the live cat grid."""
    from rich.console import Console
    from rich.live import Live

    bus = orchestrator.bus
    subscriber, _history = bus.subscribe(replay=True)
    state = BoardState()
    for event in history:
        _apply(state, event)

    result: dict[str, Any] = {}
    done = threading.Event()

    def _worker() -> None:
        try:
            result.update(asyncio.run(orchestrator.run(task, simulate=simulate)) or {})
        except Exception as exc:  # surface it on the board, never a bare traceback
            bus.publish({"type": "run.error", "message": f"{type(exc).__name__}: {exc}"})
        finally:
            done.set()

    threading.Thread(target=_worker, name="exelyn-swarm-tui", daemon=True).start()
    console = Console(color_system="truecolor")
    try:
        with Live(render_board(state, width=console.width), console=console, refresh_per_second=4, screen=False) as live:
            while not done.is_set() or not subscriber.empty():
                changed = False
                while True:
                    try:
                        event = subscriber.get_nowait()
                    except queue.Empty:
                        break
                    _apply(state, event)
                    changed = True
                if changed or not state.done:
                    live.update(render_board(state, width=console.width))
                time.sleep(0.1)
            live.update(render_board(state, width=console.width))
    except KeyboardInterrupt:
        bus.publish({"type": "run.error", "message": "Swarm interrupted."})
        raise
    finally:
        bus.unsubscribe(subscriber)
    return result


def _plain_print(text: str) -> None:
    """Print above the live CLI composer instead of into prompt_toolkit's input buffer."""
    try:
        from cli import _cprint, _pt_app_is_running

        if _pt_app_is_running():
            _cprint(text)
            return
    except Exception:
        pass
    print(text)


def _print_cat_sprite(role: str, status: str) -> None:
    try:
        from cli import ChatConsole

        ChatConsole().print(render_sprite(role, status, frame=0))
    except Exception:
        pass


def run_plain(
    orchestrator,
    task: str,
    *,
    simulate: bool = False,
    sprites: bool = False,
    show_summary: bool = True,
) -> dict[str, Any]:
    """Line-oriented fallback for non-TTY shells, CI and auto-routed chat turns.

    ``sprites=True`` prints each breed once when it joins the run, so a normal
    chat turn still shows the cats without taking over the prompt with a
    full-screen Rich Live board.
    """
    bus = orchestrator.bus
    subscriber, _history = bus.subscribe(replay=True)
    state = BoardState()
    result: dict[str, Any] = {}
    done = threading.Event()
    seen_roles: set[str] = set()

    def _worker() -> None:
        try:
            result.update(asyncio.run(orchestrator.run(task, simulate=simulate)) or {})
        except Exception as exc:
            bus.publish({"type": "run.error", "message": f"{type(exc).__name__}: {exc}"})
        finally:
            done.set()

    threading.Thread(target=_worker, name="exelyn-swarm-plain", daemon=True).start()
    try:
        while not done.is_set() or not subscriber.empty():
            try:
                event = subscriber.get(timeout=0.5)
            except queue.Empty:
                continue
            _apply(state, event)
            if event.get("type") == "agent":
                role = str(event.get("role") or event.get("agent_id") or "")
                if sprites and role and role not in seen_roles:
                    seen_roles.add(role)
                    _plain_print("")
                    _print_cat_sprite(role, str(event.get("status") or "idle"))
                _plain_print(
                    f"  {accessory_for(role)} {event.get('badge', '')} "
                    f"{breed_name(role)} · {breed_role(role)}  "
                    f"{status_label(str(event.get('status')))}  {event.get('current_action', '')}"
                )
            elif event.get("type") == "run.started":
                _plain_print(f"EXELYN SWARM · {event.get('task')}")
            elif event.get("type") == "run.done":
                if show_summary:
                    _plain_print(f"\n{event.get('summary')}\nReport: {event.get('report_path')}")
            elif event.get("type") == "run.error":
                _plain_print(f"\nSwarm error: {event.get('message')}")
    finally:
        bus.unsubscribe(subscriber)
    return result
