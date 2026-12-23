# SPDX-License-Identifier: AGPL-3.0-only
"""The block lists while the module starts, and when its start failed (T21 of the threat
model docs/threat-models/wp10-governance.md): nothing gets in because a list has not been
read yet.

Two sides ask. The ingress proxy asks about every federation request and gets no answer
before the module has started (tools/dev/smoke.py checks on a real proxy that everything
but a 200 stops the request). Synapse itself asks about events, joins and invites whenever
one of this server's users does something, whether the module has started or not.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any

import pytest
from synapse.api.errors import Codes, SynapseError
from twisted.internet import defer
from twisted.web.http_headers import Headers

from usir_synapse import UsirModule
from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_COMMUNITY_BLOCKED,
    USIR_GOVERNANCE_SERVER_BLOCKED,
    USIR_SERVICE_UNAVAILABLE,
)
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve, started
from usir_synapse.governance.guard import NOT_SPAM
from usir_synapse.governance.ingress import PATH, FederationCheck
from usir_synapse.governance.turns import FirstRead

HERE = "hs1.usir.test"
ALICE = f"@alice:{HERE}"
SPAMMER = "@s:spam.example"
CAROL = "@carol:good.example"
SPACE = "!" + "s" * 43
#: A room that names the blocked community as its own.
CHANNEL = "!" + "c" * 43
#: A room of nobody's, created on a server that is not blocked.
ROOM = "!" + "r" * 43
#: A room created here.
OWN_ROOM = "!" + "o" * 43
DAY_MS = 24 * 60 * 60 * 1000

SERVERS_READ = "usir_governance_blocked_list"
COMMUNITIES_READ = "usir_governance_blocked_community_ids"
#: Read before the lists; the tables are there by then.
TUNABLES_READ = "usir_tunables_load"


@dataclass
class Event:
    sender: str
    type: str = "m.room.message"
    state_key: str | None = None
    content: dict[str, Any] = field(default_factory=dict)
    room_id: str = ROOM
    event_id: str = "$" + "e" * 43
    unsigned: dict[str, Any] = field(default_factory=dict)

    def is_state(self) -> bool:
        return self.state_key is not None


class Api(FakeModuleApi):
    """One of its reads waits until it is released, or fails."""

    def __init__(self, desc: str, failure: Exception | None = None) -> None:
        super().__init__(HERE)
        self.desc = desc
        self.failure = failure
        self.held: list[defer.Deferred[None]] = []
        self.reads: list[str] = []
        self.left: list[tuple[str, str]] = []
        creators = {CHANNEL: CAROL, ROOM: CAROL, OWN_ROOM: ALICE}
        self.state = {
            room_id: {("m.room.create", ""): Event(creator, "m.room.create", "")}
            for room_id, creator in creators.items()
        }
        marker = {"v": 1, "space_id": SPACE, "key": "general", "kind": "chat"}
        self.state[CHANNEL][("org.usir.channel", "")] = Event(CAROL, "", "", marker)

    async def run_db_interaction(self, desc: str, func: Callable[..., Any], *args: Any) -> Any:
        self.reads.append(desc)
        if desc == self.desc:
            if self.failure is not None:
                raise self.failure
            wait: defer.Deferred[None] = defer.Deferred()
            self.held.append(wait)
            await wait
        return await super().run_db_interaction(desc, func, *args)

    def release(self) -> None:
        """What waited goes on, and nothing waits from now on."""
        self.desc, held, self.held = "", self.held, []
        for wait in held:
            wait.callback(None)

    async def get_room_state(self, room_id: str, event_filter: Any = None) -> dict[Any, Any]:
        wanted = list(event_filter or [])
        return {
            key: event
            for key, event in self.state.get(room_id, {}).items()
            if any(key[0] == t and (k is None or key[1] == k) for t, k in wanted)
        }

    async def update_room_membership(
        self, sender: str, target: str, room_id: str, new_membership: str, content: Any
    ) -> None:
        assert (sender, new_membership) == (target, "leave")
        self.left.append((target, room_id))


class Request:
    method = b"GET"
    uri = b"/_matrix/federation/v1/version"

    def __init__(self, origin: str) -> None:
        header = f'X-Matrix origin="{origin}",key="ed25519:a",sig="AAAA"'
        self.requestHeaders = Headers({b"Authorization": [header.encode()]})
        self.requester: str | None = None


def module_on(api: FakeModuleApi) -> UsirModule:
    return UsirModule(  # type: ignore[arg-type]
        UsirModule.parse_config({"subpackages": ["governance"]}), api, http=FakeAdminApi(api)
    )


class Server:
    """A server that starts again, with spam.example and one community on its lists."""

    def __init__(self, api: Api) -> None:
        before = FakeModuleApi(HERE)
        assert resolve(module_on(before).started)
        before.db.query(
            "INSERT INTO usir_governance_blocked_servers (entry, note, blocked_ts)"
            " VALUES (?, ?, ?)",
            ("spam.example", None, 1),
        )
        before.db.query(
            "INSERT INTO usir_governance_blocked_communities"
            " (space_id, server_name, name, note, blocked_ts) VALUES (?, ?, ?, ?, ?)",
            (SPACE, "good.example", None, None, 1),
        )
        api.db, api.users = before.db, before.users
        self.api = api
        self.module = module_on(api)

    def ingress(self, origin: str) -> defer.Deferred[Any]:
        """The proxy's question about a request of that server."""
        resource = self.api.resources[PATH]
        assert isinstance(resource, FederationCheck)

        async def ask() -> tuple[int, str | None]:
            try:
                status, _ = await resource._async_render_GET(Request(origin))  # type: ignore[arg-type]
            except SynapseError as e:
                return e.code, e.errcode
            return status, None

        return started(ask())

    def ask(self, name: str, *args: Any) -> defer.Deferred[Any]:
        """Synapse's way: the callbacks in turn, the first that does not pass decides."""

        async def in_turn() -> Any:
            for callback in self.api.module_callbacks[name]:
                answer = await callback(*args)
                if answer != NOT_SPAM:
                    return answer
            return NOT_SPAM

        return started(in_turn())


