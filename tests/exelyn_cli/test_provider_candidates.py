"""The no-account provider candidates must be selectable everywhere."""

from __future__ import annotations

from exelyn_cli.models_catalog_static import CANONICAL_PROVIDERS, OPENROUTER_MODELS, _PROVIDER_MODELS
from exelyn_cli.provider_catalog import provider_catalog_by_slug
from exelyn_cli.setup_quick import _POWER_ROWS


CANONICAL_CANDIDATES = {"openrouter", "minimax-oauth", "github-copilot-api", "pollinations"}
POWER_CANDIDATES = {"openrouter", "minimax-oauth", "github-copilot", "pollinations"}


def test_candidates_are_canonical_providers():
    slugs = {entry.slug for entry in CANONICAL_PROVIDERS}
    assert CANONICAL_CANDIDATES <= slugs


def test_candidates_appear_in_the_unified_provider_catalog():
    catalog = provider_catalog_by_slug()
    assert CANONICAL_CANDIDATES <= set(catalog)


def test_candidates_are_first_run_power_choices():
    keys = {key for key, _label in _POWER_ROWS}
    assert POWER_CANDIDATES <= keys
    assert [key for key, _label in _POWER_ROWS][:4] == [
        "imported", "openrouter", "pollinations", "minimax-oauth"]


def test_free_and_auto_models_are_in_the_model_lists():
    openrouter = {model for model, _description in OPENROUTER_MODELS}
    assert {"openrouter/auto", "openrouter/free"} <= openrouter
    assert any(model.endswith(":free") for model in openrouter)
    assert {"openai-fast", "openai"} <= set(_PROVIDER_MODELS["pollinations"])


def test_candidate_profiles_expose_their_auth_hooks():
    from providers import get_provider_profile

    copilot = get_provider_profile("github-copilot-api")
    assert copilot is not None and copilot.auth_handler and copilot.start_device_login
    openrouter = get_provider_profile("openrouter")
    assert openrouter is not None and openrouter.start_pkce_login
