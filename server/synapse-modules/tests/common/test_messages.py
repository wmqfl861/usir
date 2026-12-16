# SPDX-License-Identifier: AGPL-3.0-only
"""The message rate limit that the module counts instead of Synapse's ``rc_message``."""

from __future__ import annotations

import logging
from dataclasses import dataclass, field
from typing import Any

import pytest
from synapse.module_api.errors import Codes

from usir_synapse import UsirModule
from usir_synapse.common.messages import BURST, MESSAGE, PER_MINUTE, MessageLimiter
from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.ratelimit import RateLimitedError
from usir_synapse.common.state import MemoryStateStore
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve
from usir_synapse.common.tunables import TunableError, Tunables
from usir_synapse.common.usage import Usage

ALICE = "@alice:hs1.usir.test"
BOB = "@bob:hs1.usir.test"
REMOTE = "@carol:hs2.usir.test"
SERVICE = "@usir-service:hs1.usir.test"
ROOM = "!room:hs1.usir.test"


@dataclass
class Event:
    type: str
    sender: str
    state_key: str | None = None
    room_id: str = ROOM
    content: dict[str, Any] = field(default_factory=dict)

    def is_state(self) -> bool:
        return self.state_key is not None

    def get_state_key(self) -> str | None:
        return self.state_key


def message(sender: str = ALICE, event_type: str = "m.room.message") -> Event:
    return Event(event_type, sender, content={"msgtype": "m.text", "body": "hi"})


@pytest.fixture
def api() -> FakeModuleApi:
    api = FakeModuleApi()
    resolve(migrate(api, package_migrations()))
    return api


@pytest.fixture
def tunables(api: FakeModuleApi) -> Tunables:
    return Tunables(api, api.get_current_time_msec)


@pytest.fixture
def usage() -> Usage:
    return Usage()


@pytest.fixture
def limiter(api: FakeModuleApi, tunables: Tunables, usage: Usage) -> MessageLimiter:
    limiter = MessageLimiter(
        MemoryStateStore(),
        tunables,
        usage,
        api.get_current_time_msec,
        is_mine=api.is_mine,
        is_exempt=lambda user_id: user_id == SERVICE,
    )
    resolve(tunables.load())
    return limiter


def send(limiter: MessageLimiter, event: Event) -> tuple[bool, None]:
    return resolve(limiter.check_event_allowed(event, {}))


def refused(limiter: MessageLimiter, event: Event) -> RateLimitedError:
    with pytest.raises(RateLimitedError) as info:
        send(limiter, event)
    return info.value


def test_ten_at_once_then_one_every_five_seconds(
    api: FakeModuleApi, limiter: MessageLimiter
) -> None:
    assert [send(limiter, message()) for _ in range(10)] == [(True, None)] * 10
    error = refused(limiter, message())
    assert (error.code, error.errcode) == (429, Codes.LIMIT_EXCEEDED)
    assert error.retry_after_ms == 5000  # 12 a minute: one token every 5 s
    body = error.error_dict(None)
    assert body["errcode"] == "M_LIMIT_EXCEEDED" and body["retry_after_ms"] == 5000
    assert body["error"] == MESSAGE
    assert error.headers == {"Retry-After": "5"}
    api.clock.advance(4999)
    assert refused(limiter, message()).retry_after_ms == 1  # a refusal takes nothing
    api.clock.advance(1)
    assert send(limiter, message()) == (True, None)
    refused(limiter, message())
    api.clock.advance(60_000)  # refills up to the burst, never above
    assert [send(limiter, message()) for _ in range(10)] == [(True, None)] * 10
    refused(limiter, message())


def test_membership_and_state_events_are_not_counted(limiter: MessageLimiter) -> None:
    # A reviewer approving ten people into a community of 30 channels: 310 invites.
    for i in range(310):
        invite = Event("m.room.member", ALICE, f"@new{i}:hs1.usir.test")
        invite.content["membership"] = "invite"
        assert send(limiter, invite) == (True, None)
    for _ in range(50):
        assert send(limiter, Event("org.usir.community.channels", ALICE, "")) == (True, None)
        assert send(limiter, Event("m.room.member", ALICE, ALICE)) == (True, None)
    # ... and the messages are all still there.
    assert [send(limiter, message()) for _ in range(10)] == [(True, None)] * 10
    refused(limiter, message())


@pytest.mark.parametrize(
    "event_type",
    [
        "m.room.message",
        "m.room.encrypted",
        "m.sticker",
        "m.reaction",
        "m.room.redaction",
        "org.usir.dm.nudge",
        "com.example.anything",
    ],
)
def test_every_kind_of_non_state_event_counts(limiter: MessageLimiter, event_type: str) -> None:
    for _ in range(10):
        send(limiter, message(event_type=event_type))
    refused(limiter, message(event_type=event_type))


