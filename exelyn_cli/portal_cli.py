"""``exelyn portal`` and ``exelyn connect`` — connect Hermes, EXELYN, Kilo Code, and OpenCode."""
from __future__ import annotations

import sys
import webbrowser

from exelyn_cli.colors import Colors, color
from exelyn_cli.config import load_config
from exelyn_cli.portal_connect import (
    PortalError,
    api_key_for,
    connect_with_api_key,
    inference_base_url,
    run_portal_model_flow,
)
from exelyn_cli.portal_registry import (
    PORTALS,
    active_portal,
    active_portal_id,
    get_portal,
)
from exelyn_cli.portal_select import choose_portal
from exelyn_cli.portal_store import portal_is_logged_in, set_active_portal

# Static `portal tools` catalog — the partners Tool Gateway routes to today.
_CATALOG = [
    ("web", "Web search & extract", "EXELYN-managed"),
    ("image_gen", "Image generation", "FAL"),
    ("tts", "Text-to-speech", "OpenAI TTS"),
    ("browser", "Browser automation", "Browser Use"),
    ("modal", "Cloud terminal", "Modal"),
]


def _heading(title: str) -> None:
    print()
    print(color(f"  {title}", Colors.MAGENTA))
    print(color("  " + "─" * len(title), Colors.MAGENTA))


def _print_portals() -> None:
    _heading("Portals")
    active = active_portal_id()
    width = max(len(portal.id) for portal in PORTALS)
    for portal in PORTALS:
        marker = color("●", Colors.GREEN) if portal.id == active else " "
        connected = portal_is_logged_in(portal.id)
        state = color("connected", Colors.GREEN) if connected else color("not connected", Colors.DIM)
        recommended = color(" (recommended)", Colors.CYAN) if portal.recommended else ""
        print(f"  {marker} {portal.id:<{width}}  {state}  {portal.label}{recommended}")
    print()


def _cmd_list(args) -> int:
    _print_portals()
    return 0


def _cmd_use(args) -> int:
    portal = get_portal(getattr(args, "portal_id", None))
    if portal is None:
        print(f"Unknown portal: {getattr(args, 'portal_id', '')}", file=sys.stderr)
        _print_portals()
        return 1
    set_active_portal(portal.id)
    print(f"Active portal: {portal.label}")
    if not portal_is_logged_in(portal.id):
        print(f"  Connect it with: exelyn portal login {portal.id}")
    return 0


def _cmd_login(args) -> int:
    requested = getattr(args, "portal_id", None) or getattr(args, "portal_opt", None)
    if requested:
        portal = get_portal(requested)
        if portal is None:
            print(f"Unknown portal: {requested}", file=sys.stderr)
            _print_portals()
            return 1
        set_active_portal(portal.id)
    else:
        portal = choose_portal() or active_portal()

    print()
    print(f"  Connecting {portal.label}…")
    try:
        selected = run_portal_model_flow(load_config() or {}, portal=portal)
    except (KeyboardInterrupt, EOFError):
        print("\n  Portal setup cancelled.")
        return 1
    except PortalError as exc:
        print(f"  {portal.label} connection failed: {exc}", file=sys.stderr)
        return 1
    if not selected:
        print("  Credentials saved. Run `exelyn model` to choose a model.")
    return 0


def _cmd_connect(args) -> int:
    key = getattr(args, "api_key", "") or ""
    try:
        result = connect_with_api_key("exelyn", key)
    except PortalError as exc:
        print(f"EXELYN Portal connection failed: {exc}", file=sys.stderr)
        return 1
    models = result.get("models") or []
    print(f"  ✓ Connected to EXELYN Portal — {len(models)} models available")
    print(f"  Base URL: {result.get('base_url')}")
    print("  Run `exelyn model` to choose a default model.")
    return 0


def _cmd_status(args) -> int:
    portal = active_portal()
    _heading(f"{portal.label} ({portal.status_label})")
    connected = portal_is_logged_in(portal.id)
    print(f"  Status:   {color('connected', Colors.GREEN) if connected else color('not connected', Colors.YELLOW)}")
    provider = portal.provider_id if portal.provider_id == portal.id else f"{portal.provider_id} (legacy)"
    print(f"  Provider: {provider}")
    print(f"  API:      {inference_base_url(portal)}")
    print(f"  Key env:  {portal.env_var}")
    if portal.dashboard_url:
        print(f"  Dashboard:{' ' if len(portal.dashboard_url) < 10 else ''} {portal.dashboard_url}")

    model_cfg = (load_config() or {}).get("model")
    if isinstance(model_cfg, dict):
        provider = str(model_cfg.get("provider") or "")
        default = str(model_cfg.get("default") or "")
        if provider:
            print(f"  Model:    {provider} · {default or '(not set)'}")

    _print_portals()
    return 0


