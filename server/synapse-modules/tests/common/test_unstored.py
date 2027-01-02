# SPDX-License-Identifier: AGPL-3.0-only
"""``common.unstored``, without a server. tests/community/test_synapse_unstored.py runs it on two
real ones."""

from __future__ import annotations

import inspect
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import FederationError, SynapseError
from synapse.federation.federation_server import FederationHandlerRegistry, FederationServer
from synapse.handlers.federation_event import FederationEventHandler
from twisted.internet import defer

from usir_synapse.common.context import build_context, parse_config
from usir_synapse.common.testing import FakeModuleApi, resolve, started
from usir_synapse.common.unstored import AGAIN_MAX_S, AGAIN_MIN_S, Unstored

HS2 = "hs2.test"


class PostgresError(Exception):
    """As psycopg2 has it: with the code of PostgreSQL, unless this is not there any more."""

    def __init__(self, pgcode: str | None) -> None:
        super().__init__(f"code {pgcode}")
        self.pgcode = pgcode


class OperationalError(PostgresError):
    pass


class InterfaceError(PostgresError):
    pass


class DataError(PostgresError):
    pass


psycopg2 = SimpleNamespace(OperationalError=OperationalError, InterfaceError=InterfaceError)
FULL = OperationalError("53100")


class World:
    def __init__(self) -> None:
        self.api = FakeModuleApi("hs1.test")
        self.noted: list[str] = []
        self.stored: list[str] = []
        #: What goes wrong with an event, each time that it comes.
        self.wrong: dict[str, list[Exception]] = {}
        #: How often somebody was told that the database failed.
        self.told = 0
        #: What waits before it is tried again, and for how long.
        self.waits: list[tuple[float, defer.Deferred[None]]] = []
        self.federation = SimpleNamespace(
            _handle_received_pdu=self._note,
            _handle_pdus_in_txn=self._transaction,
            registry=SimpleNamespace(on_edu=self._edu),
        )
        self.events = SimpleNamespace(on_receive_pdu=self._store)
        store = SimpleNamespace(database_engine=SimpleNamespace(module=psycopg2))
        self.api._hs = SimpleNamespace(  # type: ignore[attr-defined]
            get_federation_server=lambda: self.federation,
            get_federation_event_handler=lambda: self.events,
            get_datastores=lambda: SimpleNamespace(main=store),
        )
        self.api.sleep = self._sleep  # type: ignore[method-assign]
        ctx = build_context(self.api, parse_config({}))  # type: ignore[arg-type]
        Unstored(ctx, self._tell).install()

    def _tell(self) -> None:
        self.told += 1

    def _fails(self, event: str) -> None:
        if left := self.wrong.get(event):
            raise left.pop(0)

    async def _note(self, origin: str, event: Any) -> None:
        self._fails(event.event_id)
        self.noted.append(event.event_id)

    async def _transaction(self, origin: str, transaction: list[str], time: int) -> dict[str, Any]:
        """As Synapse does it."""
        results: dict[str, Any] = {}
        for event_id in transaction:
            event = SimpleNamespace(event_id=event_id)
            try:
                await self.federation._handle_received_pdu(origin, event)
                results[event_id] = {}
            except Exception as e:
                results[event_id] = {"error": str(e)}
        return results

    async def _store(self, origin: str, event: str) -> None:
        self._fails(event)
        self.stored.append(event)

    async def _sleep(self, seconds: float) -> None:
        waits: defer.Deferred[None] = defer.Deferred()
        self.waits.append((seconds, waits))
        await waits

    async def _edu(self, edu_type: str, origin: str, content: str) -> None:
        self._fails(content)

    def sends(self, server: str, *events: str) -> Any:
        return resolve(self.federation._handle_pdus_in_txn(server, list(events), 0))


@pytest.fixture
def world() -> World:
    return World()


def test_who_sent_what_could_not_be_noted_is_refused_and_sends_it_again(world: World) -> None:
    world.wrong = {"$b": [FULL]}
    with pytest.raises(SynapseError) as refused:
        world.sends(HS2, "$a", "$b", "$c")
    assert refused.value.code == 503
    assert world.told == 1
    assert world.sends(HS2, "$a", "$b", "$c") == {"$a": {}, "$b": {}, "$c": {}}
    assert world.noted == ["$a", "$c", "$a", "$b", "$c"]
    assert world.told == 1


@pytest.mark.parametrize(
    "error",
    [
        FederationError("ERROR", 403, "bad signature", affected="$a"),
        DataError("22021"),  # a NUL in a text
        OperationalError("54000"),  # too long for an index
        OperationalError("57014"),  # took too long
    ],
)
def test_what_is_wrong_with_an_event_stays_as_it_is(world: World, error: Exception) -> None:
    world.wrong = {"$a": [error]}
    assert world.sends(HS2, "$a", "$b") == {"$a": {"error": str(error)}, "$b": {}}
    world.wrong = {"$a": [error]}
    with pytest.raises(type(error)):
        resolve(world.events.on_receive_pdu(HS2, "$a"))
    assert (world.waits, world.told) == ([], 0)


def test_an_event_is_stored_as_soon_as_the_database_is_back(world: World) -> None:
    caused = Exception("could not get what came before it")
    caused.__cause__ = OperationalError(None)
    world.wrong = {"$a": [FULL, OperationalError("57P01"), caused, InterfaceError(None)]}
    world.wrong["$a"] += [FULL] * 5
    stored = started(world.events.on_receive_pdu(HS2, "$a"))
    for number in range(9):
        assert not stored.called
        assert (len(world.waits), world.told) == (number + 1, number + 1)
        world.waits[-1][1].callback(None)
    assert stored.called
    assert (world.stored, world.told) == (["$a"], 9)
    waited = [seconds for seconds, _ in world.waits]
    assert waited == [AGAIN_MIN_S * 2**n for n in range(6)] + [AGAIN_MAX_S] * 3


def test_that_a_message_for_a_device_was_refused_is_told(world: World) -> None:
    """Synapse refuses it itself."""
    edu = world.federation.registry.on_edu
    world.wrong = {"a key": [FULL, ValueError("no key")]}
    for error, told in ((OperationalError, 1), (ValueError, 1)):
        with pytest.raises(error):
            resolve(edu("m.direct_to_device", HS2, "a key"))
        assert world.told == told
    resolve(edu("m.direct_to_device", HS2, "a key"))


def test_synapse_still_has_what_this_wraps() -> None:
    names: dict[Any, list[str]] = {
        FederationServer._handle_received_pdu: ["origin", "pdu"],
        FederationServer._handle_pdus_in_txn: ["origin", "transaction", "request_time"],
        FederationHandlerRegistry.on_edu: ["edu_type", "origin", "content"],
        FederationEventHandler.on_receive_pdu: ["origin", "pdu"],
    }
    for function, parameters in names.items():
        assert list(inspect.signature(function).parameters) == ["self", *parameters]
