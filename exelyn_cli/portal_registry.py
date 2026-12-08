"""Portal catalogue for EXELYN AGENT.

A portal is an account/gateway system the agent can connect to.  The catalogue is
deliberately small and ordered: EXELYN Portal is the recommended default, followed
by Hermes Portal, Kilo Code, and OpenCode Zen.

The module has no import-time dependency on :mod:`exelyn_cli.auth`; auth-store
lookups are lazy so low-level modules can import the registry without a cycle.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Iterable, Optional
from urllib.parse import urlparse

from exelyn_cli.auth_constants import DEFAULT_EXELYN_SCOPE

DEFAULT_PORTAL_ID = "exelyn"
AVAILABLE = "available"
COMING_SOON = "coming_soon"


@dataclass(frozen=True)
class PortalSpec:
    """One selectable portal."""

    id: str
    label: str
    status: str = AVAILABLE
    description: str = ""
    provider_id: str = ""
    auth_kind: str = "api_key"  # "device" | "api_key"
    recommended: bool = False
    env_var: str = ""
    env_aliases: tuple[str, ...] = ()
    key_prefix: str = ""
    portal_url: str = ""
    inference_url: str = ""
    models_url: str = ""
    dashboard_url: str = ""
    welcome_url: str = ""
    client_id: str = ""
    scope: str = DEFAULT_EXELYN_SCOPE
    device_code_path: str = ""
    device_token_path: str = ""
    device_request_style: str = "json"  # "json" | "form"
    api_key_supported: bool = True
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

    @property
    def all_env_vars(self) -> tuple[str, ...]:
        return tuple(dict.fromkeys((self.env_var, *self.env_aliases))) if self.env_var else self.env_aliases


# Order is user-visible: EXELYN Portal, Hermes Portal, Kilo Code, then OpenCode.
PORTALS: tuple[PortalSpec, ...] = (
    PortalSpec(
        id="exelyn",
        label="EXELYN Portal",
        status=AVAILABLE,
        description="The recommended EXELYN account portal: browser approval or a sk-exelyn- API key.",
        provider_id="exelyn",
        auth_kind="device",
        recommended=True,
        env_var="EXELYN_API_KEY",
        key_prefix="sk-exelyn-",
        portal_url="https://exelyn-ai-cloud.vercel.app",
        inference_url="https://exelyn-ai-cloud.vercel.app/api/v1",
        models_url="https://exelyn-ai-cloud.vercel.app/api/v1/models",
        dashboard_url="https://exelyn-ai-cloud.vercel.app/dashboard/portal",
        welcome_url="https://exelyn-ai-cloud.vercel.app/api/v1",
        client_id="exelyn-agent",
        scope=DEFAULT_EXELYN_SCOPE,
        signup_url="https://exelyn-ai-cloud.vercel.app/dashboard/portal",
        docs_url="https://github.com/EXELYN404/exelyn-ai-agent#portals--quick-connect",
        portal_hosts=("exelyn-ai-cloud.vercel.app", "vercel.app"),
        inference_hosts=("exelyn-ai-cloud.vercel.app", "vercel.app"),
        allow_custom_portal_url=True,
    ),
    PortalSpec(
        id="hermes",
        label="Hermes Portal",
        status=AVAILABLE,
        description="The existing Hermes account portal, using its device-code OAuth login.",
        provider_id="exelyn",
        auth_kind="legacy_device",
        env_var="HERMES_API_KEY",
        portal_url="https://portal.nousresearch.com",
        inference_url="https://inference-api.nousresearch.com/v1",
        models_url="https://inference-api.nousresearch.com/v1/models",
        dashboard_url="https://portal.nousresearch.com",
        welcome_url="https://welcome-api.nousresearch.com/v1",
        client_id="hermes-cli",
        scope=DEFAULT_EXELYN_SCOPE,
        device_code_path="/api/oauth/device/code",
        device_token_path="/api/oauth/token",
        device_request_style="form",
        api_key_supported=False,
        signup_url="https://portal.nousresearch.com",
        docs_url="https://github.com/EXELYN404/exelyn-ai-agent#portals--quick-connect",
        portal_hosts=("portal.nousresearch.com", "nousresearch.com"),
        inference_hosts=("inference-api.nousresearch.com", "welcome-api.nousresearch.com"),
        allow_custom_portal_url=True,
    ),
    PortalSpec(
        id="kilocode",
        label="Kilo Code",
        status=AVAILABLE,
        description="Connect a Kilo Code API key to the Kilo AI Gateway.",
        provider_id="kilocode",
        auth_kind="api_key",
        env_var="KILOCODE_API_KEY",
        env_aliases=("KILO_API_KEY",),
        key_prefix="kilo_",
        portal_url="https://ai-gateway.kilo.ai",
        inference_url="https://ai-gateway.kilo.ai/api/v1",
        models_url="https://ai-gateway.kilo.ai/api/v1/models",
        dashboard_url="https://kilo.ai",
        signup_url="https://kilo.ai",
        docs_url="https://kilo.ai/docs",
        portal_hosts=("ai-gateway.kilo.ai", "kilocode.ai", "kilo.ai"),
        inference_hosts=("ai-gateway.kilo.ai",),
        allow_custom_portal_url=True,
    ),
    PortalSpec(
        id="opencode",
        label="OpenCode (OpenCode Zen)",
        status=AVAILABLE,
        description="Connect an OpenCode Zen API key to the official OpenCode gateway.",
        provider_id="opencode-zen",
        auth_kind="api_key",
        env_var="OPENCODE_API_KEY",
        env_aliases=("OPENCODE_ZEN_API_KEY",),
        portal_url="https://opencode.ai",
        inference_url="https://opencode.ai/zen/v1",
        models_url="https://opencode.ai/zen/v1/models",
        dashboard_url="https://opencode.ai",
        signup_url="https://opencode.ai",
        docs_url="https://opencode.ai/docs",
        portal_hosts=("opencode.ai",),
        inference_hosts=("opencode.ai",),
        allow_custom_portal_url=True,
    ),
)

PORTALS_BY_ID: dict[str, PortalSpec] = {portal.id: portal for portal in PORTALS}
_PORTAL_ALIASES: dict[str, str] = {
    "exelyn-portal": "exelyn",
    "exelyn_ai": "exelyn",
    "hermes-portal": "hermes",
    "nous": "hermes",
    "nous-portal": "hermes",
    "kilo": "kilocode",
    "kilo-code": "kilocode",
    "kilo-gateway": "kilocode",
    "opencode-zen": "opencode",
    "opencode_zen": "opencode",
    "zen": "opencode",
}


def get_portal(portal_id: str | None) -> Optional[PortalSpec]:
    """Return the spec for *portal_id* (case-insensitive, aliases accepted)."""
    key = (portal_id or "").strip().lower()
    key = _PORTAL_ALIASES.get(key, key)
    return PORTALS_BY_ID.get(key)


def list_portals() -> tuple[PortalSpec, ...]:
    return PORTALS


def portal_for_provider(provider_id: str | None) -> Optional[PortalSpec]:
    key = (provider_id or "").strip().lower()
    return next((portal for portal in PORTALS if portal.provider_id == key), None)


def portal_for_env(env_name: str | None) -> Optional[PortalSpec]:
    key = (env_name or "").strip().upper()
    return next((portal for portal in PORTALS if key and key in portal.all_env_vars), None)


def infer_portal_id(state: dict | None) -> Optional[str]:
    """Infer a portal id from a stored auth state without reading the store."""
    state = state or {}
    explicit = str(state.get("portal_id") or "").strip().lower()
    if explicit:
        portal = get_portal(explicit)
        if portal:
            return portal.id
    provider = str(state.get("provider") or state.get("provider_id") or "").strip().lower()
    if provider:
        portal = portal_for_provider(provider)
        if portal:
            return portal.id
    host = urlparse(str(state.get("portal_base_url") or "")).hostname
    if host:
        for portal in PORTALS:
            if host in portal.portal_hosts:
                return portal.id
        # Credentials written before the portal catalogue was replaced.
        if host.endswith("nousresearch.com"):
            return "exelyn"
    return None


def active_portal_id() -> str:
    """The portal currently selected for this profile."""
    from exelyn_cli.auth import _load_auth_store

    try:
        store = _load_auth_store() or {}
    except Exception:
        return DEFAULT_PORTAL_ID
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


def active_portal() -> PortalSpec:
    return get_portal(active_portal_id()) or PORTALS_BY_ID[DEFAULT_PORTAL_ID]


def portal_index(portal_id: str | None = None) -> int:
    """Index of *portal_id* in :data:`PORTALS`, defaulting to the active portal."""
    wanted = (portal_id or active_portal_id()).strip().lower()
    wanted = _PORTAL_ALIASES.get(wanted, wanted)
    for index, portal in enumerate(PORTALS):
        if portal.id == wanted:
            return index
    return 0


def coming_soon_message(portal: PortalSpec | None = None) -> str:
    portal = portal or active_portal()
    return f"{portal.label} is not available yet. Choose another portal or configure a provider directly."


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
