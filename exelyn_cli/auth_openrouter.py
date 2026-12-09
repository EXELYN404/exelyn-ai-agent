"""OpenRouter OAuth PKCE login (``exelyn auth add openrouter --type oauth``).

Contract: https://openrouter.ai/docs/guides/overview/auth/oauth. The browser is sent to
``/auth?callback_url=...&code_challenge=...&code_challenge_method=S256``; the redirect carries
``?code=``; ``POST /api/v1/auth/keys`` swaps ``{code, code_verifier, code_challenge_method}`` for
``{"key": "sk-or-v1-..."}`` — a plain user-controlled API key, no refresh token. OpenRouter echoes no
``state`` parameter, so the CSRF nonce rides in the loopback callback PATH: a redirect to any other
path is a 404 and never reaches the exchange.
"""

from __future__ import annotations

import secrets
import webbrowser
from typing import Any
from urllib.parse import urlencode

from exelyn_cli.auth_constants import (
    OPENROUTER_AUTH_KEYS_URL, OPENROUTER_AUTH_URL, OPENROUTER_OAUTH_DOCS_URL, _openrouter_err, httpx)
from exelyn_cli.auth_device_flow import (
    _bind_loopback_callback_server, _can_open_graphical_browser, _is_remote_session,
    _make_loopback_callback_handler, _pkce_code_challenge, _pkce_code_verifier, _serve_loopback_callback)

_ERROR_BODY_LIMIT = 2048


def _openrouter_exchange_code(code: str, code_verifier: str, *, timeout_seconds: float = 20.0) -> str:
    """Exchange the authorization code for an API key; the key never enters a log or error message."""
    try:
        response = httpx.post(
            OPENROUTER_AUTH_KEYS_URL, json={
                "code": code, "code_verifier": code_verifier, "code_challenge_method": "S256"},
            headers={"Content-Type": "application/json"}, timeout=timeout_seconds)
    except Exception as exc:
        raise _openrouter_err(f"OpenRouter code exchange failed: {exc}", "openrouter_token_exchange_failed") from exc

    if response.status_code == 403:
        raise _openrouter_err(
            "OpenRouter rejected the authorization code (invalid, already used, or older than 10 minutes). "
            "Run the login again.", "openrouter_token_exchange_denied", relogin=True)
    if response.status_code >= 400:
        detail = response.text.strip()[:_ERROR_BODY_LIMIT]
        raise _openrouter_err(
            f"OpenRouter code exchange failed (HTTP {response.status_code})." + (f" Response: {detail}" if detail else ""),
            "openrouter_token_exchange_failed")
    try:
        payload = response.json()
    except ValueError as exc:
        raise _openrouter_err(
            "OpenRouter code exchange returned a non-JSON body.", "openrouter_token_exchange_invalid") from exc
    key = str(payload.get("key") or "").strip() if isinstance(payload, dict) else ""
    if not key:
        raise _openrouter_err(
            "OpenRouter code exchange response did not include a 'key'.", "openrouter_token_exchange_invalid")
    return key


def _openrouter_headless_code(auth_url: str) -> str:
    """Remote/SSH: OpenRouter shows the code on screen when ``callback_url`` is omitted; the user pastes it."""
    from exelyn_cli.secret_prompt import masked_secret_prompt
    print(
        "Remote session detected — using OpenRouter's headless flow.\n"
        f"Open this URL in a browser on any machine, authorize, then paste the code shown:\n  {auth_url}\n")
    code = masked_secret_prompt("Authorization code: ").strip()
    if not code:
        raise _openrouter_err("No authorization code entered.", "openrouter_auth_no_code")
    return code