def _cmd_open(args) -> int:
    portal = active_portal()
    url = portal.dashboard_url or portal.portal_url
    if not url:
        print(f"{portal.label} has no dashboard URL.")
        return 1
    print(f"Opening {url}")
    try:
        opened = webbrowser.open(url)
    except Exception:
        opened = False
    if opened:
        return 0
    print("Could not launch a browser. Visit the URL above manually.")
    return 1


def _cmd_tools(args) -> int:
    from exelyn_cli.exelyn_subscription import get_exelyn_subscription_features, managed_image_partner

    portal = active_portal()
    config = load_config() or {}
    try:
        features = get_exelyn_subscription_features(config)
    except Exception:
        print("Could not resolve Tool Gateway state.", file=sys.stderr)
        return 1

    _heading("Tool Gateway catalog")
    if not portal_is_logged_in(portal.id):
        print(color(f"  Not connected to {portal.label} — run `exelyn portal login {portal.id}`.", Colors.YELLOW))
        print()

    label_width = max(len(label) for _, label, _ in _CATALOG)
    for key, label, partner in _CATALOG:
        if key == "image_gen":
            partner = managed_image_partner(config) or partner
        feat = features.features.get(key)
        if feat is None:
            state = color("unknown", Colors.DIM)
        elif feat.managed_by_exelyn:
            state = color(f"via {portal.label}", Colors.GREEN)
        elif feat.active:
            state = feat.current_provider or "active"
        else:
            state = color("not configured", Colors.DIM)
        print(f"  {label:<{label_width}}  partner: {partner:<14} {state}")

    print()
    if portal.dashboard_url:
        print(color(f"  Dashboard: {portal.dashboard_url}", Colors.DIM))
    return 0


_SUBCOMMANDS = {
    None: _cmd_login,
    "": _cmd_login,
    "menu": _cmd_login,
    "login": _cmd_login,
    "list": _cmd_list,
    "use": _cmd_use,
    "info": _cmd_status,
    "status": _cmd_status,
    "open": _cmd_open,
    "tools": _cmd_tools,
}


def portal_command(args) -> int:
    """Top-level dispatch for `exelyn portal <subcommand>`."""
    sub = getattr(args, "portal_command", None)
    handler = _SUBCOMMANDS.get(sub)
    if handler is not None:
        return handler(args)
    print(f"Unknown portal subcommand: {sub}", file=sys.stderr)
    print("Run `exelyn portal -h` for usage.", file=sys.stderr)
    return 1


def connect_command(args) -> int:
    """Top-level dispatch for `exelyn connect <sk-exelyn-...>`."""
    return _cmd_connect(args)


def add_parser(subparsers) -> None:
    """Register `exelyn portal` on the given argparse subparsers object."""
    portal_parser = subparsers.add_parser(
        "portal",
        help="Connect and switch Hermes Portal, EXELYN Portal, Kilo Code, or OpenCode",
        description=(
            "Hermes Portal is the recommended default and keeps the existing device-code "
            "login. EXELYN Portal is optional; Kilo Code and OpenCode are API-key gateways. "
            "Run `exelyn portal` to connect interactively, or use "
            "`exelyn portal list`, `use`, `login`, `info`, `open`, and `tools`."
        ),
    )
    portal_sub = portal_parser.add_subparsers(dest="portal_command")

    portal_sub.add_parser("menu", help="Connect a portal interactively (default)")
    login = portal_sub.add_parser("login", help="Connect a portal and pick a model")
    login.add_argument("portal_id", nargs="?", help="Portal id (exelyn, hermes, kilocode, opencode)")
    login.add_argument("--portal", dest="portal_opt", help="Portal id (exelyn, hermes, kilocode, opencode)")
    portal_sub.add_parser("list", help="List portals and connection status")
    use = portal_sub.add_parser("use", help="Select the active portal without deleting other keys")
    use.add_argument("portal_id", help="Portal id (exelyn, hermes, kilocode, opencode)")
    portal_sub.add_parser("info", help="Show active portal, provider, and model")
    portal_sub.add_parser("status", help=None)
    portal_sub.add_parser("open", help="Open the active portal dashboard")
    portal_sub.add_parser("tools", help="List Tool Gateway tools and routing")

    portal_parser.set_defaults(func=portal_command)


def build_connect_parser(subparsers) -> None:
    """Register `exelyn connect <api_key>`."""
    parser = subparsers.add_parser(
        "connect",
        help="Connect EXELYN Portal with an sk-exelyn-... API key",
        description="Validate an EXELYN Portal key against /api/v1/models, save it to "
        "~/.exelyn/.env, and make EXELYN Portal the active provider.",
    )
    parser.add_argument("api_key", help="EXELYN Portal API key (sk-exelyn-...)")
    parser.set_defaults(func=connect_command)
