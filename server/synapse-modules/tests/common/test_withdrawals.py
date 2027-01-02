# SPDX-License-Identifier: AGPL-3.0-only
"""``common.withdrawals``: who hears that somebody declined an invitation or took back an
application, and when, if they are away. Between two servers:
tests/community/test_synapse_two_servers.py and tests/e2e/wp2."""

from __future__ import annotations

from collections.abc import Iterable
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import HttpResponseException, RequestSendFailed, SynapseError
from synapse.util.clock import Clock
from synapse.util.retryutils import NotRetryingDestination
from twisted.internet import defer, task

from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakePolicy, resolve, started
from usir_synapse.common.withdrawals import LOOK_MS, MOST_TRIES, TASK, TIMEOUT_S
from usir_synapse.module import UsirModule

HERE, THERE, ELSEWHERE, BLOCKED = "hs2.test", "hs1.test:8448", "hs3.test", "blocked.test"
ANN, BOB = f"@ann:{HERE}", f"@bob:{THERE}"
SERVICE = f"@usir-service:{ELSEWHERE}"
ROOM = "!the/room"
CREATE = {"type": "m.room.create", "state_key": "", "sender": SERVICE}

AWAY = RequestSendFailed(OSError("no route to host"), can_retry=True)
STILL_AWAY = NotRetryingDestination(0, 60_000, THERE)
#: The answers of one that is there.
REFUSED = HttpResponseException(403, "no", b"{}")
UNKNOWN = HttpResponseException(404, "no", b"{}")
NONSENSE = RequestSendFailed(ValueError("no JSON"), can_retry=False)


def event(event_id: str, membership: str, sender: str) -> Any:
    return SimpleNamespace(
        event_id=event_id,
        room_id=ROOM,
        sender=sender,
        state_key=ANN,
        content={"membership": membership, "reason": "因为"},
        unsigned={},
    )


