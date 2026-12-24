# SPDX-License-Identifier: AGPL-3.0-only
"""``common.room_state``: callbacks read what they ask for, and what they answer or raise
reaches Synapse as it does with Synapse's own version, whose class these tests use."""

from __future__ import annotations

import logging
from collections.abc import Iterable
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import ModuleFailedException, NotFoundError, SynapseError
from synapse.module_api.callbacks.third_party_event_rules_callbacks import (
    ThirdPartyEventRulesModuleApiCallbacks,
)

from usir_synapse.common import room_state
from usir_synapse.common.room_state import state_of
from usir_synapse.common.testing import resolve

ROOM = "!room"
CREATE, NAME, MEMBER = ("m.room.create", ""), ("m.room.name", ""), "m.room.member"
ALICE, BOB = "@alice:hs1.usir.test", "@bob:hs1.usir.test"
STATE = (CREATE, NAME, (MEMBER, ALICE), (MEMBER, BOB))
MESSAGE = "$message"


class Server:
    """A homeserver with one room, which notes the state events it reads."""

    def __init__(self, *, installed: bool = True) -> None:
        self.events = {f"${t}{k}": SimpleNamespace(type=t, state_key=k) for t, k in STATE}
        self.message = SimpleNamespace(room_id=ROOM, type="m.room.message", rejected_reason=None)
        self.events[MESSAGE] = self.message
        self.read: list[str] = []
        self.hostname = "hs1.usir.test"
        self.rules = ThirdPartyEventRulesModuleApiCallbacks(self)  # type: ignore[arg-type]
        if installed:
            room_state.install(SimpleNamespace(_hs=self))

    def get_datastores(self) -> SimpleNamespace:
        return SimpleNamespace(main=self)

    def get_storage_controllers(self) -> SimpleNamespace:
        return SimpleNamespace(state=self)

    def get_module_api_callbacks(self) -> SimpleNamespace:
        return SimpleNamespace(third_party_event_rules=self.rules)

    # -- the store ------------------------------------------------------------

    async def get_event(self, event_id: str, allow_rejected: bool = False) -> Any:
        event = self.events.get(event_id)
        if event is None or (event.rejected_reason is not None and not allow_rejected):
            raise NotFoundError(f"Could not find event {event_id}")
        return event

    async def get_events(self, event_ids: Iterable[str]) -> dict[str, Any]:
        found = {i: self.events[i] for i in event_ids if i in self.events}
        self.read += found
        return found

    # -- the state, before an event and after it --------------------------------

    async def get_prev_state_ids(self, state_filter: Any = None) -> dict[tuple[str, str], str]:
        ids = {(e.type, e.state_key): i for i, e in self.events.items() if i != MESSAGE}
        return state_filter.filter_state(ids) if state_filter else ids

    async def get_current_state_ids(
        self, room_id: str, state_filter: Any = None, await_full_state: bool = True
    ) -> dict[tuple[str, str], str]:
        assert room_id == ROOM
        # What completes a room joined over federation ends up in the callbacks itself.
        assert not await_full_state
        return await self.get_prev_state_ids(state_filter)

    async def get_current_state(self, room_id: str, **kwargs: Any) -> dict[tuple[str, str], Any]:
        ids = await self.get_current_state_ids(room_id, **kwargs)
        events = await self.get_events(ids.values())
        return {key: events[event_id] for key, event_id in ids.items()}

    # -- what Synapse does with an event ----------------------------------------

    def check(self, *callbacks: Any) -> tuple[bool, dict[str, Any] | None]:
        self.rules._check_event_allowed_callbacks[:] = callbacks
        return resolve(self.rules.check_event_allowed(self.events[MESSAGE], self))  # type: ignore[arg-type]

    def tell(self, *callbacks: Any) -> None:
        self.rules._on_new_event_callbacks[:] = callbacks
        resolve(self.rules.on_new_event(MESSAGE))


def ours[T](callback: T) -> T:
    """As if the callback were one of ``usir_synapse``."""
    callback.__module__ = "usir_synapse.somewhere"
    return callback


