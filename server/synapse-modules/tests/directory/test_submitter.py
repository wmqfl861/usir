# SPDX-License-Identifier: AGPL-3.0-only
"""Telling the directory about changes (AC1, AC3): what is submitted, when, and never."""

from __future__ import annotations

from typing import Any

import pytest
from wp10_directory_fakes import SERVER, FakeEvent, Server, said, space_id

from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.testing import FakeModuleApi, resolve
from usir_synapse.directory.listing import LISTING, NAME, SETTINGS, TOPIC
from usir_synapse.directory.submitter import (
    BACKOFF_MIN_MS,
    CLAIM_MS,
    DEBOUNCE_MS,
    FRESH_MS,
    GIVE_UP_MS,
    MAX_PER_FLUSH,
    RESUBMIT_JITTER_MS,
    RESUBMIT_MS,
    UNREACHABLE_MAX_MS,
    SubmissionStore,
)

STILL_TO_COME = (202, {"v": 1})


def submit_when_due(server: Server, sid: str) -> int:
    """Lets the time pass until the community is due again; says how long that was."""
    waited = server.submission(sid).due_ts - server.api.clock.now_ms
    server.api.clock.advance(waited)
    server.tick()
    return int(waited)


def test_listing_a_community_submits_it_after_the_debounce() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS - 1)
    assert server.directory_service.requests == []
    server.api.advance(1)
    [request] = server.directory_service.requests
    assert (request.method, request.path) == ("POST", "/v1/submit")
    # Only the server name, the space and whose submission it is: nothing about who
    # changed what.
    ask = request.body.pop("ask")
    assert request.body == {"v": 1, "server_name": SERVER, "space_id": sid}
    assert ask == resolve(server.directory.asks.of(sid))  # type: ignore[union-attr]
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


def test_a_community_that_is_being_closed_leaves_the_directory_until_that_is_taken_back() -> None:
    server = Server()
    sid = server.community(1)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    server.freeze(sid)
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [sid, sid]
    assert server.submission(sid) is None  # it pulled, got 404 and delisted it
    server.freeze(sid, frozen=False)
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [sid, sid, sid]
    assert server.submission(sid) is not None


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
        "/v1/submit", ConnectionRefusedError(), (503, {}), (400, {}), said("taken")
    )
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    expected = BACKOFF_MIN_MS
    for failures in (1, 2, 3):
        row = server.submission(sid)
        assert (row.failures, row.answer) == (failures, None)
        wait = row.due_ts - server.api.clock.now_ms
        assert expected <= wait <= expected + expected // 10 + 1
        server.api.clock.now_ms = row.due_ts
        server.tick()
        expected *= 2
    row = server.submission(sid)
    assert (row.failures, row.answer) == (0, "taken")
    assert len(server.directory_service.submitted()) == 4


def test_a_listing_taken_back_before_an_answer_came_is_submitted_too() -> None:
    """Without an answer nobody knows whether the directory lists it by now."""
    server = Server()
    sid = server.community(1, listed=False)
    server.directory_service.answer("/v1/submit", ConnectionResetError(), said("not_listed"))
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    server.list(sid, listed=False)
    server.api.advance(DEBOUNCE_MS)
    assert server.directory_service.submitted() == [sid, sid]
    assert server.submission(sid) is None