class World:
    """A server, and what it does about the others, in order."""

    def __init__(self, asked: Any, before: World | None = None, *, process: Any = None) -> None:
        self.api = FakeModuleApi(HERE, worker_name=process)
        self.reactor = task.Clock()
        self.done: list[tuple[str, ...]] = []
        self.events: dict[str, Any] = {"$asked": asked}
        #: What Synapse has as the last of ann in that room.
        self.last: str | None = "$asked"
        #: Who answers what, and what is in the way of ``make_leave`` and ``send_leave``.
        self.answers: dict[str, Any] = {}
        self.in_the_way: list[Any] = []
        self.members = SimpleNamespace(
            remote_reject_invite=None,
            remote_rescind_knock=None,
            _generate_local_out_of_band_leave=self._note_here,
        )
        federation = SimpleNamespace(
            do_remotely_reject_invite=self._decline, _make_and_verify_event=self._make
        )
        self.api._hs = SimpleNamespace(  # type: ignore[attr-defined]
            hostname=HERE,
            should_send_federation=lambda: False,
            get_clock=lambda: Clock(self.reactor, HERE),  # type: ignore[arg-type]
            get_datastores=lambda: SimpleNamespace(main=self),
            get_federation_client=lambda: SimpleNamespace(
                transport_layer=SimpleNamespace(client=None, make_membership_event=None),
                make_membership_event=None,
                send_leave=self._send,
            ),
            get_federation_handler=lambda: federation,
            get_federation_http_client=lambda: SimpleNamespace(get_json=self._get_json),
            get_room_member_handler=lambda: self.members,
        )
        self.api.db.query(
            "CREATE TABLE local_current_membership (room_id TEXT, user_id TEXT, membership TEXT,"
            " event_id TEXT, event_stream_ordering INTEGER)"
        )
        self.api.db.query(  # ``common.reconnect`` finds nobody in these two
            "CREATE TABLE current_state_events"
            " (room_id TEXT, type TEXT, state_key TEXT, membership TEXT)"
        )
        if before is not None:  # it starts again, with what is in its database
            self.api.clock, self.api.db = before.api.clock, before.api.db
            self.events, self.last = before.events, before.last
        self.policy = FakePolicy()
        self.policy.blocked_servers.add(BLOCKED)

    # What Synapse does.

    async def _decline(self, servers: list[str], *args: Any) -> tuple[Any, int]:
        self.done.append(("at once", *servers))
        room_id, user_id, content = args
        assert (room_id, user_id, content["reason"]) == (ROOM, ANN, "因为")
        for server in servers:
            answer = self.answers.get(server)
            if isinstance(answer, defer.Deferred):
                await answer
            if answer is None:
                self.last = "$told"
                return SimpleNamespace(event_id="$told"), 7
        raise SynapseError(502, "Failed to make_leave via any server")

    async def _note_here(
        self, asked: Any, txn_id: str | None, requester: Any, content: dict[str, Any]
    ) -> tuple[str, int]:
        assert (asked.event_id, txn_id, requester) == ("$asked", "txn", "ann's phone")
        content["membership"] = "leave"
        self.done.append(("here",))
        self.events["$here"], self.last = event("$here", "leave", ANN), "$here"
        return "$here", 8

    async def _get_json(self, server: str, path: str, **options: Any) -> dict[str, Any]:
        assert path == "/_matrix/federation/v1/make_leave/%21the%2Froom/%40ann%3Ahs2.test"
        assert not options.get("ignore_backoff")
        assert options["parser"].MAX_RESPONSE_SIZE == 256 * 1024
        self.done.append(("asks", server))
        if (answer := self.answers.get(server)) is not None:
            raise answer
        return {}

    async def _make(
        self, servers: list[str], room_id: str, user_id: str, membership: str, content: Any
    ) -> tuple[str, str, None]:
        assert (room_id, user_id, membership) == (ROOM, ANN, "leave")
        assert content == {"membership": "leave", "reason": "因为"}
        self._is_in_the_way()
        return servers[0], "her leave", None

    async def _send(self, servers: list[str], leave: str) -> None:
        assert leave == "her leave"
        self._is_in_the_way()
        self.done.append(("told", *servers))

    def _is_in_the_way(self) -> None:
        match self.in_the_way.pop(0) if self.in_the_way else None:
            case Exception() as e:
                raise e
            case str() as event_id:
                self.last = event_id

    # Its store.

    async def get_event(self, event_id: str) -> Any:
        return self.events[event_id]

    async def get_events(self, event_ids: Iterable[str]) -> dict[str, Any]:
        return {i: self.events[i] for i in event_ids if i in self.events}

    async def get_events_as_list(self, event_ids: list[str]) -> list[Any]:
        assert not event_ids
        return []

    async def get_local_current_membership_for_user_in_room(
        self, user_id: str, room_id: str
    ) -> tuple[str | None, str | None]:
        assert (user_id, room_id) == (ANN, ROOM)
        return ("leave", self.last) if self.last else (None, None)

    def untold(self) -> list[Any]:
        return self.api.db.query("SELECT event_id, servers FROM usir_common_withdrawals")

    # What happens.

    def starts(self) -> World:
        config = UsirModule.parse_config({"subpackages": []})
        module = UsirModule(config, self.api, http=FakeAdminApi(self.api))  # type: ignore[arg-type]
        module.ctx.policy.install(self.policy, owner="test")
        resolve(module.started)
        return self

    def leaves(self) -> defer.Deferred[tuple[str, int]]:
        members, asked = self.members, self.events["$asked"].content["membership"]
        leave = {"invite": members.remote_reject_invite, "knock": members.remote_rescind_knock}[
            asked
        ]
        return started(leave("$asked", "txn", "ann's phone", {"reason": "因为"}))

    def since(self) -> list[tuple[str, ...]]:
        done, self.done = self.done, []
        return done

    def looks(self, times: int = 1) -> list[tuple[str, ...]]:
        """What it does then."""
        self.since()
        for _ in range(times):
            self.api.advance(LOOK_MS)
            self.api.run_looping_call(f"usir_{TASK}")
        return self.since()


