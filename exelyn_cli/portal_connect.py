"""Connect EXELYN Portal, Kilo Code, and OpenCode from the CLI or web GUI.

EXELYN Portal supports two routes: the browser device-authorization flow
(``/api/auth/device/code`` + ``/api/auth/device/token``) and a direct
``sk-exelyn-...`` API key.  Hermes Portal keeps its original device-code OAuth
flow, and Kilo Code and OpenCode are API-key gateways.  Both API-key portals
try keys already stored by their official local clients before prompting.
"""

from __future__ import annotations

import json
import os
import time
import urllib.error
import urllib.request
from datetime import UTC, datetime, timedelta
from typing import Any, Callable, Optional

from exelyn_cli.auth_constants import (
    EXELYN_AGENT_CLIENT_NAME,
    EXELYN_DEVICE_CODE_PATH,
    EXELYN_DEVICE_TOKEN_PATH,
)
from exelyn_cli.portal_registry import PortalSpec, active_portal, get_portal
from exelyn_cli.portal_store import portal_is_logged_in, save_portal_state, set_active_portal

USER_AGENT = "EXELYN-AGENT/1.0"
_PENDING_ERRORS = frozenset({
    "authorization_pending", "pending", "slow_down", "authorization_required", "not_yet_approved",
})
_TERMINAL_ERRORS = frozenset({
    "access_denied", "expired_token", "invalid_grant", "invalid_device_code", "denied",
})


class PortalError(RuntimeError):
    """A portal request failed.  ``payload`` keeps the parsed error body."""

    def __init__(self, message: str, *, code: str = "", status: int = 0, payload: Any = None) -> None:
        super().__init__(message)
        self.code = code
        self.status = status
        self.payload = payload


def _env(name: str) -> str:
    if not name:
        return ""
    try:
        from exelyn_cli.config import get_env_value_prefer_dotenv

        value = get_env_value_prefer_dotenv(name)
    except Exception:
        value = os.environ.get(name)
    return str(value or "").strip()


def _first_env(*names: str) -> str:
    for name in names:
        value = _env(name)
        if value:
            return value
    return ""


def portal_base_url(spec: PortalSpec) -> str:
    if spec.id == "exelyn":
        return (_env("EXELYN_PORTAL_BASE_URL") or spec.portal_url).rstrip("/")
    if spec.id == "kilocode":
        return (_env("KILOCODE_PORTAL_URL") or spec.portal_url).rstrip("/")
    if spec.id == "opencode":
        return (_env("OPENCODE_PORTAL_URL") or spec.portal_url).rstrip("/")
    return spec.portal_url.rstrip("/")


def inference_base_url(spec: PortalSpec) -> str:
    if spec.id == "exelyn":
        return (_env("EXELYN_INFERENCE_BASE_URL") or spec.inference_url).rstrip("/")
    if spec.id == "kilocode":
        return (_env("KILOCODE_BASE_URL") or spec.inference_url).rstrip("/")
    if spec.id == "opencode":
        return (_env("OPENCODE_ZEN_BASE_URL") or spec.inference_url).rstrip("/")
    return spec.inference_url.rstrip("/")


def models_url(spec: PortalSpec) -> str:
    if spec.id == "exelyn":
        return (_env("EXELYN_MODELS_URL") or spec.models_url or f"{inference_base_url(spec)}/models").rstrip("/")
    if spec.id == "kilocode":
        return (_env("KILOCODE_MODELS_URL") or spec.models_url or f"{inference_base_url(spec)}/models").rstrip("/")
    if spec.id == "opencode":
        return (_env("OPENCODE_MODELS_URL") or spec.models_url or f"{inference_base_url(spec)}/models").rstrip("/")
    return (spec.models_url or f"{inference_base_url(spec)}/models").rstrip("/")


def api_key_for(spec: PortalSpec) -> str:
    """Resolve a portal key from the environment or the auth store (never logs it)."""
    value = _first_env(*spec.all_env_vars)
    if value:
        return value
    if spec.provider_id == "exelyn":
        try:
            from exelyn_cli.portal_store import get_portal_state

            return str(get_portal_state(spec.id).get("access_token") or "")
        except Exception:
            return ""
    return ""


