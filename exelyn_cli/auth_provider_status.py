"""Bespoke auth-status builders for providers whose credentials are not a plain key."""

from __future__ import annotations

from typing import Any


def get_pollinations_auth_status() -> dict[str, Any]:
    """Pollinations works anonymously, so it is configured even without a key."""
    from exelyn_cli.config import get_env_value_prefer_dotenv

    key = (get_env_value_prefer_dotenv("POLLINATIONS_API_KEY") or "").strip()
    return {
        "provider": "pollinations", "configured": True, "logged_in": True,
        "base_url": "https://text.pollinations.ai/openai",
        "source": "POLLINATIONS_API_KEY" if key else "keyless",
        "hint": "" if key else "Using Pollinations' free anonymous tier; add POLLINATIONS_API_KEY for more models.",
    }


def get_copilot_auth_status() -> dict[str, Any]:
    """Accounts-card status for the Copilot provider plugin (env token or pool row)."""
    from providers import get_provider_profile

    profile = get_provider_profile("github-copilot-api")
    status = dict(profile.account_status() or {}) if profile and profile.account_status else {}
    return {"provider": "github-copilot-api", "configured": True, "base_url": "https://api.githubcopilot.com",
            "logged_in": bool(status.get("logged_in")), **status}