def _openrouter_loopback_code(auth_url_params: dict[str, str], *, open_browser: bool, timeout_seconds: float) -> str:
    nonce = secrets.token_urlsafe(16)
    path = f"/callback/{nonce}"
    handler_cls, result = _make_loopback_callback_handler(path, display_name="OpenRouter")
    server = _bind_loopback_callback_server(
        "127.0.0.1", 0, handler_cls, err=_openrouter_err, bind_failed_code="openrouter_callback_bind_failed")
    redirect_uri = f"http://127.0.0.1:{server.server_address[1]}{path}"
    auth_url = f"{OPENROUTER_AUTH_URL}?{urlencode({'callback_url': redirect_uri, **auth_url_params})}"

    print(f"Open this URL to authorize EXELYN with OpenRouter:\n  {auth_url}\n\nDocs: {OPENROUTER_OAUTH_DOCS_URL}")
    if open_browser and _can_open_graphical_browser():
        try:
            opened = webbrowser.open(auth_url)
        except Exception:
            opened = False
        print("Browser opened for OpenRouter authorization." if opened
              else "Could not open the browser automatically; use the URL above.")
    print("Waiting for the OpenRouter callback...")
    callback = _serve_loopback_callback(
        server, result, timeout_seconds=timeout_seconds, err=_openrouter_err,
        timeout_code="openrouter_callback_timeout")
    if callback.get("error"):
        raise _openrouter_err(
            f"OpenRouter authorization failed: {callback.get('error_description') or callback['error']}",
            "openrouter_auth_denied")
    code = str(callback.get("code") or "").strip()
    if not code:
        raise _openrouter_err("OpenRouter callback did not carry an authorization code.", "openrouter_auth_no_code")
    return code


def _openrouter_pkce_login(*, open_browser: bool = True, timeout_seconds: float = 300.0) -> dict[str, Any]:
    """Run the PKCE flow and return ``{"api_key": ...}`` for the credential-pool add path."""
    code_verifier = _pkce_code_verifier()
    params = {"code_challenge": _pkce_code_challenge(code_verifier), "code_challenge_method": "S256"}
    if _is_remote_session():
        code = _openrouter_headless_code(f"{OPENROUTER_AUTH_URL}?{urlencode({**params, 'key_label': 'exelyn-agent'})}")
    else:
        code = _openrouter_loopback_code(params, open_browser=open_browser, timeout_seconds=timeout_seconds)
    print("Exchanging the authorization code for an OpenRouter API key...")
    return {"api_key": _openrouter_exchange_code(code, code_verifier)}


def save_openrouter_api_key(api_key: str, *, label: str = "OpenRouter browser sign-in") -> str:
    """Persist a PKCE-minted key in the OpenRouter credential pool and return its label."""
    import uuid
    from agent.credential_pool import AUTH_TYPE_API_KEY, PooledCredential, load_pool
    from exelyn_constants import OPENROUTER_BASE_URL

    token = str(api_key or "").strip()
    if not token:
        raise _openrouter_err("OpenRouter returned an empty key.", "openrouter_token_exchange_invalid")
    pool = load_pool("openrouter")
    entry = pool.add_entry(PooledCredential(
        provider="openrouter", id=uuid.uuid4().hex[:6], label=label,
        auth_type=AUTH_TYPE_API_KEY, priority=0, source="manual:openrouter_pkce",
        access_token=token, base_url=OPENROUTER_BASE_URL))
    return entry.label or label


