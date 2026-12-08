"""Core tests for the EXELYN multi-agent cat swarm."""

from __future__ import annotations

import asyncio
from pathlib import Path

from agent.swarm import ROLES, ROLE_BY_ID, WORKER_ROLES, SwarmOrchestrator
from agent.swarm_events import SwarmEventBus
from exelyn_cli.cat_sprites import (
    BREEDS,
    FRAME_NAMES,
    frames_for,
    render_sprite,
    sprite_for,
    sprite_matrix,
    status_label,
)


def test_role_catalog_has_lead_and_five_specialists():
    assert [role.id for role in ROLES] == ["lead", "architect", "frontend", "backend", "researcher", "qa"]
    assert {role.id for role in WORKER_ROLES} == {"architect", "frontend", "backend", "researcher", "qa"}
    assert ROLE_BY_ID["architect"].color == "#06B6D4"
    assert ROLE_BY_ID["qa"].color == "#F59E0B"


def test_cat_sprites_cover_every_live_status():
    for status in ("idle", "waiting", "thinking", "coding", "running_tool", "done", "error"):
        frame = sprite_for(status)
        assert len(frame) == 10
        assert any("▀" in line for line in frame)
        assert status_label(status)


def test_each_role_has_a_distinct_breed_and_truecolor_frames():
    assert len(BREEDS) == 6
    assert len({breed.breed for breed in BREEDS}) == 6
    assert {breed.role_id for breed in BREEDS} == {"lead", "architect", "frontend", "backend", "researcher", "qa"}
    for breed in BREEDS:
        poses = frames_for(breed.role_id)
        assert len(poses) >= 3
        assert set(poses) == set(FRAME_NAMES)
        for pose in poses:
            matrix = sprite_matrix(breed.role_id, pose)
            assert len(matrix) == 20
            assert all(len(row) == 20 for row in matrix)
            assert any(cell for row in matrix for cell in row)
        text = render_sprite(breed.role_id, "coding", 1)
        assert "▀" in text.plain
        assert any(span.style.color and span.style.bgcolor for span in text.spans)


def test_event_bus_replays_history_to_late_subscribers():
    bus = SwarmEventBus(max_history=3)
    for index in range(5):
        bus.publish({"type": "agent", "agent_id": f"cat-{index}"})
    subscriber, history = bus.subscribe(replay=True)
    try:
        assert [event["agent_id"] for event in history] == ["cat-2", "cat-3", "cat-4"]
        assert bus.subscriber_count() == 1
    finally:
        bus.unsubscribe(subscriber)
    assert bus.subscriber_count() == 0


def test_simulated_swarm_runs_parallel_and_writes_isolated_files(tmp_path: Path):
    bus = SwarmEventBus()
    orchestrator = SwarmOrchestrator(tmp_path, bus=bus, max_parallel=3, step_delay=0, role_models={})
    result = asyncio.run(orchestrator.run("build a tiny REST API", simulate=True))

    assert result["status"] == "done"
    assert result["simulated"] is True
    assert "5/5" in result["summary"]
    run_dir = Path(result["run_dir"])
    assert (run_dir / "SWARM_REPORT.md").is_file()
    assert (run_dir / "run.json").is_file()
    for role in WORKER_ROLES:
        assert (run_dir / role.id).is_dir()
    assert (run_dir / "backend" / "backend" / "api.py").is_file()
    assert (run_dir / "frontend" / "frontend" / "App.jsx").is_file()
    assert (run_dir / "qa" / "tests" / "test_api.py").is_file()

    events = bus.history()
    agents = [event for event in events if event.get("type") == "agent"]
    assert {event["agent_id"] for event in agents} >= {"lead", "architect", "frontend", "backend", "researcher", "qa"}
    assert any(event.get("status") == "running_tool" and event.get("tool_name") == "write_file" for event in agents)
    assert max(int(event.get("progress") or 0) for event in agents) == 100
    assert any(event.get("type") == "run.done" for event in events)
    assert any(event.get("type") == "run.progress" for event in events)
    for event in agents:
        for key in ("agent_id", "role", "name", "status", "current_action", "progress", "elapsed_sec", "thought_snippet"):
            assert key in event


def test_delegate_swarm_blocks_recursion_inside_worker():
    from agent.swarm import SWARM_CHILD
    from tools.swarm_tool import _delegate_swarm

    token = SWARM_CHILD.set(True)
    try:
        result = _delegate_swarm({"task": "recursive"})
    finally:
        SWARM_CHILD.reset(token)
    assert "cannot be called" in result


def test_swarm_requires_a_mission(tmp_path: Path):
    orchestrator = SwarmOrchestrator(tmp_path, bus=SwarmEventBus(), step_delay=0, role_models={})
    try:
        asyncio.run(orchestrator.run("   ", simulate=True))
    except ValueError as exc:
        assert "required" in str(exc)
    else:  # pragma: no cover - the assertion above is the contract
        raise AssertionError("empty mission should fail")