def _request_json(
    method: str, url: str, *, api_key: str = "", payload: Any = None, timeout: float = 20.0,
) -> Any:
    headers = {"Accept": "application/json", "User-Agent": USER_AGENT}
    data = None
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"
    if api_key:
        headers["Authorization"] = f"Bearer {api_key}"
    request = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            body = response.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as exc:
        body = exc.read().decode("utf-8", errors="replace")
        parsed: Any = None
        try:
            parsed = json.loads(body) if body else None
        except Exception:
            parsed = None
        message = ""
        code = ""
        if isinstance(parsed, dict):
            message = str(parsed.get("error_description") or parsed.get("message") or parsed.get("error") or "")
            code = str(parsed.get("error") or parsed.get("code") or "")
        raise PortalError(
            message or f"{url} returned HTTP {exc.code}", code=code or "http_error",
            status=int(exc.code), payload=parsed) from exc
    except urllib.error.URLError as exc:
        raise PortalError(f"Could not reach {url}: {exc.reason}", code="network_error") from exc
    if not body.strip():
        return {}
    try:
        return json.loads(body)
    except Exception as exc:
        raise PortalError(f"{url} returned invalid JSON", code="invalid_json") from exc


def _request_form(url: str, *, form: dict[str, Any], timeout: float = 20.0) -> Any:
    import urllib.parse

    data = urllib.parse.urlencode(form).encode("utf-8")
    headers = {
        "Accept": "application/json",
        "Content-Type": "application/x-www-form-urlencoded",
        "User-Agent": USER_AGENT,
    }
    request = urllib.request.Request(url, data=data, headers=headers, method="POST")
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            body = response.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as exc:
        body = exc.read().decode("utf-8", errors="replace")
        parsed: Any = None
        try:
            parsed = json.loads(body) if body else None
        except Exception:
            parsed = None
        message = ""
        code = ""
        if isinstance(parsed, dict):
            message = str(parsed.get("error_description") or parsed.get("message") or parsed.get("error") or "")
            code = str(parsed.get("error") or parsed.get("code") or "")
        raise PortalError(
            message or f"{url} returned HTTP {exc.code}", code=code or "http_error",
            status=int(exc.code), payload=parsed) from exc
    except urllib.error.URLError as exc:
        raise PortalError(f"Could not reach {url}: {exc.reason}", code="network_error") from exc
    if not body.strip():
        return {}
    try:
        return json.loads(body)
    except Exception as exc:
        raise PortalError(f"{url} returned invalid JSON", code="invalid_json") from exc


def _model_ids(payload: Any) -> list[str]:
    rows: Any = payload
    if isinstance(payload, dict):
        for key in ("data", "models", "results", "items"):
            if isinstance(payload.get(key), list):
                rows = payload[key]
                break
        else:
            rows = []
    if not isinstance(rows, list):
        return []
    out: list[str] = []
    for row in rows:
        if isinstance(row, str):
            model_id = row.strip()
        elif isinstance(row, dict):
            model_id = str(row.get("id") or row.get("name") or row.get("model") or "").strip()
        else:
            model_id = ""
        if model_id and model_id not in out:
            out.append(model_id)
    return sorted(out, key=lambda value: value.lower())


def fetch_models(spec: PortalSpec, api_key: str | None = None, *, timeout: float = 20.0) -> list[str]:
    key = (api_key if api_key is not None else api_key_for(spec)).strip()
    if not key:
        raise PortalError(f"No API key is configured for {spec.label}.", code="missing_api_key")
    payload = _request_json("GET", models_url(spec), api_key=key, timeout=timeout)
    return _model_ids(payload)


def validate_api_key(spec: PortalSpec, api_key: str, *, timeout: float = 20.0) -> list[str]:
    key = str(api_key or "").strip()
    if not key:
        raise PortalError("API key is required.", code="missing_api_key")
    if spec.key_prefix and not key.startswith(spec.key_prefix):
        raise PortalError(
            f"{spec.label} keys start with {spec.key_prefix}.", code="invalid_key_prefix")
    try:
        return fetch_models(spec, key, timeout=timeout)
    except PortalError as exc:
        if exc.code == "invalid_key_prefix":
            raise
        raise PortalError(
            f"{spec.label} rejected the key: {exc}", code=exc.code or "invalid_api_key",
            status=exc.status, payload=exc.payload) from exc


