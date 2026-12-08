"""Portal catalogue, selection, and per-portal credential storage."""

from __future__ import annotations

import argparse
import json

import pytest


@pytest.fixture
def home(tmp_path, monkeypatch):
    home = tmp_path / "exelyn"
    monkeypatch.setenv("EXELYN_HOME", str(home))
    monkeypatch.delenv("EXELYN_PORTAL_BASE_URL", raising=False)
    monkeypatch.delenv("EXELYN_INFERENCE_BASE_URL", raising=False)
    return home


def test_catalogue_puts_exelyn_first_and_keeps_hermes_available():
    from exelyn_cli.portal_registry import PORTALS

    assert [portal.id for portal in PORTALS][:2] == ["exelyn", "hermes"]
    assert PORTALS[0].status == "coming_soon"
    assert PORTALS[1].available


def test_fresh_profile_defaults_to_exelyn_portal(home):
    from exelyn_cli.portal_registry import active_portal, active_portal_id

    assert active_portal_id() == "exelyn"
    assert active_portal().status == "coming_soon"


def test_switching_portals_preserves_both_logins(home):
    from exelyn_cli.portal_store import (
        get_portal_state,
        portal_is_logged_in,
        save_portal_state,
        set_active_portal,
    )

    save_portal_state("hermes", {
        "access_token": "hermes-token",
        "portal_base_url": "https://portal.nousresearch.com",
    })
    assert portal_is_logged_in("hermes")

    set_active_portal("exelyn")
    assert not portal_is_logged_in("exelyn")
    assert get_portal_state("hermes")["access_token"] == "hermes-token"

    save_portal_state("exelyn", {"access_token": "exelyn-token"})
    set_active_portal("hermes")

    assert get_portal_state("exelyn")["access_token"] == "exelyn-token"
    assert get_portal_state("hermes")["access_token"] == "hermes-token"
    store = json.loads((home / "auth.json").read_text())
    assert store["active_portal"] == "hermes"


def test_choose_portal_skips_coming_soon_and_explains(home, monkeypatch):
    from exelyn_cli import portal_select

    calls = []

    def fake_prompt(question, choices, default=0, description=None):
        calls.append((list(choices), description))
        return 0 if len(calls) == 1 else 1

    monkeypatch.setattr("exelyn_cli.setup.is_noninteractive", lambda: False)
    monkeypatch.setattr("exelyn_cli.setup.prompt_choice", fake_prompt)

    chosen = portal_select.choose_portal()

    assert chosen is not None and chosen.id == "hermes"
    assert len(calls) == 2
    assert "coming soon" in calls[1][1].lower()


def test_login_refuses_a_coming_soon_portal_without_falling_back(home, capsys):
    from exelyn_cli.auth import PROVIDER_REGISTRY, _login_exelyn

    args = argparse.Namespace(
        portal_url=None, inference_url=None, client_id=None, scope=None,
        no_browser=True, timeout=1.0, ca_bundle=None, insecure=False,
    )
    with pytest.raises(SystemExit) as exc:
        _login_exelyn(args, PROVIDER_REGISTRY["exelyn"])

    assert exc.value.code == 1
    output = capsys.readouterr().out
    assert "Exelyn Portal is coming soon" in output
    assert "Hermes Portal" in output


def test_effective_routing_uses_the_portal_recorded_in_the_state(home):
    from exelyn_cli.auth_exelyn import _exelyn_effective_routing

    portal_url, stored, effective, client_id = _exelyn_effective_routing({
        "portal_id": "hermes",
        "portal_base_url": "https://portal.nousresearch.com",
        "inference_base_url": "https://inference-api.nousresearch.com/v1",
        "access_token": "token",
    })

    assert portal_url == "https://portal.nousresearch.com"
    assert stored == effective == "https://inference-api.nousresearch.com/v1"
    assert client_id == "hermes-cli"


def test_refresh_heals_to_the_portal_in_the_state(home):
    from exelyn_cli.auth_exelyn import _healed_exelyn_inference_url

    assert _healed_exelyn_inference_url({
        "portal_base_url": "https://portal.nousresearch.com",
        "inference_base_url": "https://inference-api.nousresearch.com/v2",
        "refresh_token": "refresh",
    }) == "https://inference-api.nousresearch.com/v2"


def test_infer_portal_id_prefers_explicit_id_then_host():
    from exelyn_cli.portal_registry import infer_portal_id

    assert infer_portal_id({"portal_id": "exelyn"}) == "exelyn"
    assert infer_portal_id({"portal_base_url": "https://portal.nousresearch.com"}) == "hermes"
    assert infer_portal_id({}) is None


def test_portal_summary_reports_login_without_leaking_tokens(home):
    from exelyn_cli.portal_store import portal_state_summary, save_portal_state

    save_portal_state("hermes", {
        "access_token": "secret-token",
        "portal_base_url": "https://portal.nousresearch.com",
    })
    summary = portal_state_summary("hermes")

    assert summary is not None
    assert summary["logged_in"] is True
    assert summary["status"] == "available"
    assert "access_token" not in summary


def test_portal_use_switches_and_warns_for_coming_soon(home, capsys):
    from exelyn_cli.portal_cli import _cmd_use
    from exelyn_cli.portal_registry import active_portal_id

    assert _cmd_use(argparse.Namespace(portal_id="hermes")) == 0
    assert active_portal_id() == "hermes"
    assert "Active portal: Hermes Portal" in capsys.readouterr().out

    assert _cmd_use(argparse.Namespace(portal_id="exelyn")) == 0
    assert active_portal_id() == "exelyn"
    output = capsys.readouterr().out
    assert "Exelyn Portal is coming soon" in output


def test_portal_state_survives_a_json_round_trip(home):
    from exelyn_cli.portal_store import save_portal_state

    save_portal_state("hermes", {
        "access_token": "hermes-token",
        "portal_base_url": "https://portal.nousresearch.com",
    })
    store = json.loads((home / "auth.json").read_text())
    assert store["portal_states"]["hermes"]["access_token"] == "hermes-token"


def test_only_the_available_portal_accepts_a_custom_url(home):
    from exelyn_cli.portal_registry import get_portal

    assert get_portal("exelyn").allow_custom_portal_url is False
    assert get_portal("hermes").allow_custom_portal_url is True


def test_setup_portal_flag_accepts_an_id_or_acts_as_a_boolean():
    import argparse

    from exelyn_cli.subcommands.setup import build_setup_parser

    parser = argparse.ArgumentParser()
    build_setup_parser(parser.add_subparsers(), cmd_setup=lambda _args: None)

    assert parser.parse_args(["setup", "--portal", "hermes"]).portal == "hermes"
    assert parser.parse_args(["setup", "--portal"]).portal is True
    assert parser.parse_args(["setup"]).portal is False
