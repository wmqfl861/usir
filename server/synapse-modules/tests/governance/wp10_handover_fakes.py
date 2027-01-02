# SPDX-License-Identifier: AGPL-3.0-only
"""Two servers that hand reports over: hs1 (alice's) and hs2 (the community's and
carol's), joined by a made-up federation, and a directory that keeps what it is told.

``Network.post`` delivers a request of one server's module to the other's public API,
as Synapse's federation client would after the Matrix discovery; a server named in
``down`` gives no answer, and an unknown one none either.
"""

from __future__ import annotations

import json
from typing import Any

from synapse.api.errors import SynapseError
from twisted.internet import defer
from wp10_report_fakes import HERE, THERE, World

from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeRequest, started
from usir_synapse.governance.handover import PeerError

#: The address the other server's requests come from (documentation range).
PEER_ADDRESS = "198.51.100.9"


class Network:
    def __init__(self, *worlds: World) -> None:
        self.worlds = {world.server_name: world for world in worlds}
        self.down: set[str] = set()
        #: (from, to, path, body) of every request, and the answers.
        self.sent: list[tuple[str, str, str, dict[str, Any]]] = []
        self.answers: list[dict[str, Any]] = []
        for world in worlds:
            client = Client(self, world.server_name)
            world.governance.handovers.federation = client
            world.governance.inbound.federation = client

    async def post(
        self, origin: str, destination: str, path: str, body: dict[str, Any]
    ) -> dict[str, Any]:
        self.sent.append((origin, destination, path, body))
        world = self.worlds.get(destination)
        if world is None or destination in self.down:
            raise PeerError(None)
        request = FakeRequest(
            "POST",
            path,
            json_body=body,
            headers={"Content-Type": "application/json"},
            client_address=PEER_ADDRESS,
        )
        try:
            _, answer = await world.module.ctx.router.dispatch(Group.PUBLIC, request)  # type: ignore[arg-type]
        except SynapseError as e:
            raise PeerError(e.code) from None
        self.answers.append(answer)
        return answer

    def settle(self) -> None:
        """Runs what both servers scheduled, until nothing is left to run now."""
        for _ in range(10):
            before = len(self.sent)
            for world in self.worlds.values():
                world.api.advance(0)
            if len(self.sent) == before:
                return


class Client:
    """A server's federation client on the ``Network``."""

    def __init__(self, network: Network, origin: str) -> None:
        self._network = network
        self._origin = origin

    async def post(
        self, destination: str, path: str, body: dict[str, Any], timeout_ms: int, max_bytes: int
    ) -> bytes:
        answer = await self._network.post(self._origin, destination, path, body)
        return json.dumps(answer).encode()


class Slow:
    """A federation whose servers answer when the test says so."""

    def __init__(self) -> None:
        #: (server, path) of every request, in the order they were made.
        self.asked: list[tuple[str, str]] = []
        self._waiting: dict[tuple[str, str], defer.Deferred[bytes]] = {}

    async def post(
        self, destination: str, path: str, body: dict[str, Any], timeout_ms: int, max_bytes: int
    ) -> bytes:
        self.asked.append((destination, path))
        answer = self._waiting[destination, path] = defer.Deferred()
        return await answer

    @property
    def waiting(self) -> list[tuple[str, str]]:
        return list(self._waiting)

    def answer(self, server: str, path: str, answer: Any = None) -> None:
        """Ends one request: with this JSON, or without an answer."""
        waiting = self._waiting.pop((server, path))
        if answer is None:
            waiting.errback(PeerError(None))
        else:
            waiting.callback(json.dumps(answer).encode())


class Directory:
    """The directory's ``POST /v1/reports``: keeps the announcements, answers ``answer``,
    and with 202 whether it has the report: those in ``has``."""

    def __init__(self) -> None:
        self.announced: list[dict[str, Any]] = []
        self.answer = 202
        self.has: set[str] = set()

    async def announce(self, body: dict[str, Any]) -> bytes:
        self.announced.append(dict(body))
        if self.answer not in (200, 202):
            raise PeerError(self.answer)
        return json.dumps({"v": 1, "known": body["report_id"] in self.has}).encode()


def start(world: World) -> None:
    """Starts what is scheduled for now, also what that schedules in turn, without waiting
    for its end."""
    while due := [
        call
        for call in world.api.delayed_calls
        if call.active() and call.due_ms <= world.api.clock.now_ms
    ]:
        for call in due:
            call.called = True
            started(call.func(*call.args))


def servers(**options: Any) -> tuple[World, World, Network, Directory]:
    """hs1 and hs2 on one network, hs1 with the directory."""
    hs1 = World(**options)
    hs2 = World(server_name=THERE, **options)
    network = Network(hs1, hs2)
    directory = Directory()
    hs1.governance.handovers.directory = directory  # type: ignore[assignment]
    hs2.governance.handovers.directory = None
    return hs1, hs2, network, directory


__all__ = [
    "HERE",
    "PEER_ADDRESS",
    "THERE",
    "Client",
    "Directory",
    "Network",
    "Slow",
    "servers",
    "start",
]
