# SPDX-License-Identifier: AGPL-3.0-only
"""``community.crossings``: a join waits for an invitation that is on its way, what counts
as a join under way, and how long an invitation waits for the other server. The reconciler's
side is in ``test_reconciler.py`` and ``test_arrivals.py``; between two servers:
tests/e2e/wp2."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import HttpResponseException, RequestSendFailed, SynapseError
from synapse.types import UserID
from synapse.types.state import StateFilter
from synapse.util.clock import Clock
from twisted.internet import defer, task
from wp2_fakes import assert_read_in_part

from usir_synapse.common.testing import FakeClock, resolve, started
from usir_synapse.community import crossings

HERE, THERE = "hs1.usir.test", "hs2.usir.test"
ANN, BOB, LOCAL = f"@ann:{THERE}", f"@bob:{THERE}", f"@cat:{HERE}"
CHANNEL, OTHER, PRIVATE = "!channel", "!other", "!private"
#: A channel of a community on the other server.
THEIRS = "!theirs"
#: What the reconciler's invitations say about someone without a name.
NAMELESS: dict[str, Any] = {"displayname": None, "avatar_url": None}


class Server:
    """The parts of Synapse that invitations and joins of other servers' users pass."""

    def __init__(self) -> None:
        self.hostname = HERE
        self.reactor = task.Clock()
        self.clock = Clock(self.reactor, HERE)  # type: ignore[arg-type]
        self.now = FakeClock()
        #: What was done, in order.
        self.done: list[tuple[str, ...]] = []
        #: What each membership change waits for, here the signature of the user's server.
        self.signature: defer.Deferred[None] = defer.Deferred()
        self.refusal: Exception | None = None
        self.members = SimpleNamespace(update_membership=self.change)
        self.federation = SimpleNamespace(
            on_make_join_request=self.template, on_make_leave_request=self.template_to_leave
        )
        #: The content of every membership change, in order.
        self.contents: list[Any] = []
        #: What other servers say about their users.
        self.profile: Any = {}
        self.profiles = SimpleNamespace(get_profile=self.ask_for_profile)
        #: The requests to sign an invitation, with what the other server answers.
        self.requests: list[tuple[tuple[Any, ...], defer.Deferred[Any]]] = []
        client = SimpleNamespace(default_timeout_seconds=60, put_json=self.put_json)
        self.transport = SimpleNamespace(client=client, send_invite_v2=self.usual_request)
        #: Rooms with a user of this server in them, and those it does not know in full yet.
        self.rooms: set[str] = set()
        self.partial: set[str] = set()
        #: What this server's users were last told about themselves in a room, and what is
        #: part of the room: (membership, event ID) and event ID.
        self.told: dict[tuple[str, str], tuple[str, str]] = {}
        self.state: dict[tuple[str, str], str] = {}
        self.joins = crossings.JoinsUnderWay(lambda: self.now.now_ms)
        crossings.install(
            SimpleNamespace(_hs=self), self.joins, lambda room_id: room_id in (CHANNEL, OTHER)
        )

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self)

    def get_storage_controllers(self) -> Any:
        return SimpleNamespace(state=self)

    async def is_host_joined(self, room_id: str, host: str) -> bool:
        assert host == HERE
        return room_id in self.rooms

    async def is_partial_state_room(self, room_id: str) -> bool:
        return room_id in self.partial

    async def get_local_current_membership_for_user_in_room(
        self, user_id: str, room_id: str
    ) -> tuple[str | None, str | None]:
        return self.told.get((room_id, user_id), (None, None))

    async def get_current_state_ids(self, room_id: str, only: StateFilter) -> dict[Any, str]:
        [(event_type, user_id)] = only.concrete_types()
        found = self.state.get((room_id, user_id))
        return {} if found is None else {(event_type, user_id): found}

    def get_room_member_handler(self) -> Any:
        return self.members

    def get_federation_handler(self) -> Any:
        return self.federation

    def get_federation_transport_client(self) -> Any:
        return self.transport

    def get_profile_handler(self) -> Any:
        return self.profiles

    def get_clock(self) -> Clock:
        return self.clock

    def run_as_background_process(self, _desc: str, func: Any) -> defer.Deferred[Any]:
        return started(func())

    def is_mine(self, user: UserID) -> bool:
        return user.domain == self.hostname

    async def change(
        self, _requester: Any, target: UserID, room_id: str, action: str, *, content: Any = None
    ) -> tuple[str, int]:
        self.contents.append(content)
        await self.signature
        self.done.append((action, room_id, target.to_string()))
        return "$change", 7

    async def template(self, origin: str, room_id: str, user_id: str) -> str:
        if self.refusal is not None:
            raise self.refusal
        self.done.append(("template", room_id, user_id))
        return f"join of {user_id}"

    async def template_to_leave(self, origin: str, room_id: str, user_id: str) -> str:
        if self.refusal is not None:
            raise self.refusal
        self.done.append(("leave", room_id, user_id))
        return f"leave of {user_id}"

    def invite(
        self,
        user_id: str,
        room_id: str,
        action: str = "invite",
        content: dict[str, Any] = NAMELESS,
    ) -> defer.Deferred[tuple[str, int]]:
        target = UserID.from_string(user_id)
        change = self.members.update_membership(None, target, room_id, action, content=content)
        return started(change)

    def ask_to_join(self, user_id: str, room_id: str, origin: str = THERE) -> defer.Deferred[str]:
        return started(self.federation.on_make_join_request(origin, room_id, user_id))

    def ask_to_leave(self, user_id: str, room_id: str, origin: str = THERE) -> defer.Deferred[str]:
        return started(self.federation.on_make_leave_request(origin, room_id, user_id))

    async def ask_for_profile(self, user_id: str) -> Any:
        self.done.append(("profile", user_id))
        if isinstance(self.profile, Exception):
            raise self.profile
        return self.profile

    async def usual_request(self, *request: Any) -> str:
        return "signed as usual"

    async def put_json(self, destination: str, path: str, **options: Any) -> Any:
        answer: defer.Deferred[Any] = defer.Deferred()
        self.requests.append(((destination, path, options), answer))
        return await answer

    def ask_to_sign(self, room_id: str = CHANNEL) -> defer.Deferred[Any]:
        return started(self.transport.send_invite_v2(THERE, room_id, "$an/event", {"event": 1}))


