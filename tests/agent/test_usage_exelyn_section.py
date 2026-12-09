"""``/usage`` shows the active provider's block, then the EXELYN balance whenever EXELYN is signed in.

On a Claude session the EXELYN balance printed inside the Claude block with "/topup to add to your
balance", which read as a Claude balance. Hiding it lost a balance the user holds, so the EXELYN
section now always follows a signed-in profile's provider block: off a EXELYN route it has its own
heading, no top-up nudge, and is read with the stored token only (a /usage read never refreshes
the EXELYN credential the session is not running on).
"""
from __future__ import annotations

import time
from datetime import UTC, datetime, timedelta

import pytest

from agent.account_usage_exelyn import EXELYN_OTHER_ROUTE_HEADING, exelyn_usage_lines
from tests.exelyn_cli.test_exelyn_account import _account_payload, _jwt

_PAYLOAD = _account_payload(allowed=True, subscription=None, subscription_credits=0, purchased_credits=7.75)


@pytest.fixture
def portal(monkeypatch):
    """A signed-in profile whose portal answers ``_PAYLOAD``; records each account fetch's token and any refresh."""
    seen = {"tokens": [], "refreshed": 0}
    state = {"access_token": _jwt({"sub": "u", "exp": int(time.time()) + 900}), "client_id": "exelyn-cli",
             "portal_base_url": "https://portal.example.test",
             "expires_at": (datetime.now(UTC) + timedelta(minutes=15)).isoformat()}

    def refresh(**kw):
        seen["refreshed"] += 1
        return state["access_token"]

    def fetch(token, base=None):
        seen["tokens"].append(token)
        return _PAYLOAD
    monkeypatch.setattr("exelyn_cli.auth.get_provider_auth_state", lambda provider: state if seen.get("signed_in", True) else {})
    monkeypatch.setattr("exelyn_cli.auth.resolve_exelyn_access_token", refresh)
    monkeypatch.setattr("exelyn_cli.exelyn_account._fetch_exelyn_account_info", fetch)
    monkeypatch.delenv("EXELYN_DEV_CREDITS_FIXTURE", raising=False)
    return seen, state


def test_another_providers_session_gets_the_labelled_exelyn_balance_without_topup_actions(portal):
    seen, state = portal
    lines = exelyn_usage_lines(exelyn_route=False)
    assert lines[0] == EXELYN_OTHER_ROUTE_HEADING and "Top-up credits: $7.75" in lines
    assert not any("/billing topup" in line or line.startswith("Top up:") for line in lines), lines
    assert seen == {"tokens": [state["access_token"]], "refreshed": 0}  # the stored token, never refreshed
    assert "(or run /billing topup)" in exelyn_usage_lines(exelyn_route=True)

