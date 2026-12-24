# SPDX-License-Identifier: AGPL-3.0-only
"""The purge round: every room this server holds.

For each room listed by ``GET /_synapse/admin/v1/rooms``:

- A room of another server's community (the space or a channel) whose community was
  dissolved: the whole copy is deleted, announcements and group files included, and
  ``media`` is told to release the files. A copy names its community by its state while a
  user of this server is in it, and afterwards by what ``copies`` wrote down; the
  dissolution is known from the space's state, or from ``copies`` once that is gone, or
  because the community's server said so when asked (``existence``). It goes as on that
  server (``community.reconciler``): the channels soon, with whoever is still in them,
  and the space, which holds no messages, only days later, because a phone that was off
  finds the marker and the removal there. Users who are still in the space an hour later,
  because this server missed that they were removed, are taken out of it (``DELETE
  /_synapse/admin/v2/rooms`` without purge).
- A channel that another server's community lists no more, by what the space says while a
  user of this server is in it: deleted the same way, once a later round still finds it
  unlisted. A new channel can be here before the list that names it.
- A space, of a dissolved community or of another server's that its last user here has
  left or was removed from: nothing. It has no messages, and a purge would take the
  removal from under a phone that has not seen it yet.
- Any other room that nobody of this server has been in for months, such as a private chat
  that was deleted: the whole room is deleted (``left``).
- Otherwise, when the room's messages are purged by time (``policy``): what is older than
  ``now - keep`` goes, the messages of this server's own users included (``history``).

A round asks Synapse only about the rooms where something came due (``hours``), unless it
is a ``full`` one: the first after a start and one a day (``Retention.round``). That one
looks for the rooms that nobody is in any more, also among those that Synapse does not list:
the rooms of other servers of which it knows no more than an invitation. ``hours`` has them,
because the invitation came by there.

Purges are tasks in Synapse. The round runs ``PARALLEL`` rooms at a time and waits for
each task, so a round never loads Synapse with more than that many purges. Two, not
one: Synapse sometimes misses a task scheduled while it is launching another and then
starts it only at its next minute; the next room's task makes it look again.

A failed room is retried by the next round. Each kind of failure is logged once a
round (the round's own line counts them all) without naming the room: an answer of the
admin API by its code alone, since its message carries the room's path, and an admin
API that could not be reached (as while Synapse stops for a restart) by the error's
type. Anything else is a fault of the module and logged with its traceback.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass, field
from functools import partial
from typing import Any, Protocol

from synapse.http import RequestTimedOutError
from synapse.module_api import ModuleApi, make_deferred_yieldable, run_in_background
from twisted.internet import defer

from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.service import AdminApiError, RoomSummary
from usir_synapse.retention.history import History
from usir_synapse.retention.hours import Hours
from usir_synapse.retention.left import LeftRooms, Verdict
from usir_synapse.retention.policy import COMMUNITY_KINDS
from usir_synapse.retention.rooms import RoomPolicies
from usir_synapse.retention.store import Store

logger = logging.getLogger(__name__)

PAGE = 500
CREATE = "m.room.create"
SPACE_TYPE = "m.space"
DISSOLVED = "org.usir.community.dissolved"
STATUS = "org.usir.community.status"
#: A room whose purge or deletion takes this long counts as heavy in the round's log.
HEAVY_MS = 1000
#: Rooms handled at the same time.
PARALLEL = 2
#: Waits between status checks of a purge or a deletion, growing to the last one. Most
#: purges have nothing to do and end within a few milliseconds.
POLL_S = (0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0)
DONE = frozenset({"complete", "failed"})


class _Admin(Protocol):
    async def list_rooms(self, start: int = 0, limit: int = 100) -> Any: ...

    async def purge_status(self, purge_id: str) -> str: ...

    async def delete_room(
        self, room_id: str, *, block: bool = False, purge: bool = True
    ) -> str: ...

    async def delete_status(self, delete_id: str) -> str: ...


class _Api(Protocol):
    server_name: str

    async def get_room_state(self, room_id: str, event_filter: Any = None) -> Any: ...


@dataclass
class RoundStats:
    rooms: int = 0
    #: Purged up to the cut.
    purged: int = 0
    #: Nothing to purge there.
    empty: int = 0
    #: Synapse not asked: nothing came due there.
    quiet: int = 0
    #: Messages that lost their content because no purge gets to them (``History.strip``).
    stripped: int = 0
    #: Not purged by time (announcements, group files, spaces).
    kept: int = 0
    #: Copies of other servers' communities deleted.
    deleted: int = 0
    #: Rooms deleted because nobody of this server is in them any more.
    left: int = 0
    failed: int = 0
    took_ms: int = 0
    slowest_ms: int = 0
    #: Rooms that took at least HEAVY_MS (a first purge of a big room), and how long
    #: they took together.
    heavy: int = 0
    heavy_ms: int = 0


def server_of(user_id: str) -> str:
    return user_id.split(":", 1)[1] if ":" in user_id else ""


async def creator_of(api: ModuleApi, room_id: str) -> str:
    """Who created a room of a community; "" if this server does not know.

    The room ID tells: that of a room of version 12, as all rooms of communities are, is
    the hash of the event that created it. The creator in ``GET /rooms`` can be wrong for a
    room of another server. Synapse 1.167 notes it once, when it first hears of the room:
    nobody for an invitation, and for a join whoever is named by the server that it goes
    through, before it checks the answer and also when the join then fails. So any server
    that a user here tries to join a room through can put its own user there.

    Not part of the module API: pinned together with Synapse (requirements-dev.txt)."""
    created = await api._hs.get_datastores().main.get_event(
        "$" + room_id[1:], check_room_id=room_id, allow_none=True
    )
    return str(created.sender) if created is not None and created.type == CREATE else ""


@dataclass(frozen=True)
class _Listing:
    """What the space of another server's community says about its channels."""

    creator: str
    rooms: frozenset[str]