class OpenRouterPKCESession:
    """In-app (Desktop/Web) OpenRouter PKCE session.

    OpenRouter has no token endpoint: the callback code is traded for a permanent
    API key, so the session returns that key as ``access_token`` and the caller
    stores it through :func:`save_openrouter_api_key`.
    """

    poll_interval = 2

    def __init__(self) -> None:
        import threading

        from exelyn_cli.auth_device_flow import (
            _bind_loopback_callback_server, _make_loopback_callback_handler,
            _pkce_code_challenge, _pkce_code_verifier)

        self._lock = threading.Lock()
        self._exchanged = False
        self._serving = False
        self._verifier = _pkce_code_verifier()
        nonce = secrets.token_urlsafe(16)
        path = f"/callback/{nonce}"
        handler_cls, self._result = _make_loopback_callback_handler(path, display_name="OpenRouter")
        self._server = _bind_loopback_callback_server(
            "127.0.0.1", 0, handler_cls, err=_openrouter_err, bind_failed_code="openrouter_callback_bind_failed")
        self.redirect_uri = f"http://127.0.0.1:{self._server.server_address[1]}{path}"
        params = {
            "callback_url": self.redirect_uri,
            "code_challenge": _pkce_code_challenge(self._verifier),
            "code_challenge_method": "S256",
        }
        self.auth_url = f"{OPENROUTER_AUTH_URL}?{urlencode(params)}"
        self.expires_in = 600

    def _exchange(self, code: str) -> dict[str, Any]:
        import time

        with self._lock:
            if self._exchanged:
                raise _openrouter_err("Authorization code was already exchanged.", "oauth_already_exchanged")
            self._exchanged = True
        key = _openrouter_exchange_code(code, self._verifier)
        return {"access_token": key, "refresh_token": None, "expires_at_ms": None,
                "last_refresh": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}

    def wait_for_callback(self, *, cancelled: Any = None, manual_callback_reader: Any = None,
                          allow_stdin_paste: bool = False) -> dict[str, Any] | None:
        from exelyn_cli.auth_device_flow import _serve_loopback_callback

        del cancelled, manual_callback_reader, allow_stdin_paste
        self._serving = True
        try:
            callback = _serve_loopback_callback(
                self._server, self._result, timeout_seconds=self.expires_in, err=_openrouter_err,
                timeout_code="openrouter_callback_timeout")
        finally:
            self._serving = False
        if callback is None:
            return None
        if callback.get("error"):
            raise _openrouter_err(
                f"OpenRouter authorization failed: {callback.get('error_description') or callback['error']}",
                "openrouter_auth_denied")
        code = str(callback.get("code") or "").strip()
        if not code:
            raise _openrouter_err("OpenRouter callback did not carry an authorization code.", "openrouter_auth_no_code")
        return self._exchange(code)

    def submit_code(self, code: str) -> dict[str, Any]:
        from urllib.parse import parse_qs, urlparse

        raw = str(code or "").strip()
        if "code=" in raw:
            raw = str((parse_qs(urlparse(raw).query).get("code") or [""])[0]).strip()
        if not raw:
            raise _openrouter_err("No authorization code entered.", "openrouter_auth_no_code")
        return self._exchange(raw)

    def close(self) -> None:
        import contextlib

        if self._serving:
            with contextlib.suppress(Exception):
                self._server.shutdown()
        with contextlib.suppress(Exception):
            self._server.server_close()


def start_openrouter_pkce_session() -> dict[str, Any]:
    """Profile hook payload: the session plus the saver the web/desktop router calls on success."""
    def _on_complete(tokens: dict[str, Any]) -> dict[str, Any]:
        save_openrouter_api_key(str(tokens.get("access_token") or ""))
        return {}

    return {"session": OpenRouterPKCESession(), "on_complete": _on_complete}


def _openrouter_pconfig():
    """OpenRouter is absent from PROVIDER_REGISTRY (its model flow synthesizes this same pconfig)."""
    from exelyn_cli.auth import ProviderConfig

    return ProviderConfig(id="openrouter", name="OpenRouter", auth_type="api_key", api_key_env_vars=("OPENROUTER_API_KEY",))


def get_openrouter_auth_status() -> dict[str, Any]:
    """``exelyn auth status openrouter``: the API-key resolution every registry provider gets, the env
    var, then the credential pool a ``exelyn auth add openrouter`` key lands in."""
    from exelyn_cli.auth import get_api_key_provider_status

    return get_api_key_provider_status("openrouter", _openrouter_pconfig())


def resolve_openrouter_api_key() -> str:
    """The OpenRouter key that resolution finds (env var, then the credential pool), or ``""``."""
    from exelyn_cli.auth import _resolve_api_key_provider_secret

    return _resolve_api_key_provider_secret("openrouter", _openrouter_pconfig())[0]
