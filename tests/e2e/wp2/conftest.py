# SPDX-License-Identifier: AGPL-3.0-only
"""The WP2 end-to-end tests need the development environment: ``tools/dev/env.sh up``.

Without it every test is skipped, unless ``USIR_E2E_REQUIRE_ENV=1`` is set (the nightly
pipeline): then the run stops at once with exit code 1, so it cannot pass by skipping.
"""

from __future__ import annotations

import os
import time
from collections.abc import Iterator

import pytest

from harness import HS1, HS2, Homeserver, set_tunable

REQUIRE_ENV = "USIR_E2E_REQUIRE_ENV"


def pytest_collection_modifyitems(config: pytest.Config, items: list[pytest.Item]) -> None:
    down = [s.name for s in (HS1, HS2) if not s.healthy()]
    if not down:
        return
    reason = f"dev environment not running ({', '.join(down)})"
    if os.environ.get(REQUIRE_ENV) == "1":
        pytest.exit(f"{reason}, and {REQUIRE_ENV}=1 requires it", returncode=1)
    skip = pytest.mark.skip(reason=reason)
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
