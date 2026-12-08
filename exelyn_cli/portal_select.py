"""Interactive portal selection shared by the CLI and setup flows."""

from __future__ import annotations

from typing import Optional

from exelyn_cli.portal_registry import (
    PORTALS,
    PortalSpec,
    active_portal,
    active_portal_id,
    coming_soon_message,
    portal_index,
)


def portal_menu_labels() -> list[str]:
    """One label per portal, in catalogue order, with status and active marker."""
    active = active_portal_id()
    labels: list[str] = []
    for portal in PORTALS:
        label = f"{portal.label} — {portal.status_label}"
        if portal.id == active:
            label += "  (active)"
        labels.append(label)
    return labels


def _next_available_index(index: int) -> int:
    for offset in range(1, len(PORTALS) + 1):
        candidate = (index + offset) % len(PORTALS)
        if PORTALS[candidate].available:
            return candidate
    return index


def choose_portal(
    default_id: str | None = None,
    *,
    prompt: str = "Select a portal:",
) -> Optional[PortalSpec]:
    """Show the portal list and return an available portal.

    The cursor starts on the active portal (Exelyn Portal on a fresh profile).
    Choosing a ``coming_soon`` portal prints its message and moves the cursor to
    the next available portal instead of silently falling back.
    """
    from exelyn_cli.setup import is_noninteractive, prompt_choice

    if is_noninteractive():
        return None

    labels = portal_menu_labels()
    default = portal_index(default_id or active_portal_id())
    description = None
    while True:
        index = prompt_choice(prompt, labels, default, description=description)
        portal = PORTALS[index]
        if portal.available:
            return portal
        description = coming_soon_message(portal)
        default = _next_available_index(index)


def select_portal_for_login(*, force_choice: bool = False) -> Optional[PortalSpec]:
    """Return a portal ready for login, prompting only when needed."""
    portal = active_portal()
    if portal.available and not force_choice:
        return portal
    return choose_portal()


def ensure_active_portal(*, force_choice: bool = False) -> Optional[PortalSpec]:
    """Select a portal and make it active; ``None`` when the user cancels."""
    portal = select_portal_for_login(force_choice=force_choice)
    if portal is None:
        return None
    from exelyn_cli.portal_store import set_active_portal

    if active_portal_id() != portal.id:
        set_active_portal(portal.id)
    return portal