def start_device_flow(spec: PortalSpec, *, timeout: float = 20.0) -> dict[str, Any]:
    if spec.auth_kind not in {"device", "legacy_device"}:
        raise PortalError(f"{spec.label} does not use browser device authorization.", code="unsupported_flow")
    base = portal_base_url(spec)
    code_path = spec.device_code_path or EXELYN_DEVICE_CODE_PATH
    if spec.device_request_style == "form":
        data = _request_form(
            f"{base}{code_path}",
            form={"client_id": spec.client_id, "scope": spec.scope}, timeout=timeout)
    else:
        data = _request_json(
            "POST", f"{base}{code_path}",
            payload={"client_name": EXELYN_AGENT_CLIENT_NAME, "scope": spec.scope}, timeout=timeout)
    if not isinstance(data, dict):
        raise PortalError("The device-code endpoint returned an unexpected response.", code="invalid_response")
    device_code = str(data.get("device_code") or data.get("deviceCode") or "").strip()
    user_code = str(data.get("user_code") or data.get("userCode") or data.get("code") or "").strip()
    verification_uri = str(
        data.get("verification_uri") or data.get("verification_url") or data.get("verificationUri") or ""
    ).strip()
    complete = str(
        data.get("verification_uri_complete") or data.get("verification_url_complete") or ""
    ).strip()
    if not complete:
        if verification_uri:
            separator = "&" if "?" in verification_uri else "?"
            complete = f"{verification_uri}{separator}code={user_code}"
        else:
            complete = f"{base}/connect?code={user_code}"
    if not device_code or not user_code:
        raise PortalError("The device-code response did not include a device code.", code="invalid_response")
    try:
        expires_in = max(30, int(data.get("expires_in") or 900))
    except (TypeError, ValueError):
        expires_in = 900
    try:
        interval = max(1, int(data.get("interval") or 5))
    except (TypeError, ValueError):
        interval = 5
    return {
        "portal_id": spec.id,
        "label": spec.label,
        "device_code": device_code,
        "user_code": user_code,
        "verification_uri": verification_uri or f"{base}/connect",
        "verification_uri_complete": complete,
        "expires_in": expires_in,
        "interval": interval,
    }


def _approved_result(spec: PortalSpec, data: dict[str, Any], token: str, *, timeout: float) -> dict[str, Any]:
    base_url = str(
        data.get("base_url") or data.get("inference_base_url") or data.get("inference_url") or inference_base_url(spec)
    ).rstrip("/")
    auth_method = "legacy_device" if spec.auth_kind == "legacy_device" else "device"
    save_api_key(spec, token, base_url=base_url, auth_method=auth_method)
    if spec.auth_kind == "legacy_device":
        try:
            from exelyn_cli.portal_store import get_portal_state

            state = get_portal_state(spec.id)
            try:
                expires_at = (datetime.now(UTC) + timedelta(seconds=int(data.get("expires_in") or 0))).isoformat()
            except (TypeError, ValueError):
                expires_at = None
            state.update({
                "portal_base_url": portal_base_url(spec),
                "client_id": spec.client_id,
                "scope": data.get("scope") or spec.scope,
                "token_type": data.get("token_type", "Bearer"),
                "refresh_token": data.get("refresh_token"),
                "expires_at": expires_at,
                "source": "legacy_portal",
            })
            save_portal_state(spec.id, state)
        except Exception:
            pass
    try:
        models = fetch_models(spec, token, timeout=timeout)
    except PortalError:
        models = []
    return {
        "status": "approved", "portal_id": spec.id, "access_token": token,
        "base_url": base_url, "models": models,
    }


def poll_device_flow(
    spec: PortalSpec, device_code: str, *, timeout: float = 20.0,
) -> dict[str, Any]:
    base = portal_base_url(spec)
    token_path = spec.device_token_path or EXELYN_DEVICE_TOKEN_PATH
    try:
        if spec.device_request_style == "form":
            data = _request_form(
                f"{base}{token_path}",
                form={
                    "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
                    "client_id": spec.client_id,
                    "device_code": device_code,
                }, timeout=timeout)
        else:
            data = _request_json(
                "POST", f"{base}{token_path}",
                payload={"device_code": device_code}, timeout=timeout)
    except PortalError as exc:
        payload = exc.payload if isinstance(exc.payload, dict) else {}
        error = str(payload.get("error") or payload.get("status") or exc.code or "").lower()
        if error in _PENDING_ERRORS:
            return {"status": "pending", "error": error, "interval": payload.get("interval")}
        raise
    if not isinstance(data, dict):
        raise PortalError("The token endpoint returned an unexpected response.", code="invalid_response")
    token = str(data.get("access_token") or data.get("token") or data.get("api_key") or "").strip()
    if token:
        return _approved_result(spec, data, token, timeout=timeout)
    error = str(data.get("error") or data.get("status") or "").lower()
    if error in _PENDING_ERRORS or data.get("approved") is False:
        return {"status": "pending", "error": error or "authorization_pending", "interval": data.get("interval")}
    if error in _TERMINAL_ERRORS:
        raise PortalError(
            str(data.get("error_description") or data.get("message") or "Authorization was not approved."),
            code=error, payload=data)
    raise PortalError(
        str(data.get("error_description") or data.get("message") or "The token endpoint did not return a key."),
        code=error or "invalid_response", payload=data)


