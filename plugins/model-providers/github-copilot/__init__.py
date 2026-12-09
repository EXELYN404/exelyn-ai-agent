"""GitHub Copilot provider — GitHub device sign-in and the Copilot API.

The pool stores the GitHub OAuth token (``gho_``/``ghu_``) or a fine-grained PAT;
the Copilot API needs a short-lived IDE token, so ``prepare_pool_entry`` and
``resolve_api_key_secret`` exchange it at request time and cache the result.
Classic ``ghp_`` tokens are rejected by Copilot and stay invalid here too.
"""

from __future__ import annotations

import json
import logging
import time
import urllib.parse
import urllib.request
import uuid
from pathlib import Path
from typing import Any, Optional

from providers import register_provider
from providers.base import ProviderProfile

logger = logging.getLogger(__name__)

COPILOT_BASE_URL = "https://api.githubcopilot.com"
COPILOT_MODELS_URL = f"{COPILOT_BASE_URL}/models"
COPILOT_EXCHANGE_URL = "https://api.github.com/copilot_internal/v2/token"
COPILOT_OAUTH_CLIENT_ID = "Iv1.b507a08c87ecfe98"
COPILOT_ENV_VARS = ("COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN")
_SUPPORTED_PREFIXES = ("gho_", "ghu_", "github_pat_")
_PAT_PREFIX = "github_pat_"
_DEVICE_CODE_EXPIRES_IN = 900
_POLL_SAFETY_MARGIN = 3
_EDITOR_VERSION = "vscode/1.104.1"
_EDITOR_PLUGIN_VERSION = "copilot-chat/0.26.7"
_GITHUB_API_VERSION = "2026-08-01"
_STATIC_MODELS = ("gpt-5.5", "gpt-5.4", "gpt-5.4-mini")
_jwt_cache: dict[str, tuple[str, float, str | None]] = {}


def _secret(name: str) -> str:
    try:
        from exelyn_cli.config import get_env_value_prefer_dotenv

        return (get_env_value_prefer_dotenv(name) or "").strip()
    except (ImportError, OSError, ValueError, TypeError):
        return ""


def validate_copilot_token(token: str) -> tuple[bool, str]:
    token = (token or "").strip()
    if not token:
        return False, "Empty token"
    if not token.startswith(_SUPPORTED_PREFIXES):
        return False, (
            "Unsupported GitHub token for Copilot. Use a `gho_`/`ghu_` OAuth token "
            "from `exelyn auth add github-copilot-api` or a `github_pat_` token with Copilot Requests permission."
        )
    return True, "OK"


def _post_form(url: str, fields: dict[str, str], timeout: float = 15.0) -> dict[str, Any]:
    req = urllib.request.Request(
        url,
        data=urllib.parse.urlencode(fields).encode(),
        headers={
            "Accept": "application/json",
            "Content-Type": "application/x-www-form-urlencoded",
            "User-Agent": "EXELYNAgent/1.0",
        },
    )
    with urllib.request.urlopen(req, timeout=timeout) as response:
        return json.loads(response.read(65536).decode())


def copilot_device_code_login(*, timeout_seconds: float = 300.0) -> Optional[str]:
    """Run GitHub's OAuth device flow and return the GitHub token."""
    try:
        start = _post_form(
            "https://github.com/login/device/code",
            {"client_id": COPILOT_OAUTH_CLIENT_ID, "scope": "read:user"},
        )
    except (OSError, ValueError, TypeError) as exc:
        print(f"  ✗ Could not start GitHub device sign-in: {exc}")
        return None
    device_code = str(start.get("device_code") or "")
    user_code = str(start.get("user_code") or "")
    if not device_code or not user_code:
        print("  ✗ GitHub did not return a device code.")
        return None
    url = str(start.get("verification_uri") or "https://github.com/login/device")
    interval = max(int(start.get("interval") or 5), 1)
    print(f"\n  Open this URL in your browser: {url}\n  Enter this code: {user_code}\n")
    print("  Waiting for authorization...", end="", flush=True)
    deadline = time.monotonic() + timeout_seconds
    fields = {
        "client_id": COPILOT_OAUTH_CLIENT_ID,
        "device_code": device_code,
        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
    }
    while time.monotonic() < deadline:
        time.sleep(interval + _POLL_SAFETY_MARGIN)
        try:
            result = _post_form("https://github.com/login/oauth/access_token", fields, 10)
        except (OSError, ValueError, TypeError):
            print(".", end="", flush=True)
            continue
        if result.get("access_token"):
            print(" ✓")
            return str(result["access_token"])
        error = str(result.get("error") or "")
        if error == "slow_down":
            interval = int(result.get("interval") or interval + 5)
        if error in ("authorization_pending", "slow_down"):
            print(".", end="", flush=True)
            continue
        if error:
            message = "Device code expired." if error == "expired_token" else (
                "Authorization was denied." if error == "access_denied" else f"Authorization failed: {error}")
            print(f"\n  ✗ {message}")
            return None
    print("\n  ✗ Timed out waiting for GitHub authorization.")
    return None