def test_all_kinds_share_one_bucket(limiter: MessageLimiter) -> None:
    for event_type in ("m.room.message", "m.reaction", "m.room.redaction", "m.room.encrypted"):
        for _ in range(2):
            send(limiter, message(event_type=event_type))
    send(limiter, message(event_type="m.sticker"))
    send(limiter, message(event_type="org.usir.dm.nudge"))
    refused(limiter, message(event_type="m.reaction"))


def test_each_account_has_its_own_bucket(limiter: MessageLimiter) -> None:
    for _ in range(10):
        send(limiter, message(ALICE))
    refused(limiter, message(ALICE))
    assert [send(limiter, message(BOB)) for _ in range(10)] == [(True, None)] * 10


def test_other_servers_and_the_service_account_are_not_counted(limiter: MessageLimiter) -> None:
    for _ in range(100):
        assert send(limiter, message(REMOTE)) == (True, None)
        assert send(limiter, message(SERVICE)) == (True, None)


def test_the_tunables_apply_at_once(
    api: FakeModuleApi, tunables: Tunables, limiter: MessageLimiter
) -> None:
    assert (tunables.get(PER_MINUTE), tunables.get(BURST)) == (12, 10)
    resolve(tunables.update({PER_MINUTE: 60, BURST: 3}))
    assert [send(limiter, message()) for _ in range(3)] == [(True, None)] * 3
    assert refused(limiter, message()).retry_after_ms == 1000
    resolve(tunables.update({PER_MINUTE: 0}))  # the module stops counting
    assert [send(limiter, message()) for _ in range(1000)] == [(True, None)] * 1000
    resolve(tunables.update({PER_MINUTE: 12, BURST: 10}))
    refused(limiter, message())  # switching the count back on does not refill the bucket
    api.clock.advance(5000)
    send(limiter, message())


@pytest.mark.parametrize(
    "changes", [{PER_MINUTE: -1}, {PER_MINUTE: 6001}, {BURST: 0}, {BURST: 1001}, {BURST: 2.5}]
)
def test_the_tunables_have_bounds(
    tunables: Tunables, limiter: MessageLimiter, changes: Any
) -> None:
    with pytest.raises(TunableError):
        resolve(tunables.update(changes))


def test_the_usage_checker_scales_the_limits_per_account(
    api: FakeModuleApi, usage: Usage, limiter: MessageLimiter
) -> None:
    seen: list[tuple[str, int]] = []

    class Tiers:  # WP10's low tier: a fifth, rounded up
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            raise AssertionError("messages are not checked action by action")

        async def scale(self, user_id: str, limit: int) -> int:
            seen.append((user_id, limit))
            return -(-limit // 5) if user_id == BOB else limit

    usage.install(Tiers(), owner="wp10")
    assert [send(limiter, message(BOB)) for _ in range(2)] == [(True, None)] * 2
    assert refused(limiter, message(BOB)).retry_after_ms == 20_000  # 3 a minute
    assert seen[:2] == [(BOB, 12), (BOB, 10)]
    assert [send(limiter, message(ALICE)) for _ in range(10)] == [(True, None)] * 10
    refused(limiter, message(ALICE))
    api.clock.advance(20_000)
    send(limiter, message(BOB))
    seen.clear()
    send(limiter, message(REMOTE))
    send(limiter, message(SERVICE))
    assert seen == []  # not counted, not scaled


def test_nothing_is_logged(limiter: MessageLimiter, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG)
    for _ in range(10):
        send(limiter, message())
    refused(limiter, message())
    assert caplog.records == []


def test_the_module_registers_the_limit_with_synapse(api: FakeModuleApi) -> None:
    module = UsirModule(UsirModule.parse_config({}), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(module.started) is True
    limiter = module.ctx.messages
    callbacks = api.module_callbacks["check_event_allowed"]
    assert callbacks[0] == limiter.check_event_allowed  # before the sub-packages' checks

    def through_all(event: Event) -> None:
        for callback in callbacks:
            assert resolve(callback(event, {})) == (True, None)

    for _ in range(10):
        through_all(message())
    with pytest.raises(RateLimitedError):
        through_all(message())
    for _ in range(20):
        through_all(message(SERVICE))  # the module's own service account


def test_a_deployment_sets_its_own_defaults(api: FakeModuleApi) -> None:
    raw = {"tunables": {PER_MINUTE: 120, BURST: 30}}
    module = UsirModule(UsirModule.parse_config(raw), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(module.started) is True
    limiter = module.ctx.messages
    assert [send(limiter, message()) for _ in range(30)] == [(True, None)] * 30
    assert refused(limiter, message()).retry_after_ms == 500
