"""Portal credential storage and active-portal switching.

EXELYN Portal and Hermes Portal credentials live in the auth store under
``providers.exelyn`` for backward compatibility and are mirrored under
``portal_states.<portal>``.  OpenCode is an ordinary API-key provider: its
secret lives in ``~/.exelyn/.env`` and its routing in ``config.yaml``.
Switching portals never deletes another portal's credentials.
"""

from __future__ import annotations

from typing import Any, Optional

from exelyn_cli.portal_registry import (
    DEFAULT_PORTAL_ID,
    PORTALS_BY_ID,
    PortalSpec,
    get_portal,
    infer_portal_id,
    portal_for_provider,
)


def _spec(portal_id: str) -> Optional[PortalSpec]:
    return get_portal(portal_id)


def active_portal_id_from_store(store: dict[str, Any] | None) -> str:
    """Return the portal selected by *store* without touching the disk."""
    store = store or {}
    explicit = str(store.get("active_portal") or "").strip().lower()
    portal = get_portal(explicit)
    if portal:
        return portal.id
    state = ((store.get("providers") or {}).get("exelyn") or {})
    inferred = infer_portal_id(state)
    if inferred:
        return inferred
    active_provider = str(store.get("active_provider") or "").strip().lower()
    provider_portal = portal_for_provider(active_provider)
    if provider_portal:
        return provider_portal.id
    if state.get("access_token") or state.get("refresh_token"):
        return "exelyn"
    return DEFAULT_PORTAL_ID


def _states(store: dict[str, Any]) -> dict[str, dict[str, Any]]:
    states = store.setdefault("portal_states", {})
    if not isinstance(states, dict):
        states = {}
        store["portal_states"] = states
    return states


def mirror_state_into_store(store: dict[str, Any], state: dict[str, Any]) -> str:
    """Record *state* under its portal id without changing the active portal."""
    portal_id = infer_portal_id(state) or active_portal_id_from_store(store)
    state["portal_id"] = portal_id
    _states(store)[portal_id] = dict(state)
    return portal_id


def _activate_provider(spec: PortalSpec) -> None:
    """Point config.yaml + auth.json at the portal's provider."""
    try:
        from exelyn_cli.auth import _update_config_for_provider

        _update_config_for_provider(spec.provider_id, spec.inference_url)
    except Exception:
        # A read-only config must not prevent remembering the selected portal.
        pass


def set_active_portal(portal_id: str) -> dict[str, Any]:
    """Switch the active portal, preserving every portal's credentials."""
    spec = _spec(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")

    from exelyn_cli.auth import _auth_store_lock, _load_auth_store, _save_auth_store

    with _auth_store_lock():
        store = _load_auth_store()
        providers = store.setdefault("providers", {})
        current = providers.get("exelyn") or {}
        if current:
            mirror_state_into_store(store, dict(current))
        if spec.provider_id == "exelyn":
            new_state = dict(_states(store).get(spec.id) or {})
            new_state["portal_id"] = spec.id
            providers["exelyn"] = new_state
        store["active_portal"] = spec.id
        _save_auth_store(store)

    _activate_provider(spec)
    return dict((_states(store).get(spec.id) or {}))


def get_portal_state(portal_id: str) -> dict[str, Any]:
    """Return the stored marker/credentials for *portal_id* (active or inactive)."""
    from exelyn_cli.auth import _load_auth_store

    spec = _spec(portal_id)
    if spec is None:
        return {}
    store = _load_auth_store() or {}
    if spec.provider_id == "exelyn" and active_portal_id_from_store(store) == spec.id:
        return dict(((store.get("providers") or {}).get("exelyn") or {}))
    return dict((_states(store).get(spec.id) or {}))


def _env_has(name: str) -> bool:
    if not name:
        return False
    import os

    if os.environ.get(name):
        return True
    try:
        from exelyn_cli.config import get_env_value_prefer_dotenv

        return bool(get_env_value_prefer_dotenv(name))
    except Exception:
        return False


def portal_is_logged_in(portal_id: str) -> bool:
    spec = _spec(portal_id)
    if spec is None:
        return False
    state = get_portal_state(spec.id)
    if spec.provider_id == "exelyn":
        if state.get("access_token") or state.get("refresh_token"):
            return True
        if spec.id == "hermes":
            try:
                from exelyn_cli.auth import get_exelyn_auth_status_local

                if get_exelyn_auth_status_local().get("logged_in"):
                    return True
            except Exception:
                pass
        return any(_env_has(name) for name in spec.all_env_vars)
    try:
        from exelyn_cli.auth import get_api_key_provider_status

        status = get_api_key_provider_status(spec.provider_id) or {}
        if status.get("configured") or status.get("logged_in"):
            return True
    except Exception:
        pass
    return any(_env_has(name) for name in spec.all_env_vars)


def save_portal_state(portal_id: str, state: dict[str, Any]) -> dict[str, Any]:
    """Persist one portal's state; mirror it to ``providers.exelyn`` when active."""
    spec = _spec(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")

    from exelyn_cli.auth import _auth_store_lock, _load_auth_store, _save_auth_store

    state = dict(state)
    state["portal_id"] = spec.id
    with _auth_store_lock():
        store = _load_auth_store()
        _states(store)[spec.id] = dict(state)
        if spec.provider_id == "exelyn" and active_portal_id_from_store(store) == spec.id:
            store.setdefault("providers", {})["exelyn"] = dict(state)
        _save_auth_store(store)
    return state


def portal_state_summary(portal_id: str) -> Optional[dict[str, Any]]:
    """Small, UI-friendly view of a portal's connection state (never includes secrets)."""
    spec = _spec(portal_id)
    if spec is None:
        return None
    state = get_portal_state(spec.id)
    connected = portal_is_logged_in(spec.id)
    return {
        "id": spec.id,
        "label": spec.label,
        "status": spec.status,
        "available": spec.available,
        "recommended": spec.recommended,
        "description": spec.description,
        "provider_id": spec.provider_id,
        "auth_kind": spec.auth_kind,
        "api_key_supported": spec.api_key_supported,
        "env_var": spec.env_var,
        "key_prefix": spec.key_prefix,
        "dashboard_url": spec.dashboard_url,
        "signup_url": spec.signup_url or spec.dashboard_url or spec.portal_url,
        "docs_url": spec.docs_url,
        "models_url": spec.models_url,
        "portal_url": spec.portal_url,
        "inference_url": state.get("inference_base_url") or spec.inference_url,
        "logged_in": connected,
        "connected": connected,
        "free_tier": bool(state.get("auth_method") == "anonymous"),
        "auth_method": state.get("auth_method") or ("api_key" if connected else ""),
    }


def sync_active_portal_for_provider(provider_id: str) -> Optional[str]:
    """Remember *provider_id*'s portal as active without touching credentials."""
    spec = portal_for_provider(provider_id)
    if spec is None:
        return None
    from exelyn_cli.auth import _auth_store_lock, _load_auth_store, _save_auth_store

    with _auth_store_lock():
        store = _load_auth_store()
        store["active_portal"] = spec.id
        _save_auth_store(store)
    return spec.id
