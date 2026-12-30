# SPDX-License-Identifier: AGPL-3.0-only
"""Getting events that follow something that nobody has any more (``common.beginnings``). On two
real servers: tests/community/test_synapse_two_servers.py."""

from __future__ import annotations

import inspect
from collections.abc import Collection, Iterable
from types import SimpleNamespace
from typing import Any

import pytest
import synapse.server  # before its handlers, which import one another in a circle
from synapse.api.errors import (
    FederationError,
    FederationPullAttemptBackoffError,
    HttpResponseException,
    RequestSendFailed,
)
from synapse.api.room_versions import RoomVersions
from synapse.federation.federation_client import FederationClient
from synapse.handlers.federation_event import FederationEventHandler
from synapse.state import StateHandler
from synapse.storage.databases.main import DataStore
from synapse.storage.databases.main.state import EventMetadata

from usir_synapse.common.beginnings import Beginnings, take_first
from usir_synapse.common.testing import resolve

assert synapse.server
ROOM, OTHER, HS2 = "!channel:hs1.usir.test", "!other:hs1.usir.test", "hs2.usir.test"
JOIN = SimpleNamespace(
    event_id="$join",
    room_id=ROOM,
    room_version=RoomVersions.V12,
    prev_event_ids=lambda: ["$before", "$beside"],
)
CREATE, POWER, NAME = "m.room.create", "m.room.power_levels", "m.room.name"
MEMBERS = {f"$member{n}": ("m.room.member", f"@user{n}:{HS2}") for n in range(40)}
STATE = {"$create": (CREATE, ""), "$power": (POWER, ""), **MEMBERS}
#: Not in effect any more, but it is why something else is.
EARLIER = {"$earlier": (POWER, "")}
#: Nobody has the event before, or nobody had a short while ago.
UNKNOWN = HttpResponseException(404, "Not Found", b"{}")
SHORTLY_BEFORE = FederationPullAttemptBackoffError(["$before"], "tried", 5)


class Synapse:
    """What takes part of it, as ``HomeServer``, ``DataStore``, ``FederationClient``,
    ``StateHandler`` and ``FederationEventHandler`` at once."""

    def __init__(self, answer: Exception | None = UNKNOWN) -> None:
        #: What comes of asking for the state after the event before.
        self.answer = answer
        self.timeline: set[str] = set()
        #: The rest that it has, each with its room, its type and its state key.
        self.known = {
            i: EventMetadata(ROOM, *about, None) for i, about in (STATE | EARLIER).items()
        }
        #: What the other server says that the state before the join was.
        self.theirs: dict[str, tuple[str, str]] | Exception = STATE
        self.asked: list[tuple[Any, ...]] = []
        self.contexts: list[tuple[Any, ...]] = []
        self.taken: list[tuple[Any, ...]] = []
        for name in ("federation_event_handler", "federation_client", "state_handler"):
            setattr(self, f"get_{name}", lambda: self)
        self.get_datastores = lambda: SimpleNamespace(main=self)
        Beginnings(SimpleNamespace(api=SimpleNamespace(_hs=self))).install()  # type: ignore

    async def _compute_event_context_with_maybe_missing_prevs(self, dest: str, event: Any) -> Any:
        assert (dest, event) == (HS2, JOIN)
        if isinstance(self.answer, HttpResponseException | RequestSendFailed):
            try:
                raise self.answer
            except Exception:
                raise FederationError("ERROR", 403, "no state", affected="$join")  # noqa: B904
        if self.answer is not None:
            raise self.answer
        return "Synapse's own"

    async def have_events_in_timeline(self, event_ids: Iterable[str]) -> set[str]:
        return self.timeline & {*event_ids}

    async def have_seen_events(self, room_id: str, event_ids: Iterable[str]) -> set[str]:
        assert room_id == ROOM
        return self.known.keys() & {*event_ids}

    async def get_metadata_for_events(self, event_ids: Collection[str]) -> dict[str, Any]:
        return {i: self.known[i] for i in event_ids if i in self.known}

    async def get_room_state_ids(self, destination: str, room_id: str, event_id: str) -> Any:
        self.asked.append(("ids", destination, room_id, event_id))
        if isinstance(self.theirs, Exception):
            raise self.theirs
        return [*self.theirs], [*EARLIER]

    async def get_room_state(
        self, destination: str, room_id: str, event_id: str, room_version: Any
    ) -> Any:
        assert room_version is RoomVersions.V12
        self.asked.append(("all", destination, room_id, event_id))
        assert not isinstance(self.theirs, Exception)
        return [*self.theirs], [*EARLIER]

    async def _auth_and_persist_outliers(
        self, room_id: str, events: Iterable[Any], from_send_join: bool = False
    ) -> bool:
        assert not from_send_join
        self._keeps(room_id, events)
        return True

    async def _get_events_and_persist(
        self, destination: str, room_id: str, event_ids: Collection[str]
    ) -> None:
        self.asked.append(("some", destination, room_id, sorted(event_ids)))
        self._keeps(room_id, event_ids)

    def _keeps(self, room_id: str, event_ids: Iterable[str]) -> None:
        about = {**EARLIER, **(self.theirs if isinstance(self.theirs, dict) else {})}
        self.known |= {i: EventMetadata(room_id, *about[i], None) for i in event_ids}

    async def compute_event_context(
        self, event: Any, state_ids_before_event: Any = None, partial_state: Any = None
    ) -> str:
        self.contexts.append((event, state_ids_before_event, partial_state))
        return "the state before it"

    async def _process_pulled_events(self, origin: str, events: Any, backfilled: bool) -> None:
        self.taken.append((origin, events, backfilled))
        if self.answer is None:
            self.timeline |= {event.event_id for event in events}
        elif not isinstance(self.answer, HttpResponseException):  # that one Synapse writes down
            raise self.answer