def test_a_join_follows_the_invitation_that_is_on_its_way() -> None:
    server = Server()
    invited = server.invite(ANN, CHANNEL)
    join = server.ask_to_join(ANN, CHANNEL)
    server.reactor.advance(crossings.INVITATION_S - 1)
    assert not join.called
    server.signature.callback(None)
    server.reactor.advance(0)
    assert (resolve(invited), resolve(join)) == (("$change", 7), f"join of {ANN}")
    assert server.done == [("invite", CHANNEL, ANN), ("template", CHANNEL, ANN)]
    assert server.reactor.getDelayedCalls() == []  # nothing left that would time out


def test_who_declines_an_invitation_that_is_on_its_way_leaves_after_it() -> None:
    """Or who takes an application back. Otherwise they would stay invited here."""
    server = Server()
    invited = server.invite(ANN, CHANNEL)
    leave = server.ask_to_leave(ANN, CHANNEL)
    server.reactor.advance(crossings.INVITATION_S - 1)
    assert not leave.called
    server.signature.callback(None)
    server.reactor.advance(0)
    assert (resolve(invited), resolve(leave)) == (("$change", 7), f"leave of {ANN}")
    assert server.done == [("invite", CHANNEL, ANN), ("leave", CHANNEL, ANN)]
    assert server.reactor.getDelayedCalls() == []
    assert server.joins.wait_ms(CHANNEL, ANN) == 0  # only a join keeps invitations back


def test_a_leave_waits_for_nothing_else_and_not_for_ever() -> None:
    server = Server()
    for user_id, room_id in ((ANN, OTHER), (BOB, CHANNEL), (ANN, PRIVATE), (LOCAL, CHANNEL)):
        server.invite(user_id, room_id)
    assert resolve(server.ask_to_leave(ANN, CHANNEL)) == f"leave of {ANN}"
    assert resolve(server.ask_to_leave(ANN, PRIVATE)) == f"leave of {ANN}"
    # Synapse refuses what is asked about somebody of another server.
    assert resolve(server.ask_to_leave(BOB, CHANNEL, HERE)) == f"leave of {BOB}"
    leave = server.ask_to_leave(ANN, OTHER)
    server.reactor.advance(crossings.INVITATION_S)
    assert resolve(leave) == f"leave of {ANN}"
    server.refusal = SynapseError(403, "You are not invited to this room.")
    with pytest.raises(SynapseError, match="You are not invited"):
        resolve(server.ask_to_leave(ANN, CHANNEL))


def says(
    action: str, server: Server, room_id: str = THEIRS, user_id: str = LOCAL
) -> defer.Deferred[Any]:
    """A user of this server joins or leaves a room, being invited as far as they were told."""
    server.told[(room_id, user_id)] = ("invite", "$invitation")
    server.signature.callback(None)
    target = UserID.from_string(user_id)
    return started(server.members.update_membership(None, target, room_id, action))


