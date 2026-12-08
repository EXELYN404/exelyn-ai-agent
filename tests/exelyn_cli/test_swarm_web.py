"""Web GUI contracts for the swarm board API and role-model settings."""

from __future__ import annotations

from pathlib import Path

import pytest

from tests.waiting import wait_until


@pytest.fixture()
def web_home(tmp_path: Path, monkeypatch):
    import exelyn_cli.webgui.server as server

    home = tmp_path / ".exelyn"
    home.mkdir()
    monkeypatch.setattr(server, "_home", lambda: home)
    monkeypatch.setattr(server, "PROJECT_ROOT", tmp_path)
    def _fake_load_config():
        config_path = home / "config.yaml"
        if not config_path.exists():
            return {}
        from ruamel.yaml import YAML

        return YAML(typ="safe").load(config_path.read_text(encoding="utf-8")) or {}

    monkeypatch.setattr("exelyn_cli.config.load_config", _fake_load_config)
    with server._SWARM_LOCK:
        server._SWARM_STATE.update({
            "running": False, "run_id": "", "task": "", "started": 0.0,
            "finished": 0.0, "summary": "", "error": "", "simulated": False, "report_path": "",
        })
    server._SWARM_THREAD = None
    return server, home


def test_swarm_settings_lists_every_role(web_home):
    server, _ = web_home
    settings = server._swarm_settings()
    ids = [role["id"] for role in settings["roles"]]
    assert ids == ["lead", "architect", "frontend", "backend", "researcher", "qa"]
    assert settings["roles"][1]["color"] == "#06B6D4"
    assert settings["roles"][1]["display"] == "Siamese Blueprint Cat"
    assert settings["roles"][1]["breed"] == "Siamese"


def test_swarm_sprite_catalog_is_web_ready():
    from exelyn_cli.cat_sprites import sprite_catalog

    roles = sprite_catalog()
    assert len(roles) == 6
    assert {role["id"] for role in roles} == {"lead", "architect", "frontend", "backend", "researcher", "qa"}
    for role in roles:
        assert role["display"]
        assert len(role["frames"]) == 5
        assert all(len(frame) == 20 and all(len(row) == 20 for row in frame) for frame in role["frames"].values())


def test_swarm_start_streams_events_and_writes_report(web_home):
    server, _ = web_home
    started = server._swarm_start({"task": "build a tiny REST API", "simulate": True, "max_parallel": 3})
    assert started["running"] is True
    state = wait_until(
        lambda: None if server._SWARM_STATE.get("running") else server._swarm_state_payload(),
        what="swarm run to finish",
    )
    assert state["summary"].startswith("Swarm completed")
    assert state["simulated"] is True
    assert Path(state["report_path"]).is_file()
    types = {event.get("type") for event in state["events"]}
    assert {"run.started", "agent", "run.progress", "run.done"} <= types
    agents = [event for event in state["events"] if event.get("type") == "agent"]
    assert any(event.get("tool_name") == "write_file" for event in agents)


def test_swarm_role_models_are_saved_to_config(web_home):
    server, home = web_home
    saved = server._swarm_save_settings({
        "roles": {
            "architect": {"model": "anthropic/claude-sonnet-4.6", "provider": "openrouter"},
            "qa": {"model": "deepseek/deepseek-v3.2"},
        }
    })
    assert saved["roles"][1]["model"] == "anthropic/claude-sonnet-4.6"
    assert saved["roles"][5]["model"] == "deepseek/deepseek-v3.2"
    text = (home / "config.yaml").read_text(encoding="utf-8")
    assert "architect" in text and "openrouter" in text
