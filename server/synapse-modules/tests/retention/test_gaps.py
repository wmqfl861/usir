# SPDX-License-Identifier: AGPL-3.0-only
"""What this server missed of a room, before and after it deletes the old messages there
(``retention/gaps.py``). Synapse's own purge deletes them, and ``tests/common/history.py`` says
what else of this is Synapse's own."""

from __future__ import annotations

import random
from types import MethodType, SimpleNamespace

import pytest
from synapse.storage.databases.main.purge_events import PurgeEventsStore
from synapse.types import RoomStreamToken

from tests.common.history import OTHER, ROOM, THERE, Server, down, to_an_end
from usir_synapse.retention import gaps

__all__ = ["to_an_end"]


def a_server(*, repaired: bool = True) -> Server:
    server = Server()
    store = server.store
    store._purge_history_txn = MethodType(PurgeEventsStore._purge_history_txn, store)
    store._get_state_group_for_event = store.have_seen_event = None
    for forgets in (
        "_invalidate_cache_and_stream_bulk",
        "_invalidate_caches_for_room_events_and_stream",
        "invalidate_get_event_cache_after_txn",
    ):
        setattr(store, forgets, lambda *_what: None)
    if repaired:
        gaps.install(SimpleNamespace(_hs=server))
    return server


def purge(server: Server, before: str, *, there: bool = True) -> None:
    """What is less deep than this message goes, as in a round; ``there``: on the other server
    as well."""
    depth = server.all[before].depth
    old = {name for name, message in server.all.items() if message.depth < depth}
    server.store._purge_history_txn(
        server._transaction("purge_history"),
        ROOM,
        RoomStreamToken(topological=depth, stream=0),
        True,
    )
    server.here -= {name for name in old if server.all[name].room_id == ROOM}
    if there:
        server.others[THERE] |= old


def lacks(server: Server, room_id: str = ROOM) -> set[str]:
    sql = "SELECT event_id FROM event_backward_extremities WHERE room_id = ?"
    return {name for (name,) in server.connection.execute(sql, (room_id,))}


def away(server: Server, *before: str, name: str = "missed") -> str:
    """The other server writes sixty messages while this one is away for long, which then gets the
    last one and the ten before it. The name of the last one."""
    last = server.talk(name, 60, *before, here=False)
    server.get(*reversed(down(name, 60, 50)))
    return last


@pytest.mark.parametrize("limit", [7, 100])
def test_what_was_missed_still_comes_after_a_purge(limit: int) -> None:
    server = a_server()
    away(server, server.talk("recent", 3, server.talk("old", 3)))
    assert lacks(server) == {"missed49"}
    purge(server, "recent1")
    assert lacks(server) == {"missed49"}
    assert server.everything(limit) == down("missed", 60) + down("recent", 3)
    assert lacks(server) == set()


def test_without_the_repair_it_does_not() -> None:
    """If this fails after an upgrade, Synapse does it by itself: take the repair out."""
    server = a_server(repaired=False)
    away(server, server.talk("recent", 3, server.talk("old", 3)))
    purge(server, "recent1")
    assert lacks(server) == {"old3"}
    assert server.everything(100) == down("missed", 60, 50) + down("recent", 3)


def test_nobody_is_asked_for_what_was_deleted() -> None:
    for repaired in (True, False):
        server = a_server(repaired=repaired)
        server.talk("recent", 3, server.talk("old", 3))
        purge(server, "recent1")
        assert server.everything(100) == down("recent", 3)
        assert server.asked == ([] if repaired else [(THERE, ["old3"])])


def test_a_gap_goes_with_the_message_after_it() -> None:
    server = a_server()
    last = away(server, server.talk("recent", 3, away(server, server.talk("old", 3), name="lost")))
    assert lacks(server) == {"lost49", "missed49"}
    purge(server, "recent1")
    assert lacks(server) == {"missed49"}
    purge(server, last)
    assert lacks(server) == set()


def test_a_gap_right_behind_what_was_deleted() -> None:
    """All that came before it is old. The first message that was missed names something that no
    server has any more: that it comes as well is up to ``common/beginnings.py``, which is not
    here (``test_synapse_gaps.py`` runs everything together)."""
    server = a_server()
    away(server, server.talk("old", 3))
    purge(server, "missed1")
    assert server.everything(100) == down("missed", 60, 2)


def test_an_invitation_that_came_by_itself_is_still_missing() -> None:
    """Synapse has it without what was before it: with that, it still has to get it."""
    server = a_server()
    server.invite("invited", server.talk("missed", 5, server.talk("old", 3), here=False))
    server.talk("recent", 2, "invited")
    assert lacks(server) == {"invited"}
    purge(server, "missed1")
    assert lacks(server) == {"invited"}


def test_other_rooms_keep_theirs() -> None:
    server = a_server()
    server.talk("recent", 3, server.talk("old", 3))
    server.say("there1", room_id=OTHER, here=False)
    server.say("there2", "there1", room_id=OTHER)
    purge(server, "recent1")
    assert lacks(server, OTHER) == {"there1"}


def test_a_purge_that_finds_nothing() -> None:
    server = a_server()
    away(server, server.talk("recent", 3))
    for _ in range(2):
        purge(server, "recent1")
        assert lacks(server) == {"missed49"}


@pytest.mark.parametrize("seed", range(60))
def test_whatever_is_missing(seed: int) -> None:
    """Rooms of any shape, with messages missing anywhere, and several purges: the list still has
    all that was never here and that a message names which stays, and nothing new."""
    chance = random.Random(seed)  # noqa: S311
    server = a_server()
    was_here: set[str] = set()
    newest: list[str] = []
    for n in range(40):
        before = chance.sample(newest[-5:], min(len(newest), chance.choice([1, 1, 1, 2, 3])))
        newest.append(server.say(f"m{n}", *before, here=chance.random() < 0.7))
        if chance.random() < 0.1:
            cut = chance.choice(newest)
            was_here |= server.here
            stays = {one for one in server.here if server.all[one].depth >= server.all[cut].depth}
            named = {name for one in stays for name in server.all[one].before}
            lacked = lacks(server)
            purge(server, cut)
            assert server.here == stays
            assert named - was_here <= lacks(server) <= lacked & named