@pytest.mark.parametrize("action", ["join", "leave"])
def test_whoever_answers_an_invitation_waits_until_it_is_part_of_the_room(action: str) -> None:
    server = Server()
    server.rooms.add(THEIRS)
    server.state[(THEIRS, LOCAL)] = "$removal"  # they were there before
    answer = says(action, server)
    server.reactor.advance(1)
    assert not answer.called
    server.state[(THEIRS, LOCAL)] = "$invitation"
    server.reactor.advance(0.1)
    assert resolve(answer) == ("$change", 7)
    assert server.reactor.getDelayedCalls() == []


def test_whoever_removes_somebody_invited_does_not_wait() -> None:
    server = Server()
    server.rooms.add(THEIRS)
    assert resolve(says("kick", server)) == ("$change", 7)


@pytest.mark.parametrize("why", ["not in the room", "not all of it", "ours", "withdrawn"])
def test_a_join_does_not_wait_where_that_changes_nothing(why: str) -> None:
    server = Server()
    room_id = CHANNEL if why == "ours" else THEIRS
    if why != "not in the room":
        server.rooms.add(room_id)
    if why == "not all of it":
        server.partial.add(room_id)
    join = says("join", server, room_id)
    if why == "withdrawn":
        assert not join.called
        server.told[(room_id, LOCAL)] = ("leave", "$withdrawal")
        server.reactor.advance(0.1)
    assert resolve(join) == ("$change", 7)


def test_an_invitation_that_does_not_arrive_keeps_a_join_waiting_for_seconds_only() -> None:
    server = Server()
    server.rooms.add(THEIRS)
    join = says("join", server)
    for _ in range(crossings.ANSWERED_S * 10 - 1):
        server.reactor.advance(0.1)
    assert not join.called
    server.reactor.advance(0.1)
    assert resolve(join) == ("$change", 7)


def test_a_join_waits_for_nothing_else() -> None:
    server = Server()
    server.invite(ANN, OTHER)
    server.invite(BOB, CHANNEL)
    server.invite(LOCAL, CHANNEL)
    server.invite(ANN, CHANNEL, "kick")
    server.invite(ANN, PRIVATE)
    for room_id in (CHANNEL, PRIVATE):
        assert resolve(server.ask_to_join(ANN, room_id)) == f"join of {ANN}"


def test_an_invitation_that_takes_too_long_keeps_nobody_waiting() -> None:
    server = Server()
    server.invite(ANN, CHANNEL)
    join = server.ask_to_join(ANN, CHANNEL)
    server.reactor.advance(crossings.INVITATION_S)
    assert resolve(join) == f"join of {ANN}"
    # The invitation goes on, and later ones are not held up.
    server.signature.callback(None)
    assert resolve(server.invite(ANN, CHANNEL)) == ("$change", 7)


def test_a_join_is_under_way_until_it_is_here_or_has_taken_too_long() -> None:
    server = Server()
    joins = server.joins
    assert joins.wait_ms(CHANNEL, ANN) == 0
    resolve(server.ask_to_join(ANN, CHANNEL))
    assert joins.wait_ms(CHANNEL, ANN) == crossings.JOIN_MS
    assert joins.wait_ms(OTHER, ANN) == joins.wait_ms(CHANNEL, BOB) == 0
    server.now.advance(1000)
    resolve(server.ask_to_join(BOB, CHANNEL))
    assert joins.wait_ms(CHANNEL, ANN) == crossings.JOIN_MS - 1000
    assert joins.end(CHANNEL, ANN)
    assert not joins.end(CHANNEL, ANN)  # a join that nobody asked for
    assert (joins.wait_ms(CHANNEL, ANN), joins.wait_ms(CHANNEL, BOB)) == (0, crossings.JOIN_MS)
    server.now.advance(crossings.JOIN_MS)
    assert joins.wait_ms(CHANNEL, BOB) == 0
    resolve(server.ask_to_join(ANN, OTHER))
    assert list(joins._since) == [(OTHER, ANN)]  # what is over is forgotten


def test_it_is_under_way_as_soon_as_it_is_asked_for() -> None:
    server = Server()
    server.invite(ANN, CHANNEL)
    server.ask_to_join(ANN, CHANNEL)  # still waits for the invitation
    assert server.joins.wait_ms(CHANNEL, ANN) == crossings.JOIN_MS