def print_device_panel(info: dict[str, Any]) -> None:
    """Print a clean device-code panel; rich is used when available."""
    code = info["user_code"]
    url = info["verification_uri_complete"]
    try:
        from rich.console import Console
        from rich.panel import Panel
        from rich.text import Text

        body = Text()
        body.append("Open this URL and approve the request:\n", style="dim")
        body.append(f"{url}\n\n", style="cyan underline")
        body.append("Verification code\n", style="dim")
        body.append(f"{code}\n", style="bold white")
        body.append(f"Waiting for approval… (expires in {info['expires_in']}s)", style="dim")
        Console().print(Panel(body, title="[bold cyan]EXELYN Portal[/]", border_style="cyan", padding=(1, 2)))
    except Exception:
        line = "─" * 58
        print(f"\n┌{line}┐")
        print(f"│  EXELYN Portal device authorization{' ' * 20}│")
        print(f"├{line}┤")
        print(f"│  URL:  {url[:70]:<70}│")
        print(f"│  Code: {code:<70}│")
        print(f"│  Waiting for approval (expires in {info['expires_in']}s){' ' * 14}│")
        print(f"└{line}┘\n")


def _open_browser(url: str) -> None:
    try:
        import webbrowser

        webbrowser.open(url)
    except Exception:
        pass


def poll_device_login(
    spec: PortalSpec, *, open_browser: bool = True, timeout: float = 20.0,
    on_verification: Optional[Callable[[dict[str, Any]], None]] = None,
    on_pending: Optional[Callable[[dict[str, Any]], None]] = None,
) -> dict[str, Any]:
    info = start_device_flow(spec, timeout=timeout)
    print_device_panel(info)
    if on_verification is not None:
        on_verification(info)
    if open_browser:
        _open_browser(info["verification_uri_complete"])
    deadline = time.monotonic() + info["expires_in"]
    interval = info["interval"]
    while time.monotonic() < deadline:
        time.sleep(interval)
        result = poll_device_flow(spec, info["device_code"], timeout=timeout)
        if result.get("status") == "approved":
            return result
        if on_pending is not None:
            on_pending(result)
        try:
            interval = max(1, int(result.get("interval") or interval))
        except (TypeError, ValueError):
            pass
    raise PortalError("The device authorization request expired. Run the login again.", code="expired_token")


def _now_iso() -> str:
    return datetime.now(UTC).isoformat()


def save_api_key(
    spec: PortalSpec, api_key: str, *, base_url: str | None = None, auth_method: str = "api_key",
    default_model: str | None = None,
) -> dict[str, Any]:
    """Persist a portal key in ``~/.exelyn/.env`` and route the provider at it."""
    key = str(api_key or "").strip()
    if not key:
        raise PortalError("API key is required.", code="missing_api_key")
    if auth_method == "api_key" and spec.key_prefix and not key.startswith(spec.key_prefix):
        raise PortalError(f"{spec.label} keys start with {spec.key_prefix}.", code="invalid_key_prefix")
    resolved_base = (base_url or inference_base_url(spec)).rstrip("/")

    from exelyn_cli.config import save_env_value

    save_env_value(spec.env_var, key)

    if spec.provider_id == "exelyn":
        state = {
            "portal_id": spec.id, "provider": "exelyn", "auth_method": auth_method,
            "access_token": key, "token_type": "Bearer", "client_id": spec.client_id,
            "scope": spec.scope, "portal_base_url": portal_base_url(spec),
            "inference_base_url": resolved_base, "obtained_at": _now_iso(),
            "expires_at": None, "refresh_token": None, "source": "exelyn_portal",
        }
        save_portal_state(spec.id, state)
    else:
        save_portal_state(spec.id, {
            "portal_id": spec.id, "provider": spec.provider_id, "auth_method": "api_key",
            "inference_base_url": resolved_base, "obtained_at": _now_iso(),
        })
    set_active_portal(spec.id)

    if default_model:
        try:
            from exelyn_cli.auth import _update_config_for_provider

            _update_config_for_provider(spec.provider_id, resolved_base, default_model=default_model)
        except Exception:
            pass
    return {"portal_id": spec.id, "provider_id": spec.provider_id, "base_url": resolved_base}


