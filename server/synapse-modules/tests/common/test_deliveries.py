# SPDX-License-Identifier: AGPL-3.0-only
"""How sending codes goes: what clears a failure, and what does not count as one."""

from __future__ import annotations

import pytest

from usir_synapse.common.deliveries import (
    CONNECT,
    LOGIN,
    MESSAGE,
    SENDER,
    Failure,
    Outbox,
    Sending,
)
from usir_synapse.common.testing import FakeClock

MINUTE = 60 * 1000


@pytest.fixture
def clock() -> FakeClock:
    return FakeClock()


@pytest.fixture
def outbox(clock: FakeClock) -> Outbox:
    return Outbox(lambda: clock.now_ms)


def test_nothing_is_known_before_the_first_try(outbox: Outbox) -> None:
    assert outbox.now == Sending(worked_ts=None, failure=None, refused=0)


def test_failures_in_a_row_are_one_that_began_with_the_first(
    outbox: Outbox, clock: FakeClock
) -> None:
    outbox.taken()
    worked_ts = clock.now_ms
    clock.advance(MINUTE)
    since_ts = clock.now_ms
    outbox.failed(CONNECT, "TimeoutError")
    clock.advance(MINUTE)
    outbox.failed(LOGIN, "SMTP 535")
    # Nobody got a code since the first of them, whatever each one failed at.
    assert outbox.now == Sending(
        worked_ts, Failure(LOGIN, "SMTP 535", since_ts, clock.now_ms, count=2)
    )


def test_a_message_that_is_taken_ends_every_failure(outbox: Outbox, clock: FakeClock) -> None:
    outbox.refused()
    for step in (CONNECT, LOGIN, SENDER, MESSAGE):
        outbox.failed(step, "SMTP 450")
        outbox.taken()
        assert outbox.now == Sending(worked_ts=clock.now_ms)


@pytest.mark.parametrize(
    ("step", "after_a_login", "after_a_refusal"),
    [(CONNECT, 0, 0), (LOGIN, 0, 0), (SENDER, 1, 0), (MESSAGE, 1, 1)],
)
def test_what_got_further_than_a_failure_ends_it(
    clock: FakeClock, step: str, after_a_login: int, after_a_refusal: int
) -> None:
    for got_further, left in (
        (Outbox.logged_in, after_a_login),
        (Outbox.refused, after_a_refusal),
    ):
        outbox = Outbox(lambda: clock.now_ms)
        outbox.failed(step, "SMTP 550")
        got_further(outbox)
        failure = outbox.now.failure
        assert (failure.count if failure is not None else 0) == left, got_further


def test_refused_recipients_are_counted_apart(outbox: Outbox) -> None:
    for _ in range(3):
        outbox.refused()
    assert outbox.now == Sending(refused=3)
    outbox.failed(MESSAGE, "SMTP 554")
    outbox.logged_in()
    assert outbox.now.refused == 3
    outbox.taken()
    assert outbox.now.refused == 0
