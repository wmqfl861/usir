# SPDX-License-Identifier: AGPL-3.0-only
"""``community.withdrawals``: whom Synapse tells when an application is taken back, and what
happens when that server does not answer. Between two servers: tests/e2e/wp2."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import RequestSendFailed, SynapseError
from synapse.util.clock import Clock
from twisted.internet import defer, task

from usir_synapse.common.testing import resolve, started
from usir_synapse.community import withdrawals

HERE, THERE = "hs2.usir.test", "hs1.usir.test"
SERVICE = f"@usir-service:{HERE}"
APPLICANT = f"@ann:{HERE}"
SPACE = "!space"
CREATE = {"type": "m.room.create", "state_key": "", "sender": f"@usir-service:{THERE}"}


class Server:
    """The parts of Synapse that a withdrawn knock passes through."""

    def __init__(self, room_state: Any, answer: Any = None) -> None:
        self.hostname = HERE
        self.reactor = task.Clock()
        self.clock = Clock(self.reactor, HERE)  # type: ignore[arg-type]
        self.knock = SimpleNamespace(
            room_id=SPACE, sender=APPLICANT, unsigned={"knock_room_state": room_state}
        )
        #: What was done, in order.
        self.done: list[tuple[str, ...]] = []
        self.answer = answer
        self.members = SimpleNamespace(remote_rescind_knock=self.take_back_here)
        withdrawals.install(
            SimpleNamespace(_hs=self), SERVICE, lambda server: server != "blocked.example"
        )

    def get_room_member_handler(self) -> Any:
        return self.members

    def get_federation_handler(self) -> Any:
        return self

    def get_federation_client(self) -> Any:
        return self

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self)

    def get_clock(self) -> Clock:
        return self.clock

    async def get_event(self, event_id: str) -> Any:
        assert event_id == "$knock"
        return self.knock

    async def _make_and_verify_event(
        self, hosts: list[str], room_id: str, user_id: str, membership: str, content: Any
    ) -> tuple[str, str, None]:
        self.done.append(("make", *hosts, room_id, user_id, membership))
        if isinstance(self.answer, Exception):
            raise self.answer
        if self.answer is not None:
            await self.answer
        return hosts[0], f"leave of {user_id}", None

    async def send_leave(self, hosts: list[str], event: str) -> None:
        self.done.append(("send", *hosts, event))

    async def take_back_here(self, *_args: Any) -> tuple[str, int]:
        self.done.append(("here",))
        return "$leave", 7

    def withdraw(self) -> defer.Deferred[tuple[str, int]]:
        content = {"membership": "leave"}
        return started(self.members.remote_rescind_knock("$knock", None, None, content))


TOLD = ("make", THERE, SPACE, APPLICANT, "leave")


def test_the_communitys_server_is_told_first() -> None:
    server = Server([{"type": "m.room.name", "content": {"name": "x"}}, CREATE])
    assert resolve(server.withdraw()) == ("$leave", 7)
    assert server.done == [TOLD, ("send", THERE, f"leave of {APPLICANT}"), ("here",)]


@pytest.mark.parametrize(
    "error",
    [
        SynapseError(502, "Failed to make_leave via any server"),
        RequestSendFailed(OSError(), can_retry=True),
        SynapseError(403, "not in the room"),  # refused meanwhile
        AssertionError(),  # an event that is not this leave
    ],
)
def test_the_application_is_gone_here_when_the_server_cannot_be_told(error: Exception) -> None:
    server = Server([CREATE], error)
    assert resolve(server.withdraw()) == ("$leave", 7)
    assert server.done == [TOLD, ("here",)]


def test_a_server_that_does_not_answer_keeps_nobody_waiting() -> None:
    server = Server([CREATE], defer.Deferred())
    left = server.withdraw()
    server.reactor.advance(withdrawals.TIMEOUT_S - 1)
    assert not left.called
    server.reactor.advance(1)
    assert resolve(left) == ("$leave", 7)
    assert server.done == [TOLD, ("here",)]


@pytest.mark.parametrize(
    "room_state",
    [
        None,
        "nonsense",
        ["nonsense", {"type": "m.room.create"}, {**CREATE, "sender": 7}],
        [{**CREATE, "sender": f"@bob:{THERE}"}],  # a room that is no community
        [{**CREATE, "sender": f"@usir-service-2:{THERE}"}],
        [{**CREATE, "sender": SERVICE}],  # says it is of this server
        [{**CREATE, "sender": "@usir-service:blocked.example"}],
    ],
)
def test_nobody_is_told_about_other_rooms(room_state: Any) -> None:
    server = Server(room_state)
    assert resolve(server.withdraw()) == ("$leave", 7)
    assert server.done == [("here",)]
