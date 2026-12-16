# SPDX-License-Identifier: AGPL-3.0-only
"""The WP2 end-to-end tests need the development environment: ``tools/dev/env.sh up``."""

from __future__ import annotations

import time
from collections.abc import Iterator

import pytest

from harness import HS1, HS2, Homeserver, set_tunable


def pytest_collection_modifyitems(config: pytest.Config, items: list[pytest.Item]) -> None:
    down = [s.name for s in (HS1, HS2) if not s.healthy()]
    if not down:
        return
    skip = pytest.mark.skip(reason=f"dev environment not running ({', '.join(down)})")
    for item in items:
        item.add_marker(skip)


@pytest.fixture
def stamp() -> str:
    """Makes the localparts of one test unique across runs on the same environment."""
    return f"{time.time_ns() // 1_000_000 % 10**10}"


@pytest.fixture
def hs1() -> Homeserver:
    return HS1


@pytest.fixture
def hs2() -> Homeserver:
    return HS2


@pytest.fixture
def hs2_without_checks() -> Iterator[None]:
    """hs2 stops checking its users' writes into communities of other servers.

    It then behaves like a server without U社's checks: only the community's own
    server (layer 2) stands between an invalid write and its effect."""
    set_tunable(HS2, "community.check_other_servers", False)
    try:
        yield
    finally:
        set_tunable(HS2, "community.check_other_servers", None)