def refused(errcode: str) -> Any:
    return "M_FORBIDDEN", {"errcode": errcode}


def join(user_id: str, room_id: str) -> Event:
    return Event(user_id, "m.room.member", user_id, {"membership": "join"}, room_id)


def invite(inviter: str, invitee: str, room_id: str = ROOM) -> Event:
    return Event(inviter, "m.room.member", invitee, {"membership": "invite"}, room_id)


#: What Synapse asks, what the answer must be with the two lists above.
QUESTIONS: list[tuple[str, tuple[Any, ...], Any]] = [
    ("check_event_for_spam", (Event(SPAMMER),), Codes.FORBIDDEN),
    ("check_event_for_spam", (Event(CAROL),), NOT_SPAM),
    ("check_event_for_spam", (Event(ALICE),), NOT_SPAM),
    ("user_may_invite", (ALICE, SPAMMER, OWN_ROOM), refused(USIR_GOVERNANCE_SERVER_BLOCKED)),
    ("user_may_invite", (ALICE, CAROL, CHANNEL), refused(USIR_GOVERNANCE_COMMUNITY_BLOCKED)),
    ("user_may_invite", (ALICE, CAROL, OWN_ROOM), NOT_SPAM),
    (
        "federated_user_may_invite",
        (invite(SPAMMER, ALICE),),
        refused(USIR_GOVERNANCE_SERVER_BLOCKED),
    ),
    (
        "federated_user_may_invite",
        (invite(CAROL, ALICE, CHANNEL),),
        refused(USIR_GOVERNANCE_COMMUNITY_BLOCKED),
    ),
    ("federated_user_may_invite", (invite(CAROL, ALICE),), NOT_SPAM),
    (
        "user_may_join_room",
        (ALICE, CHANNEL, False),
        refused(USIR_GOVERNANCE_COMMUNITY_BLOCKED),
    ),
    ("user_may_join_room", (ALICE, ROOM, False), NOT_SPAM),
    ("user_may_join_room", (ALICE, OWN_ROOM, False), NOT_SPAM),
]


# ---- The ingress proxy -------------------------------------------------------------------


@pytest.mark.parametrize("read", [TUNABLES_READ, SERVERS_READ])
def test_requests_wait_however_long_the_start_takes(read: str) -> None:
    server = Server(Api(read))
    asked = [server.ingress("spam.example"), server.ingress("good.example")]
    server.api.advance(7 * DAY_MS)
    assert not server.module.started.called
    assert not any(answer.called for answer in asked)
    server.api.release()
    assert resolve(server.module.started) is True
    assert [resolve(answer) for answer in asked] == [
        (403, USIR_GOVERNANCE_SERVER_BLOCKED),
        (200, None),
    ]


