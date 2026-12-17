# SPDX-License-Identifier: AGPL-3.0-only
"""The usage check of governance (AC10): counting, tunables, the low tier, suspension."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common.errors import UsirError
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeUser, resolve
from usir_synapse.common.tunables import TunableError
from usir_synapse.common.usage import UsageLimitExceeded
from usir_synapse.governance import Governance
from usir_synapse.governance.usage import DAY_MS, HOUR_MS, is_key_identity, percent_of

HERE = "hs1.usir.test"
# The two kinds of account IDs U社 issues (contracts/formats/account-id.md).
REGULAR = f"@u{'a' * 16}:{HERE}"
KEY = f"@k{'b' * 32}:{HERE}"
OTHER_KEY = f"@k{'c' * 32}:{HERE}"
FRIEND, STRANGER = f"@u{'d' * 16}:{HERE}", f"@u{'e' * 16}:{HERE}"


class Server:
    def __init__(self) -> None:
        self.api = FakeModuleApi()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        assert resolve(self.module.started)

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    def check(self, user_id: str, action: str, **params: Any) -> None:
        resolve(self.module.ctx.usage.check(user_id, action, **params))

    def allowed(self, user_id: str, action: str, times: int, **params: Any) -> int:
        """How many of ``times`` checks in a row pass."""
        passed = 0
        for _ in range(times):
            try:
                self.check(user_id, action, **params)
            except UsirError as e:
                assert (e.code, e.errcode, e.params) == (
                    403,
                    "USIR_USAGE_LIMIT_EXCEEDED",
                    {"action": action},
                )
                continue
            passed += 1
        return passed

    def tune(self, **values: Any) -> None:
        resolve(self.module.ctx.tunables.update({f"governance.{k}": v for k, v in values.items()}))

    def account(self, user_id: str, *, age_ms: int = 0) -> str:
        """An account that Synapse registered ``age_ms`` ago."""
        self.api.users[user_id] = FakeUser(creation_ts=(self.api.clock.now_ms - age_ms) // 1000)
        return user_id

    def created_ms(self, user_id: str) -> int:
        return self.api.users[user_id].creation_ts * 1000

    def suspend(self, user_id: str, suspended: bool = True) -> None:
        resolve(self.module.ctx.admin.set_suspended(user_id, suspended))


@pytest.fixture
def server() -> Server:
    s = Server()
    for user_id in (REGULAR, FRIEND, STRANGER):
        s.account(user_id, age_ms=30 * DAY_MS)
    return s


def test_private_chat_requests_are_limited_per_day(server: Server) -> None:
    assert server.allowed(REGULAR, "dm.request", 40) == 30
    server.api.advance(DAY_MS - 1)
    assert server.allowed(REGULAR, "dm.request", 1) == 0
    server.api.advance(1)
    assert server.allowed(REGULAR, "dm.request", 40) == 30


def test_each_account_has_its_own_count(server: Server) -> None:
    assert server.allowed(REGULAR, "dm.request", 30) == 30
    assert server.allowed(FRIEND, "dm.request", 1) == 1


def test_nudging_a_contact_is_limited_per_contact_and_hour(server: Server) -> None:
    assert server.allowed(REGULAR, "dm.nudge", 5, target=FRIEND) == 3
    assert server.allowed(REGULAR, "dm.nudge", 5, target=STRANGER) == 3
    assert server.allowed(FRIEND, "dm.nudge", 5, target=REGULAR) == 3
    server.api.advance(HOUR_MS)
    assert server.allowed(REGULAR, "dm.nudge", 5, target=FRIEND) == 3


def refusal(server: Server, user_id: str, action: str, **params: Any) -> UsageLimitExceeded:
    with pytest.raises(UsageLimitExceeded) as refused:
        server.check(user_id, action, **params)
    return refused.value


def test_a_refusal_says_when_the_window_ends(server: Server) -> None:
    assert server.allowed(REGULAR, "dm.request", 1) == 1  # the window starts here
    server.api.advance(HOUR_MS)
    assert server.allowed(REGULAR, "dm.request", 29) == 29
    server.api.advance(5_000)
    assert refusal(server, REGULAR, "dm.request").retry_in_ms == DAY_MS - HOUR_MS - 5_000
    server.api.advance(DAY_MS - HOUR_MS - 5_000)
    assert server.allowed(REGULAR, "dm.request", 1) == 1


def test_a_nudge_refusal_says_when_that_contacts_window_ends(server: Server) -> None:
    assert server.allowed(REGULAR, "dm.nudge", 3, target=FRIEND) == 3
    server.api.advance(10 * 60_000)
    assert server.allowed(REGULAR, "dm.nudge", 3, target=STRANGER) == 3
    server.api.advance(60_000)
    assert refusal(server, REGULAR, "dm.nudge", target=FRIEND).retry_in_ms == HOUR_MS - 11 * 60_000
    assert refusal(server, REGULAR, "dm.nudge", target=STRANGER).retry_in_ms == HOUR_MS - 60_000


def test_with_a_limit_of_0_a_refusal_names_a_whole_window(server: Server) -> None:
    server.tune(dm_requests_per_day=0, nudges_per_hour=0)
    assert refusal(server, REGULAR, "dm.request").retry_in_ms == DAY_MS
    assert refusal(server, REGULAR, "dm.nudge", target=FRIEND).retry_in_ms == HOUR_MS


def test_nudging_needs_the_contact(server: Server) -> None:
    with pytest.raises(ValueError, match="needs target"):
        server.check(REGULAR, "dm.nudge")


def test_a_lower_limit_applies_at_once(server: Server) -> None:
    assert server.allowed(REGULAR, "dm.request", 10) == 10
    server.tune(dm_requests_per_day=5)
    assert server.allowed(REGULAR, "dm.request", 1) == 0
    server.tune(dm_requests_per_day=0)
    assert server.allowed(FRIEND, "dm.request", 1) == 0


def test_a_higher_limit_applies_at_once_and_refusals_do_not_count(server: Server) -> None:
    assert server.allowed(REGULAR, "dm.request", 50) == 30
    server.tune(dm_requests_per_day=32)
    assert server.allowed(REGULAR, "dm.request", 5) == 2
    server.tune(nudges_per_hour=4)
    assert server.allowed(REGULAR, "dm.nudge", 9, target=FRIEND) == 4


def test_other_actions_are_not_counted_here(server: Server) -> None:
    for action in ("community.create", "relay.credentials", "media.declare"):
        assert server.allowed(REGULAR, action, 200) == 200


def test_new_key_identity_accounts_get_a_fifth_until_they_move_up(server: Server) -> None:
    key = server.account(KEY)
    usage = server.governance.usage
    tier = resolve(usage.tier(key))
    assert (tier.name, tier.upgrade_ts) == ("low", server.created_ms(key) + 7 * DAY_MS)
    assert server.allowed(key, "dm.request", 30) == 6
    assert server.allowed(key, "dm.nudge", 3, target=FRIEND) == 1
    server.api.advance(7 * DAY_MS)
    assert resolve(usage.tier(key)).name == "standard"
    assert resolve(usage.tier(key)).upgrade_ts is None
    assert server.allowed(key, "dm.request", 40) == 30
    assert server.allowed(key, "dm.nudge", 5, target=FRIEND) == 3


def test_the_low_tier_follows_its_tunables_at_once(server: Server) -> None:
    key = server.account(KEY)
    server.tune(low_tier_percent=50)
    assert server.allowed(key, "dm.request", 30) == 15
    server.tune(low_tier_days=0)
    assert resolve(server.governance.usage.tier(key)).name == "standard"
    assert server.allowed(key, "dm.request", 30) == 15
    server.tune(low_tier_days=30)
    other = server.account(OTHER_KEY, age_ms=29 * DAY_MS)
    tier = resolve(server.governance.usage.tier(other))
    assert tier.name == "low"
    assert tier.upgrade_ts == server.created_ms(other) + 30 * DAY_MS


def test_only_new_key_identity_accounts_are_in_the_low_tier(server: Server) -> None:
    new_regular = f"@u{'f' * 16}:{HERE}"
    server.account(new_regular)
    old_key = server.account(KEY, age_ms=7 * DAY_MS)
    unknown_age = server.account(OTHER_KEY)
    server.api.users[unknown_age].creation_ts = None  # type: ignore[assignment]
    usage = server.governance.usage
    for user_id in (new_regular, old_key, unknown_age, "@nobody:hs1.usir.test"):
        assert resolve(usage.tier(user_id)).name == "standard"
    assert server.allowed(new_regular, "dm.request", 30) == 30


@pytest.mark.parametrize(
    ("limit", "percent", "scaled"),
    [
        (30, 20, 6),
        (10, 20, 2),
        (3, 20, 1),
        (12, 20, 3),
        (200, 20, 40),
        (1, 20, 1),
        (0, 20, 0),
        (5000, 20, 1000),
        (30, 100, 30),
        (7, 50, 4),
    ],
)
def test_percent_of_rounds_up_in_integers(limit: int, percent: int, scaled: int) -> None:
    assert percent_of(limit, percent) == scaled


def test_the_low_tier_keeps_positive_limits_positive(server: Server) -> None:
    with pytest.raises(TunableError):
        server.tune(low_tier_percent=0)
    key = server.account(KEY)
    server.tune(low_tier_percent=1)
    assert [resolve(server.governance.usage.scale(key, n)) for n in (1, 30, 5000)] == [1, 1, 50]


def test_scale_gives_other_parts_the_limit_of_the_account(server: Server) -> None:
    key = server.account(KEY)
    usage = server.governance.usage
    assert [resolve(usage.scale(key, n)) for n in (30, 10, 12, 0)] == [6, 2, 3, 0]
    assert resolve(usage.scale(REGULAR, 30)) == 30
    server.api.advance(7 * DAY_MS)
    assert resolve(usage.scale(key, 30)) == 30


def test_suspended_accounts_are_refused_everything_that_is_checked(server: Server) -> None:
    server.suspend(REGULAR)
    for action in ("community.create", "relay.credentials", "dm.request"):
        with pytest.raises(SynapseError) as raised:
            server.check(REGULAR, action)
        assert (raised.value.code, raised.value.errcode) == (403, "M_USER_SUSPENDED")
        assert "@" not in raised.value.msg
    server.suspend(REGULAR, False)
    assert server.allowed(REGULAR, "dm.request", 40) == 30


def test_the_usage_check_of_the_module_is_governance(server: Server) -> None:
    server.tune(dm_requests_per_day=1)
    server.check(REGULAR, "dm.request")
    with pytest.raises(UsirError):
        server.check(REGULAR, "dm.request")
    key = server.account(KEY)
    usage = server.module.ctx.usage
    assert [resolve(usage.scale(user_id, 30)) for user_id in (key, REGULAR)] == [6, 30]


def test_key_identity_ids_are_told_by_their_format() -> None:
    assert is_key_identity(KEY)
    assert not is_key_identity(REGULAR)
    assert not is_key_identity(f"@k{'b' * 31}:{HERE}")
    assert not is_key_identity(f"@k{'B' * 32}:{HERE}")
    assert not is_key_identity(f"@k{'1' * 32}:{HERE}")
    assert not is_key_identity(f"@kk{'b' * 32}:{HERE}")