def listing_of(space: Mapping[tuple[str, str], Any]) -> _Listing | None:
    """From the space's state here; None if that has no list, as when no user of this
    server is in the space."""
    create, status = space.get((CREATE, "")), space.get((STATUS, ""))
    if create is None or status is None or status.sender != create.sender:
        return None
    channels = status.content.get("channels")
    if not isinstance(channels, Mapping) or not channels:
        return None
    return _Listing(str(create.sender), frozenset(str(room) for room in channels.values()))


@dataclass
class _Round:
    """What one round knows besides its numbers."""

    #: Room ID -> space ID of the copies written down (as the round started, and those
    #: the round wrote).
    copies: dict[str, str]
    #: Dissolved communities of other servers and since when this server knows (as the
    #: round started, and those found).
    dissolved: dict[str, int]
    #: Ask Synapse about every room, not only where something came due.
    full: bool
    #: When it began, from which every room is counted.
    began_ms: int
    #: What the spaces say whose state the round already looked at.
    listings: dict[str, _Listing | None] = field(default_factory=dict)
    #: Channels that their community does not list, and since when this server knows.
    unlisted: dict[str, int] = field(default_factory=dict)
    #: Rooms the round deleted.
    deleted: set[str] = field(default_factory=set)
    #: Rooms that are not purged by time.
    kept: set[str] = field(default_factory=set)
    #: Space ID -> server of the communities whose copies stay.
    communities: dict[str, str] = field(default_factory=dict)
    #: Kinds of failure already logged.
    failures: set[str] = field(default_factory=set)


@dataclass(frozen=True)
class Dissolved:
    """What happens how long after a community was dissolved."""

    #: The channels are deleted.
    channels_ms: int
    #: Whoever is still in the space is taken out.
    members_ms: int
    #: The space is deleted.
    space_ms: int


class TaskFailed(Exception):
    """Something that Synapse took on but did not finish."""


def unreachable(e: Exception) -> bool:
    """The admin API could not be reached or did not answer."""
    return (
        isinstance(e, (ConnectionError, TimeoutError, RequestTimedOutError))
        or type(e).__module__.split(".", 1)[0] == "twisted"
    )


def failure_of(e: Exception) -> tuple[str, bool]:
    """What went wrong, without the room, and whether it is a fault of the module
    (logged with its traceback) rather than of Synapse."""
    if isinstance(e, TaskFailed):
        return str(e), False
    if isinstance(e, AdminApiError):
        return f"the admin API answered {e.code} {e.errcode or ''}".strip(), False
    if unreachable(e):
        return f"the admin API could not be reached: {type(e).__name__}", False
    return type(e).__name__, True


