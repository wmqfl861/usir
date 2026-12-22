# SPDX-License-Identifier: AGPL-3.0-only
"""Telling the directory about changes (AC1, AC3): what is submitted, when, and never."""

from __future__ import annotations

from wp10_directory_fakes import SERVER, FakeEvent, Server, space_id

from usir_synapse.common.testing import resolve
from usir_synapse.directory.listing import LISTING, NAME, SETTINGS, TOPIC
from usir_synapse.directory.submitter import (
    BACKOFF_MIN_MS,
    DEBOUNCE_MS,
    MAX_PER_FLUSH,
    RESUBMIT_JITTER_MS,
    RESUBMIT_MS,
    SubmissionStore,
)


def test_listing_a_community_submits_it_after_the_debounce() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS - 1)
    assert server.directory_service.requests == []
    server.api.advance(1)
    [request] = server.directory_service.requests
    assert (request.method, request.path) == ("POST", "/v1/submit")
    # Only the server name and the space: nothing about who changed what.
    assert request.body == {"v": 1, "server_name": SERVER, "space_id": sid}
    assert request.headers == {"Content-Type": "application/json"}
    row = server.submission(sid)
    assert row.listed and row.failures == 0 and row.rejected_reason is None
    assert row.answered_ts == server.api.clock.now_ms
    due = row.due_ts - server.api.clock.now_ms
    assert RESUBMIT_MS <= due < RESUBMIT_MS + RESUBMIT_JITTER_MS


def test_a_burst_of_changes_is_one_submission() -> None:
    server = Server()
    sid = server.community(1)
    for i in range(5):
        server.set_state(sid, NAME, {"name": f"改名 {i}"})
        server.set_state(sid, TOPIC, {"topic": f"简介 {i}"})
        server.api.advance(500)
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [sid]


def test_a_change_while_a_submission_waits_does_not_wait_for_the_minute_tick() -> None:
    """The waiting flush runs before the second community is due; another one follows it."""
    server = Server()
    first, second = (server.community(seed, listed=False) for seed in (1, 2))
    server.list(first)
    server.api.advance(DEBOUNCE_MS - 1)
    server.list(second)
    server.api.advance(1)
    assert server.directory_service.submitted() == [first]
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [first, second]
    # The flushes stop once nothing changes any more.
    flushes = server.api.db.interactions.count("usir_directory_due")
    server.api.advance(2 * DEBOUNCE_MS)
    assert server.api.db.interactions.count("usir_directory_due") <= flushes + 1
    server.api.advance(2 * DEBOUNCE_MS)
    assert server.api.db.interactions.count("usir_directory_due") <= flushes + 1


def test_changes_that_do_not_touch_the_card_are_ignored() -> None:
    server = Server()
    sid = server.community(1)
    server.new_event(FakeEvent("m.room.member", sid, {"membership": "join"}, state_key="@a:x"))
    server.new_event(FakeEvent("m.room.message", sid, {"body": "hi"}, state_key=None))
    server.new_event(FakeEvent(LISTING, sid, {"v": 1}, state_key="not-empty"))
    other = space_id(99)  # not a community of this server
    server.new_event(FakeEvent(NAME, other, {"name": "x"}))
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.requests == []
    assert server.submission(sid) is None and server.submission(other) is None


def test_on_new_event_leaves_the_work_to_a_task() -> None:
    """Synapse waits for on_new_event before it tells clients about the event."""
    server = Server()
    sid = server.community(1)
    callbacks = server.api.module_callbacks["on_new_event"]
    assert server.directory.submitter.on_new_event in callbacks
    before = len(server.api.db.interactions)
    for callback in callbacks:
        resolve(callback(FakeEvent(NAME, sid, {"name": "新名字"}), {}))
    assert len(server.api.db.interactions) == before
    server.api.advance(0)
    assert server.submission(sid) is not None


def test_communities_that_are_not_listed_are_never_named() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.set_state(sid, NAME, {"name": "不上架的社群"})
    server.set_state(sid, SETTINGS, {"v": 1, "join_mode": "invite"})
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.requests == []
    assert server.submission(sid) is None
    # An invite-only community whose listing says listed is not listed either.
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.requests == []


def test_delisting_is_submitted_once() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    server.list(sid, listed=False)
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [sid, sid]
    assert server.submission(sid) is None
    server.set_state(sid, NAME, {"name": "下架以后改名"})
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [sid, sid]


