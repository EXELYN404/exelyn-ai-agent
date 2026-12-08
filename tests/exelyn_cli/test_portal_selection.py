"""Portal catalogue, connection, and credential-storage behaviour."""

from __future__ import annotations

import argparse
import json

import pytest


@pytest.fixture
def home(tmp_path, monkeypatch):
    home = tmp_path / "exelyn"
    monkeypatch.setenv("EXELYN_HOME", str(home))
    for name in (
        "EXELYN_PORTAL_BASE_URL", "EXELYN_INFERENCE_BASE_URL", "EXELYN_API_KEY",
        "KILOCODE_API_KEY", "KILO_API_KEY", "OPENCODE_API_KEY", "OPENCODE_ZEN_API_KEY",
        "KILOCODE_BASE_URL", "OPENCODE_ZEN_BASE_URL",
    ):
        monkeypatch.delenv(name, raising=False)
    return home


def test_catalogue_has_three_portals_in_order():
    from exelyn_cli.portal_registry import PORTALS

    assert [portal.id for portal in PORTALS] == ["exelyn", "hermes", "kilocode", "opencode"]
    assert PORTALS[0].recommended is True
    assert PORTALS[0].auth_kind == "device"
    assert PORTALS[1].auth_kind == "legacy_device"
    assert PORTALS[2].provider_id == "kilocode"
    assert PORTALS[3].provider_id == "opencode-zen"
    assert all(portal.available for portal in PORTALS)


def test_fresh_profile_defaults_to_exelyn_portal(home):
    from exelyn_cli.portal_registry import active_portal, active_portal_id

    assert active_portal_id() == "exelyn"
    assert active_portal().label == "EXELYN Portal"