def connect_with_api_key(
    portal_id: str, api_key: str, *, validate: bool = True, default_model: str | None = None,
) -> dict[str, Any]:
    spec = get_portal(portal_id)
    if spec is None:
        raise PortalError(f"Unknown portal: {portal_id}", code="unknown_portal")
    if not spec.api_key_supported:
        raise PortalError(
            f"{spec.label} uses browser approval, not an API key.", code="unsupported_flow")
    models = validate_api_key(spec, api_key) if validate else []
    saved = save_api_key(spec, api_key, default_model=default_model)
    return {"ok": True, "portal": spec.id, "label": spec.label, **saved, "models": models}


def _ask_key(spec: PortalSpec) -> str:
    prompt = f"  {spec.label} API key"
    if spec.key_prefix:
        prompt += f" ({spec.key_prefix}…)"
    prompt += ": "
    try:
        import getpass

        return getpass.getpass(prompt).strip()
    except Exception:
        return input(prompt).strip()


def _ask_choice(title: str, choices: list[str], default: int = 0) -> int:
    try:
        from exelyn_cli.setup import is_noninteractive, prompt_choice

        if is_noninteractive():
            return default
        return prompt_choice(title, choices, default)
    except Exception:
        print(title)
        for index, choice in enumerate(choices, 1):
            print(f"  {index}. {choice}")
        try:
            raw = input(f"  Choice [{default + 1}]: ").strip()
        except (EOFError, KeyboardInterrupt):
            return default
        try:
            return max(0, min(len(choices) - 1, int(raw or default + 1) - 1))
        except ValueError:
            return default


def _normalize_connect_result(spec: PortalSpec, result: dict[str, Any]) -> dict[str, Any]:
    models = list(result.get("models") or [])
    normalized = {
        "ok": True,
        "portal": spec.id,
        "portal_id": spec.id,
        "label": spec.label,
        "provider_id": spec.provider_id,
        "auth_kind": spec.auth_kind,
        "base_url": result.get("base_url") or inference_base_url(spec),
        "models": models,
    }
    normalized.update(result)
    normalized["models"] = models
    return normalized


def _portal_dashboard_url(spec: PortalSpec) -> str:
    return (spec.signup_url or spec.dashboard_url or spec.portal_url or "").strip()


def _open_portal_dashboard(spec: PortalSpec) -> str:
    """Open the portal's key page in the default browser; return the URL."""
    url = _portal_dashboard_url(spec)
    if not url:
        return ""
    try:
        import webbrowser

        webbrowser.open(url, new=2)
    except Exception:
        pass
    return url


def discover_local_credentials(spec: PortalSpec, *, validate: bool = True):
    """Look for a key already stored by the official Kilo Code or OpenCode client."""
    from exelyn_cli.portal_discovery import discover_portal_credentials

    return discover_portal_credentials(spec, validate=validate)


def connect_discovered_credentials(spec: PortalSpec, *, validate: bool = True) -> dict[str, Any] | None:
    """Import the first valid local credential and activate its portal."""
    found = discover_local_credentials(spec, validate=validate)
    if found is None:
        return None
    result = connect_with_api_key(spec.id, found.token, validate=False)
    result.update({
        "models": list(found.models),
        "source": found.source,
        "discovered": True,
    })
    return result