def test_a_join_that_is_refused_is_not_under_way() -> None:
    server = Server()
    server.refusal = SynapseError(403, "You do not belong to any of the required rooms/spaces")
    with pytest.raises(SynapseError, match="You do not belong"):
        resolve(server.ask_to_join(ANN, CHANNEL))
    assert server.joins.wait_ms(CHANNEL, ANN) == 0


@pytest.mark.parametrize(
    ("user_id", "room_id"), [(ANN, PRIVATE), (LOCAL, CHANNEL), ("nonsense", CHANNEL)]
)
def test_what_synapse_refuses_or_is_no_business_of_communities_is_left_to_it(
    user_id: str, room_id: str
) -> None:
    server = Server()
    assert resolve(server.ask_to_join(user_id, room_id)) == f"join of {user_id}"
    assert server.joins.wait_ms(room_id, user_id) == 0


def test_a_room_does_not_wait_long_for_a_signature() -> None:
    server = Server()
    signed = server.ask_to_sign()
    server.reactor.advance(crossings.ANSWER_S - 1)
    assert not signed.called
    server.reactor.advance(1)
    with pytest.raises(RequestSendFailed):
        resolve(signed)
    # The request goes on, for as long as usual: an answer shows that the server is up.
    [((destination, path, options), answer)] = server.requests
    assert destination == THERE
    assert path == "/_matrix/federation/v2/invite/%21channel/%24an%2Fevent"
    assert_read_in_part(options.pop("parser"))
    assert options == {"data": {"event": 1}, "ignore_backoff": True, "timeout": 60_000}
    answer.callback({"event": 2})
    assert server.reactor.getDelayedCalls() == []


def answered(code: int) -> HttpResponseException:
    return HttpResponseException(code, "No", b"{}")


@pytest.mark.parametrize(
    ("answer", "outcome"),
    [
        (answered(403), 403),
        (RequestSendFailed(answered(429), can_retry=True), 429),  # not down: asked too often
        (RequestSendFailed(answered(503), can_retry=True), None),
        (RequestSendFailed(OSError("no such name"), can_retry=False), None),
    ],
)
def test_what_the_server_says_is_final(answer: Exception, outcome: int | None) -> None:
    server = Server()
    signed = server.ask_to_sign()
    server.requests[0][1].errback(answer)
    with pytest.raises((HttpResponseException, RequestSendFailed)) as raised:
        resolve(signed)
    assert getattr(raised.value, "code", None) == outcome
    assert len(server.requests) == 1


def test_a_cut_connection_gets_a_second_try_while_the_room_waits() -> None:
    server = Server()
    cut = RequestSendFailed(ConnectionError("cut"), can_retry=True)
    signed = server.ask_to_sign()
    server.requests[0][1].errback(cut)
    server.requests[1][1].callback({"event": 2})
    assert resolve(signed) == {"event": 2}
    for first_after_s in (0, crossings.ANSWER_S):
        server.requests.clear()
        failed = server.ask_to_sign()
        server.reactor.advance(first_after_s)
        server.requests[0][1].errback(cut)
        if not first_after_s:
            server.requests[1][1].errback(cut)
        with pytest.raises(RequestSendFailed):
            resolve(failed)
        assert len(server.requests) == (1 if first_after_s else 2)


def test_other_rooms_wait_as_usual() -> None:
    server = Server()
    assert resolve(server.ask_to_sign(PRIVATE)) == "signed as usual"
    assert server.requests == []


@pytest.mark.parametrize(
    ("profile", "content"),
    [
        ({"displayname": "Ann", "avatar_url": "mxc://a/b", "m.tz": "UTC"}, ("Ann", "mxc://a/b")),
        ({"displayname": 7}, (None, None)),
        ([], (None, None)),
        (SynapseError(502, "Failed to fetch profile"), (None, None)),
    ],
)
def test_who_is_invited_is_asked_before_the_room_is_held(
    profile: Any, content: tuple[str | None, str | None]
) -> None:
    server = Server()
    server.profile = profile
    server.invite(ANN, CHANNEL, content={})
    assert server.done == [("profile", ANN)]
    assert server.contents == [dict(zip(crossings.PROFILE, content, strict=True))]


def test_nobody_is_asked_about_other_users_or_what_the_invitation_says() -> None:
    server = Server()
    server.invite(ANN, CHANNEL)
    server.invite(LOCAL, CHANNEL, content={})
    server.invite(ANN, PRIVATE, content={})
    server.invite(ANN, CHANNEL, "kick", content={})
    assert server.done == []
    assert server.contents == [NAMELESS, {}, {}, {}]
