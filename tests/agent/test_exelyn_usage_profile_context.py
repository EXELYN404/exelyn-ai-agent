from pathlib import Path

import pytest

from agent import account_usage_exelyn, billing_usage
from exelyn_constants import (
    get_exelyn_home,
    reset_exelyn_home_override,
    set_exelyn_home_override,
)


@pytest.mark.parametrize(
    "fetcher",
    [account_usage_exelyn._fetch_portal_account, billing_usage.fetch_exelyn_account],
)
def test_exelyn_account_fetch_preserves_profile_home_in_timeout_worker(
    monkeypatch, tmp_path: Path, fetcher
):
    """The bounded account fetch must read auth from the routed profile, not the launch profile."""
    launch_home = tmp_path / "launch"
    profile_home = tmp_path / "profiles" / "secondary"
    launch_home.mkdir()
    profile_home.mkdir(parents=True)
    monkeypatch.setenv("EXELYN_HOME", str(launch_home))

    observed_homes: list[Path] = []

    def fake_account_fetch(*, force_fresh: bool = False):
        assert force_fresh is True
        observed_homes.append(get_exelyn_home())
        return observed_homes[-1]

    monkeypatch.setattr(
        "exelyn_cli.exelyn_account.get_exelyn_portal_account_info",
        fake_account_fetch,
    )

    token = set_exelyn_home_override(profile_home)
    try:
        assert get_exelyn_home() == profile_home
        assert fetcher(1.0) == profile_home
    finally:
        reset_exelyn_home_override(token)

    assert observed_homes == [profile_home]
