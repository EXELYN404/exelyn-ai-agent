"""Per-portal credential storage and active-portal switching.

The auth store keeps the active portal's credentials under
``providers.exelyn`` for backward compatibility.  Every portal's state is also
mirrored under the top-level ``portal_states`` map, so switching portals never
discards another portal's login.
"""

from __future__ import annotations

from typing import Any, Optional

from exelyn_cli.portal_registry import (
    DEFAULT_PORTAL_ID,
    PORTALS_BY_ID,
    get_portal,
    infer_portal_id,
)


def active_portal_id_from_store(store: dict[str, Any] | None) -> str:
    """Return the portal selected by *store* without touching the disk."""
    state = (((store or {}).get("providers") or {}).get("exelyn") or {})
    inferred = infer_portal_id(state)
    if inferred:
        return inferred
    explicit = str((store or {}).get("active_portal") or "").strip().lower()
    if explicit in PORTALS_BY_ID:
        return explicit
    if state.get("access_token") or state.get("refresh_token"):
        # Stores written before portal_id existed belong to the only portal
        # that was available then.
        return "hermes"
    return DEFAULT_PORTAL_ID


def _states(store: dict[str, Any]) -> dict[str, dict[str, Any]]:
    states = store.setdefault("portal_states", {})
    if not isinstance(states, dict):
        states = {}
        store["portal_states"] = states
    return states


def mirror_state_into_store(store: dict[str, Any], state: dict[str, Any]) -> str:
    """Record *state* under its portal id without changing the active portal.

    Called from the auth-store write path, so every login/refresh updates the
    per-portal copy as well as ``providers.exelyn``.
    """
    portal_id = infer_portal_id(state) or active_portal_id_from_store(store)
    state["portal_id"] = portal_id
    _states(store)[portal_id] = dict(state)
    return portal_id


def set_active_portal(portal_id: str) -> dict[str, Any]:
    """Switch the active portal, preserving both portals' credentials."""
    spec = get_portal(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")

    from exelyn_cli.auth import _auth_store_lock, _load_auth_store, _save_auth_store

    with _auth_store_lock():
        store = _load_auth_store()
        providers = store.setdefault("providers", {})
        current = providers.get("exelyn") or {}
        if current:
            mirror_state_into_store(store, dict(current))
        new_state = dict(_states(store).get(spec.id) or {})
        new_state["portal_id"] = spec.id
        providers["exelyn"] = new_state
        store["active_portal"] = spec.id
        _save_auth_store(store)
    return new_state


def get_portal_state(portal_id: str) -> dict[str, Any]:
    """Return the stored credentials for *portal_id* (active or inactive)."""
    from exelyn_cli.auth import _load_auth_store

    store = _load_auth_store() or {}
    if active_portal_id_from_store(store) == portal_id:
        return dict(((store.get("providers") or {}).get("exelyn") or {}))
    return dict((_states(store).get(portal_id) or {}))


def portal_is_logged_in(portal_id: str) -> bool:
    state = get_portal_state(portal_id)
    return bool(state.get("access_token") or state.get("refresh_token"))


def save_portal_state(portal_id: str, state: dict[str, Any]) -> dict[str, Any]:
    """Persist one portal's state; mirror it to the top level when active."""
    spec = get_portal(portal_id)
    if spec is None:
        raise ValueError(f"Unknown portal: {portal_id}")

    from exelyn_cli.auth import _auth_store_lock, _load_auth_store, _save_auth_store

    state = dict(state)
    state["portal_id"] = spec.id
    with _auth_store_lock():
        store = _load_auth_store()
        _states(store)[spec.id] = dict(state)
        if active_portal_id_from_store(store) == spec.id:
            store.setdefault("providers", {})["exelyn"] = dict(state)
        _save_auth_store(store)
    return state


def portal_state_summary(portal_id: str) -> Optional[dict[str, Any]]:
    """Small, UI-friendly view of a portal's login state."""
    spec = get_portal(portal_id)
    if spec is None:
        return None
    state = get_portal_state(spec.id)
    return {
        "id": spec.id,
        "label": spec.label,
        "status": spec.status,
        "logged_in": bool(state.get("access_token") or state.get("refresh_token")),
        "free_tier": bool(state.get("auth_method") == "anonymous"),
        "portal_base_url": state.get("portal_base_url") or spec.portal_url,
        "inference_base_url": state.get("inference_base_url") or spec.inference_url,
    }