def context(server: Synapse) -> Any:
    return resolve(server._compute_event_context_with_maybe_missing_prevs(HS2, JOIN))


def by_key(state: dict[str, tuple[str, str]]) -> dict[tuple[str, str], str]:
    return {key: event_id for event_id, key in state.items()}


@pytest.mark.parametrize("answer", [UNKNOWN, SHORTLY_BEFORE])
def test_the_server_that_has_an_event_is_asked_for_the_state_just_before_it(
    answer: Exception,
) -> None:
    server = Synapse(answer)
    assert context(server) == "the state before it"
    assert server.asked == [("ids", HS2, ROOM, "$join")]
    assert server.contexts == [(JOIN, by_key(STATE), False)]


@pytest.mark.parametrize("missing", [["$power"], ["$earlier", "$member1", "$member2", "$power"]])
def test_what_of_it_is_not_here_is_got_one_by_one(missing: list[str]) -> None:
    server = Synapse()
    for event_id in missing:
        del server.known[event_id]
    context(server)
    assert server.asked == [("ids", HS2, ROOM, "$join"), ("some", HS2, ROOM, missing)]
    assert server.contexts == [(JOIN, by_key(STATE), False)]


def test_if_much_of_it_is_not_here_all_is_got_at_once() -> None:
    server = Synapse()
    for event_id in ("$earlier", "$member1", "$member2", "$member3", "$power"):
        del server.known[event_id]
    context(server)
    assert server.asked == [("ids", HS2, ROOM, "$join"), ("all", HS2, ROOM, "$join")]
    assert server.contexts == [(JOIN, by_key(STATE), False)]
    assert server.known.keys() == {*STATE, *EARLIER}


def test_only_state_of_that_room_counts() -> None:
    server = Synapse()
    server.known["$member1"] = EventMetadata(OTHER, *STATE["$member1"], None)
    server.known["$member2"] = EventMetadata(ROOM, "m.room.message", None, None)
    context(server)
    rest = {i: about for i, about in STATE.items() if i not in ("$member1", "$member2")}
    assert server.contexts == [(JOIN, by_key(rest), False)]