def _legacy_device_login(spec: PortalSpec) -> dict[str, Any]:
    """Run the legacy device-code OAuth flow and persist its state."""
    try:
        from exelyn_cli.auth_exelyn import _exelyn_device_code_login
        from exelyn_cli.auth_constants import AuthError
    except Exception as exc:
        raise PortalError(f"{spec.label} login is unavailable: {exc}", code="legacy_auth_missing") from exc
    try:
        state = _exelyn_device_code_login(
            portal_base_url=portal_base_url(spec),
            inference_base_url=inference_base_url(spec),
            client_id=spec.client_id,
            scope=spec.scope,
        )
    except AuthError as exc:
        raise PortalError(str(exc), code="device_login_failed") from exc
    if not isinstance(state, dict) or not state.get("access_token"):
        raise PortalError(f"{spec.label} did not return an access token.", code="invalid_response")
    state["portal_id"] = spec.id
    save_portal_state(spec.id, state)
    set_active_portal(spec.id)
    try:
        models = fetch_models(spec, state["access_token"])
    except PortalError:
        models = []
    return {"status": "approved", "portal_id": spec.id, "access_token": state["access_token"], "models": models}


def connect_interactive(spec: PortalSpec, *, open_browser: bool = True) -> dict[str, Any]:
    """Connect one portal interactively (browser approval or pasted key)."""
    if spec.auth_kind == "legacy_device":
        result = _legacy_device_login(spec)
        result = _normalize_connect_result(spec, result)
        print(f"  ✓ Connected to {spec.label} ({len(result.get('models') or [])} models)")
        return result
    if spec.auth_kind == "device":
        choice = _ask_choice(
            f"Connect {spec.label}",
            ["Login via browser (approve automatically in EXELYN AI)", "Paste an API key (sk-exelyn-...)"],
            0)
        if choice == 1:
            key = _ask_key(spec)
            result = _normalize_connect_result(spec, connect_with_api_key(spec.id, key))
            print(f"  ✓ Connected to {spec.label} ({len(result.get('models') or [])} models)")
            return result
        result = _normalize_connect_result(spec, poll_device_login(spec, open_browser=open_browser))
        print(f"  ✓ Connected to {spec.label} ({len(result.get('models') or [])} models)")
        return result

    found = connect_discovered_credentials(spec)
    if found is not None:
        found = _normalize_connect_result(spec, found)
        print(f"  ✓ Imported existing {spec.label} key from {found['source']}")
        print(f"  ✓ Connected to {spec.label} ({len(found.get('models') or [])} models)")
        return found

    print(f"  No local {spec.label} key found.")
    if open_browser:
        try:
            from exelyn_cli.setup import is_noninteractive

            interactive = not is_noninteractive()
        except Exception:
            interactive = True
        if interactive:
            url = _open_portal_dashboard(spec)
            if url:
                print(f"  Opened {url} in your browser.")

    key = _ask_key(spec)
    result = _normalize_connect_result(spec, connect_with_api_key(spec.id, key))
    print(f"  ✓ Connected to {spec.label} ({len(result.get('models') or [])} models)")
    return result


def run_portal_model_flow(config: dict[str, Any], current_model: str = "", portal: PortalSpec | None = None) -> str | None:
    """Connect a portal (if needed), fetch its live models, and save the chosen default."""
    spec = portal or active_portal()
    if not portal_is_logged_in(spec.id):
        try:
            connect_interactive(spec)
        except (KeyboardInterrupt, EOFError):
            print("  Portal setup cancelled.")
            return None
        except PortalError as exc:
            print(f"  {spec.label} connection failed: {exc}")
            return None

    set_active_portal(spec.id)
    try:
        models = fetch_models(spec)
    except PortalError as exc:
        print(f"  Could not fetch {spec.label} models: {exc}")
        models = []
    if not models:
        try:
            from exelyn_cli.setup import is_noninteractive

            if is_noninteractive():
                print(f"  No models returned by {spec.label}; keeping the current model.")
                return None
        except Exception:
            pass
        print(f"  No models returned by {spec.label}. Enter a model name or skip.")

    from exelyn_cli.auth import _prompt_model_selection

    selected = _prompt_model_selection(
        models, current_model=current_model, confirm_provider=spec.provider_id,
        confirm_base_url=inference_base_url(spec), confirm_api_key=api_key_for(spec))
    if not selected:
        print("No change.")
        return None
    try:
        from exelyn_cli.auth import _update_config_for_provider

        _update_config_for_provider(spec.provider_id, inference_base_url(spec), default_model=selected)
    except Exception as exc:
        print(f"  Could not save the model: {exc}")
        return None
    print(f"  Default model set to: {selected} (via {spec.label})")
    return selected
