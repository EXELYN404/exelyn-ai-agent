"""First-run ``exelyn setup`` after an agent import: a model the import brought is offered first and
kept by default, instead of being replaced by a sign-in step."""

from argparse import Namespace
from unittest.mock import patch

import pytest


def _fake_import(_exelyn_home):
    """What an agent import leaves behind: a model in config.yaml and its key in .env."""
    from exelyn_cli.config import load_config, save_config, save_env_value
    config = load_config()
    config["model"] = {"provider": "openrouter", "default": "anthropic/claude-sonnet-4.5"}
    save_config(config)
    save_env_value("OPENROUTER_API_KEY", "sk-or-demo-not-a-real-key")
    return "OpenClaw"


def _fake_exelyn_flow(config):
    """The real flow logs in and saves provider ``exelyn`` with a Portal model."""
    from exelyn_cli.config import save_config
    config["model"] = {"provider": "exelyn", "default": "Exelyn-4-405B"}
    save_config(config)


@pytest.mark.parametrize("pick_portal, exelyn_runs, expected_model", [
    (False, 0, {"provider": "openrouter", "default": "anthropic/claude-sonnet-4.5"}),
    (True, 1, {"provider": "exelyn", "default": "Exelyn-4-405B"}),
])
def test_first_run_keeps_imported_model_unless_user_picks_another(pick_portal, exelyn_runs, expected_model):
    from exelyn_cli.config import get_env_value, load_config
    from exelyn_cli.setup import run_setup_wizard

    menus = []

    def answer(question, choices, default=0, description=None):
        menus.append((question, list(choices)))
        if pick_portal:
            for prefix in ("Sign in to Hermes Portal", "Sign in to a portal", "Hermes Portal"):
                if any(c.startswith(prefix) for c in choices):
                    return next(i for i, c in enumerate(choices) if c.startswith(prefix))
        return default

    with patch("exelyn_cli.setup.is_interactive_stdin", return_value=True), \
            patch("exelyn_cli.setup.offer_agent_import", side_effect=_fake_import), \
            patch("exelyn_cli.setup.prompt_choice", side_effect=answer), \
            patch("exelyn_cli.model_setup_flows._model_flow_exelyn", side_effect=_fake_exelyn_flow) as exelyn, \
            patch("exelyn_cli.setup.setup_terminal_backend") as terminal, \
            patch("exelyn_cli.setup.setup_gateway") as gateway, \
            patch("exelyn_cli.setup._record_setup_completed"):
        run_setup_wizard(Namespace(non_interactive=False, section=None, reset=False,
                                   reconfigure=False, quick=False))

    assert exelyn.call_count == exelyn_runs
    model = load_config()["model"]
    assert {k: model.get(k) for k in expected_model} == expected_model
    assert get_env_value("OPENROUTER_API_KEY") == "sk-or-demo-not-a-real-key"
    # One power question (plus the portal picker when the portal row is chosen);
    # no terminal or messaging screens follow.
    assert menus[0][0] == "How do you want to power Exelyn?"
    assert menus[0][1][0] == "Keep my imported model (OpenRouter · anthropic/claude-sonnet-4.5)"
    if pick_portal:
        assert menus[1][0] == "Select a portal:"
    else:
        assert len(menus) == 1
    terminal.assert_not_called()
    gateway.assert_not_called()
