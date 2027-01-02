# SPDX-License-Identifier: AGPL-3.0-only
"""What this server lost of its own communities comes back from the other servers in them.

A server that goes back to a backup knows nothing of what happened since: who came, who was
banned, which channels there are, who runs the community now. The other servers still have all
that, and go on from there. If the reconciler went by the space of the time of the backup, it
would take whoever came since out of the channels again. So after a restore the others are
asked first, about the space of every community and then about its channels.

``after-restore.sql`` of the deployment marks the communities (``Store.behind``); nothing that
comes from outside does. While the others are being asked about the space the reconciler waits.
If nobody answers, it goes on with what is here. They are asked again after a while, and soon
after one of them sends something. If that is about the space, it waits until its server was
asked: it follows events that are not here yet.

Those are asked whom the space knew at the time of the backup, also without anybody of them in
there: somebody may have come since who had been invited then, had asked to be let in, or had
left. Until one of them writes something, they are sent nothing of what is written here. When it
turns out who is in a room, they get that (``tell_who_came``).

Of a server that came in since the backup nothing is known here. It is asked as soon as it shows
that it knows more: it sends something that follows what is not here, or a channel has heard of
somebody of it whom the space does not know. They are not taken out of the channel before their
server was asked about the space, or did not answer for an hour (``unexplained``).

The mark stays until a server that was in there before the restore has told about the space, and
somebody about each channel, or no other knows the channel. That is a server of which the space
knew somebody at the time of the backup, or nobody until it told. Whoever comes in through this
one after the restore is known here at once, and their server has nothing to tell. If there was
no other, the mark stays for good, and does no harm.

Once the space is back, a channel that nobody could be asked about stays as it was at the time of
the backup until somebody tells. One that was created since is not here at all, and is not
created anew at once, because the others would delete theirs (``rejoin``).

What is done here before that follows an old state of the space: ``merges`` sees to it that both
count. What nobody else has stays lost: what happened in rooms with nobody from another server,
and the communities that were created since the backup. And a server that nobody here knows from
the space, and that no other server there tells about, is unknown until it sends something to a
room that is here.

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

from usir_synapse.common.lost_rooms import tell_who_came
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
#: How long a server is asked that shows that it knows more of a space.
AHEAD_MS = 3_600_000
#: Of how many people of a server it is looked up whether they are new in a space.
MOST_LOOKED_UP = 20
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
    #: The servers that may know more of the space than this one, those last that did not answer:
    #: whom the space knew at the time of the backup, and others that show it, until a time.
    to_ask: dict[str, int | None] = field(default_factory=dict)
    #: Whether those that the space knew are among them.
    begun: bool = False
    #: Those that told what they know of the space, or that nobody of them is in there, or did
    #: not answer in time.
    told: set[str] = field(default_factory=set)
    #: Whether something came of the space, and nobody was asked about the channels since then.
    news: bool = False
    #: Whether one that was in there before the restore told about the space: that was all.
    is_back: bool = False
    #: The channels that nobody has told about yet, each with the servers that know nothing of
    #: it.
    left: dict[str, set[str]] = field(default_factory=dict)
    #: Whether the others are being asked, how often that came to an end, and what fires when it
    #: does the next time.
    asking: bool = False
    askings: int = 0
    asked: ObservableDeferred[None] = field(default_factory=_signal)
    #: When somebody was asked last, and after which time they are asked again.
    asked_ms: int = 0
    retry_ms: int = RETRY_MIN_MS
    #: How often each server could not be asked about a channel since it last sent something:
    #: the others come first, and of these the one that sent something last, or those that told
    #: about the space.
    silent: Counter[str] = field(default_factory=Counter)
    heard_from: list[str] = field(default_factory=list)

    def ask_first(self, server: str, until: int) -> None:
        """Ask this server about the space before the others. ``until`` when, if it was not to be
        asked anyway."""
        self.to_ask = {server: until, **self.to_ask}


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
        if server in lost.to_ask or await self._is_ahead(space_id, lost, event):
            lost.ask_first(server, self._clock_ms() + AHEAD_MS)
        elif all(server in strangers for strangers in lost.left.values()):
            return  # it has nothing to say about what is left
        lost.heard_from = [server]
        del lost.silent[server]
        self._tried.discard(server)
        # While others are being asked it may be too late for this one: then it is the next time.
        until = lost.askings + (2 if lost.asking else 1)
        self._ask_soon(space_id, lost)
        while event.room_id == space_id and self.behind(space_id) and lost.askings < until:
            if not await self._wait(lost.asked, SENDER_S):
                break

    async def _is_ahead(self, space_id: str, lost: _Lost, event: Any) -> bool:
        """Whether an event shows that its server knows more of the space than this one: it
        follows something that is not here. In a channel that need not mean much, and counts
        once."""
        if lost.is_back or (event.room_id != space_id and server_of(event.sender) in lost.told):
            return False
        before = {*event.prev_event_ids()}
        return not before <= await self._catch_up.here(before)

    # -- the reconciler --------------------------------------------------------

    async def before_pass(self, space_id: str) -> int | None:
        """Get back what this server may have lost of a community. When its past came back,
        until ``settled``, this returns where the stream of events went on from after the
        restore, otherwise zero; None if it takes longer than a pass can wait."""
        lost = self._lost.get(space_id)
        if lost is not None and self.behind(space_id):
            if not lost.asking and not lost.askings:
                self._ask(space_id, lost)
            if lost.asking and not await self._wait(lost.asked, PASS_S):
                return None
        return self._came_back.get(space_id, 0)

    def behind(self, space_id: str) -> bool:
        """Whether this server may have lost something of a space, and somebody who may know it
        has not answered yet."""
        lost = self._lost.get(space_id)
        return lost is not None and (not lost.begun or lost.news or bool(lost.to_ask))

    def unfinished(self, space_id: str) -> bool:
        """Whether something of a community is still to be asked about."""
        return space_id in self._lost

    def waits(self, space_id: str) -> bool:
        """Whether it is for others to go on with that: they were asked already."""
        lost = self._lost.get(space_id)
        return lost is not None and lost.askings > 0

    def unexplained(
        self, space_id: str, in_space: StateEvent | None, in_channel: StateEvent | None
    ) -> bool:
        """Whether a channel has heard of somebody since the backup, and the space has not:
        they came or went then, or were banned, and the space will tell when it is back. Has
        their server asked, if it was not."""
        lost = self._lost.get(space_id)
        if lost is None or lost.is_back:
            return False
        if in_channel is None or 0 < in_channel.stored <= lost.since:
            return False  # below zero: another server gave it with the state of the room
        if in_space is not None and in_space.stored > lost.since:
            return False
        server = server_of(in_channel.state_key)
        if server == self._hs.hostname or in_channel.membership in ("leave", "ban"):
            return self.behind(space_id)
        if server not in lost.to_ask:
            if server in lost.told or not self._may_be_asked(server):
                return False
            lost.ask_first(server, self._clock_ms() + AHEAD_MS)
            self._ask_soon(space_id, lost)
        return True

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

    def _ask_soon(self, space_id: str, lost: _Lost) -> None:
        """Ask the others, though not again and again."""
        lost.retry_ms = RETRY_MIN_MS
        wait_ms = lost.asked_ms + RETRY_MIN_MS - self._clock_ms()
        if wait_ms > 0:
            self._ask_later(space_id, wait_ms)
        elif not lost.asking:
            self._ask(space_id, lost)

    def _ask(self, space_id: str, lost: _Lost) -> None:
        """Ask the others about a community, and after a while again about what is left."""
        lost.asking = True

        async def run() -> None:
            told = False
            came: list[str] = []
            try:
                async with self._turns.queue(""):  # type: ignore[union-attr]
                    told, came = await self._get_back(space_id, lost)
            finally:
                lost.asking = False
                lost.askings += 1
                if done := lost.is_back and not (lost.news or lost.left):
                    self._lost.pop(space_id, None)
                elif lost.left or self.behind(space_id):
                    self._ask_later(space_id, lost.retry_ms)
                    lost.retry_ms = min(2 * lost.retry_ms, RETRY_MAX_MS)
                if told or came or done:
                    self._tell(space_id, dict.fromkeys(came, lost.since))
                asked, lost.asked = lost.asked, _signal()
                with PreserveLoggingContext():
                    asked.callback(None)

        self._hs.run_as_background_process("usir_community_recovery", run)

    async def _get_back(self, space_id: str, lost: _Lost) -> tuple[bool, list[str]]:
        """Get what is missing of a community from the others in there, first of the space and
        then of its channels. Returns whether anybody told about the space, and those channels
        that one of them told about."""
        told = await self._get_space_back(space_id, lost)
        channels = [room for room in await self._rooms_with(space_id) if room != space_id]
        if lost.news:
            left: dict[str, set[str]] = {room_id: set() for room_id in channels}
        else:
            left = {room_id: who for room_id, who in lost.left.items() if room_id in channels}
        came = await self._get_channels_back(space_id, lost, left)
        lost.left = left
        if lost.news:
            lost.news, lost.retry_ms = False, RETRY_MIN_MS
            self._came_back[space_id] = lost.since
        return told, came

    async def _get_space_back(self, space_id: str, lost: _Lost) -> bool:
        """Get what is missing of a space. Returns whether anybody told about it."""
        if not lost.begun:
            known = await self._known_before(space_id, lost.since)
            lost.to_ask |= dict.fromkeys(known)  # besides who sent something by now
            lost.begun = True
        for server in [server for server in lost.to_ask if not self._may_be_asked(server)]:
            del lost.to_ask[server]
        told = False
        tried: set[str] = set()
        while len(tried) < MOST_ASKED and (
            asked := [server for server in lost.to_ask if server not in tried][:MAX_SERVERS]
        ):
            known_before = {server for server in asked if lost.to_ask[server] is None}
            newcomers = {*await self._there(space_id)} - known_before
            # Synapse leaves a server alone for a while that did not answer. By now it may.
            insist = {*asked} - (known_before & self._tried)
            tried |= {*asked}
            self._tried |= {*asked}
            space = await self._catch_up.room(
                space_id, self._service, asked, SPACE_EVENTS, insist=insist
            )
            # By now it is known here who came since the backup. Who is not in there has no say:
            # maybe what they answered could not be used.
            there = await self._there(space_id)
            answered = [server for server in space.answered if server in there]
            in_vain = {*space.silent, *space.answered}.difference(answered)
            lost.asked_ms = self._clock_ms()
            for server in asked:
                until = lost.to_ask.pop(server)
                if server in in_vain and (until is None or until > lost.asked_ms):
                    lost.to_ask[server] = until
                else:
                    lost.told.add(server)
                    told = True
            lost.news |= space.events > 0
            if not answered:
                continue
            logger.info("got %d events of a community that were missing", space.events)
            tell_who_came(self._hs, self._later, space_id)
            lost.heard_from = answered
            if not newcomers.issuperset(answered):
                lost.is_back = lost.news = True
                lost.to_ask.clear()
        if lost.to_ask:
            logger.info("%d servers could not be asked about a community", len(lost.to_ask))
        return told

    async def _get_channels_back(
        self, space_id: str, lost: _Lost, left: dict[str, set[str]]
    ) -> list[str]:
        """Get what is missing of the channels in ``left``, and leave only those there that a
        server may still tell about which could not be asked. Returns the channels that came."""
        if not left:
            return []
        there = await self._there(space_id)
        first = [server for server in (*lost.heard_from, *there) if server in there]
        servers = sorted(dict.fromkeys(first), key=lost.silent.__getitem__)
        came: list[str] = []

        async def channel(room_id: str) -> None:
            strangers = left[room_id]
            while asked := [s for s in servers[:MOST_ASKED] if s not in strangers]:
                asked = asked[:SERVERS_PER_CHANNEL]
                gained = await self._catch_up.room(
                    room_id, self._service, asked, CHANNEL_EVENTS, insist=asked
                )
                lost.asked_ms = self._clock_ms()
                if gained.answered:
                    came.append(room_id)
                    tell_who_came(self._hs, self._later, room_id)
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

    async def _known_before(self, space_id: str, since: int) -> list[str]:
        """The servers with somebody whom the space named already at the time of the backup, in
        there or not, those first that have been there the longest."""
        state, store = self._hs.get_storage_controllers().state, self._hs.get_datastores().main
        members = await state.get_current_state_ids(
            space_id, StateFilter.from_types([(plan.MEMBER, None)])
        )
        named: dict[str, list[str]] = {}
        for (_, user_id), event_id in members.items():
            named.setdefault(server_of(user_id), []).append(event_id)
        known: set[str] = set()
        for some in (slice(1), slice(1, MOST_LOOKED_UP)):  # mostly one of them is enough
            unsure = [ids[some] for server, ids in named.items() if server not in known]
            events = await store.get_events([event_id for ids in unsure for event_id in ids])
            for event in events.values():
                # Below zero: another server gave it since, with the state of the room. So it is
                # not from here either.
                if event.internal_metadata.stream_ordering <= since:
                    known.add(server_of(event.state_key))
        there = [server for server in await self._there(space_id) if server in known]
        return [*there, *sorted(known.difference(there))]

    def _may_be_asked(self, server: str) -> bool:
        return server not in ("", self._hs.hostname) and self._server_allowed(server)