def test_what_synapse_finds_out_by_itself_is_left_to_it() -> None:
    server = Synapse(None)
    assert context(server) == "Synapse's own"
    assert server.asked == server.contexts == []


@pytest.mark.parametrize(
    "answer",
    [
        HttpResponseException(403, "Forbidden", b"{}"),
        HttpResponseException(502, "Bad Gateway", b"{}"),
        RequestSendFailed(TimeoutError(), can_retry=True),
        FederationError("ERROR", 500, "not implemented", affected="$join"),
    ],
)
def test_an_error_that_may_pass_stays_one(answer: Exception) -> None:
    """The next time that server may tell what came before."""
    server = Synapse(answer)
    with pytest.raises(FederationError):
        context(server)
    assert server.asked == server.contexts == []


@pytest.mark.parametrize("answer", [UNKNOWN, SHORTLY_BEFORE])
def test_if_some_of_what_came_before_is_here_it_is_not_the_first(answer: Exception) -> None:
    """It would follow what this server has, and what the other one says would replace that."""
    server = Synapse(answer)
    server.timeline.add("$beside")
    with pytest.raises((FederationError, FederationPullAttemptBackoffError)):
        context(server)
    assert server.asked == server.contexts == []


@pytest.mark.parametrize("answer", [UNKNOWN, SHORTLY_BEFORE])
def test_if_that_server_does_not_know_that_either_it_is_refused_as_before(
    answer: Exception, caplog: pytest.LogCaptureFixture
) -> None:
    caplog.set_level("INFO")
    server = Synapse(answer)
    server.theirs = HttpResponseException(404, "Not Found", b"{}")
    with pytest.raises((FederationError, FederationPullAttemptBackoffError)) as raised:
        context(server)
    assert raised.value.__cause__ is server.theirs and server.contexts == []
    assert "nobody knows what a room was like: HttpResponseException" in caplog.text


# -- an event that this server asked for -------------------------------------------


@pytest.mark.parametrize(("answer", "took"), [(None, True), (UNKNOWN, False)])
def test_an_event_that_this_server_asked_for(answer: Exception | None, took: bool) -> None:
    server = Synapse(answer)
    assert resolve(take_first(server, HS2, JOIN)) is took
    assert server.taken == [(HS2, [JOIN], False)]


def test_an_error_about_one_event_is_no_harm(caplog: pytest.LogCaptureFixture) -> None:
    assert resolve(take_first(Synapse(OSError("$join")), HS2, JOIN)) is False
    assert "could not take an event as the first: OSError" in caplog.text
    assert "$join" not in caplog.text


# -- Synapse ---------------------------------------------------------------------


def test_install_is_a_safe_no_op_without_a_real_homeserver() -> None:
    lacks_it = SimpleNamespace(get_federation_event_handler=object)
    for api in (SimpleNamespace(), SimpleNamespace(_hs=lacks_it)):
        Beginnings(SimpleNamespace(api=api)).install()  # type: ignore[arg-type]


@pytest.mark.parametrize(
    ("ours", "owner"),
    [
        (Synapse._compute_event_context_with_maybe_missing_prevs, FederationEventHandler),
        (Synapse._process_pulled_events, FederationEventHandler),
        (Synapse._auth_and_persist_outliers, FederationEventHandler),
        (Synapse._get_events_and_persist, FederationEventHandler),
        (Synapse.get_room_state_ids, FederationClient),
        (Synapse.get_room_state, FederationClient),
        (Synapse.compute_event_context, StateHandler),
        (Synapse.have_events_in_timeline, DataStore),
        (Synapse.have_seen_events, DataStore),
        (Synapse.get_metadata_for_events, DataStore),
    ],
)
def test_synapse_still_has_what_it_uses(ours: Any, owner: Any) -> None:
    """If this fails after an upgrade, look at whether common/beginnings.py still fits."""
    method = inspect.getattr_static(owner, ours.__name__)
    method = getattr(method, "orig", method)  # without the cache that it may have
    assert inspect.iscoroutinefunction(method)
    assert [*inspect.signature(method).parameters] == [*inspect.signature(ours).parameters]
