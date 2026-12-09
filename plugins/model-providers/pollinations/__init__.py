"""Pollinations.ai text provider — no account and no API key required.

The anonymous text endpoint exposes a small free catalog; an optional
``POLLINATIONS_API_KEY`` unlocks the wider ``gen.pollinations.ai`` catalog.
The default models are the free anonymous models, so selecting this provider
works immediately after install.
"""

from __future__ import annotations

import json
import logging
import urllib.request
from typing import Any

from providers import register_provider
from providers.base import ProviderProfile

logger = logging.getLogger(__name__)

POLLINATIONS_BASE_URL = "https://text.pollinations.ai/openai"
POLLINATIONS_MODELS_URL = "https://text.pollinations.ai/models"
_FREE_MODELS = ("openai-fast", "openai")


class PollinationsProfile(ProviderProfile):
    """Keyless text inference through Pollinations.ai."""

    def resolve_api_key_secret(self) -> tuple[str, str] | None:
        """Return the optional key, or the keyless placeholder the runtime sends."""
        try:
            from exelyn_cli.config import get_env_value_prefer_dotenv

            key = (get_env_value_prefer_dotenv("POLLINATIONS_API_KEY") or "").strip()
        except (ImportError, OSError, ValueError, TypeError):
            key = ""
        return (key or "no-key-required", "POLLINATIONS_API_KEY" if key else "keyless")

    def fetch_models(
        self, *, api_key: str | None = None, base_url: str | None = None, timeout: float = 8.0
    ) -> list[str] | None:
        """Read the public anonymous catalog, including aliases such as ``openai``."""
        try:
            req = urllib.request.Request(
                POLLINATIONS_MODELS_URL, headers={"Accept": "application/json", "User-Agent": "exelyn-cli"})
            with urllib.request.urlopen(req, timeout=timeout) as response:
                payload = json.loads(response.read().decode())
        except (OSError, ValueError, TypeError) as exc:
            logger.debug("fetch_models(pollinations): %s", exc)
            return None
        if not isinstance(payload, list):
            return None
        models: list[str] = []
        for item in payload:
            if not isinstance(item, dict):
                continue
            for name in (item.get("name"), *(item.get("aliases") or [])):
                if isinstance(name, str) and name.strip() and name.strip() not in models:
                    models.append(name.strip())
        return models or None

    def build_extra_body(self, **_: Any) -> dict[str, Any]:
        return {}


pollinations = PollinationsProfile(
    name="pollinations",
    aliases=("pollinations.ai", "pollinations-ai", "poll"),
    display_name="Pollinations.ai",
    description="Pollinations.ai — free keyless text models (optional API key unlocks more)",
    signup_url="https://pollinations.ai",
    env_vars=("POLLINATIONS_API_KEY",),
    base_url=POLLINATIONS_BASE_URL,
    models_url=POLLINATIONS_MODELS_URL,
    fallback_models=_FREE_MODELS,
    default_aux_model="openai-fast",
)

register_provider(pollinations)
