"""Tests for automatic single-vs-swarm routing in the interactive CLI."""

from __future__ import annotations

from types import SimpleNamespace

from exelyn_cli.swarm_router import classify_task, route_task


def test_simple_question_stays_single():
    decision = classify_task("apa itu REST API?")
    assert decision.mode == "single"
    assert decision.roles == ()


def test_full_stack_mission_routes_to_swarm():
    decision = classify_task(
        "build a full REST API with frontend, backend, tests, and docs"
    )
    assert decision.mode == "swarm"
    assert decision.score >= 0.5
    assert "backend" in decision.roles


def test_explicit_swarm_always_wins():
    decision = classify_task("pakai swarm untuk audit keamanan aplikasi ini")
    assert decision.mode == "swarm"
    assert decision.forced is True


def test_explicit_single_override_wins():
    decision = classify_task("build a full app, tapi jangan pakai swarm")
    assert decision.mode == "single"
    assert decision.forced is True


def test_disabled_auto_route_returns_single(monkeypatch):
    monkeypatch.setattr("exelyn_cli.swarm_router._config_values", lambda: (False, 0.5))
    decision = route_task("build a full REST API with frontend, backend, tests, and docs")
    assert decision.mode == "single"
    assert decision.forced is True


def test_enabled_auto_route_uses_config_threshold(monkeypatch):
    monkeypatch.setattr("exelyn_cli.swarm_router._config_values", lambda: (True, 0.9))
    decision = route_task("build a full REST API with frontend, backend, tests, and docs")
    assert decision.mode == "single"
