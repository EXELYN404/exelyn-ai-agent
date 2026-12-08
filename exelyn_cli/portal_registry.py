"""Portal catalogue for Exelyn Agent sign-in.

A portal is an account system the agent can authenticate against.  The list is
ordered: Exelyn Portal is always first (currently ``coming_soon``), followed by
Hermes Portal.  Future portals only need a new :class:`PortalSpec` entry.

This module deliberately has no dependency on :mod:`exelyn_cli.auth` at import
time; auth-store lookups are done lazily so the registry can be imported from
low-level modules without a cycle.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Iterable, Optional
from urllib.parse import urlparse

from exelyn_cli.auth_constants import DEFAULT_EXELYN_SCOPE

DEFAULT_PORTAL_ID = "exelyn"
COMING_SOON = "coming_soon"
AVAILABLE = "available"


@dataclass(frozen=True)
class PortalSpec:
    """One selectable portal."""

    id: str
    label: str
    status: str = AVAILABLE
    description: str = ""
    portal_url: str = ""
    inference_url: str = ""
    welcome_url: str = ""
    client_id: str = ""
    scope: str = DEFAULT_EXELYN_SCOPE
    signup_url: str = ""
    docs_url: str = ""
    portal_hosts: tuple[str, ...] = ()
    inference_hosts: tuple[str, ...] = ()
    allow_custom_portal_url: bool = True

    @property
    def available(self) -> bool:
        return self.status == AVAILABLE

    @property
    def status_label(self) -> str:
        return "available" if self.available else "coming soon"


# Order is user-visible: Exelyn Portal first, Hermes Portal second.
PORTALS: tuple[PortalSpec, ...] = (
    PortalSpec(
        id="exelyn",
        label="Exelyn Portal",
        status=COMING_SOON,
        description="Your own Exelyn account portal. Coming soon.",
        allow_custom_portal_url=False,
    ),
    PortalSpec(
        id="hermes",
        label="Hermes Portal",
        status=AVAILABLE,
        description="Sign in with an existing Hermes subscription.",
        portal_url="https://portal.nousresearch.com",
        inference_url="https://inference-api.nousresearch.com/v1",
        welcome_url="https://welcome-api.nousresearch.com/v1",
        client_id="hermes-cli",
        scope=DEFAULT_EXELYN_SCOPE,
        signup_url="https://portal.nousresearch.com/manage-subscription",
        portal_hosts=("portal.nousresearch.com",),
        inference_hosts=("inference-api.nousresearch.com", "welcome-api.nousresearch.com"),
        allow_custom_portal_url=True,
    ),
)

PORTALS_BY_ID: dict[str, PortalSpec] = {portal.id: portal for portal in PORTALS}


def get_portal(portal_id: str | None) -> Optional[PortalSpec]:
    """Return the spec for *portal_id* (case-insensitive), or ``None``."""
    return PORTALS_BY_ID.get((portal_id or "").strip().lower())


def list_portals() -> tuple[PortalSpec, ...]:
    return PORTALS


def infer_portal_id(state: dict | None) -> Optional[str]:
    """Infer a portal id from a stored auth state without reading the store."""
    state = state or {}
    explicit = str(state.get("portal_id") or "").strip().lower()
    if explicit in PORTALS_BY_ID:
        return explicit
    host = urlparse(str(state.get("portal_base_url") or "")).hostname
    if host:
        for portal in PORTALS:
            if host in portal.portal_hosts:
                return portal.id
    return None


def active_portal_id() -> str:
    """The portal currently selected for this profile.

    Existing Hermes credentials keep working; a fresh profile defaults to
    Exelyn Portal (``coming_soon``) and never silently falls back to Hermes.
    """
    from exelyn_cli.auth import _load_auth_store

    try:
        store = _load_auth_store() or {}
    except Exception:
        return DEFAULT_PORTAL_ID
    state = ((store.get("providers") or {}).get("exelyn") or {})
    inferred = infer_portal_id(state)
    if inferred:
        return inferred
    # Legacy stores predate portal_id/portal_base_url normalisation but still
    # carry a token; treat them as the only portal that existed then.
    if state.get("access_token") or state.get("refresh_token"):
        return "hermes"
    return DEFAULT_PORTAL_ID


def active_portal() -> PortalSpec:
    return get_portal(active_portal_id()) or PORTALS_BY_ID[DEFAULT_PORTAL_ID]


def portal_index(portal_id: str | None = None) -> int:
    """Index of *portal_id* in :data:`PORTALS`, defaulting to the active portal."""
    wanted = (portal_id or active_portal_id()).strip().lower()
    for index, portal in enumerate(PORTALS):
        if portal.id == wanted:
            return index
    return 0


def coming_soon_message(portal: PortalSpec | None = None) -> str:
    portal = portal or active_portal()
    alternative = next((candidate for candidate in PORTALS if candidate.available), None)
    example = f", for example {alternative.label}" if alternative else ""
    return (
        f"{portal.label} is coming soon and cannot sign in yet. "
        f"Choose another portal below{example}."
    )


def allowed_portal_hosts(portal_id: str | None = None) -> frozenset[str]:
    portal = get_portal(portal_id) if portal_id else active_portal()
    return frozenset(portal.portal_hosts if portal else ())


def allowed_inference_hosts(portal_id: str | None = None) -> frozenset[str]:
    portal = get_portal(portal_id) if portal_id else active_portal()
    return frozenset(portal.inference_hosts if portal else ())


def welcome_hosts(portal_id: str | None = None) -> frozenset[str]:
    portal = get_portal(portal_id) if portal_id else active_portal()
    if not portal or not portal.welcome_url:
        return frozenset()
    host = urlparse(portal.welcome_url).hostname
    return frozenset({host} if host else ())


def all_portal_hosts() -> frozenset[str]:
    return frozenset(host for portal in PORTALS for host in portal.portal_hosts)


def all_inference_hosts() -> frozenset[str]:
    return frozenset(host for portal in PORTALS for host in portal.inference_hosts)


def iter_available_portals() -> Iterable[PortalSpec]:
    return (portal for portal in PORTALS if portal.available)
