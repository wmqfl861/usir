# SPDX-License-Identifier: AGPL-3.0-only
"""What this server lost of its own communities comes back from the other servers in them.

A server that goes back to a backup knows nothing of what happened since: who came, who was
banned, which channels there are, who runs the community now. The other servers still have all
that, and go on from there. If the reconciler went by the space of the time of the backup, it
would take whoever came since out of the channels again. So after a restore the others are
asked first, about the space of every community and then about its channels.

``after-restore.sql`` of the deployment marks the communities (``Store.behind``); nothing that
comes from outside does. The mark stays until another server has answered. While they are being
asked the reconciler waits. If nobody answers, it goes on with what is here, and leaves alone
whom a channel has heard of since and the space has not (``unexplained``). The others are asked
again after a while, and soon after one of them sends something. If that is about the space, it
waits until its server was asked: it follows events that are not here yet.

What is done here before that follows an old state of the space: ``merges`` sees to it that both
count. What nobody else has stays lost: what happened in rooms with nobody from another server,
and the communities that were created since the backup.

tests/e2e/wp2/test_recovery.py runs it on two servers.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Iterable
from dataclasses import dataclass, field
from typing import Any

from synapse.logging.context import PreserveLoggingContext, make_deferred_yieldable
from synapse.module_api import NOT_SPAM
from synapse.util.async_helpers import (
    Linearizer,
    ObservableDeferred,
    concurrently_execute,
    timeout_deferred,
)
from twisted.internet import defer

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
#: How many of those that answered are asked about each channel.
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
    #: Whether the others are being asked, and what fires when that comes to an end the next
    #: time.
    asking: bool = False
    asked: ObservableDeferred[None] = field(default_factory=_signal)
    #: How often they were asked in vain, when that was last, and after which time they are
    #: asked again if nobody answers.
    in_vain: int = 0
    in_vain_ms: int = 0
    retry_ms: int = RETRY_MIN_MS
    #: The server that sent something last. This one may not know any more that somebody of it
    #: came.
    heard_from: str = ""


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
        look_again: Callable[[str], None],
    ) -> None:
        """``started()``: returns once this module knows its communities; ``space_of(room_id)``:
        the space of the community of this server that a room is of; ``rooms_with(space_id)``:
        that space and its channels; ``look_again(space_id)``: have the reconciler look at all
        of a community soon."""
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
        self._look_again = look_again
        #: By space, until another server has answered.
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
        lost = self._lost.get(space_id)
        if lost is None:
            return
        lost.heard_from = server_of(event.sender)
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
        if lost is not None:
            if not lost.asking and not lost.in_vain:
                self._ask(space_id, lost)
            if lost.asking and not await self._wait(lost.asked, PASS_S):
                return None
        return self._came_back.get(space_id, 0)

    def behind(self, space_id: str) -> bool:
        """Whether this server may have lost something of a community, and nobody who is in
        there has answered yet."""
        return space_id in self._lost

    def unexplained(
        self, space_id: str, in_space: StateEvent | None, in_channel: StateEvent | None
    ) -> bool:
        """Whether a channel has heard of somebody since the backup, and the space has not:
        they came or went then, or were banned, and the space will tell when it is back."""
        lost = self._lost.get(space_id)
        if lost is None or in_channel is None or 0 < in_channel.stored <= lost.since:
            return False  # below zero: another server gave it with the state of the room
        return in_space is None or in_space.stored <= lost.since

    async def rejoin(self, space_id: str, room_id: str) -> bool:
        """Get a channel back that this server created since the backup. Whether that worked:
        somebody else has to be in there."""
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
            if lost is not None and not lost.asking:
                self._ask(space_id, lost)

        self._later(f"community_recovery_{space_id}", wait_ms, ask)

    def _ask(self, space_id: str, lost: _Lost) -> None:
        """Ask the others about a community, and if nobody answers, again after a while."""
        lost.asking = True

        async def run() -> None:
            answered = False
            try:
                async with self._turns.queue(""):  # type: ignore[union-attr]
                    answered = await self._get_back(space_id, lost)
            finally:
                lost.asking = False
                if answered:
                    del self._lost[space_id]
                    self._came_back[space_id] = lost.since
                    self._look_again(space_id)
                else:
                    lost.in_vain += 1
                    lost.in_vain_ms = self._clock_ms()
                    self._ask_later(space_id, lost.retry_ms)
                    lost.retry_ms = min(2 * lost.retry_ms, RETRY_MAX_MS)
                asked, lost.asked = lost.asked, _signal()
                with PreserveLoggingContext():
                    asked.callback(None)

        self._hs.run_as_background_process("usir_community_recovery", run)

    async def _get_back(self, space_id: str, lost: _Lost) -> bool:
        """Get what is missing of a community from the others in there. Whether one of them
        answered."""
        others = await self._there(space_id)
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
            # By now it is known here who came since the backup. Who is not in there has no say.
            there = await self._there(space_id)
            if answered := [server for server in space.answered if server in there]:
                servers = dict.fromkeys([*answered, *there])
                await self._get_channels_back(space_id, list(servers)[:SERVERS_PER_CHANNEL])
                logger.info("got %d events of a community that were missing", space.events)
                return True
        if others:
            logger.info("no other server could be asked about a community")
        return False

    async def _get_channels_back(self, space_id: str, servers: list[str]) -> None:
        async def channel(room_id: str) -> None:
            await self._catch_up.room(room_id, self._service, servers, CHANNEL_EVENTS)

        rooms = [room for room in await self._rooms_with(space_id) if room != space_id]
        await concurrently_execute(channel, rooms, ROOM_CONCURRENCY)

    async def _there(self, space_id: str) -> list[str]:
        """The other servers in a community, those first that have been there the longest."""
        state = self._hs.get_storage_controllers().state
        there = await state.get_current_hosts_in_room_ordered(space_id)
        return [server for server in there if self._may_be_asked(server)]

    def _may_be_asked(self, server: str) -> bool:
        return server not in ("", self._hs.hostname) and self._server_allowed(server)