@pytest.mark.parametrize("read", [TUNABLES_READ, SERVERS_READ, COMMUNITIES_READ])
def test_no_request_passes_after_a_failed_start(read: str) -> None:
    server = Server(Api(read, OSError("the database is away")))
    assert resolve(server.module.started) is False
    for origin in ("spam.example", "good.example"):
        assert resolve(server.ingress(origin)) == (503, USIR_SERVICE_UNAVAILABLE)
    # Not even once the lists have been read: the rest of the module is not running.
    server.api.failure, server.api.desc = None, ""
    assert resolve(server.ask("check_event_for_spam", Event(CAROL))) == NOT_SPAM
    assert resolve(server.ingress("good.example")) == (503, USIR_SERVICE_UNAVAILABLE)


# ---- Synapse's own questions -------------------------------------------------------------


@pytest.mark.parametrize("failed", [False, True], ids=["starting", "failed"])
@pytest.mark.parametrize(("name", "args", "answer"), QUESTIONS)
def test_the_lists_count_before_the_start_is_done_and_after_a_failed_one(
    name: str, args: tuple[Any, ...], answer: Any, failed: bool
) -> None:
    server = Server(Api(TUNABLES_READ, OSError("one bad value") if failed else None))
    assert server.module.started.called is failed
    assert SERVERS_READ not in server.api.reads and COMMUNITIES_READ not in server.api.reads
    assert resolve(server.ask(name, *args)) == answer


@pytest.mark.parametrize("failed", [False, True], ids=["starting", "failed"])
def test_a_join_that_nothing_was_known_about_is_undone_all_the_same(failed: bool) -> None:
    server = Server(Api(TUNABLES_READ, OSError("one bad value") if failed else None))
    unknown = "!" + "u" * 43
    assert resolve(server.ask("user_may_join_room", ALICE, unknown, False)) == NOT_SPAM
    server.api.state[unknown] = {("m.room.create", ""): Event(SPAMMER, "m.room.create", "")}
    for room_id in (unknown, CHANNEL, ROOM):
        for callback in server.api.module_callbacks["on_new_event"]:
            resolve(callback(join(ALICE, room_id), {}))
    server.api.advance(0)
    assert sorted(server.api.left) == sorted([(ALICE, unknown), (ALICE, CHANNEL)])


@pytest.mark.parametrize("read", [SERVERS_READ, COMMUNITIES_READ])
def test_nothing_passes_while_a_list_cannot_be_read(read: str) -> None:
    server = Server(Api(read, OSError("the database is away")))
    assert resolve(server.module.started) is False
    depends = {
        SERVERS_READ: ("check_event_for_spam", (Event(CAROL),)),
        COMMUNITIES_READ: ("user_may_join_room", (ALICE, ROOM, False)),
    }
    name, args = depends[read]
    for _ in range(2):  # an error, which Synapse passes on; it is no answer that sticks
        with pytest.raises(OSError, match="the database is away"):
            resolve(server.ask(name, *args))
    # What needs no list goes on: people here go on writing to each other.
    assert resolve(server.ask("check_event_for_spam", Event(ALICE))) == NOT_SPAM
    server.api.failure, server.api.desc = None, ""
    for name, args, answer in QUESTIONS:
        assert resolve(server.ask(name, *args)) == answer


def test_many_questions_at_once_make_one_read() -> None:
    server = Server(Api(TUNABLES_READ))
    server.api.desc = SERVERS_READ
    asked = [server.ask("check_event_for_spam", Event(SPAMMER)) for _ in range(5)]
    assert not any(answer.called for answer in asked)
    server.api.held.pop().callback(None)  # the start itself goes on waiting
    assert [resolve(answer) for answer in asked] == [Codes.FORBIDDEN] * 5
    assert server.api.reads.count(SERVERS_READ) == 1 and not server.module.started.called


# ---- Read once, by whoever asks first ----------------------------------------------------


def test_the_others_wait_for_the_first_to_read() -> None:
    reads: list[defer.Deferred[None]] = []

    async def read() -> None:
        reads.append(defer.Deferred())
        await reads[-1]
        first.done = True

    first = FirstRead(read)
    waiting = [started(first.wait()) for _ in range(3)]
    assert len(reads) == 1 and not any(w.called for w in waiting)
    reads[0].errback(OSError("away"))  # only the one who read gets it; the next one tries
    with pytest.raises(OSError, match="away"):
        resolve(waiting[0])
    assert len(reads) == 2 and not waiting[1].called and not waiting[2].called
    reads[1].callback(None)
    for w in waiting[1:]:
        resolve(w)
    resolve(first.wait())
    assert len(reads) == 2


def test_it_is_read_again_when_a_change_came_in_between() -> None:
    reads = 0

    async def read() -> None:
        nonlocal reads
        reads += 1
        first.done = reads == 2

    first = FirstRead(read)
    resolve(first.wait())
    assert reads == 2