def _load_cached(token: str) -> tuple[str, float, str | None] | None:
    cached = _jwt_cache.get(token)
    if cached and cached[1] > time.time() + 120:
        return cached
    return None


def _exchange_token(raw_token: str) -> tuple[str, str | None]:
    """Return ``(copilot_api_token, base_url)``; a fine-grained PAT is its own bearer."""
    raw_token = (raw_token or "").strip()
    if not raw_token:
        return "", None
    if raw_token.startswith(_PAT_PREFIX):
        return raw_token, None
    cached = _load_cached(raw_token)
    if cached:
        return cached[0], cached[2]
    req = urllib.request.Request(
        COPILOT_EXCHANGE_URL,
        headers={
            "Authorization": f"Bearer {raw_token}",
            "Accept": "application/json",
            "Editor-Version": _EDITOR_VERSION,
            "Editor-Plugin-Version": _EDITOR_PLUGIN_VERSION,
            "User-Agent": "GitHubCopilotChat/0.26.7",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=20) as response:
            payload = json.loads(response.read(65536).decode())
    except (OSError, ValueError, TypeError) as exc:
        logger.debug("Copilot token exchange failed: %s", exc)
        return raw_token, None
    api_token = str(payload.get("token") or "").strip()
    if not api_token:
        return raw_token, None
    expires_at = float(payload.get("expires_at") or 0) or (time.time() + 1800)
    base_url = ""
    endpoints = payload.get("endpoints")
    if isinstance(endpoints, dict):
        base_url = str(endpoints.get("api") or "").strip().rstrip("/")
    _jwt_cache[raw_token] = (api_token, expires_at, base_url or None)
    return api_token, base_url or None


def _env_token() -> tuple[str, str]:
    """First supported Copilot token in the environment: ``(token, variable)``."""
    for var in COPILOT_ENV_VARS:
        token = _secret(var)
        if token and validate_copilot_token(token)[0]:
            return token, var
    return "", ""


def _pool_token() -> str:
    try:
        from agent.credential_pool import load_pool

        entry = load_pool("github-copilot-api").peek()
        return str(getattr(entry, "access_token", "") or "").strip() if entry else ""
    except (ImportError, OSError, ValueError, TypeError):
        return ""


def copilot_auth_handler(action: str, args: Any = None) -> bool:
    """``exelyn auth add github-copilot-api``: GitHub device sign-in, stored as a pool row."""
    if action != "add":
        return False
    token = copilot_device_code_login()
    if not token:
        raise SystemExit("GitHub sign-in did not complete; nothing was saved.")
    from agent.credential_pool import AUTH_TYPE_API_KEY, PooledCredential, load_pool

    pool = load_pool("github-copilot-api")
    label = (getattr(args, "label", None) or "").strip() or f"github-device-{len(pool.entries()) + 1}"
    pool.add_entry(PooledCredential(
        provider="github-copilot-api", id=uuid.uuid4().hex[:6], label=label,
        auth_type=AUTH_TYPE_API_KEY, priority=0, source="manual:device_code",
        access_token=token, base_url=COPILOT_BASE_URL))
    print(f'Added GitHub Copilot credential #{len(pool.entries())}: "{label}"')
    return True


def start_device_login() -> dict[str, Any]:
    """First half of the in-app GitHub device sign-in (Desktop / Web card)."""
    data = _post_form(
        "https://github.com/login/device/code",
        {"client_id": COPILOT_OAUTH_CLIENT_ID, "scope": "read:user"},
    )
    device_code, user_code = str(data.get("device_code") or ""), str(data.get("user_code") or "")
    if not device_code or not user_code:
        raise RuntimeError("GitHub did not return a device code.")
    interval = max(int(data.get("interval") or 5), 1)
    return {
        "user_code": user_code,
        "verification_url": str(data.get("verification_uri") or "https://github.com/login/device"),
        "expires_in": int(data.get("expires_in") or _DEVICE_CODE_EXPIRES_IN),
        "interval": interval + _POLL_SAFETY_MARGIN,
        "state": {"device_code": device_code, "interval": interval},
    }


def poll_device_login(state: dict[str, Any]) -> dict[str, Any]:
    """One in-app poll; a transport blip is a pending tick, as in the CLI flow."""
    fields = {
        "client_id": COPILOT_OAUTH_CLIENT_ID,
        "device_code": state["device_code"],
        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
    }
    try:
        result = _post_form("https://github.com/login/oauth/access_token", fields, 10)
    except (OSError, ValueError):
        return {"status": "pending"}
    if result.get("access_token"):
        return {"status": "approved", "credential": result["access_token"]}
    error = str(result.get("error") or "")
    if not error or error == "authorization_pending":
        return {"status": "pending"}
    if error == "slow_down":
        interval = int(result.get("interval") or state.get("interval") or 1) + 5
        return {"status": "pending", "interval": interval + _POLL_SAFETY_MARGIN,
                "state": {**state, "interval": interval}}
    if error == "expired_token":
        return {"status": "expired", "message": "Device code expired. Please try again."}
    if error == "access_denied":
        return {"status": "denied", "message": "Authorization was denied."}
    return {"status": "error", "message": f"Authorization failed: {error}"}


def save_device_login(token: str) -> None:
    """Persist an in-app device-login token where the CLI sign-in reads it."""
    from exelyn_cli.config import save_env_value

    save_env_value("COPILOT_GITHUB_TOKEN", str(token).strip())


def copilot_account_status() -> dict[str, Any]:
    """Subprocess-free status for the Accounts card."""
    token, source = _env_token()
    if not token:
        token, source = _pool_token(), ("Credential pool" if _pool_token() else "")
    return {"logged_in": bool(token), "source": source or None,
            "source_label": source or None, "token_preview": None, "expires_at": None}


class CopilotProfile(ProviderProfile):
    """GitHub Copilot on the OpenAI-compatible Copilot API."""

    def prepare_pool_entry(self, entry: Any, api_key: str) -> str:
        return _exchange_token(api_key)[0] or api_key

    def resolve_api_key_secret(self) -> tuple[str, str] | None:
        token, source = _env_token()
        if not token:
            token = _pool_token()
            source = "credential_pool:github-copilot-api" if token else ""
        if not token:
            return "", ""
        return _exchange_token(token)[0] or token, source

    def fetch_models(
        self, *, api_key: str | None = None, base_url: str | None = None, timeout: float = 8.0
    ) -> list[str] | None:
        if not api_key:
            resolved = self.resolve_api_key_secret() or ("", "")
            token = resolved[0]
        else:
            token = api_key
        if not token:
            return None
        req = urllib.request.Request(
            COPILOT_MODELS_URL,
            headers={
                "Authorization": f"Bearer {token}",
                "Accept": "application/json",
                "Editor-Version": _EDITOR_VERSION,
                "Editor-Plugin-Version": _EDITOR_PLUGIN_VERSION,
                "Copilot-Integration-Id": "vscode-chat",
                "X-GitHub-Api-Version": _GITHUB_API_VERSION,
                "User-Agent": "GitHubCopilotChat/0.26.7",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=timeout) as response:
                payload = json.loads(response.read(1_000_000).decode())
        except (OSError, ValueError, TypeError) as exc:
            logger.debug("fetch_models(copilot): %s", exc)
            return None
        items = payload.get("data") if isinstance(payload, dict) else payload
        if not isinstance(items, list):
            return None
        return [str(item.get("id")) for item in items if isinstance(item, dict) and item.get("id")] or None


copilot = CopilotProfile(
    name="github-copilot-api",
    display_name="GitHub Copilot",
    description="GitHub Copilot — device sign-in with your GitHub account (gho_ token)",
    signup_url="https://github.com/features/copilot",
    env_vars=COPILOT_ENV_VARS,
    base_url=COPILOT_BASE_URL,
    models_url=COPILOT_MODELS_URL,
    auth_type="oauth_device_code",
    fallback_models=_STATIC_MODELS,
    default_aux_model="gpt-5.4",
    auth_handler=copilot_auth_handler,
    account_card={"name": "GitHub Copilot", "docs_url": "https://docs.github.com/en/copilot"},
    account_status=copilot_account_status,
    start_device_login=start_device_login,
    poll_device_login=poll_device_login,
    save_device_login=save_device_login,
    default_headers={
        "Editor-Version": _EDITOR_VERSION,
        "Editor-Plugin-Version": _EDITOR_PLUGIN_VERSION,
        "Copilot-Integration-Id": "vscode-chat",
        "X-GitHub-Api-Version": _GITHUB_API_VERSION,
        "User-Agent": "GitHubCopilotChat/0.26.7",
    },
)

register_provider(copilot)