def test_dissolving_and_closing_are_submitted() -> None:
    server = Server()
    a, b = server.community(1), server.community(2)
    for sid in (a, b):
        server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    server.dissolve(a)
    # Closing: the rooms may be gone before the notification arrives.
    server.local.discard(b)
    resolve(server.ctx.hooks.community_dissolved(b))
    server.api.advance(DEBOUNCE_MS)
    assert sorted(server.directory_service.submitted()[2:]) == sorted([a, b])
    assert server.submission(a) is None and server.submission(b) is None


def test_listed_communities_are_submitted_again_every_day() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    due = server.submission(sid).due_ts
    server.api.clock.now_ms = due - 1
    server.tick()
    assert server.directory_service.submitted() == [sid]
    server.api.clock.now_ms = due
    server.tick()
    assert server.directory_service.submitted() == [sid, sid]
    assert server.submission(sid).due_ts > due + RESUBMIT_MS - 1


def test_failures_back_off_and_recover() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.directory_service.answer(
        "/v1/submit", ConnectionRefusedError(), (503, {}), (400, {}), (202, {"v": 1})
    )
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    expected = BACKOFF_MIN_MS
    for failures in (1, 2, 3):
        row = server.submission(sid)
        assert row.failures == failures and row.listed is False
        wait = row.due_ts - server.api.clock.now_ms
        assert expected <= wait <= expected + expected // 10 + 1
        server.api.clock.now_ms = row.due_ts
        server.tick()
        expected *= 2
    row = server.submission(sid)
    assert (row.failures, row.listed) == (0, True)
    assert len(server.directory_service.submitted()) == 4


def test_too_many_requests_pauses_every_submission() -> None:
    server = Server()
    a, b = server.community(1, listed=False), server.community(2, listed=False)
    server.directory_service.answer(
        "/v1/submit", (429, {"errcode": "M_LIMIT_EXCEEDED", "retry_after_ms": 120_000}), (202, {})
    )
    server.list(a)
    server.list(b)
    server.api.advance(DEBOUNCE_MS)
    # The first answer was 429: the other community waits as well.
    assert len(server.directory_service.submitted()) == 1
    assert server.submission(a).failures == 0
    server.api.clock.advance(119_000)
    server.tick()
    assert len(server.directory_service.submitted()) == 1
    server.api.clock.advance(1_000)
    server.tick()
    assert sorted(server.directory_service.submitted()[1:]) == sorted([a, b])
    assert server.submission(a).listed and server.submission(b).listed


def test_a_refusal_is_kept_with_its_reason() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.directory_service.answer(
        "/v1/submit",
        (403, {"errcode": "USIR_DIRECTORY_REJECTED", "reason": "not_usir_server"}),
    )
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    row = server.submission(sid)
    assert (row.listed, row.failures, row.rejected_reason) == (True, 0, "not_usir_server")
    # Refused communities are submitted again the next day: refusals can be lifted.
    assert row.due_ts - server.api.clock.now_ms >= RESUBMIT_MS


def test_a_change_during_a_submission_is_submitted_afterwards() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    changed = []

    def change_while_answering() -> None:
        if not changed:
            changed.append(True)
            server.set_state(sid, NAME, {"name": "提交时改了名"})

    server.directory_service.on_submit = change_while_answering
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    assert server.submission(sid).due_ts <= server.api.clock.now_ms + DEBOUNCE_MS
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [sid, sid]


def test_a_full_batch_schedules_the_next_one() -> None:
    server = Server()
    ids = [server.community(seed, listed=False) for seed in range(MAX_PER_FLUSH + 5)]
    for sid in ids:
        server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    assert len(server.directory_service.submitted()) == MAX_PER_FLUSH
    server.api.advance(DEBOUNCE_MS)
    assert sorted(server.directory_service.submitted()) == sorted(ids)


def test_a_row_is_claimed_once() -> None:
    """Two processes that see the same due row: only one submits it."""
    server = Server()
    store = SubmissionStore(server.api)  # type: ignore[arg-type]
    resolve(store.mark("!a", 1000))
    assert resolve(store.claim("!a", 1000, 9000))
    assert not resolve(store.claim("!a", 1000, 9000))
    # A newer change is due earlier than the claim, and the answer leaves it be.
    resolve(store.mark("!a", 2000))
    resolve(store.answered("!a", 9000, listed=True, answered_ts=1, next_ts=99, reason=None))
    row = resolve(store.get("!a"))
    assert (row.due_ts, row.listed) == (2000, True)
