"""``exelyn portal`` — choose a portal, sign in, and inspect routing."""
from __future__ import annotations

import sys
import webbrowser

from exelyn_cli.colors import Colors, color
from exelyn_cli.config import load_config
from exelyn_cli.portal_registry import (
    PORTALS,
    active_portal,
    active_portal_id,
    coming_soon_message,
    get_portal,
)
from exelyn_cli.portal_select import choose_portal
from exelyn_cli.portal_store import portal_is_logged_in, set_active_portal

# Static `portal tools` catalog — the partners Tool Gateway routes to today: (key, label, partner).
_CATALOG = [
    ("web", "Web search & extract", "Exelyn-managed"),
    ("image_gen", "Image generation", "FAL"),
    ("tts", "Text-to-speech", "OpenAI TTS"),
    ("browser", "Browser automation", "Browser Use"),
    ("modal", "Cloud terminal", "Modal"),
]


def _feature_state(feat, *, via_exelyn: str) -> str:
    """Routing column shared by `portal info` and `portal tools`."""
    if feat.managed_by_exelyn:
        return color(via_exelyn, Colors.GREEN)
    if feat.active:
        return feat.current_provider or "active"
    return color("not configured", Colors.DIM)


def _heading(title: str) -> None:
    print()
    print(color(f"  {title}", Colors.MAGENTA))
    print(color("  " + "─" * len(title), Colors.MAGENTA))


def _print_portals() -> None:
    _heading("Portals")
    active = active_portal_id()
    width = max(len(portal.label) for portal in PORTALS)
    for portal in PORTALS:
        marker = color("●", Colors.GREEN) if portal.id == active else " "
        status = color(portal.status_label, Colors.GREEN if portal.available else Colors.YELLOW)
        if portal.available:
            login = color("logged in", Colors.GREEN) if portal_is_logged_in(portal.id) else color("not logged in", Colors.DIM)
        else:
            login = color("—", Colors.DIM)
        print(f"  {marker} {portal.label:<{width}}  {status:<22} {login}")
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
    if not portal.available:
        print()
        print(coming_soon_message(portal))
        print("  Use `exelyn portal use hermes` to sign in now.")
    return 0


def _login_selected(portal) -> int:
    from exelyn_cli.setup import _run_portal_one_shot

    config = load_config() or {}
    try:
        _run_portal_one_shot(config, portal=portal)
    except (KeyboardInterrupt, EOFError):
        print()
        print("Portal setup cancelled.")
        return 1
    return 0


def _cmd_menu(args) -> int:
    portal = choose_portal()
    if portal is None:
        _print_portals()
        return 1
    set_active_portal(portal.id)
    return _login_selected(portal)


def _cmd_login(args) -> int:
    requested = getattr(args, "portal", None)
    if requested:
        portal = get_portal(requested)
        if portal is None:
            print(f"Unknown portal: {requested}", file=sys.stderr)
            _print_portals()
            return 1
        set_active_portal(portal.id)

    portal = active_portal()
    if not portal.available:
        print()
        print(coming_soon_message(portal))
        print()
        chosen = choose_portal()
        if chosen is None:
            _print_portals()
            return 1
        set_active_portal(chosen.id)
        portal = chosen
    return _login_selected(portal)


def _cmd_status(args) -> int:
    """Show the active portal's auth + Tool Gateway routing summary."""
    from exelyn_cli.auth import get_exelyn_auth_status_local
    from exelyn_cli.exelyn_subscription import get_exelyn_subscription_features

    config = load_config() or {}
    portal = active_portal()
    _heading(f"{portal.label} ({portal.status_label})")

    if not portal.available:
        print(f"  Status:  {color('coming soon', Colors.YELLOW)}")
        print("  Sign in: choose another portal with `exelyn portal use hermes`.")
        _print_portals()
        _heading("Tool Gateway")
        print("  Available after signing in to a portal.")
        return 0

    try:
        auth = get_exelyn_auth_status_local() or {}  # refresh-free snapshot
    except Exception:
        auth = {}
    logged_in = bool(auth.get("logged_in"))
    free_tier = bool(auth.get("free_tier"))
    if free_tier:
        from exelyn_cli.anon_auth import FREE_TIER_LABEL, GUEST_MODEL, UPGRADE_HINT
        print(f"  Auth:    {color(f'{FREE_TIER_LABEL} · {GUEST_MODEL}', Colors.GREEN)}")
        print(f"           {UPGRADE_HINT}")
        if auth.get("inference_base_url"):
            print(f"  API:     {auth['inference_base_url']}")
    elif logged_in:
        print(f"  Auth:    {color('✓ logged in', Colors.GREEN)}")
        print(f"  Portal:  {auth.get('portal_base_url') or portal.portal_url}")
        if auth.get("inference_base_url"):
            print(f"  API:     {auth['inference_base_url']}")
    else:
        print(f"  Auth:    {color('not logged in', Colors.YELLOW)}")
        if portal.signup_url:
            print(f"  Sign up: {portal.signup_url}")
        print("  Login:   exelyn portal login")

    model_cfg = config.get("model") if isinstance(config.get("model"), dict) else {}
    provider = str(model_cfg.get("provider") or "").strip().lower()
    if provider == "exelyn":
        print(f"  Model:   {color('✓ using this portal as inference provider', Colors.GREEN)}")
    elif provider:
        print(f"  Model:   currently {provider} (switch with `exelyn model`)")

    _print_portals()
    _heading("Tool Gateway")
    try:
        features = get_exelyn_subscription_features(config)
    except Exception:
        print("  (could not resolve subscription state)")
        return 0
    rows = [(feat.label, _feature_state(feat, via_exelyn=f"via {portal.label}")) for feat in features.items()]
    width = max((len(r[0]) for r in rows), default=0)
    for label, state in rows:
        print(f"  {label:<{width}}   {state}")
    if not logged_in and portal.docs_url:
        print()
        print(color(f"  Docs: {portal.docs_url}", Colors.DIM))
    return 0