def asking(*wanted: tuple[str, str | None]) -> tuple[Any, list[Any]]:
    """A callback that reads this of the state, and what it got."""
    got: list[Any] = []

    async def callback(event: Any, state_events: Any) -> tuple[bool, None]:
        got.append(sorted(await state_of(state_events, wanted)))
        return True, None

    return ours(callback), got


@pytest.mark.parametrize("moment", ["check", "tell"])
def test_a_callback_reads_only_the_state_it_asks_for(moment: str) -> None:
    server = Server()
    run = getattr(server, moment)

    nothing, got = asking()
    run(nothing)
    assert (got, server.read) == ([[]], [])

    one, got = asking((MEMBER, BOB), ("m.room.topic", ""))
    run(one)
    assert (got, server.read) == ([[(MEMBER, BOB)]], [f"${MEMBER}{BOB}"])

    server.read.clear()
    every, got = asking((MEMBER, None), CREATE)
    run(every)
    assert got == [[CREATE, (MEMBER, ALICE), (MEMBER, BOB)]]
    assert len(server.read) == 3


@pytest.mark.parametrize("moment", ["check", "tell"])
def test_with_another_modules_callback_everyone_gets_the_whole_state(moment: str) -> None:
    server = Server()
    seen: list[set[Any]] = []

    async def others(event: Any, state_events: Any) -> tuple[bool, None]:
        seen.append(set(state_events))
        return True, None

    one, got = asking((MEMBER, BOB), ("m.room.topic", ""), ("org.usir.nothing", None))
    every, got_every = asking((MEMBER, None), NAME)
    getattr(server, moment)(one, others, every)
    assert seen == [set(STATE)]
    assert got == [[(MEMBER, BOB)]]
    assert got_every == [[(MEMBER, ALICE), (MEMBER, BOB), NAME]]
    assert len(server.read) == len(STATE)


def test_looking_something_up_in_the_state_without_asking_for_it_fails() -> None:
    @ours
    async def careless(event: Any, state_events: Any) -> tuple[bool, None]:
        return state_events.get(CREATE) is None, None

    with pytest.raises(ModuleFailedException) as caught:
        Server().check(careless)
    assert isinstance(caught.value.__cause__, AttributeError)


@pytest.mark.parametrize("installed", [True, False])
def test_answers_and_errors_reach_synapse_as_from_its_own_version(installed: bool) -> None:
    server = Server(installed=installed)
    asked: list[str] = []

    def answering(name: str, answer: Any) -> Any:
        @ours
        async def callback(event: Any, state_events: Any) -> Any:
            asked.append(name)
            if isinstance(answer, Exception):
                raise answer
            return answer

        return callback

    fine, last = answering("fine", (True, None)), answering("last", (True, None))
    assert server.check() == (True, None)
    assert server.check(fine, last) == (True, None)
    assert asked == ["fine", "last"]

    assert server.check(fine, answering("refuses", (False, None)), last) == (False, None)
    assert asked[2:] == ["fine", "refuses"]
    replacement = {"type": "m.room.message"}
    assert server.check(answering("replaces", (True, replacement)), last) == (True, replacement)
    assert asked[4:] == ["replaces"]

    refusal = SynapseError(429, "too many")
    with pytest.raises(SynapseError) as caught:
        server.check(answering("raises", refusal), last)
    assert caught.value is refusal
    with pytest.raises(ModuleFailedException):
        server.check(answering("breaks", RuntimeError("the database went away")), last)
    assert asked[5:] == ["raises", "breaks"]

    # After the event a callback that fails keeps no other from hearing of it.
    asked.clear()
    server.tell()
    server.tell(answering("breaks", RuntimeError("the database went away")), last)
    assert asked == ["breaks", "last"]


def test_nobody_hears_of_an_event_that_was_rejected(caplog: pytest.LogCaptureFixture) -> None:
    server = Server()
    callback, got = asking(CREATE)
    server.message.rejected_reason = "auth_error"
    with caplog.at_level(logging.DEBUG):
        server.tell(callback)
    assert got == []
    [record] = caplog.records
    assert (record.levelno, record.getMessage()) == (
        logging.DEBUG,
        f"a new event was rejected: {MESSAGE}",
    )

    # One that should be there and is not is an error, as with Synapse's own version.
    del server.events[MESSAGE]
    with pytest.raises(NotFoundError):
        server.tell(callback)
    assert got == []
