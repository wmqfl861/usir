# SPDX-License-Identifier: AGPL-3.0-only
"""What this server lost of its own communities comes back from the other servers in them.

A server that goes back to a backup knows nothing of what happened since: who came, who was
banned, which channels there are, who runs the community now. The other servers still have all
that, and go on from there. If the reconciler went by the space of the time of the backup, it
would take whoever came since out of the channels again. So after a restore the others are
asked first, about the space of every community and then about its channels.

``after-restore.sql`` of the deployment marks the communities (``Store.behind``); nothing that
comes from outside does. The mark stays until another server has told about the space and about
each channel, or no other knows the channel. While they are being asked about the space the
reconciler waits. If nobody answers, it goes on with what is here, and leaves alone whom a
channel has heard of since and the space has not (``unexplained``). The others are asked again
after a while, and soon after one of them sends something. If that is about the space, it waits
until its server was asked: it follows events that are not here yet.

Those are asked as well whom this server knows from the space without anybody of them in there:
somebody may have come since the backup who had been invited then, had asked to be let in, or
had left. Until one of them writes something, they are sent nothing of what is written here.
When it turns out that a server is in a room, it is sent that (``tell``).

Once the space is back, a channel that nobody could be asked about stays as it was at the time
of the backup until somebody tells. One that was created since is not here at all, and is not
created anew at once, because the others would delete theirs (``rejoin``).

What is done here before that follows an old state of the space: ``merges`` sees to it that both
count. What nobody else has stays lost: what happened in rooms with nobody from another server,
and the communities that were created since the backup. And a server that nobody here knows from
the space, and that no other server there tells about, is unknown until it sends something.

tests/community/test_synapse_two_servers.py and tests/e2e/wp2/test_recovery.py run it on two
servers.
"""

from __future__ import annotations

import logging
from collections import Counter
from collections.abc import Awaitable, Callable, Iterable, Mapping
from dataclasses import dataclass, field
from typing import Any

from synapse.logging.context import PreserveLoggingContext, make_deferred_yieldable
from synapse.module_api import NOT_SPAM
from synapse.types.state import StateFilter
from synapse.util.async_helpers import (
    Linearizer,
    ObservableDeferred,
    concurrently_execute,
    timeout_deferred,
)
from twisted.internet import defer

from usir_synapse.common.lost_rooms import tell
from usir_synapse.community import plan
from usir_synapse.community.catch_up import CatchUp, catching_up
from usir_synapse.community.matrix import StateEvent
from usir_synapse.community.remote import server_of
from usir_synapse.community.store import Store

logger = logging.getLogger(__name__)

#: If nobody answers, they are asked again after this time, and after twice as long each time.
RETRY_MIN_MS = 15_000
RETRY_MAX_MS = 3_600_000
#: How many servers are asked about a space at once, and how many in all if none of them answers.
MAX_SERVERS = 5
MOST_ASKED = 20
#: How many are asked about each channel at once, those first that answered.
SERVERS_PER_CHANNEL = 2
#: Communities, and channels of each, asked about at the same time. What comes is in memory
#: until all of a room is there.
COMMUNITY_CONCURRENCY = 3
ROOM_CONCURRENCY = 8
#: How many missing events of a room are got one by one. In a space they are its members and
#: its settings, and all of them count. In a channel they are mostly messages, of which every
#: phone is notified again; older ones are found by scrolling back.
SPACE_EVENTS = 5_000
CHANNEL_EVENTS = 100
#: How long, at most, a pass of the reconciler waits for the others, before it is put off, and
#: an event of the space that another server sends.
PASS_S = 60.0
SENDER_S = 300.0


def _signal() -> ObservableDeferred[None]:
    return ObservableDeferred(defer.Deferred())