def invitation(state: Any = None, *, by: str = BOB) -> Any:
    asked = event("$asked", "invite", by)
    asked.unsigned = {"invite_room_state": [CREATE] if state is None else state}
    return asked


def application(state: Any = None) -> Any:
    asked = event("$asked", "knock", ANN)
    asked.unsigned = {"knock_room_state": [CREATE] if state is None else state}
    return asked


@pytest.mark.parametrize(
    ("asked", "servers"),
    [(invitation(), (THERE, ELSEWHERE)), (application(), (ELSEWHERE,))],
    ids=["an invitation", "an application"],
)
def test_the_others_are_told_first(asked: Any, servers: tuple[str, ...]) -> None:
    world = World(asked).starts()
    assert resolve(world.leaves()) == ("$told", 7)
    assert world.since() == [("at once", *servers)]
    assert world.looks(3) == []


@pytest.mark.parametrize("answer", [AWAY, STILL_AWAY], ids=["away", "still away"])
def test_who_is_away_is_told_once_they_are_back(answer: Exception) -> None:
    world = World(invitation([])).starts()
    world.answers[THERE] = answer
    assert resolve(world.leaves()) == ("$here", 8)
    assert world.since() == [("at once", THERE), ("here",)]
    assert world.looks(3 * MOST_TRIES) == 3 * MOST_TRIES * [("asks", THERE)]
    del world.answers[THERE]
    assert world.looks(3) == [("asks", THERE), ("told", THERE)]


def test_whoever_is_there_of_the_two_is_told() -> None:
    world = World(invitation()).starts()
    world.answers = {THERE: AWAY, ELSEWHERE: AWAY}
    resolve(world.leaves())
    del world.answers[ELSEWHERE]
    assert world.looks(3) == [("asks", THERE), ("asks", ELSEWHERE), ("told", ELSEWHERE)]


def test_a_server_that_does_not_answer_keeps_nobody_waiting() -> None:
    world = World(application()).starts()
    world.answers[ELSEWHERE] = defer.Deferred()
    left = world.leaves()
    world.reactor.advance(TIMEOUT_S - 1)
    assert not left.called
    world.reactor.advance(1)
    assert resolve(left) == ("$here", 8)
    del world.answers[ELSEWHERE]
    assert world.looks(3) == [("asks", ELSEWHERE), ("told", ELSEWHERE)]


@pytest.mark.parametrize("answer", [REFUSED, UNKNOWN], ids=["refused", "unknown"])
def test_who_says_that_there_is_nothing_to_decline_is_not_asked_again(answer: Exception) -> None:
    world = World(invitation()).starts()
    world.answers = {THERE: answer, ELSEWHERE: AWAY}
    resolve(world.leaves())
    assert world.looks(3) == [("asks", THERE), *3 * [("asks", ELSEWHERE)]]
    world.answers[ELSEWHERE] = answer
    assert world.looks(3) == [("asks", ELSEWHERE)]
    assert world.untold() == []


def test_who_is_there_and_cannot_be_told_is_asked_a_few_times() -> None:
    world = World(invitation([])).starts()
    world.answers[THERE] = NONSENSE
    resolve(world.leaves())
    assert world.looks(3 * MOST_TRIES) == MOST_TRIES * [("asks", THERE)]


def test_who_goes_away_again_meanwhile_is_told_later() -> None:
    world = World(invitation([])).starts()
    world.answers[THERE] = AWAY
    resolve(world.leaves())
    del world.answers[THERE]
    world.in_the_way = [None, SynapseError(502, "Failed to send_leave via any server")]
    assert world.looks() == [("asks", THERE)]
    assert world.looks(3) == [("asks", THERE), ("told", THERE)]


def test_who_is_invited_again_has_not_declined() -> None:
    world = World(invitation([])).starts()
    world.answers[THERE] = AWAY
    resolve(world.leaves())
    world.last = "$invited again"
    del world.answers[THERE]
    assert world.looks(3) == []