class Purger:
    def __init__(
        self,
        api: _Api,
        admin: _Admin,
        policies: RoomPolicies,
        store: Store,
        hours: Hours,
        history: History,
        left: LeftRooms,
        *,
        creator_of: Callable[[str], Awaitable[str]],
        delete_room: Callable[[str], Awaitable[None]],
        dissolved: Callable[[], Dissolved],
        on_dissolved: Callable[[str], Awaitable[None]],
        clock_ms: Callable[[], int],
        sleep: Callable[[float], Awaitable[None]],
        timeout_s: Callable[[], int],
    ) -> None:
        self._api = api
        self._admin = admin
        self._policies = policies
        self._store = store
        self._hours = hours
        self._creator_of = creator_of
        self._history = history
        self._left = left
        self._delete_room = delete_room
        self._dissolved = dissolved
        self._on_dissolved = on_dissolved
        self._clock_ms = clock_ms
        self._sleep = sleep
        self._timeout_s = timeout_s
        self._server = api.server_name
        #: Space ID -> server of every community on another server that the last round
        #: found copies of, without the dissolved ones (``existence`` asks about them).
        self.communities: dict[str, str] = {}
        #: ``_Round.unlisted`` of the last round.
        self._unlisted: dict[str, int] = {}

    async def round(self, *, full: bool = True) -> RoundStats:
        stats = RoundStats()
        started = self._clock_ms()
        listed = await self._all_rooms()
        copies = await self._store.copies()
        dissolved = await self._store.dissolved()
        await self._hours.load()
        state = _Round(dict(copies), dict(dissolved), full, started)
        work = [(summary.room_id, partial(self._room, summary)) for summary in listed]
        if full:
            others = self._hours.rooms() - {summary.room_id for summary in listed}
            work += [(room_id, partial(self._invitation, room_id)) for room_id in others]
        rooms = iter(work)

        async def lane() -> None:
            for room_id, see_to in rooms:  # shared: each room goes to one lane
                stats.rooms += 1
                began = self._clock_ms()
                try:
                    await see_to(stats, state)
                except Exception as e:
                    stats.failed += 1
                    self._hours.again(room_id)
                    failure, fault = failure_of(e)
                    if failure not in state.failures:
                        state.failures.add(failure)
                        logger.log(
                            logging.ERROR if fault else logging.WARNING,
                            "retention failed for a room (%s); the next round tries again",
                            failure,
                            exc_info=fault,
                        )
                took = self._clock_ms() - began
                stats.slowest_ms = max(stats.slowest_ms, took)
                if took >= HEAVY_MS:
                    stats.heavy += 1
                    stats.heavy_ms += took

        lanes = [run_in_background(lane) for _ in range(PARALLEL)]
        await make_deferred_yieldable(defer.gatherResults(lanes, consumeErrors=True))
        await self._tidy(listed, copies, dissolved, state)
        self.communities = state.communities
        self._unlisted = state.unlisted
        stats.took_ms = self._clock_ms() - started
        return stats

    async def _tidy(
        self,
        listed: list[RoomSummary],
        copies: dict[str, str],
        dissolved: dict[str, int],
        state: _Round,
    ) -> None:
        """Forget copies that are gone, dissolutions with no copy left, and the hours of
        rooms that need none or are gone. Only rows that were there when the round started:
        ``copies`` may write new ones meanwhile."""
        here = {summary.room_id for summary in listed} - state.deleted
        await self._store.forget_copies(room for room in copies if room not in here)
        left = {state.copies[room] for room in here if room in state.copies}
        await self._store.forget_dissolved(
            space for space in dissolved if space not in left and space not in here
        )
        await self._hours.forget(state.kept | state.deleted)

    async def _all_rooms(self) -> list[RoomSummary]:
        """Every room, listed before any is handled: the pages are offsets, which a
        deletion would shift."""
        rooms: dict[str, RoomSummary] = {}
        start: int | None = 0
        while start is not None:
            page = await self._admin.list_rooms(start, PAGE)
            for summary in page.rooms:
                rooms.setdefault(summary.room_id, summary)
            start = page.next_start
        return list(rooms.values())

    async def _room(self, summary: RoomSummary, stats: RoundStats, state: _Round) -> None:
        room_id = summary.room_id
        room, keep = await self._policies.keep_ms(room_id)
        space_id: str | None = None
        creator = ""
        if room.kind in COMMUNITY_KINDS or room_id in state.copies:
            creator = await self._creator_of(room_id)  # not ``summary.creator``
        if creator != "" and server_of(creator) != self._server:
            if room.kind in COMMUNITY_KINDS and room.space_id is not None:
                space_id = room.space_id
                if state.copies.get(room_id) != space_id:
                    await self._store.add_copy(room_id, space_id, self._clock_ms())
                    state.copies[room_id] = space_id
            else:  # no user of this server is in it any more: Synapse dropped its state
                space_id = state.copies.get(room_id)
        if space_id is not None:
            since = await self._dissolved_since(space_id, state)
            if since is not None:
                age_ms = self._clock_ms() - since
                await self._dissolved_copy(summary, space_id, age_ms, stats, state)
                return
            if room_id == space_id:
                # Whose community it is, its space says and nothing else: any server can
                # create a room that claims to be a channel of it.
                state.communities[space_id] = server_of(creator)
            elif await self._removed(room_id, creator, space_id, state):
                await self._delete_copy(room_id, stats, state)
                return
        elif (
            state.full
            and summary.joined_local_members == 0
            and await self._left.verdict(room_id) is Verdict.GOES
        ):
            await self._delete(room_id, state)
            stats.left += 1
            return
        if keep is None or space_id == room_id or await self._is_space(room, room_id):
            stats.kept += 1
            state.kept.add(room_id)
            return
        before = state.began_ms - keep
        if not state.full and not self._hours.due(room_id, before):
            stats.quiet += 1
            return
        purge_id = await self._history.purge(room_id, before)
        if purge_id is None:
            stats.empty += 1
        else:
            status = await self._wait(self._admin.purge_status, purge_id)
            if status != "complete":
                raise TaskFailed(f"a purge ended as {status}")
            stats.purged += 1
        stats.stripped += await self._history.strip(room_id, before)
        if state.full:
            stats.stripped += await self._history.strip_fetched(room_id, before)
        await self._hours.purged(room_id, before)

    async def _invitation(self, room_id: str, stats: RoundStats, state: _Round) -> None:
        """A room of which Synapse knows no more than an invitation, or nothing any more."""
        verdict = await self._left.verdict(room_id)
        if verdict is Verdict.GOES:
            await self._delete(room_id, state)
            stats.left += 1
            return
        stats.kept += 1
        if verdict is Verdict.STAYS:
            state.kept.add(room_id)

    async def _is_space(self, room: RoomClass, room_id: str) -> bool:
        """Whether a room of no kind is a space: that of a community dissolved here."""
        if room.kind is not RoomKind.NONE:
            return False
        create = (await self._api.get_room_state(room_id, [(CREATE, "")])).get((CREATE, ""))
        return create is not None and create.content.get("type") == SPACE_TYPE

    async def _listing(self, space_id: str, state: _Round) -> _Listing | None:
        """What the space says about its channels. Notes on the way that it is dissolved."""
        if space_id not in state.listings:
            space = await self._api.get_room_state(
                space_id, [(CREATE, ""), (DISSOLVED, ""), (STATUS, "")]
            )
            if (DISSOLVED, "") in space and space_id not in state.dissolved:
                now = self._clock_ms()
                await self._store.add_dissolved(space_id, now)
                state.dissolved[space_id] = now
            state.listings[space_id] = listing_of(space)
        return state.listings[space_id]

    async def _dissolved_since(self, space_id: str, state: _Round) -> int | None:
        """When this server learned that the community was dissolved; None: it was not."""
        if space_id not in state.dissolved:
            await self._listing(space_id, state)
        return state.dissolved.get(space_id)

    async def _removed(self, room_id: str, creator: str, space_id: str, state: _Round) -> bool:
        """Whether the community has done without this channel for a while. Any server can
        create a room that claims to be a channel of it, and that is no reason to delete
        the room: only one that the community's own server created counts."""
        listing = await self._listing(space_id, state)
        if listing is None or listing.creator != creator or room_id in listing.rooms:
            return False
        now = self._clock_ms()
        since = state.unlisted[room_id] = self._unlisted.get(room_id, now)
        return now - since >= self._dissolved().channels_ms

    async def _dissolved_copy(
        self, summary: RoomSummary, space_id: str, age_ms: int, stats: RoundStats, state: _Round
    ) -> None:
        """A room of another server's community that was dissolved ``age_ms`` ago."""
        room_id = summary.room_id
        after = self._dissolved()
        if room_id == space_id:
            await self._on_dissolved(space_id)
            if age_ms >= after.members_ms and summary.joined_local_members > 0:
                await self._take_out(room_id)
        if age_ms < (after.space_ms if room_id == space_id else after.channels_ms):
            stats.kept += 1
            return
        await self._delete_copy(room_id, stats, state)

    async def _delete_copy(self, room_id: str, stats: RoundStats, state: _Round) -> None:
        await self._delete(room_id, state)
        stats.deleted += 1
        await self._store.forget_copies([room_id])

    async def _delete(self, room_id: str, state: _Round) -> None:
        await self._delete_room(room_id)
        state.deleted.add(room_id)
        self._policies.forget(room_id)

    async def _take_out(self, room_id: str) -> None:
        """This server's users leave the room, which stays."""
        delete_id = await self._admin.delete_room(room_id, block=False, purge=False)
        status = await self._wait(self._admin.delete_status, delete_id)
        if status != "complete":
            raise TaskFailed(f"taking users out of a room ended as {status}")

    async def _wait(self, status_of: Callable[[str], Awaitable[str]], task_id: str) -> str:
        """Poll until the task is done or the timeout passed ("timeout")."""
        deadline = self._clock_ms() + self._timeout_s() * 1000
        tries = 0
        while True:
            status = await status_of(task_id)
            if status in DONE:
                return status
            if self._clock_ms() >= deadline:
                return "timeout"
            await self._sleep(POLL_S[min(tries, len(POLL_S) - 1)])
            tries += 1