def _cmd_open(args) -> int:
    """Open the active portal's subscription/sign-up page in the default browser."""
    portal = active_portal()
    url = portal.signup_url or portal.portal_url
    if not url:
        print(coming_soon_message(portal))
        return 1
    print(f"Opening {url}")
    try:
        opened = webbrowser.open(url)
    except Exception:
        opened = False
    if opened:
        return 0
    print()
    print("Could not launch a browser. Visit the URL above manually.")
    return 1


def _cmd_tools(args) -> int:
    """List the Tool Gateway catalog + current routing."""
    from exelyn_cli.exelyn_subscription import get_exelyn_subscription_features, managed_image_partner

    portal = active_portal()
    if not portal.available:
        print(coming_soon_message(portal))
        return 1
    config = load_config() or {}
    try:
        features = get_exelyn_subscription_features(config)
    except Exception:
        print("Could not resolve Tool Gateway state.", file=sys.stderr)
        return 1

    _heading("Tool Gateway catalog")
    if not features.exelyn_auth_present:
        print(color(f"  Not logged into {portal.label} — sign in with `exelyn portal login`.", Colors.YELLOW))
        print()

    label_width = max(len(label) for _, label, _ in _CATALOG)
    for key, label, partner in _CATALOG:
        if key == "image_gen":
            partner = managed_image_partner(config) or partner
        feat = features.features.get(key)
        state = color("unknown", Colors.DIM) if feat is None else _feature_state(feat, via_exelyn=f"✓ via {portal.label}")
        print(f"  {label:<{label_width}}  partner: {partner:<14} {state}")

    print()
    if portal.signup_url:
        print(color(f"  Manage your subscription: {portal.signup_url}", Colors.DIM))
    if portal.docs_url:
        print(color(f"  Docs: {portal.docs_url}", Colors.DIM))
    return 0


# Default (None/"") is the interactive portal menu. `status` is a back-compat alias for `info`.
_SUBCOMMANDS = {
    None: _cmd_menu,
    "": _cmd_menu,
    "menu": _cmd_menu,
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


def add_parser(subparsers) -> None:
    """Register `exelyn portal` on the given argparse subparsers object."""
    portal_parser = subparsers.add_parser(
        "portal",
        help="Choose a portal, sign in, and inspect routing; see also `portal list`",
        description=(
            "Run `exelyn portal` with no subcommand to choose a portal interactively. "
            "Exelyn Portal is listed first (coming soon); Hermes Portal is available now. "
            "Subcommands: menu (default), login, list, use, info, open, tools."
        ),
    )
    portal_sub = portal_parser.add_subparsers(dest="portal_command")

    portal_sub.add_parser("menu", help="Choose a portal interactively (default)")
    login = portal_sub.add_parser("login", help="Log in to the active portal (or choose one)")
    login.add_argument("--portal", help="Portal id to use (exelyn, hermes)")
    portal_sub.add_parser("list", help="List portals and login status")
    use = portal_sub.add_parser("use", help="Select the active portal")
    use.add_argument("portal_id", help="Portal id (exelyn, hermes)")
    portal_sub.add_parser("info", help="Show active portal auth + Tool Gateway routing")
    portal_sub.add_parser("status", help=None)
    portal_sub.add_parser("open", help="Open the active portal's sign-up page")
    portal_sub.add_parser("tools", help="List Tool Gateway tools and routing")

    portal_parser.set_defaults(func=portal_command)