def test_switching_portals_preserves_both_logins(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_store import get_portal_state, portal_is_logged_in, set_active_portal

    monkeypatch.setattr(
        portal_connect, "_request_json",
        lambda method, url, **kwargs: {"data": [{"id": "model/one"}]})

    portal_connect.connect_with_api_key("exelyn", "sk-exelyn-keep")
    portal_connect.connect_with_api_key("opencode", "opencode-key")
    assert portal_is_logged_in("exelyn")
    assert portal_is_logged_in("opencode")

    set_active_portal("exelyn")
    assert portal_is_logged_in("exelyn")
    assert portal_is_logged_in("opencode")
    assert get_portal_state("exelyn")["access_token"] == "sk-exelyn-keep"

    store = json.loads((home / "auth.json").read_text())
    assert store["active_portal"] == "exelyn"
    env = (home / ".env").read_text()
    assert "EXELYN_API_KEY=sk-exelyn-keep" in env
    assert "OPENCODE_API_KEY=opencode-key" in env


def test_connect_with_api_key_writes_env_config_and_runtime_state(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.auth_exelyn import get_exelyn_auth_status_local, resolve_exelyn_runtime_credentials

    monkeypatch.setattr(
        portal_connect, "_request_json",
        lambda method, url, **kwargs: {"data": [{"id": "z/model-b"}, {"id": "a/model-a"}]})

    result = portal_connect.connect_with_api_key("exelyn", "sk-exelyn-testkey")

    assert result["portal"] == "exelyn"
    assert result["models"] == ["a/model-a", "z/model-b"]
    assert "EXELYN_API_KEY=sk-exelyn-testkey" in (home / ".env").read_text()
    config = (home / "config.yaml").read_text()
    assert "provider: exelyn" in config
    assert "https://exelyn-ai-cloud.vercel.app/api/v1" in config

    creds = resolve_exelyn_runtime_credentials()
    assert creds["api_key"] == "sk-exelyn-testkey"
    assert creds["base_url"] == "https://exelyn-ai-cloud.vercel.app/api/v1"
    assert creds["source"] == "api_key"
    assert get_exelyn_auth_status_local()["logged_in"] is True


def test_connect_rejects_wrong_exelyn_prefix(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect

    with pytest.raises(portal_connect.PortalError, match="sk-exelyn-"):
        portal_connect.connect_with_api_key("exelyn", "sk-wrong")


def test_device_flow_start_and_poll_approves(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_registry import get_portal
    from exelyn_cli.portal_store import portal_is_logged_in

    calls = []

    def fake_request(method, url, **kwargs):
        calls.append(url)
        if url.endswith("/api/auth/device/code"):
            return {
                "device_code": "dev123", "user_code": "EXLN-ABCD",
                "expires_in": 900, "interval": 5,
            }
        if url.endswith("/api/auth/device/token"):
            return {
                "access_token": "sk-exelyn-device",
                "base_url": "https://exelyn-ai-cloud.vercel.app/api/v1",
            }
        if url.endswith("/api/v1/models"):
            return {"data": [{"id": "openai/kilo-auto/free"}]}
        raise AssertionError(url)

    monkeypatch.setattr(portal_connect, "_request_json", fake_request)
    spec = get_portal("exelyn")

    info = portal_connect.start_device_flow(spec)
    assert info["user_code"] == "EXLN-ABCD"
    assert info["verification_uri_complete"] == "https://exelyn-ai-cloud.vercel.app/connect?code=EXLN-ABCD"

    result = portal_connect.poll_device_flow(spec, info["device_code"])
    assert result["status"] == "approved"
    assert result["models"] == ["openai/kilo-auto/free"]
    assert portal_is_logged_in("exelyn")
    assert calls[0].endswith("/api/auth/device/code")
    assert calls[1].endswith("/api/auth/device/token")


def test_device_flow_reports_pending(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_registry import get_portal

    def fake_request(method, url, **kwargs):
        raise portal_connect.PortalError(
            "authorization pending", code="authorization_pending",
            status=400, payload={"error": "authorization_pending"})

    monkeypatch.setattr(portal_connect, "_request_json", fake_request)
    result = portal_connect.poll_device_flow(get_portal("exelyn"), "dev123")
    assert result["status"] == "pending"


def test_legacy_hermes_login_persists_oauth_state(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_registry import get_portal
    from exelyn_cli.portal_store import get_portal_state, portal_is_logged_in

    monkeypatch.setattr(
        portal_connect, "fetch_models",
        lambda spec, token=None, **kwargs: ["hermes/model"])
    monkeypatch.setattr(
        "exelyn_cli.auth_exelyn._exelyn_device_code_login",
        lambda **kwargs: {
            "access_token": "hermes-access", "refresh_token": "hermes-refresh",
            "portal_base_url": "https://portal.nousresearch.com",
            "inference_base_url": "https://inference-api.nousresearch.com/v1",
            "auth_method": "oauth_device_code",
        })

    result = portal_connect.connect_interactive(get_portal("hermes"), open_browser=False)

    assert result["status"] == "approved"
    assert result["models"] == ["hermes/model"]
    assert portal_is_logged_in("hermes")
    state = get_portal_state("hermes")
    assert state["access_token"] == "hermes-access"
    assert state["portal_id"] == "hermes"


def test_discovers_kilo_key_from_local_config(home, tmp_path, monkeypatch):
    from exelyn_cli.portal_discovery import discover_portal_credentials
    from exelyn_cli.portal_registry import get_portal

    monkeypatch.setenv("HOME", str(tmp_path))
    config = tmp_path / ".kilocode" / "config.json"
    config.parent.mkdir(parents=True)
    config.write_text(json.dumps({"kilocode": {"apiKey": "kilo_local_test_key_123456"}}))
    monkeypatch.setattr(
        "exelyn_cli.portal_connect.fetch_models",
        lambda spec, token=None, **kwargs: ["kilo/model"],
    )

    found = discover_portal_credentials(get_portal("kilocode"))

    assert found is not None
    assert found.token == "kilo_local_test_key_123456"
    assert found.source.startswith("file:")
    assert found.models == ("kilo/model",)


def test_discovers_opencode_key_from_auth_json(home, tmp_path, monkeypatch):
    from exelyn_cli.portal_discovery import discover_portal_credentials
    from exelyn_cli.portal_registry import get_portal

    monkeypatch.setenv("HOME", str(tmp_path))
    auth = tmp_path / ".local" / "share" / "opencode" / "auth.json"
    auth.parent.mkdir(parents=True)
    auth.write_text(json.dumps({"opencode": {"type": "api", "key": "oc_local_test_key_123456"}}))
    monkeypatch.setattr(
        "exelyn_cli.portal_connect.fetch_models",
        lambda spec, token=None, **kwargs: ["opencode/model"],
    )

    found = discover_portal_credentials(get_portal("opencode"))

    assert found is not None
    assert found.token == "oc_local_test_key_123456"
    assert found.models == ("opencode/model",)


def test_discovery_skips_invalid_local_candidates(home, tmp_path, monkeypatch):
    from exelyn_cli.portal_discovery import discover_portal_credentials
    from exelyn_cli.portal_registry import get_portal

    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.setenv("KILOCODE_API_KEY", "kilo_invalid_key_123456")
    monkeypatch.setenv("KILO_API_KEY", "kilo_valid_key_123456")

    def _fetch(spec, token=None, **kwargs):
        return [] if token == "kilo_invalid_key_123456" else ["kilo/model"]

    monkeypatch.setattr("exelyn_cli.portal_connect.fetch_models", _fetch)

    found = discover_portal_credentials(get_portal("kilocode"))

    assert found is not None
    assert found.token == "kilo_valid_key_123456"
    assert found.source == "env:KILO_API_KEY"


def test_connect_interactive_imports_local_key_without_prompt(home, tmp_path, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_registry import get_portal

    monkeypatch.setenv("HOME", str(tmp_path))
    config = tmp_path / ".kilocode" / "config.json"
    config.parent.mkdir(parents=True)
    config.write_text(json.dumps({"apiKey": "kilo_local_test_key_123456"}))
    monkeypatch.setattr(
        portal_connect, "fetch_models",
        lambda spec, token=None, **kwargs: ["kilo/model"],
    )
    monkeypatch.setattr(
        portal_connect, "_ask_key",
        lambda spec: (_ for _ in ()).throw(AssertionError("should not prompt for a local key")),
    )

    result = portal_connect.connect_interactive(get_portal("kilocode"), open_browser=False)

    assert result["discovered"] is True
    assert result["models"] == ["kilo/model"]
    assert "KILOCODE_API_KEY=kilo_local_test_key_123456" in (home / ".env").read_text()


def test_connect_interactive_opens_dashboard_when_no_local_key(home, tmp_path, monkeypatch):
    import webbrowser

    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_registry import get_portal

    monkeypatch.setenv("HOME", str(tmp_path))
    opened: list[str] = []
    monkeypatch.setattr(webbrowser, "open", lambda url, new=0: opened.append(url))
    monkeypatch.setattr(
        portal_connect, "fetch_models",
        lambda spec, token=None, **kwargs: ["kilo/model"],
    )
    monkeypatch.setattr(portal_connect, "_ask_key", lambda spec: "kilo_pasted_key_123456")

    result = portal_connect.connect_interactive(get_portal("kilocode"), open_browser=True)

    assert opened == ["https://kilo.ai"]
    assert result["portal"] == "kilocode"
    assert result["models"] == ["kilo/model"]


def test_hermes_rejects_api_key_connection(home):
    import exelyn_cli.portal_connect as portal_connect

    with pytest.raises(portal_connect.PortalError, match="browser approval"):
        portal_connect.connect_with_api_key("hermes", "not-an-api-key")


def test_hermes_device_flow_uses_form_endpoints(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_registry import get_portal

    calls: list[tuple[str, dict]] = []

    def _form(url, *, form, timeout=20.0):
        calls.append((url, form))
        return {
            "device_code": "device-code",
            "user_code": "EXLN-TEST",
            "verification_uri": "https://portal.nousresearch.com/device",
            "verification_uri_complete": "https://portal.nousresearch.com/device?code=EXLN-TEST",
            "expires_in": 900,
            "interval": 5,
        }

    monkeypatch.setattr(portal_connect, "_request_form", _form)

    info = portal_connect.start_device_flow(get_portal("hermes"))

    assert calls[0][0].endswith("/api/oauth/device/code")
    assert calls[0][1] == {"client_id": "hermes-cli", "scope": calls[0][1]["scope"]}
    assert info["portal_id"] == "hermes"
    assert info["user_code"] == "EXLN-TEST"


def test_hermes_device_poll_persists_oauth_state(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_registry import get_portal
    from exelyn_cli.portal_store import get_portal_state

    calls: list[tuple[str, dict]] = []

    def _form(url, *, form, timeout=20.0):
        calls.append((url, form))
        return {
            "access_token": "hermes-access-token",
            "refresh_token": "hermes-refresh-token",
            "expires_in": 3600,
            "scope": "inference.invoke",
            "token_type": "Bearer",
        }

    monkeypatch.setattr(portal_connect, "_request_form", _form)
    monkeypatch.setattr(
        portal_connect, "fetch_models",
        lambda spec, token=None, **kwargs: ["hermes/model"],
    )

    result = portal_connect.poll_device_flow(get_portal("hermes"), "device-code")

    assert result["status"] == "approved"
    assert calls[0][0].endswith("/api/oauth/token")
    assert calls[0][1]["grant_type"] == "urn:ietf:params:oauth:grant-type:device_code"
    assert calls[0][1]["client_id"] == "hermes-cli"
    state = get_portal_state("hermes")
    assert state["access_token"] == "hermes-access-token"
    assert state["refresh_token"] == "hermes-refresh-token"
    assert state["auth_method"] == "legacy_device"
    assert state["source"] == "legacy_portal"


def test_portal_state_summary_marks_api_key_support(home):
    from exelyn_cli.portal_store import portal_state_summary

    assert portal_state_summary("exelyn")["api_key_supported"] is True
    assert portal_state_summary("hermes")["api_key_supported"] is False
    assert portal_state_summary("kilocode")["api_key_supported"] is True
    assert portal_state_summary("opencode")["api_key_supported"] is True


def test_portal_state_summary_never_leaks_the_key(home, monkeypatch):
    import exelyn_cli.portal_connect as portal_connect
    from exelyn_cli.portal_store import portal_state_summary

    monkeypatch.setattr(
        portal_connect, "_request_json",
        lambda method, url, **kwargs: {"data": [{"id": "model/one"}]})
    portal_connect.connect_with_api_key("exelyn", "sk-exelyn-secret")

    summary = portal_state_summary("exelyn")
    assert summary["connected"] is True
    assert "access_token" not in summary
    assert "sk-exelyn-secret" not in json.dumps(summary)


def test_infer_portal_id_from_new_hosts():
    from exelyn_cli.portal_registry import infer_portal_id

    assert infer_portal_id({"portal_base_url": "https://exelyn-ai-cloud.vercel.app"}) == "exelyn"
    assert infer_portal_id({"portal_base_url": "https://portal.nousresearch.com"}) == "hermes"
    assert infer_portal_id({"portal_base_url": "https://ai-gateway.kilo.ai"}) == "kilocode"
    assert infer_portal_id({"portal_base_url": "https://opencode.ai"}) == "opencode"


def test_cli_registers_portal_and_connect_commands():
    from exelyn_cli.portal_cli import add_parser, build_connect_parser

    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command")
    add_parser(sub)
    build_connect_parser(sub)

    assert parser.parse_args(["connect", "sk-exelyn-key"]).api_key == "sk-exelyn-key"
    assert parser.parse_args(["portal", "use", "hermes"]).portal_id == "hermes"
    assert parser.parse_args(["portal", "login", "kilocode"]).portal_id == "kilocode"
    assert parser.parse_args(["portal", "login", "opencode"]).portal_id == "opencode"
