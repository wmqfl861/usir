# SPDX-License-Identifier: AGPL-3.0-only
"""``community.crossings``: a join waits for an invitation that is on its way, and what
counts as a join under way. The reconciler's side is in ``test_reconciler.py``; between two
servers: tests/e2e/wp2."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import SynapseError
from synapse.types import UserID
from synapse.util.clock import Clock
from twisted.internet import defer, task

from usir_synapse.common.testing import FakeClock, resolve, started
from usir_synapse.community import crossings

HERE, THERE = "hs1.usir.test", "hs2.usir.test"
ANN, BOB, LOCAL = f"@ann:{THERE}", f"@bob:{THERE}", f"@cat:{HERE}"
CHANNEL, OTHER, PRIVATE = "!channel", "!other", "!private"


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
        self.federation = SimpleNamespace(on_make_join_request=self.template)
        self.joins = crossings.JoinsUnderWay(lambda: self.now.now_ms)
        crossings.install(
            SimpleNamespace(_hs=self), self.joins, lambda room_id: room_id in (CHANNEL, OTHER)
        )

    def get_room_member_handler(self) -> Any:
        return self.members

    def get_federation_handler(self) -> Any:
        return self.federation

    def get_clock(self) -> Clock:
        return self.clock

    def is_mine(self, user: UserID) -> bool:
        return user.domain == self.hostname

    async def change(
        self, _requester: Any, target: UserID, room_id: str, action: str, *, content: Any = None
    ) -> tuple[str, int]:
        await self.signature
        self.done.append((action, room_id, target.to_string()))
        return "$change", 7

    async def template(self, origin: str, room_id: str, user_id: str) -> str:
        if self.refusal is not None:
            raise self.refusal
        self.done.append(("template", room_id, user_id))
        return f"join of {user_id}"

    def invite(
        self, user_id: str, room_id: str, action: str = "invite"
    ) -> defer.Deferred[tuple[str, int]]:
        target = UserID.from_string(user_id)
        return started(self.members.update_membership(None, target, room_id, action, content={}))

    def ask_to_join(self, user_id: str, room_id: str, origin: str = THERE) -> defer.Deferred[str]:
        return started(self.federation.on_make_join_request(origin, room_id, user_id))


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
    joins.end(CHANNEL, ANN)
    joins.end(CHANNEL, ANN)  # a join that nobody asked for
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
