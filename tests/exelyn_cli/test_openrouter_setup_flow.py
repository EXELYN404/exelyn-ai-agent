"""The OpenRouter setup flow offers browser PKCE first and never asks for a key by default."""

from __future__ import annotations

from exelyn_cli import auth, auth_openrouter, model_setup_flows, models, models_pricing


def test_openrouter_flow_defaults_to_browser_pkce(monkeypatch):
    seen: dict = {}

    def choose(title, choices, default):
        seen["title"] = title
        seen["choices"] = choices
        seen["default"] = default
        return 0

    monkeypatch.setattr(model_setup_flows, "_existing_api_key_for_model_flow", lambda *_: ("", ""))
    monkeypatch.setattr(model_setup_flows, "_curses_choice", choose)
    monkeypatch.setattr(model_setup_flows, "_finish_model", lambda *args, **kwargs: None)
    monkeypatch.setattr(auth, "_prompt_model_selection", lambda *args, **kwargs: "openai/gpt-4.1")
    monkeypatch.setattr(models, "model_ids", lambda **kwargs: ["openai/gpt-4.1"])
    monkeypatch.setattr(models_pricing, "get_pricing_for_provider", lambda *args, **kwargs: {})
    monkeypatch.setattr(auth_openrouter, "_openrouter_pkce_login", lambda: {"api_key": "sk-or-test"})
    monkeypatch.setattr(auth_openrouter, "save_openrouter_api_key", lambda key: "OpenRouter browser sign-in")

    model_setup_flows._model_flow_openrouter({}, "")

    assert seen["title"] == "Sign in to OpenRouter"
    assert seen["default"] == 0
    assert seen["choices"][0].startswith("Browser sign-in (PKCE)")