@dataclass
class _Lost:
    """A community that this server may have lost something of."""

    #: Where the stream of events went on from after the restore.
    since: int
    #: Once somebody has told about the space: its channels that nobody has told about yet, each
    #: with the servers that know nothing of it.
    left: dict[str, set[str]] | None = None
    #: Whether the others are being asked, and what fires when that comes to an end the next
    #: time.
    asking: bool = False
    asked: ObservableDeferred[None] = field(default_factory=_signal)
    #: How often something was left after they were asked, when that was last, and after which
    #: time they are asked again.
    in_vain: int = 0
    in_vain_ms: int = 0
    retry_ms: int = RETRY_MIN_MS
    #: How often each server could not be asked about a channel since it last sent something:
    #: the others come first.
    silent: Counter[str] = field(default_factory=Counter)
    #: The server that sent something last. This one may not know any more that somebody of it
    #: came.
    heard_from: str = ""
    #: Those that said that nobody of them is in the space.
    outside: set[str] = field(default_factory=set)


class Recovery:
    def __init__(
        self,
        hs: Any,
        store: Store,
        service_user_id: str,
        *,
        started: Callable[[], Awaitable[None]],
        space_of: Callable[[str], str | None],
        rooms_with: Callable[[str], Awaitable[Iterable[str]]],
        server_allowed: Callable[[str], bool],
        clock_ms: Callable[[], int],
        later: Callable[[str, int, Callable[[], Awaitable[Any]]], None],
        came_back: Callable[[str, Mapping[str, int]], None],
    ) -> None:
        """``started()``: returns once this module knows its communities; ``space_of(room_id)``:
        the space of the community of this server that a room is of; ``rooms_with(space_id)``:
        that space and its channels; ``came_back(space_id, channels)``: have the reconciler look
        at all of a community soon, and at what came back in these channels, where the stream of
        events went on from there."""
        self._hs = hs
        self._rows = store
        self._service = service_user_id
        self._catch_up = CatchUp(hs, clock_ms)
        self._started = started
        self._space_of = space_of
        self._rooms_with = rooms_with
        self._server_allowed = server_allowed
        self._clock_ms = clock_ms
        self._later = later
        self._tell = came_back
        #: By space, until nothing is left to ask about.
        self._lost: dict[str, _Lost] = {}
        #: The spaces whose past came back, until a pass went by it, and where the stream of
        #: events went on from after the restore.
        self._came_back: dict[str, int] = {}
        #: Whose turn it is to be asked about.
        self._turns: Linearizer | None = None
        #: The servers that were asked since the start.
        self._tried: set[str] = set()

    async def load(self) -> None:
        """At start-up."""
        self._lost = {space_id: _Lost(since) for space_id, since in await self._rows.behind()}
        if self._lost:
            logger.info("after a restore: %d communities to ask others about", len(self._lost))
            clock = self._hs.get_clock()
            self._turns = Linearizer("usir_community_recovery", clock, COMMUNITY_CONCURRENCY)

    # -- what comes in ---------------------------------------------------------

    async def check_event_for_spam(self, event: Any) -> Any:
        """Synapse asks this for every event that another server sends, before it does anything
        about it. If this failed, this server would do without the event."""
        try:
            if server_of(event.sender) != self._hs.hostname and not catching_up.get():
                await self._arrived(event)
        except Exception as e:
            logger.warning("could not see whether something is missing: %s", type(e).__name__)
        return NOT_SPAM

    async def _arrived(self, event: Any) -> None:
        await self._started()
        space_id = self._space_of(event.room_id) or ""
        lost, server = self._lost.get(space_id), server_of(event.sender)
        if lost is None:
            return
        if lost.left is not None and all(server in strangers for strangers in lost.left.values()):
            return  # it has nothing to say about what is left
        lost.heard_from = server
        del lost.silent[server]
        lost.retry_ms = RETRY_MIN_MS
        # While others are being asked it may be too late for this one: then it is the next time.
        until = lost.in_vain + (2 if lost.asking else 1)
        wait_ms = lost.in_vain_ms + RETRY_MIN_MS - self._clock_ms()
        if wait_ms > 0:
            self._ask_later(space_id, wait_ms)
        elif not lost.asking:
            self._ask(space_id, lost)
        while event.room_id == space_id and self.behind(space_id) and lost.in_vain < until:
            if not await self._wait(lost.asked, SENDER_S):
                break

    # -- the reconciler --------------------------------------------------------

    async def before_pass(self, space_id: str) -> int | None:
        """Get back what this server may have lost of a community. When its past came back,
        until ``settled``, this returns where the stream of events went on from after the
        restore, otherwise zero; None if it takes longer than a pass can wait."""
        lost = self._lost.get(space_id)
        if lost is not None and lost.left is None:
            if not lost.asking and not lost.in_vain:
                self._ask(space_id, lost)
            if lost.asking and not await self._wait(lost.asked, PASS_S):
                return None
        return self._came_back.get(space_id, 0)

    def behind(self, space_id: str) -> bool:
        """Whether this server may have lost something of a space, and nobody who is in there
        has answered yet."""
        lost = self._lost.get(space_id)
        return lost is not None and lost.left is None

    def unfinished(self, space_id: str) -> bool:
        """Whether something of a community is still to be asked about."""
        return space_id in self._lost

    def unexplained(
        self, space_id: str, in_space: StateEvent | None, in_channel: StateEvent | None
    ) -> bool:
        """Whether a channel has heard of somebody since the backup, and the space has not:
        they came or went then, or were banned, and the space will tell when it is back."""
        lost = self._lost.get(space_id)
        if lost is None or lost.left is not None:
            return False
        if in_channel is None or 0 < in_channel.stored <= lost.since:
            return False  # below zero: another server gave it with the state of the room
        return in_space is None or in_space.stored <= lost.since

    async def rejoin(self, space_id: str, room_id: str) -> bool | None:
        """Get a channel back that this server created since the backup. Whether that worked:
        somebody else has to be in there. None if it may another time: a server that could not be
        asked just now may have it."""
        others = (await self._there(space_id))[:MOST_ASKED]
        return await self._catch_up.rejoin(room_id, self._service, others)

    def settled(self, space_id: str) -> None:
        """A pass went by what came back."""
        self._came_back.pop(space_id, None)

    # -- asking ----------------------------------------------------------------

    async def _wait(self, signal: ObservableDeferred[None], seconds: float) -> bool:
        """Whether it came in time."""
        clock = self._hs.get_clock()
        waiting = timeout_deferred(deferred=signal.observe(), timeout=seconds, clock=clock)
        try:
            await make_deferred_yieldable(waiting)
        except defer.TimeoutError:
            logger.warning("getting back what is missing of a community takes long")
            return False
        return True

    def _ask_later(self, space_id: str, wait_ms: int) -> None:
        async def ask() -> None:
            lost = self._lost.get(space_id)
            if self._space_of(space_id) is None:  # it was dissolved meanwhile
                self._lost.pop(space_id, None)
            elif lost is not None and not lost.asking:
                self._ask(space_id, lost)

        self._later(f"community_recovery_{space_id}", wait_ms, ask)

    def _ask(self, space_id: str, lost: _Lost) -> None:
        """Ask the others about a community, and after a while again about what is left."""
        lost.asking = True

        async def run() -> None:
            was_behind = lost.left is None
            came: list[str] = []
            try:
                async with self._turns.queue(""):  # type: ignore[union-attr]
                    came = await self._get_back(space_id, lost)
            finally:
                lost.asking = False
                space_came = was_behind and lost.left is not None
                if space_came:
                    self._came_back[space_id] = lost.since
                    lost.retry_ms = RETRY_MIN_MS
                if lost.left == {}:
                    del self._lost[space_id]
                else:
                    lost.in_vain += 1
                    lost.in_vain_ms = self._clock_ms()
                    self._ask_later(space_id, lost.retry_ms)
                    lost.retry_ms = min(2 * lost.retry_ms, RETRY_MAX_MS)
                if space_came or came or lost.left == {}:
                    self._tell(space_id, dict.fromkeys(came, lost.since))
                asked, lost.asked = lost.asked, _signal()
                with PreserveLoggingContext():
                    asked.callback(None)

        self._hs.run_as_background_process("usir_community_recovery", run)

    async def _get_back(self, space_id: str, lost: _Lost) -> list[str]:
        """Get what is missing of a community from the others in there, first of the space and
        then of its channels. Returns those channels that one of them told about."""
        told: list[str] = []
        if lost.left is None and not (told := await self._get_space_back(space_id, lost)):
            return []
        channels = [room for room in await self._rooms_with(space_id) if room != space_id]
        if lost.left is None:
            left: dict[str, set[str]] = {room_id: set() for room_id in channels}
        else:
            left = {room_id: who for room_id, who in lost.left.items() if room_id in channels}
        came = await self._get_channels_back(space_id, lost, left, told)
        lost.left = left
        return came

    async def _get_space_back(self, space_id: str, lost: _Lost) -> list[str]:
        """Get what is missing of a space. Returns the servers that answered."""
        before = await self._there(space_id)
        others = list(dict.fromkeys([*before, *await self._known_from(space_id, lost)]))
        if self._may_be_asked(lost.heard_from):
            others = list(dict.fromkeys([lost.heard_from, *others]))
        for first in range(0, min(len(others), MOST_ASKED), MAX_SERVERS):
            asked = others[first : first + MAX_SERVERS]
            # Synapse leaves a server alone for a while that did not answer. By now it may.
            insist = {*asked} - self._tried | {lost.heard_from}
            self._tried |= {*asked}
            space = await self._catch_up.room(
                space_id, self._service, asked, SPACE_EVENTS, insist=insist
            )
            lost.outside |= {*asked} - {*space.answered, *space.silent}
            # By now it is known here who came since the backup. Who is not in there has no say.
            there = await self._there(space_id)
            if answered := [server for server in space.answered if server in there]:
                logger.info("got %d events of a community that were missing", space.events)
                await tell(self._hs, space_id, {*there} - {*before})
                return answered
        if others:
            logger.info("no other server could be asked about a community")
        return []

    async def _get_channels_back(
        self, space_id: str, lost: _Lost, left: dict[str, set[str]], told: list[str]
    ) -> list[str]:
        """Get what is missing of the channels in ``left``, and leave only those there that a
        server may still tell about which could not be asked. ``told``: the servers that just
        answered. Returns the channels that came."""
        there = await self._there(space_id)
        first = [server for server in (*told, lost.heard_from) if server in there]
        servers = sorted(dict.fromkeys([*first, *there]), key=lost.silent.__getitem__)
        came: list[str] = []

        async def channel(room_id: str) -> None:
            strangers, before = left[room_id], await self._there(room_id)
            while asked := [s for s in servers[:MOST_ASKED] if s not in strangers]:
                asked = asked[:SERVERS_PER_CHANNEL]
                gained = await self._catch_up.room(
                    room_id, self._service, asked, CHANNEL_EVENTS, insist=asked
                )
                if gained.answered:
                    came.append(room_id)
                    await tell(self._hs, room_id, {*await self._there(room_id)} - {*before})
                    break
                strangers |= {*asked} - {*gained.silent}
                if gained.silent:  # the next time, after a while
                    lost.silent.update(gained.silent)
                    return
            del left[room_id]

        await concurrently_execute(channel, list(left), ROOM_CONCURRENCY)
        if left:
            logger.info("%d channels of a community are still to be asked about", len(left))
        return came

    async def _there(self, room_id: str) -> list[str]:
        """The other servers in a room, those first that have been there the longest."""
        state = self._hs.get_storage_controllers().state
        there = await state.get_current_hosts_in_room(room_id)
        # Synapse goes on with its first answer to this, whoever has come or gone since.
        in_order = dict.fromkeys(await state.get_current_hosts_in_room_ordered(room_id))
        servers = [*(host for host in in_order if host in there), *sorted(there - in_order.keys())]
        return [server for server in servers if self._may_be_asked(server)]

    async def _known_from(self, space_id: str, lost: _Lost) -> list[str]:
        """The other servers with somebody whom the space names, in there or not."""
        state = self._hs.get_storage_controllers().state
        named = await state.get_current_state_ids(
            space_id, StateFilter.from_types([(plan.MEMBER, None)])
        )
        servers = {server_of(user_id) for _, user_id in named} - lost.outside
        return sorted(server for server in servers if self._may_be_asked(server))

    def _may_be_asked(self, server: str) -> bool:
        return server not in ("", self._hs.hostname) and self._server_allowed(server)