def test_too_many_requests_pauses_every_submission() -> None:
    server = Server()
    a, b = server.community(1, listed=False), server.community(2, listed=False)
    server.directory_service.answer(
        "/v1/submit",
        (429, {"errcode": "M_LIMIT_EXCEEDED", "retry_after_ms": 120_000}),
        said("taken"),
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
    assert (row.listed, row.failures, row.answer) == (True, 0, "refused")
    assert row.rejected_reason == "not_usir_server"
    # Refused communities are submitted again the next day: refusals can be lifted.
    assert row.due_ts - server.api.clock.now_ms >= RESUBMIT_MS
    server.directory_service.answer("/v1/submit", said("taken"))
    submit_when_due(server, sid)
    row = server.submission(sid)
    assert (row.answer, row.rejected_reason) == ("taken", None)


@pytest.mark.parametrize(
    "reason", [None, 7, "", "Removed", "x" * 65, "two words", "<b>no</b>", "no\n"]
)
def test_only_words_are_kept_as_reasons(reason: Any) -> None:
    """The reason ends up in the app and in the log."""
    server = Server()
    sid = server.community(1, listed=False)
    server.directory_service.answer(
        "/v1/submit", (403, {"errcode": "USIR_DIRECTORY_REJECTED", "reason": reason})
    )
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    row = server.submission(sid)
    assert (row.answer, row.rejected_reason) == ("refused", None)


def test_an_unreachable_server_hears_soon_that_it_is_reachable_again() -> None:
    """The directory could not fetch: it is told again after as long as that has lasted,
    from a minute to an hour, not the next day."""
    server = Server()
    sid = server.community(1, listed=False)
    server.directory_service.answer("/v1/submit", said("unreachable"))
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    since = server.submission(sid).answered_ts
    waits = [submit_when_due(server, sid) for _ in range(12)]
    row = server.submission(sid)
    assert (row.answer, row.since_ts, row.failures) == ("unreachable", since, 0)
    assert row.answered_ts == server.api.clock.now_ms > since
    assert BACKOFF_MIN_MS <= waits[0] <= 1.1 * BACKOFF_MIN_MS + 1
    lasted = waits[0]
    for wait in waits[1:]:
        expected = min(max(lasted, BACKOFF_MIN_MS), UNREACHABLE_MAX_MS)
        assert expected <= wait <= expected + expected // 10 + 1
        lasted += wait
    assert waits[-1] >= UNREACHABLE_MAX_MS
    server.directory_service.answer("/v1/submit", said("taken"))
    assert submit_when_due(server, sid) <= 1.1 * UNREACHABLE_MAX_MS + 1
    row = server.submission(sid)
    assert (row.answer, row.since_ts) == ("taken", server.api.clock.now_ms)
    assert row.due_ts - server.api.clock.now_ms >= RESUBMIT_MS


def test_a_directory_that_gets_through_to_somebody_else() -> None:
    """The name of this server leads to a machine that does not know the community."""
    server = Server()
    sid = server.community(1, listed=False)
    server.directory_service.answer("/v1/submit", said("not_listed"))
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    row = server.submission(sid)
    assert (row.answer, row.listed) == ("unreachable", True)


def test_a_pull_that_is_still_to_come_is_asked_about_again() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.directory_service.answer("/v1/submit", STILL_TO_COME)
    server.list(sid)
    changed = server.api.clock.now_ms
    server.api.advance(DEBOUNCE_MS)
    row = server.submission(sid)
    assert (row.answer, row.changed_ts, row.listed) == (None, changed, True)
    waits = [submit_when_due(server, sid) for _ in range(15)]
    assert waits[0] < 2 * BACKOFF_MIN_MS and waits[:9] == sorted(waits[:9])
    assert RESUBMIT_MS <= waits[-1] <= RESUBMIT_MS * 1.1 + 1
    # An unknown result says no more than none.
    server.directory_service.answer("/v1/submit", said("held"), said("taken"))
    submit_when_due(server, sid)
    assert server.submission(sid).answer is None
    submit_when_due(server, sid)
    row = server.submission(sid)
    assert (row.answer, row.changed_ts) == ("taken", None)
    # Without a change since, what it said last stands, and it is asked the next day.
    server.directory_service.answer("/v1/submit", STILL_TO_COME)
    submit_when_due(server, sid)
    row = server.submission(sid)
    assert (row.answer, row.changed_ts) == ("taken", None)
    assert row.due_ts - server.api.clock.now_ms >= RESUBMIT_MS


def test_a_server_that_was_off_asks_soon_whether_the_directory_has_pulled() -> None:
    server = Server()
    sid = server.community(1)
    server.directory_service.answer("/v1/submit", STILL_TO_COME, STILL_TO_COME, said("taken"))
    server.set_state(sid, NAME, {"name": "停机以前改了名"})
    server.api.advance(DEBOUNCE_MS)
    server.api.clock.advance(RESUBMIT_MS)
    server.tick()
    assert submit_when_due(server, sid) < 3 * BACKOFF_MIN_MS
    assert server.submission(sid).answer == "taken"


@pytest.mark.parametrize("before", [[], [STILL_TO_COME]])
def test_a_directory_that_was_down_is_asked_soon_whether_it_has_pulled(before: list[Any]) -> None:
    """It hears of the change only now, or has to begin again, however long ago that was."""
    server = Server()
    sid = server.community(1)
    down = [ConnectionResetError()] * 9
    server.directory_service.answer("/v1/submit", *before, *down, STILL_TO_COME, said("taken"))
    server.set_state(sid, NAME, {"name": "目录停着的时候改了名"})
    server.api.advance(DEBOUNCE_MS)
    waits = [submit_when_due(server, sid) for _ in [*before, *down]]
    assert sum(waits) > 4 * 60 * BACKOFF_MIN_MS
    assert server.submission(sid).failures == 0
    assert submit_when_due(server, sid) < 2 * BACKOFF_MIN_MS
    assert server.submission(sid).answer == "taken"


@pytest.mark.parametrize("answer", [said("unreachable"), STILL_TO_COME, said("taken")])
def test_a_delisted_community_is_submitted_until_the_directory_knows(answer: Any) -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    server.directory_service.answer("/v1/submit", answer)
    server.list(sid, listed=False)
    server.api.advance(DEBOUNCE_MS)
    assert server.submission(sid).listed
    submit_when_due(server, sid)
    assert server.submission(sid).listed
    server.directory_service.answer("/v1/submit", said("not_listed"))
    submit_when_due(server, sid)
    assert server.submission(sid) is None


@pytest.mark.parametrize("answer", [said("unreachable"), STILL_TO_COME])
def test_a_delisted_community_is_not_submitted_for_ever(answer: Any) -> None:
    """After seven days of not reaching this server the directory does not list it."""
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    server.directory_service.answer("/v1/submit", answer)
    server.list(sid, listed=False)
    server.api.advance(DEBOUNCE_MS)
    began = server.api.clock.now_ms
    while server.submission(sid) is not None:
        submit_when_due(server, sid)
    assert GIVE_UP_MS <= server.api.clock.now_ms - began <= GIVE_UP_MS + 2 * RESUBMIT_MS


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


def test_a_change_while_others_are_submitted_counts_as_one() -> None:
    """Many are due at once after an outage, and each takes its time. One of them changes
    before its turn comes: what the directory has yet to pull is asked about again soon."""
    server = Server()
    both = {server.community(seed, listed=False) for seed in (1, 2)}
    for sid in both:
        server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    server.api.advance(DEBOUNCE_MS)
    server.api.clock.advance(RESUBMIT_MS + RESUBMIT_JITTER_MS)
    changed = []

    def change_the_other() -> None:
        if not changed:
            [sid] = both - {server.directory_service.submitted()[-1]}
            changed.append(sid)
            server.set_state(sid, NAME, {"name": "轮到它以前改了名"})

    server.directory_service.on_submit = change_the_other
    server.directory_service.answer("/v1/submit", said("taken"), STILL_TO_COME, said("taken"))
    server.tick()
    assert server.directory_service.submitted()[-1:] == changed
    assert submit_when_due(server, changed[0]) <= 2 * BACKOFF_MIN_MS
    assert server.submission(changed[0]).changed_ts is None


def test_a_full_batch_schedules_the_next_one() -> None:
    server = Server()
    ids = [server.community(seed, listed=False) for seed in range(MAX_PER_FLUSH + 5)]
    for sid in ids:
        server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    assert len(server.directory_service.submitted()) == MAX_PER_FLUSH
    server.api.advance(DEBOUNCE_MS)
    assert sorted(server.directory_service.submitted()) == sorted(ids)


def renewed(server: Server, sid: str) -> bool:
    """Whether asking for an answer brings another submission."""
    before = len(server.directory_service.submitted())
    row = server.submission(sid)
    resolve(server.directory.submitter.renew(row))  # type: ignore[union-attr]
    server.api.advance(DEBOUNCE_MS)
    return len(server.directory_service.submitted()) > before


def test_an_old_answer_is_renewed_when_somebody_wants_to_know() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    server.api.advance(DEBOUNCE_MS)
    assert not renewed(server, sid)
    server.api.clock.advance(FRESH_MS)
    assert renewed(server, sid)
    # That one is fresh, and the next daily submission counts from it.
    assert not renewed(server, sid)
    assert server.submission(sid).due_ts >= server.submission(sid).answered_ts + RESUBMIT_MS

    # What the directory does not answer is tried again as it is, whoever asks.
    server.directory_service.answer("/v1/submit", ConnectionRefusedError())
    server.api.clock.advance(FRESH_MS)
    assert renewed(server, sid)
    due_ts = server.submission(sid).due_ts
    assert not renewed(server, sid)
    assert server.submission(sid).due_ts == due_ts


def test_what_goes_out_anyway_is_not_renewed() -> None:
    server = Server()
    sid = server.community(1, listed=False)
    server.list(sid)
    # A change that the directory has not heard of yet.
    assert server.submission(sid).answered_ts is None
    server.api.advance(DEBOUNCE_MS)
    server.api.clock.advance(FRESH_MS)
    store = server.directory.submitter.store  # type: ignore[union-attr]
    now = server.api.clock.now_ms
    # While it is being submitted, with an answer that is old already.
    assert resolve(store.claim(sid, server.submission(sid).due_ts, now + CLAIM_MS))
    resolve(server.directory.submitter.renew(server.submission(sid)))  # type: ignore[union-attr]
    assert server.submission(sid).due_ts == now + CLAIM_MS


def test_what_was_told_before_the_answers_were_kept_is_told_again() -> None:
    api = FakeModuleApi(SERVER)
    scripts = package_migrations()
    resolve(migrate(api, {**scripts, "directory": scripts["directory"][:1]}))
    before = [
        # space_id, listed, due_ts, failures, answered_ts, rejected_reason
        ("!never", False, 7_000, 1, None, None),
        ("!refused", True, 9_000, 0, 1_000, "removed"),
        ("!told", True, 9_000, 0, 1_000, None),
    ]

    def insert(t: Any) -> None:
        for row in before:
            t.execute("INSERT INTO usir_directory_submissions VALUES (?, ?, ?, ?, ?, ?)", row)

    resolve(api.run_db_interaction("test", insert))
    resolve(migrate(api, scripts))

    store = SubmissionStore(api)  # type: ignore[arg-type]
    never, refused, told = resolve(store.page("", 10, problems=False))
    assert (never.answer, never.changed_ts, never.due_ts) == (None, 7_000, 7_000)
    assert (refused.answer, refused.rejected_reason) == ("refused", "removed")
    assert (refused.since_ts, refused.changed_ts, refused.due_ts) == (1_000, None, 9_000)
    assert (told.answer, told.changed_ts, told.due_ts) == (None, 1_000, 1_000)


def test_a_row_is_claimed_once() -> None:
    """Two processes that see the same due row: only one submits it."""
    server = Server()
    store = SubmissionStore(server.api)  # type: ignore[arg-type]
    resolve(store.mark("!a", 500, 1000))
    assert resolve(store.claim("!a", 1000, 9000))
    assert not resolve(store.claim("!a", 1000, 9000))
    # A newer change is due earlier than the claim, and the answer leaves it be.
    resolve(store.mark("!a", 1500, 2000))
    resolve(store.answered("!a", 9000, answer="taken", answered_ts=1, next_ts=99))
    row = resolve(store.get("!a"))
    assert (row.due_ts, row.listed, row.answer) == (2000, True, "taken")
    assert row.changed_ts is not None