def test_who_is_invited_again_in_this_moment_has_not_declined() -> None:
    world = World(invitation([])).starts()
    world.answers[THERE] = AWAY
    resolve(world.leaves())
    del world.answers[THERE]
    world.in_the_way = ["$invited again"]
    assert world.looks(3) == [("asks", THERE)]


def test_they_are_told_of_a_room_that_is_deleted_here() -> None:
    world = World(invitation([])).starts()
    world.answers[THERE] = AWAY
    resolve(world.leaves())
    world.last = None
    del world.answers[THERE]
    assert world.looks(3) == [("asks", THERE), ("told", THERE)]


@pytest.mark.parametrize(
    "asked",
    [
        application("nonsense"),
        application(["nonsense", {"type": "m.room.create"}, {**CREATE, "sender": 7}]),
        application([{**CREATE, "sender": "nobody"}]),
        application([{**CREATE, "sender": f"@usir-service:{HERE}"}]),
        application([{**CREATE, "sender": f"@usir-service:{BLOCKED}"}]),
        invitation([], by=f"@bob:{BLOCKED}"),
    ],
    ids=[
        "nonsense",
        "no creator",
        "no user",
        "says it is from here",
        "blocked",
        "by a blocked one",
    ],
)
def test_nobody_is_told_where_nobody_is_known(asked: Any) -> None:
    world = World(asked).starts()
    assert resolve(world.leaves()) == ("$here", 8)
    assert world.since() == [("here",)]
    assert world.looks(3) == []


def test_who_is_blocked_since_is_not_asked() -> None:
    world = World(invitation([])).starts()
    world.answers[THERE] = AWAY
    resolve(world.leaves())
    world.policy.blocked_servers.add(THERE)
    assert world.looks(3) == []
    assert world.untold() == []


def test_they_are_told_after_another_start() -> None:
    """Of an application, its answer and all that came with it are erased by then."""
    world = World(application()).starts()
    world.answers[ELSEWHERE] = AWAY
    resolve(world.leaves())
    del world.events["$asked"]
    world = World(None, world).starts()
    assert world.looks(3) == [("asks", ELSEWHERE), ("told", ELSEWHERE)]
    assert World(None, world).starts().looks(3) == []


@pytest.mark.parametrize("days", [29, 30])
def test_a_start_gives_up_what_is_older_than_thirty_days(days: int) -> None:
    world = World(invitation()).starts()
    world.answers = {THERE: AWAY, ELSEWHERE: AWAY}
    resolve(world.leaves())
    world.api.clock.advance(days * 24 * 3_600_000)
    assert world.untold() == [("$here", f"{THERE} {ELSEWHERE}")]
    kept = World(None, world).starts().looks()
    assert kept == ([("asks", THERE), ("told", THERE)] if days == 29 else [])
    assert world.untold() == []


def test_of_one_that_is_deleted_here_nothing_is_told_after_another_start() -> None:
    """Nothing says any more who it was."""
    world = World(invitation([])).starts()
    world.answers[THERE] = AWAY
    resolve(world.leaves())
    gone = ("$gone", ELSEWHERE, world.api.clock.now_ms)
    world.api.db.query("INSERT INTO usir_common_withdrawals VALUES (?, ?, ?)", gone)
    assert World(None, world).starts().looks(3) == [("asks", THERE), ("told", THERE)]
    assert world.untold() == []


def test_who_declines_after_the_first_look_is_told_in_the_same_way() -> None:
    world = World(invitation([])).starts()
    assert world.looks() == []
    world.answers[THERE] = AWAY
    resolve(world.leaves())
    del world.answers[THERE]
    assert world.looks(3) == [("asks", THERE), ("told", THERE)]


def test_other_processes_leave_it_to_the_main_one() -> None:
    world = World(invitation(), process="w1").starts()
    assert world.members.remote_reject_invite is None
    assert f"usir_{TASK}" not in [call.desc for call in world.api.looping_calls]
