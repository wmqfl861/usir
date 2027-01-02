# SPDX-License-Identifier: AGPL-3.0-only
"""The reconciler: keeps every channel of a community in line with its space.

It runs on the community's server only, as the service account, and never reads
messages. A pass

1. reads the space and checks the desired-state events that arrived since the last
   pass (``rules.check``, against the state accepted before). A rejected event takes
   no effect; its reason goes into the status and the accepted content is written back
   over it, so the space's state always shows what is in effect;
2. creates the rooms of new channels and ends those no longer listed;
3. brings the space's and every channel's settings to the target of ``plan``;
4. compares every member's membership in every channel with the target of ``plan``, takes
   out whoever is to go, and notes down who is to be let in;
5. writes ``org.usir.community.status`` when it changed.

Letting people in comes after the pass, since it can take minutes, and stops for the next
one (``_let_in``). And before a pass reads anything, it puts back what a late event took
from the space (``merges``): nobody decided that.

Every step compares the rooms' current state with the target, so actions are never
repeated and a pass that stopped half-way is completed by the next one. What a pass
looks at depends on what triggered it: a membership change looks at that member, a
desired-state event at the settings; the first pass after start-up and the periodic
full pass look at everything. Passes of one community never overlap; triggers that
arrive meanwhile are merged into the next pass.

Rooms that are over are deleted later (``delete_ended``). Channels go after a few minutes,
with their messages: a sync that meets the deletion of a room it tells about fails. The
space of a dissolved community, which holds no messages, stays for days: Synapse tells a
phone nothing of a room that is gone, so its marker and the member's removal are all that
tells a phone that was off meanwhile. Channels go with their members still in them. Taking
5000 members out of one takes Synapse minutes, out of 30 hours; the space tells them all
there is to know, that the community is dissolved or lists the channel no more, and until
a channel is gone nobody can write in it. Other servers do the same with their copies
(``retention.purger``).
"""

from __future__ import annotations

import logging
import uuid
from collections.abc import Awaitable, Callable, Iterable, Mapping
from dataclasses import dataclass, field, replace
from typing import Any

from synapse.logging.context import PreserveLoggingContext, make_deferred_yieldable
from synapse.util.async_helpers import concurrently_execute
from twisted.internet import defer

from usir_synapse.community import events as ev
from usir_synapse.community import plan, rules
from usir_synapse.community.knocks import Knocks
from usir_synapse.community.matrix import ActionFailed, Rooms, StateEvent, plain
from usir_synapse.community.merges import Merges
from usir_synapse.community.recovery import Recovery
from usir_synapse.community.remote import server_of
from usir_synapse.community.rules import Desired, Limits, Rejection, Writer
from usir_synapse.community.store import (
    ACTIVE,
    CREATING,
    DISSOLVED,
    DISSOLVING,
    AcceptedRow,
    ChannelRow,
    SpaceRow,
    Store,
)

logger = logging.getLogger(__name__)

#: Status lists at most this many rejections (the newest) and waiting members (the
#: longest waiting), to stay far below Matrix's 64 KiB event size.
STATUS_REJECTED = 20
STATUS_PENDING = 100
#: Rooms worked on at the same time within one pass. Synapse handles the events of
#: one room one after another, so more than this buys nothing.
ROOM_CONCURRENCY = 8
#: How many are let into a channel at once at most (``_join_together``). A removal that comes
#: meanwhile waits for them.
TOGETHER = 250
#: For how long whoever comes last waits for the invitations to a channel (``_Action.last``), and
#: how much longer for each of them.
PATIENCE_MS = 30_000
PATIENCE_EACH_MS = 250
#: How often one membership action is retried after Synapse rate-limited it.
RATE_LIMIT_RETRIES = 30
#: Retry delays of actions that failed for other reasons.
RETRY_MIN_MS = 2_000
RETRY_MAX_MS = 3_600_000
#: What lets people into a channel.
ARRIVALS = frozenset({plan.Op.JOIN, plan.Op.INVITE})
#: Synapse's code for an invitation that the invited user's server did not answer.
NO_ANSWER = 502
#: Synapse reports a join (``on_new_event``) well within this time.
REPORTED_MS = 60_000
#: How long Synapse gets to check what another server missed (``_wake_servers``).
WAKE_S = 0.5
#: The join rules of a room that everyone is taken out of: nobody may come back.
CLOSED = {"join_rule": "invite"}
#: Memberships of someone still to be taken out.
PRESENT = frozenset({"join", "invite", "knock"})
#: When a merge changed something about more members than this, a pass looks at everyone.
MANY = 100
#: How often the others are asked for a channel that was lost, while one of them may have it that
#: does not answer: with the delays above for about an hour. Nobody can use it until then.
LOST_TRIES = 11

_SPACE_FILTER = [
    *((t, None) for t in sorted(ev.DESIRED_TYPES)),
    (plan.PL, ""),
    (plan.JOIN_RULES, ""),
    (plan.SPACE_CHILD, None),
    (ev.STATUS, ""),
    ("m.room.create", ""),
]
_CHANNEL_FILTER = [
    (plan.PL, ""),
    (plan.JOIN_RULES, ""),
    (plan.HISTORY, ""),
    (plan.NAME, ""),
    (plan.GUEST_ACCESS, ""),
    (plan.ENCRYPTION_TYPE, ""),
    (ev.CHANNEL, ""),
    (ev.RETENTION, ""),
    (plan.SPACE_PARENT, None),
    ("m.room.create", ""),
]


#: Member events by user.
_Members = dict[str, StateEvent]


@dataclass
class Scope:
    """What a pass looks at."""

    settings: bool = False
    members: set[str] = field(default_factory=set)
    everything: bool = False

    def merge(self, other: Scope) -> None:
        self.settings = self.settings or other.settings
        self.members |= other.members
        self.everything = self.everything or other.everything

    @property
    def empty(self) -> bool:
        return not (self.settings or self.members or self.everything)

    @property
    def only_members(self) -> bool:
        return not (self.settings or self.everything)


@dataclass
class _Community:
    """What the reconciler keeps in memory about one community between passes."""

    scheduled: bool = False
    running: bool = False
    dirty: Scope = field(default_factory=Scope)
    #: Everybody was looked at since start-up, and since a channel was added last. Until then
    #: every pass is a full one.
    synced: bool = False
    #: Members of an encrypted community waiting for invitations: user -> (since, keys).
    pending: dict[str, tuple[int, set[str]]] = field(default_factory=dict)
    #: Joins and invitations still to be made, by channel and user (``_let_in``).
    arrivals: dict[str, dict[str, _Action]] = field(default_factory=dict)
    #: Until when those who come last wait for the invitations to a channel.
    patience: dict[str, int] = field(default_factory=dict)
    #: What to look at again once a failure has waited long enough, and when.
    retry: Scope = field(default_factory=Scope)
    retry_due_ms: int | None = None
    #: Passes that failed in a row, for the delay of the next try.
    failures: int = 0
    #: Up to where nothing of the space's state is missing, in the order of all events.
    seen: int = 0
    #: Channels in which a merge changed something, and a place before that.
    merged: dict[str, int] = field(default_factory=dict)
    #: Those that have to wait until they are put right.
    left_alone: set[str] = field(default_factory=set)
    #: The rooms of channels that this server lost and may still get back, by key.
    awaited: dict[str, str] = field(default_factory=dict)
    #: Who was muted when the channels were last given their settings.
    muted: frozenset[str] = frozenset()

    @property
    def arriving(self) -> bool:
        """Whether someone is still to be let in somewhere."""
        return any(self.arrivals.values())

    def merged_since(self, room_id: str, place: int) -> None:
        """Merges changed something in a channel after this place."""
        self.merged[room_id] = min(place, self.merged.get(room_id, place))

    def only_these(self, keys: set[str]) -> None:
        """Nobody waits for a channel that is over."""
        waiting = {user: (since, of & keys) for user, (since, of) in self.pending.items()}
        self.pending = {user: (since, of) for user, (since, of) in waiting.items() if of}

    def decide_anew(self, scope: Scope) -> None:
        """Nobody of ``scope`` is let in before the pass that looks at them."""
        if scope.everything:
            self.arrivals.clear()
        for queue in self.arrivals.values():
            for user in scope.members:
                queue.pop(user, None)


@dataclass(frozen=True)
class _Action:
    room_id: str
    user_id: str
    op: plan.Op
    cause: str
    profile: Mapping[str, Any]
    #: Let in after everybody else who waits for that channel (``_let_in``).
    last: bool = False
    #: Not let in together with others: that did not work.
    alone: bool = False


class Reconciler:
    def __init__(
        self,
        rooms: Rooms,
        store: Store,
        *,
        service_user_id: str,
        clock_ms: Callable[[], int],
        limits: Callable[[], Limits],
        later: Callable[[str, int, Callable[[], Awaitable[None]]], None],
        sleep: Callable[[float], Awaitable[None]],
        on_dissolved: Callable[[str], Awaitable[None]] | None = None,
        on_applicant_removed: Callable[[str, str, StateEvent], Awaitable[None]] | None = None,
        on_members: Callable[[str, Iterable[str]], Awaitable[None]] | None = None,
        joining: Callable[[str, str], int] | None = None,
        recovery: Recovery | None = None,
        knocks: Knocks | None = None,
        debounce_ms: int = 500,
    ) -> None:
        """``on_members(space_id, user_ids)``: everyone joined to a space, whenever a full
        pass read them, and nobody once the community is dissolved.

        ``joining(room_id, user_id)``: how many milliseconds a join of that room by that
        user of another server, which is under way, may still take; 0 when none is. They
        are not invited meanwhile (``crossings``)."""
        self._rooms = rooms
        self._store = store
        self.service = service_user_id
        self._clock_ms = clock_ms
        self._limits = limits
        self._later = later
        self._sleep = sleep
        self._on_dissolved = on_dissolved
        self._on_applicant_removed = on_applicant_removed
        self._on_members = on_members
        self._joining = joining or (lambda room_id, user_id: 0)
        self._merges = Merges(rooms, service_user_id=service_user_id, clock_ms=clock_ms)
        self._recovery = recovery
        self._knocks = knocks
        self.debounce_ms = debounce_ms
        self._communities: dict[str, _Community] = {}
        #: (attempts, not before) of actions that failed, by room and user, and of servers
        #: that did not answer an invitation, by name.
        self._backoff: dict[tuple[str, str] | str, tuple[int, int]] = {}
        #: Servers that answered the last invitation they got.
        self._answering: set[str] = set()
        #: When the joins were made here that ``made_join`` was not asked about yet, by room
        #: and user.
        self._joins: dict[tuple[str, str], int] = {}
        #: Other servers that were woken since this server started.
        self._awake: set[str] = set()
        #: Room IDs of channels -> space ID, for routing triggers.
        self.channel_spaces: dict[str, str] = {}
        self.spaces: set[str] = set()

    # -- index ----------------------------------------------------------------

    async def load(self) -> None:
        """At start-up: learn which rooms are ours."""
        for row in await self._store.spaces():
            if row.state != DISSOLVED:
                self.spaces.add(row.space_id)
        for channel in await self._store.all_channels():
            if channel.space_id in self.spaces and channel.room_id is not None:
                self.channel_spaces[channel.room_id] = channel.space_id

    def space_of(self, room_id: str) -> str | None:
        """The local community a room (space or channel) belongs to."""
        if room_id in self.spaces:
            return room_id
        return self.channel_spaces.get(room_id)

    # -- scheduling -----------------------------------------------------------

    def schedule(self, space_id: str, scope: Scope, *, delay_ms: int | None = None) -> None:
        state = self._communities.setdefault(space_id, _Community())
        state.dirty.merge(scope)
        if state.scheduled or state.running:
            return
        state.scheduled = True
        delay = self.debounce_ms if delay_ms is None else delay_ms
        now = self._clock_ms()

        async def mark() -> None:
            # Remembered across a restart: start-up passes take these first.
            await self._store.set_pending(space_id, now)

        async def run() -> None:
            await self.run(space_id)

        self._later(f"community_pending_{space_id}", 0, mark)
        self._later(f"community_{space_id}", delay, run)

    async def follow_merge(self, space_id: str, event: Any) -> None:
        """An event came that may follow older ones than the latest. Look at what a merge
        changed then, of which there is no event."""
        before, changed = await self._merges.changed_with(event)
        if changed is not None and not changed:
            return
        if event.room_id != space_id:
            state = self._communities.setdefault(space_id, _Community())
            state.merged_since(event.room_id, before)
        members = {user for event_type, user in changed or () if event_type == plan.MEMBER}
        if changed is None or len(members) > MANY:
            scope = Scope(everything=True)
        else:
            scope = Scope(settings=len(members) < len(changed), members=members)
        self.schedule(space_id, scope, delay_ms=0)

    def came_back(self, space_id: str, channels: Mapping[str, int]) -> None:
        """This server has again what it had lost of a community (``recovery``). Look at all of
        it. Its own events came back too, and nobody looked at what they changed in these
        channels since a place."""
        state = self._communities.setdefault(space_id, _Community())
        for room_id, place in channels.items():
            state.merged_since(room_id, place)
        self.schedule(space_id, Scope(everything=True))

    async def run(self, space_id: str, *, arrivals: bool = True) -> None:
        """Run passes until no trigger is left and everyone is let into the channels, or
        leave that to another run (``arrivals``); never two runs at once for one community."""
        state = self._communities.setdefault(space_id, _Community())
        state.scheduled = False
        if state.running:
            return
        state.running = True
        try:
            while not state.dirty.empty or (arrivals and state.arriving):
                scope, state.dirty = state.dirty, Scope()
                try:
                    if not scope.empty:
                        if not state.synced:
                            scope.everything = True
                        state.decide_anew(scope)
                        await self._pass(space_id, scope, state)
                    if arrivals:
                        await self._let_in(space_id, state)
                except Exception:
                    logger.exception("reconciler pass failed for a community; retrying later")
                    delay = min(RETRY_MIN_MS * 2**state.failures, RETRY_MAX_MS)
                    state.failures += 1
                    self._retry(space_id, scope, delay)
                    break
                state.failures = 0
        finally:
            state.running = False
        if not state.dirty.empty or (state.arriving and not arrivals):
            self.schedule(space_id, Scope())
        elif (
            state.retry.empty
            and not state.arriving
            # That mark stays until other servers have told all they can.
            and not (self._recovery is not None and self._recovery.unfinished(space_id))
        ):
            await self._store.set_pending(space_id, None)

    async def run_full(self, space_id: str, *, arrivals: bool = True) -> None:
        """A full pass now (start-up, the periodic pass, tests)."""
        state = self._communities.setdefault(space_id, _Community())
        state.dirty.merge(Scope(everything=True))
        await self.run(space_id, arrivals=arrivals)

    def made_join(self, room_id: str, user_id: str) -> bool:
        """Whether this join, which Synapse just reported, is one that the reconciler made.
        It says so once for each."""
        made_ms = self._joins.pop((room_id, user_id), None)
        return made_ms is not None and self._clock_ms() - made_ms < REPORTED_MS

    def _retry(self, space_id: str, scope: Scope, delay_ms: int) -> None:
        """Look at ``scope`` again in ``delay_ms``, also when called during a pass."""
        state = self._communities.setdefault(space_id, _Community())
        state.retry.merge(scope)
        due = self._clock_ms() + delay_ms
        if state.retry_due_ms is not None and state.retry_due_ms <= due:
            return  # an earlier retry takes this scope along

        state.retry_due_ms = due

        async def fire() -> None:
            state.retry_due_ms = None
            scope, state.retry = state.retry, Scope()
            self.schedule(space_id, scope, delay_ms=0)

        self._later(f"community_retry_{space_id}", delay_ms, fire)

    # -- one pass -------------------------------------------------------------

    async def _pass(self, space_id: str, scope: Scope, state: _Community) -> None:
        row = await self._store.space(space_id)
        if row is None or row.state == DISSOLVED:
            state.arrivals.clear()
            return
        since = await self._recovery.before_pass(space_id) if self._recovery else 0
        if since is None:  # the others are still being asked
            self._retry(space_id, Scope(everything=True), RETRY_MIN_MS)
            return
        #: What is new in the space may be from the time that this server knows nothing of.
        restored = since > 0 or (self._recovery is not None and self._recovery.behind(space_id))
        servers = {server_of(user) for user in scope.members}
        if scope.everything:
            servers |= await self._rooms.servers_in(space_id)
        await self._wake(servers)
        if row.state == ACTIVE and not await self._put_back(space_id, row, scope, state):
            return
        now = self._clock_ms()
        space_state = await self._rooms.state(space_id, _SPACE_FILTER)
        if row.state == CREATING and (ev.SETTINGS, "") not in space_state:
            if now - row.created_ts > 60_000:
                await self.give_up(space_id)
            return
        if ("m.room.create", "") not in space_state:
            return
        desired, changed = await self._accept(space_id, row, space_state, restored=restored)
        if desired is None:
            return
        if desired.dissolved is not None or row.state == DISSOLVING:
            state.arrivals.clear()
            await self._dissolve(space_id, row, desired, space_state)
            return
        if row.state == CREATING:
            await self._welcome_owner(space_id, desired)
            await self._store.update_space(space_id, now, state=ACTIVE)
        rows = await self._store.channels(space_id)
        await self._put_back_in_channels(space_id, self._listed(rows), state)
        new_rooms: list[plan.ChannelRoom] = []
        muted = frozenset(desired.active_mutes(now))  # some mutes can have ended since
        due = scope.settings or scope.everything or changed or muted != state.muted
        if due or self._needs_rooms(desired, rows):
            rows, new_rooms = await self._sync_channels(
                space_id, desired, rows, space_state, state, restored=restored
            )
            cause = _latest_desired(space_state)
            await self._apply_settings(space_id, desired, rows, space_state, cause)
            state.muted = muted
        listed = self._listed(rows)
        for room_id in state.arrivals.keys() - {room.room_id for room in listed}:
            del state.arrivals[room_id]
        state.only_these({room.key for room in listed})
        if scope.everything:
            await self._sync_members(space_id, desired, listed, None, state)
        else:
            if scope.members:
                await self._sync_members(space_id, desired, listed, scope.members, state)
            if new_rooms:
                await self._sync_members(space_id, desired, new_rooms, None, state, partial=True)
        state.synced = True
        await self._write_status(space_id, desired, listed, space_state, state)
        self._schedule_mute_expiry(space_id, desired, now)
        if since > 0 and self._recovery is not None:
            self._recovery.settled(space_id)

    async def give_up(self, space_id: str) -> None:
        """Forget a community whose space was never finished: the server stopped, or Synapse
        failed, while it was being created. Synapse stores the first two events of a new room
        one by one and all others, the settings among them, together. If it got as far as the
        first two, a room stays that has nothing in it, and nobody but the service account."""
        await self._store.forget_space(space_id)
        self.spaces.discard(space_id)

    async def _wake(self, servers: set[str]) -> None:
        """Before the first changes since this server started go out to other servers,
        let Synapse check whether those missed any events.

        Synapse does so before it sends a server the first event anyway, and that can
        lose events: a pass changes all channels at once, Synapse 1.167 queues the events
        of different rooms at the same time, and if a later one is queued first, the
        check finds that one alone, sends it, and takes the earlier ones for sent. The
        other server then never hears of them, and its user stays in those channels, for
        good if nobody else of that server is there (docs/verification/
        04-community-consistency.md, finding 11). Once the check is out of the way,
        events are queued and sent one after another.
        """
        asleep = servers - self._awake - {self._rooms.server_name, ""}
        if asleep:
            self._awake |= asleep
            for server_name in sorted(asleep):
                self._rooms.wake(server_name)
            await self._sleep(WAKE_S)

    # -- what a late event took back ------------------------------------------

    async def _put_back(
        self, space_id: str, row: SpaceRow, scope: Scope, state: _Community
    ) -> bool:
        """Have the space say again what is in effect. Whether the pass can go on: until then
        the space says what nobody decided."""
        if row.state_seen is None:  # just created, or from before this was kept
            state.seen = self._rooms.last_stored()
            await self._store.set_state_seen(space_id, state.seen)
            return True
        look = await self._merges.put_back(space_id, row.state_seen, space_id)
        if look is None:
            self._retry(space_id, Scope(everything=True), self._merges.wait_ms(space_id))
            return False
        if look.was_lost:
            scope.everything = True
        if look.again:
            actions = [
                _Action(space_id, user, decision.op, decision.cause, {})
                for user, decision in look.again.items()
                if decision.op is not None and decision.cause is not None
            ]
            await self._execute(space_id, actions)
            look = await self._merges.look(space_id, row.state_seen)
        state.seen = look.place
        if look.place > row.state_seen and not look.again:  # else what failed is tried again
            await self._store.set_state_seen(space_id, look.place)
        return True

    async def _put_back_in_channels(
        self, space_id: str, listed: list[plan.ChannelRoom], state: _Community
    ) -> None:
        """What admins decide in a channel itself is what is pinned there. All the rest
        follows from the space."""
        rooms = {room.room_id for room in listed}
        budget = f"{space_id}/channels"
        merged, state.merged = state.merged, {}
        try:
            for room_id, place in list(merged.items()):
                if room_id in rooms and await self._merges.put_back(room_id, place, budget) is None:
                    self._retry(space_id, Scope(settings=True), self._merges.wait_ms(budget))
                else:
                    del merged[room_id]
        finally:
            state.left_alone = set(merged)
            for room_id, place in merged.items():
                state.merged_since(room_id, place)

    # -- 1. desired state -----------------------------------------------------

    async def space_membership(self, space_id: str, user_id: str) -> str | None:
        found = await self._rooms.state(space_id, [(plan.MEMBER, user_id)])
        event = found.get((plan.MEMBER, user_id))
        return event.membership if event else None

    async def desired(self, space_id: str) -> Desired | None:
        """The accepted desired state, as stored."""
        row = await self._store.space(space_id)
        if row is None:
            return None
        return self._desired_from_rows(row, await self._store.accepted(space_id))[0]

    def _desired_from_rows(
        self, row: SpaceRow, accepted: Mapping[tuple[str, str], AcceptedRow]
    ) -> tuple[Desired | None, rules.Leftovers]:
        settings_row = accepted.get((ev.SETTINGS, ""))
        if settings_row is None:
            return None, {}
        desired = Desired(settings=ev.parse_settings(settings_row.content), encrypted=row.encrypted)
        left: rules.Leftovers = {}
        for (event_type, state_key), accepted_row in sorted(accepted.items()):
            if event_type == ev.SETTINGS:
                continue
            value = ev.PARSERS[event_type](accepted_row.content)
            desired, also_left = desired.apply(event_type, state_key, value)
            left.update(also_left)
        return desired, left

    async def _accept(
        self,
        space_id: str,
        row: SpaceRow,
        space_state: Mapping[tuple[str, str], StateEvent],
        *,
        restored: bool = False,
    ) -> tuple[Desired | None, bool]:
        """What is in effect now, and whether that changed.

        Only the last event of each kind is left to look at. What this server's users wrote was
        checked before it became an event, by all that the space said then. Some of that may be
        gone: an owner who dismisses an admin, mutes them and appoints somebody else has done
        nothing wrong. So it is not checked again, except whether a new owner is still there.

        ``restored``: this server got the space's history back since a backup, but not what it
        had accepted meanwhile. Users of other servers had the power for what they wrote then,
        or no server would have taken it, whoever is an admin now."""
        accepted = await self._store.accepted(space_id)
        candidates = [
            event
            for key, event in space_state.items()
            if key[0] in ev.DESIRED_TYPES
            and (key not in accepted or accepted[key].event_id != event.event_id)
        ]
        rejected = await self._store.rejected_ids(space_id, [e.event_id for e in candidates])
        candidates = [e for e in candidates if e.event_id not in rejected]
        candidates = await self._newer(candidates, accepted)
        # The rest goes by the settings, which say who the owner is. After a restore only the
        # last ones are there, and they can be later than what somebody wrote as the owner.
        # Whom a mute is for was an ordinary member then, but whether they are one now is for
        # the last roles to say, which can be later as well.
        candidates.sort(
            key=lambda e: (
                restored and e.type != ev.SETTINGS,
                e.type == ev.MUTE and self._rooms.is_mine(e.sender),
                e.depth,
                e.origin_server_ts,
                e.event_id,
            )
        )
        desired, left = self._desired_from_rows(row, accepted)
        if desired is None:
            # A space being created: its first settings come from the service account.
            first = space_state.get((ev.SETTINGS, ""))
            if first is None or first.sender != self.service:
                return None, False
            desired = Desired(settings=ev.parse_settings(first.content))
        limits = self._limits()
        now = self._clock_ms()
        changed = False

        async def membership(user_id: str) -> str | None:
            return await self.space_membership(space_id, user_id)

        async def accept(key: tuple[str, str], event_id: str, content: Any) -> None:
            await self._store.accept(space_id, *key, event_id, content, now)
            accepted[key] = AcceptedRow(*key, event_id, content)

        async def shrink(leftovers: rules.Leftovers) -> None:
            for key, content in leftovers.items():
                await accept(key, accepted[key].event_id, content)

        await shrink(left)  # a pass that stopped in between did not get to it
        for event in candidates:
            key = (event.type, event.state_key)
            try:
                value = await rules.check(
                    desired,
                    event.type,
                    event.state_key,
                    plain(event.content),
                    Writer(
                        event.sender,
                        is_trusted=event.sender == self.service
                        or (
                            self._rooms.is_mine(event.sender)
                            and (restored or event.type != ev.SETTINGS)
                        ),
                        had_power=restored,
                    ),
                    server_name=self._rooms.server_name,
                    service_user_id=self.service,
                    limits=limits,
                    membership=membership,
                    now_ms=now,
                )
            except Rejection as rejection:
                logger.info("rejected %s %s: %s", event.type, event.event_id, rejection.reason)
                await self._store.reject(
                    space_id, event.event_id, event.type, event.state_key, rejection.reason, now
                )
                changed = True
                continue
            desired, left = desired.apply(event.type, event.state_key, value)
            await accept(key, event.event_id, plain(event.content))
            changed = True
            if event.type == ev.SETTINGS:
                await self._store.update_space(
                    space_id, now, owner=value.owner, encrypted=desired.encrypted or None
                )
            await shrink(left)
        await self._show_accepted(space_id, space_state, accepted)
        return desired, changed

    async def _newer(
        self, candidates: list[StateEvent], accepted: Mapping[tuple[str, str], AcceptedRow]
    ) -> list[StateEvent]:
        """Without those that are older than what was accepted last. When one of them holds
        again, nobody decided that (``merges``), and it is written over."""

        def is_newer(event: StateEvent, last: StateEvent) -> bool:
            if event.stored > 0 and last.stored > 0:
                return event.stored > last.stored
            # Another server gave one of them with the state of the room: this one was away.
            return (event.depth, event.stored) > (last.depth, last.stored)

        rows = [accepted.get((e.type, e.state_key)) for e in candidates]
        known = await self._rooms.events([row.event_id for row in rows if row is not None])
        return [
            event
            for event, row in zip(candidates, rows, strict=True)
            if row is None or row.event_id not in known or is_newer(event, known[row.event_id])
        ]

    async def _show_accepted(
        self,
        space_id: str,
        space_state: Mapping[tuple[str, str], StateEvent],
        accepted: Mapping[tuple[str, str], AcceptedRow],
    ) -> None:
        """Make the space show what is in effect: write it over a rejected event, over one
        that a later event made void (``Desired.apply``), and where it is missing."""
        shown = {key: e.content for key, e in space_state.items() if key[0] in ev.DESIRED_TYPES}
        for key in sorted(shown.keys() | accepted.keys()):
            neutral = rules.neutral_content(key[0])
            content = accepted[key].content if key in accepted else neutral
            if content is not None and content != plain(shown.get(key, neutral)):
                await self._send_state(space_id, space_id, *key, content)

    # -- 2. channels ----------------------------------------------------------

    def _needs_rooms(self, desired: Desired, rows: list[ChannelRow]) -> bool:
        have = {r.key for r in rows if r.listed and r.room_id is not None}
        return any(spec.key not in have for spec in desired.channels.channels) or any(
            not r.listed and not r.over for r in rows
        )

    @staticmethod
    def _listed(rows: Iterable[ChannelRow]) -> list[plan.ChannelRoom]:
        return [
            plan.ChannelRoom(r.room_id, r.key, r.kind, r.created_ts, r.created_by)
            for r in rows
            if r.listed and r.room_id is not None
        ]

    async def _sync_channels(
        self,
        space_id: str,
        desired: Desired,
        rows: list[ChannelRow],
        space_state: Mapping[tuple[str, str], StateEvent],
        state: _Community,
        *,
        restored: bool = False,
    ) -> tuple[list[ChannelRow], list[plan.ChannelRoom]]:
        """Create the rooms of listed channels that have none; remove unlisted ones."""
        now = self._clock_ms()
        wanted = desired.channels.by_key()
        channels_event = space_state.get((ev.CHANNELS, ""))
        created_by = channels_event.event_id if channels_event else ""
        current = {r.key: r for r in rows if r.listed}
        for key, channel_row in current.items():
            if key not in wanted:
                await self._store.mark_channel(channel_row.channel_id, removed_ts=now)
        new_rooms = []
        awaited: dict[str, str] = {}
        for spec in desired.channels.channels:
            channel_row = current.get(spec.key)
            if channel_row is not None and channel_row.room_id is not None:
                if await self._created_ts(channel_row.room_id) is not None:
                    continue
                # Recorded while Synapse created the room, which then failed.
                await self._store.set_channel_room(channel_row.channel_id, None)
            room_id = None
            if restored or spec.key in state.awaited:
                room_id = self._stated_room(spec, space_state)
            if room_id is not None:
                is_back = await self._is_back(space_id, room_id)
                if is_back is None:
                    awaited[spec.key] = room_id
                    continue
                room_id = room_id if is_back else None
            state.synced = False  # until everybody is in there; this pass can still fail
            if channel_row is None:
                created_ts = await self._created_ts(room_id) if room_id is not None else None
                channel_row = ChannelRow(
                    channel_id=uuid.uuid4().hex,
                    space_id=space_id,
                    key=spec.key,
                    kind=spec.kind,
                    room_id=None,
                    created_by=created_by,
                    created_ts=now if created_ts is None else created_ts,
                )
                await self._store.add_channel(channel_row)
            if room_id is None:
                room_id = await self._create_channel(space_id, desired, spec)
            await self._store.set_channel_room(channel_row.channel_id, room_id)
            self.channel_spaces[room_id] = space_id
            new_rooms.append(
                plan.ChannelRoom(
                    room_id, spec.key, spec.kind, channel_row.created_ts, channel_row.created_by
                )
            )

        state.awaited = awaited

        async def end(channel_row: ChannelRow) -> None:
            await self._end_channel(space_id, channel_row, created_by)

        rows = await self._store.channels(space_id)
        unlisted = [r for r in rows if not r.listed and not r.over]
        await concurrently_execute(end, unlisted, ROOM_CONCURRENCY)
        return await self._store.channels(space_id), new_rooms

    async def _created_ts(self, room_id: str) -> int | None:
        """When a room was created, None if it does not exist here."""
        key = ("m.room.create", "")
        create = (await self._rooms.state(room_id, [key])).get(key)
        return create.origin_server_ts if create is not None else None

    async def _create_channel(self, space_id: str, desired: Desired, spec: ev.ChannelSpec) -> str:
        target = plan.channel_target(
            desired, space_id, spec, self._rooms.server_name, self._clock_ms()
        )
        initial_state = [
            {"type": t, "state_key": sk, "content": content}
            for (t, sk), content in target.items()
            if t != plan.PL
        ]
        marker = ev.ChannelMarker(space_id, spec.key, spec.kind)
        config = {
            "room_version": "12",
            "preset": "private_chat",
            "visibility": "private",
            "creation_content": {
                ev.ORIGIN_FIELD: ev.origin(encrypted=desired.encrypted, channel=marker)
            },
            "initial_state": [
                {"type": plan.PL, "state_key": "", "content": target[(plan.PL, "")]},
                *initial_state,
            ],
        }
        room_id = await self._rooms.create_room(self.service, config)
        logger.info("created a channel room of kind %s", spec.kind)
        return room_id

    @staticmethod
    def _stated_room(
        spec: ev.ChannelSpec, space_state: Mapping[tuple[str, str], StateEvent]
    ) -> str | None:
        """The room of a channel that this server created since a backup and does not know any
        more: the space says which one it is."""
        status = space_state.get((ev.STATUS, ""))
        channels = plain(status.content).get("channels") if status is not None else None
        room_id = channels.get(spec.key) if isinstance(channels, dict) else None
        return room_id if isinstance(room_id, str) else None

    async def _is_back(self, space_id: str, room_id: str) -> bool | None:
        """Whether this server has a channel again that it had lost. None if it may still get it
        back: until then the space goes on to name that room, or the others would delete it."""
        if await self._created_ts(room_id) is not None:
            return True
        key = (room_id, self.service)
        tried, until = self._backoff.get(key, (0, 0))
        if until <= self._clock_ms() and self._recovery is not None:
            is_back = await self._recovery.rejoin(space_id, room_id)
            if is_back is not None or tried == LOST_TRIES:
                self._backoff.pop(key, None)
                if is_back:
                    logger.info("got a channel back that was lost")
                else:
                    logger.warning("nobody has a channel that was lost; it is created anew")
                return bool(is_back)
        self._retry(space_id, Scope(settings=True), self._back_off(key))
        return None

    async def _end_channel(self, space_id: str, row: ChannelRow, cause: str) -> None:
        """From now on nobody can write in this channel, which the space lists no more;
        ``delete_ended`` deletes its room."""
        if row.room_id is None or await self._created_ts(row.room_id) is None:
            if row.room_id is not None:
                self.channel_spaces.pop(row.room_id, None)
            await self._store.mark_channel(row.channel_id, deleted_ts=self._clock_ms())
            return
        if await self._silence(space_id, row.room_id, cause):
            await self._store.mark_channel(row.channel_id, ended_ts=self._clock_ms())

    async def _silence(self, space_id: str, room_id: str, cause: str) -> bool:
        """Only the service account can do anything in the room any more; whether it worked."""
        current = await self._rooms.state(room_id, [(plan.PL, "")])
        silence = {(plan.PL, ""): plan.SILENCE}
        return await self._apply_target(space_id, room_id, silence, current, cause or None)

    async def _empty(self, space_id: str, cause: str) -> tuple[_Members, _Members]:
        """Take everyone out of a space for good. Returns who was in it and who still is,
        because the kick failed: the pass that ``_execute`` then schedules comes back."""
        rule = (await self._rooms.state(space_id, [(plan.JOIN_RULES, "")])).get(
            (plan.JOIN_RULES, "")
        )
        if rule is None or plain(rule.content) != CLOSED:
            await self._rooms.send_state(self.service, space_id, plan.JOIN_RULES, "", CLOSED)
        before = await self._present(space_id)
        await self._execute(
            space_id,
            [
                _Action(space_id, user, plan.Op.KICK, cause or event.event_id, _profile(event))
                for user, event in before.items()
            ],
        )
        return before, await self._present(space_id)

    async def _present(self, room_id: str) -> _Members:
        members = await self._rooms.state(room_id, [(plan.MEMBER, None)])
        return {
            user: event
            for user, event in _by_user(members).items()
            if user != self.service and event.membership in PRESENT
        }

    async def delete_ended(self, channels_ms: int, spaces_ms: int) -> int:
        """Delete the channels that ended ``channels_ms`` ago and the spaces of communities
        that did ``spaces_ms`` ago; returns how many rooms."""
        now = self._clock_ms()
        deleted = 0
        for room_id in await self._store.ended_rooms(now - channels_ms, now - spaces_ms):
            space_id = self.channel_spaces.get(room_id)
            if space_id in self.spaces:  # the community goes on without this channel
                await self._withdraw_invitations(space_id, room_id)
            try:
                await self._rooms.delete_room(room_id)
            except ActionFailed as e:  # the next run tries again
                logger.warning("could not delete a room that is over: %s", e)
                continue
            self.channel_spaces.pop(room_id, None)
            await self._store.room_deleted(room_id, now)
            deleted += 1
        if deleted:
            logger.info("deleted %d rooms that were over", deleted)
        return deleted

    async def _withdraw_invitations(self, space_id: str, room_id: str) -> None:
        """Those of this server's users go with the room; other servers would keep the
        invitations of theirs for good. One that cannot be withdrawn stays."""
        channels = (await self._rooms.state(space_id, [(ev.CHANNELS, "")])).get((ev.CHANNELS, ""))
        joined = await self._rooms.joined_users(room_id)
        for user, event in (await self._rooms.members(room_id, without=joined)).items():
            if event.membership == "invite" and not self._rooms.is_mine(user):
                cause = (channels or event).event_id
                await self._try(_Action(room_id, user, plan.Op.KICK, cause, _profile(event)))

    # -- 3. settings ----------------------------------------------------------

    async def _apply_settings(
        self,
        space_id: str,
        desired: Desired,
        rows: list[ChannelRow],
        space_state: Mapping[tuple[str, str], StateEvent],
        cause: StateEvent | None,
    ) -> None:
        now = self._clock_ms()
        server = self._rooms.server_name
        cause_id = cause.event_id if cause is not None else None
        listed = {r.key: r.room_id for r in rows if r.listed and r.room_id is not None}
        removed = [r.room_id for r in rows if not r.listed and r.room_id is not None]
        target = plan.space_target(desired, listed, removed, server)
        await self._apply_target(space_id, space_id, target, space_state, cause_id)
        specs = desired.channels.by_key()

        async def one(key: str) -> None:
            room_id = listed[key]
            current = await self._rooms.state(room_id, _CHANNEL_FILTER)
            target = plan.channel_target(desired, space_id, specs[key], server, now)
            await self._apply_target(space_id, room_id, target, current, cause_id)

        await concurrently_execute(one, sorted(k for k in listed if k in specs), ROOM_CONCURRENCY)

    async def _apply_target(
        self,
        space_id: str,
        room_id: str,
        target: Mapping[tuple[str, str], Mapping[str, Any]],
        current: Mapping[tuple[str, str], StateEvent],
        cause_id: str | None,
    ) -> bool:
        """Whether the room is as it should be now."""
        done = True
        for key, content in target.items():
            event = current.get(key)
            seen = plain(event.content) if event is not None else None
            if plan.differs(key, seen, content):
                if key[0] == plan.PL and cause_id is not None:
                    content = {**content, ev.CAUSE_FIELD: ev.cause(cause_id)}
                done = await self._send_state(space_id, room_id, *key, content) and done
        return done

    async def _send_state(
        self,
        space_id: str,
        room_id: str,
        event_type: str,
        state_key: str,
        content: Mapping[str, Any],
    ) -> bool:
        """Whether it worked."""
        done = True
        try:
            await self._rooms.send_state(self.service, room_id, event_type, state_key, content)
        except ActionFailed as e:
            logger.warning("could not send %s: %s", event_type, e)
            done = False
        return self._or_again(done, space_id, (room_id, event_type), Scope(settings=True))

    def _or_again(self, done: bool, space_id: str, key: tuple[str, str], scope: Scope) -> bool:
        """Whether something is ``done``. If not, look at ``scope`` again soon, and each time
        later: nothing else may happen in this community for a long time. ``key``: what it was."""
        if done:
            self._backoff.pop(key, None)
        else:
            self._retry(space_id, scope, self._back_off(key))
        return done

    # -- 4. membership --------------------------------------------------------

    async def _welcome_owner(self, space_id: str, desired: Desired) -> None:
        """A new community: the owner joins the space before its channels exist."""
        owner = desired.owner
        found = await self._rooms.state(space_id, [(plan.MEMBER, owner)])
        event = found.get((plan.MEMBER, owner))
        membership = event.membership if event else None
        if membership == "join":
            return
        if membership != "invite" and desired.settings.join_mode != "open":
            await self._rooms.set_membership(self.service, owner, space_id, "invite", {})
        await self._rooms.set_membership(owner, owner, space_id, "join", {})

    async def _sync_members(
        self,
        space_id: str,
        desired: Desired,
        channels: list[plan.ChannelRoom],
        users: set[str] | None,
        state: _Community,
        *,
        partial: bool = False,
    ) -> None:
        """Bring the given users (None: everyone) in the given channels in line.

        ``partial``: only some channels are looked at, so the waiting list keeps the
        other channels of each member.
        """
        if not channels:
            return
        #: Whether somebody is left alone until the space tells about them (``recovery``).
        unexplained, was_behind = False, self._recovery and self._recovery.behind(space_id)
        #: Room -> who is in the space and in that channel: nothing to do about them.
        settled: dict[str, frozenset[str]] = {}
        if users is None:
            joined = await self._rooms.joined_users(space_id)
            if not partial and self._on_members is not None:
                await self._on_members(space_id, joined)
            for room in channels:
                settled[room.room_id] = joined & await self._rooms.joined_users(room.room_id)
            everywhere = frozenset.intersection(*settled.values())
            in_space = await self._rooms.members(space_id, without=everywhere)
        else:
            wanted = [(plan.MEMBER, user) for user in sorted(users)]
            in_space = _by_user(await self._rooms.state(space_id, wanted))
        #: Nobody can ever read what was written in an encrypted channel before they came in, and
        #: these are the first to write in a new one: the others are to be there by then.
        last = {desired.owner, *desired.admins} if desired.encrypted else set()
        actions: list[_Action] = []
        waiting: dict[str, tuple[int, set[str]]] = {}
        #: The join with which they came into the space, of those for whom it matters.
        entered: dict[str, StateEvent] = {}

        async def decide(
            user: str,
            in_space: StateEvent | None,
            in_channel: StateEvent | None,
            room: plan.ChannelRoom,
        ) -> plan.Decision:
            def going_by(in_space: StateEvent | None) -> plan.Decision:
                return plan.channel_membership(
                    user,
                    _member(in_space),
                    _member(in_channel),
                    room,
                    encrypted=desired.encrypted,
                    local=self._rooms.is_mine(user),
                )

            decision = going_by(entered.get(user, in_space))
            if decision.by_entry and in_space is not None and user not in entered:
                entered[user] = await self._rooms.entered(in_space)
                decision = going_by(entered[user])
            return decision

        for room in channels:
            if users is None:
                there = settled[room.room_id]
                in_channel = await self._rooms.members(room.room_id, without=there)
                people = (set(in_space) | set(in_channel)) - there
            else:
                in_channel = _by_user(await self._rooms.state(room.room_id, wanted))
                people = users
            for user in sorted(people):
                if user == self.service:
                    continue
                space_event = in_space.get(user)
                channel_event = in_channel.get(user)
                if self._recovery is not None and self._recovery.unexplained(
                    space_id, space_event, channel_event
                ):
                    unexplained = True
                    continue
                decision = await decide(user, space_event, channel_event, room)
                if decision.pending:
                    since = entered[user].origin_server_ts
                    waiting.setdefault(user, (since, set()))[1].add(room.key)
                elif (op := decision.op) is not None and decision.cause is not None:
                    profile = _profile(channel_event if op is plan.Op.KICK else space_event)
                    actions.append(
                        _Action(room.room_id, user, op, decision.cause, profile, user in last)
                    )
        if (unexplained and not was_behind) or (
            (actions or waiting)
            and (
                state.merged.keys() - state.left_alone
                or (await self._merges.look(space_id, state.seen)).lost
            )
        ):  # Another server is asked first, or a late event came in between: this may go by
            # what nobody decided.
            state.dirty.merge(Scope(everything=users is None, members=set(users or ())))
            return
        looked_at = users if users is not None else {*state.pending, *waiting}
        self._update_pending(state, waiting, looked_at, {r.key for r in channels}, partial)
        await self._execute(space_id, actions)
        if self._knocks is not None and not partial:
            left = await self._knocks.settle(space_id, users, in_space)
            self._or_again(not left, space_id, (space_id, plan.REDACTION), Scope(members=left))

    def _update_pending(
        self,
        state: _Community,
        waiting: dict[str, tuple[int, set[str]]],
        looked_at: set[str],
        keys: set[str],
        partial: bool,
    ) -> None:
        for user in looked_at:
            before = state.pending.get(user)
            now_waiting = waiting.get(user)
            if partial and before is not None:
                kept = before[1] - keys
                if now_waiting is not None:
                    kept |= now_waiting[1]
                if kept:
                    state.pending[user] = (before[0], kept)
                else:
                    state.pending.pop(user, None)
            elif now_waiting is not None:
                state.pending[user] = now_waiting
            else:
                state.pending.pop(user, None)

    async def _execute(self, space_id: str, actions: list[_Action]) -> None:
        """Take people out, one room after another within a room, and note down who is to be
        let in (``_let_in``)."""
        if not actions:
            return
        await self._wake({server_of(action.user_id) for action in actions})
        arrivals = self._communities.setdefault(space_id, _Community()).arrivals
        by_room: dict[str, list[_Action]] = {}
        for action in actions:
            wait_ms = self._wait_ms(action)
            if wait_ms > 0:  # failed before: tried again once its delay is over
                self._retry(space_id, Scope(members={action.user_id}), wait_ms)
            elif action.op in ARRIVALS:
                arrivals.setdefault(action.room_id, {})[action.user_id] = action
            else:
                by_room.setdefault(action.room_id, []).append(action)
        for room_id, queue in arrivals.items():  # joins go first: they wait for no server
            in_order = sorted(queue.values(), key=lambda a: (a.last, a.op is not plan.Op.JOIN))
            arrivals[room_id] = {action.user_id: action for action in in_order}

        async def room_actions(room_id: str) -> None:
            for action in by_room[room_id]:
                await self._act(space_id, action)

        await concurrently_execute(room_actions, sorted(by_room), ROOM_CONCURRENCY)

    async def _let_in(self, space_id: str, state: _Community) -> None:
        """Let people into channels until there is something else to do.

        This can take long. A new channel of a community of thousands needs minutes to fill.
        An invitation waits for the server of the invited user, which may be slow, or be so
        on purpose: anybody can join an open community from a server of their own. What
        happens meanwhile, such as the removal of a member, waits for the few joins and
        invitations that have begun and for no others.

        Once someone joined a channel, the other users of this server who wait for it follow
        together, in one channel at a time: whatever comes meanwhile waits for that, too.

        A server that did not answer its last invitation, or never got one, gets one at a
        time. While it does not answer, it is left alone for longer each time.
        """
        begun = 0
        #: Whether several are being let in together somewhere.
        together = False
        #: Where someone is being let in, and the server of that user.
        under_way: dict[str, str] = {}
        #: Fires when that is done somewhere.
        done: defer.Deferred[None] = defer.Deferred()
        failure: Exception | None = None

        def go_on() -> bool:
            if failure is not None:
                return False
            # Where people come and go all the time, there is always something else to do:
            # a few get in all the same.
            return state.dirty.empty or (state.dirty.only_members and begun < ROOM_CONCURRENCY)

        async def let_in(_: int) -> None:
            nonlocal begun, together, done, failure
            while go_on():
                action = self._next_arrival(state, under_way)
                if action is None:
                    if not under_way:
                        return
                    await make_deferred_yieldable(done)
                    continue
                begun += 1
                under_way[action.room_id] = server_of(action.user_id)
                queue = state.arrivals.pop(action.room_id)
                if action.op is plan.Op.INVITE and action.room_id not in state.patience:
                    until = self._clock_ms() + PATIENCE_MS + PATIENCE_EACH_MS * len(queue)
                    state.patience[action.room_id] = until
                del queue[action.user_id]
                state.arrivals[action.room_id] = queue  # the other rooms are next
                try:
                    await self._act(space_id, action)
                    self._put_off(space_id, state, under_way[action.room_id])
                    if action.op is plan.Op.JOIN and not together and go_on():
                        together = True
                        tried = await self._join_together(space_id, state, action)
                        together = False
                        begun += tried
                except Exception as e:  # not Synapse's answer, but say the database is down
                    failure = e
                    state.retry.merge(Scope(members={action.user_id}))
                finally:
                    del under_way[action.room_id]
                    fired, done = done, defer.Deferred()
                    with PreserveLoggingContext():
                        fired.callback(None)

        now = self._clock_ms()
        self._joins = {key: at for key, at in self._joins.items() if now - at < REPORTED_MS}
        # Once everybody is in a channel, the patience with its invitations starts anew.
        state.patience = {r: until for r, until in state.patience.items() if state.arrivals.get(r)}
        await concurrently_execute(let_in, range(ROOM_CONCURRENCY), ROOM_CONCURRENCY)
        if failure is not None:
            raise failure  # now that nothing is under way any more; ``run`` tries again later

    def _next_arrival(self, state: _Community, under_way: Mapping[str, str]) -> _Action | None:
        """Whom to let in next: nobody whom the next pass looks at, nor where someone else is
        being let in, for whom Synapse has them wait; no server that may not answer
        while there is anybody else; and whoever comes last after all others of the channel,
        unless their invitations take too long."""
        unsure, now = None, self._clock_ms()
        for room_id, queue in state.arrivals.items():
            if room_id in under_way:
                continue
            waited_for = False
            in_order: Iterable[_Action] = queue.values()
            if now >= state.patience.get(room_id, now + 1):
                in_order = sorted(in_order, key=lambda action: not action.last)
            for action in in_order:
                if action.user_id in state.dirty.members:
                    continue
                if action.last and waited_for:
                    break
                server = server_of(action.user_id)
                if action.op is plan.Op.JOIN or server in self._answering:
                    return action
                waited_for = True
                if unsure is None and server not in under_way.values():
                    unsure = action
        return unsure

    async def _join_together(self, space_id: str, state: _Community, first: _Action) -> int:
        """After ``first``, let the other users of this server in who wait for the same channel,
        all at once: one by one takes Synapse over ten times as long. Answers for how many it
        tried.

        Whoever is not in there then is let in alone, which tells what is in the way (``_try``)."""
        room_id, queue = first.room_id, state.arrivals[first.room_id]
        joins = [
            action
            for action in queue.values()
            if action.op is plan.Op.JOIN
            and action.last == first.last
            and not action.alone
            and action.user_id not in state.dirty.members
        ][:TOGETHER]
        if len(joins) < 2:
            return 0
        now = self._clock_ms()
        for action in joins:
            del queue[action.user_id]
            self._joins[(room_id, action.user_id)] = now
        tried = True
        try:
            in_space = await self._rooms.joined_users(space_id)
            wanted = {a.user_id: _content(a) for a in joins if a.user_id in in_space}
            try:
                tried = await self._rooms.join_together(self.service, room_id, wanted)
            except ActionFailed as e:
                logger.warning("letting %d members in at once failed: %s", len(wanted), e)
            there = await self._rooms.joined_users(room_id)
        except Exception:
            state.retry.merge(Scope(members={action.user_id for action in joins}))
            raise
        left = [replace(a, alone=tried) for a in joins if a.user_id not in there]
        logger.info("let %d members into a channel at once", len(joins) - len(left))
        for action in joins:
            key = (room_id, action.user_id)
            (self._backoff if action.user_id in there else self._joins).pop(key, None)
        state.arrivals[room_id] = {**{action.user_id: action for action in left}, **queue}
        return len(joins)

    def _put_off(self, space_id: str, state: _Community, server: str) -> None:
        """Invite nobody else of a server that did not answer, until it is asked again."""
        if server not in self._backoff:
            return
        for queue in state.arrivals.values():
            for action in [a for a in queue.values() if server_of(a.user_id) == server]:
                wait_ms = self._wait_ms(action)
                if wait_ms > 0:
                    del queue[action.user_id]
                    self._retry(space_id, Scope(members={action.user_id}), wait_ms)

    async def _act(self, space_id: str, action: _Action) -> None:
        """Carry out an action. If that does not work now, look at the user again later."""
        wait_ms = self._wait_ms(action) or await self._try(action)
        if wait_ms is None and action.op is plan.Op.UNBAN:
            wait_ms = 0  # whoever is in the space again already is let in after that
        if wait_ms is not None:
            self._retry(space_id, Scope(members={action.user_id}), wait_ms)

    async def _try(self, action: _Action) -> int | None:
        """Carry out an action. None once there is nothing left to do about it, else in how
        many milliseconds to look at it again."""
        content = _content(action)
        key = (action.room_id, action.user_id)
        server = server_of(action.user_id)
        if action.op is plan.Op.JOIN:
            sender, membership = action.user_id, "join"
        else:
            sender, membership = self.service, str(action.op)
        for _ in range(RATE_LIMIT_RETRIES):
            if action.op is plan.Op.INVITE:
                joining_ms = self._joining(action.room_id, action.user_id)
                if joining_ms > 0:
                    return joining_ms
            elif action.op is plan.Op.JOIN:
                self._joins[key] = self._clock_ms()
            try:
                await self._rooms.set_membership(
                    sender, action.user_id, action.room_id, membership, content
                )
            except ActionFailed as e:
                self._joins.pop(key, None)
                # A wait below zero: the limit lets nothing through at all.
                if e.retry_after_ms is not None and e.retry_after_ms >= 0:
                    await self._sleep(max(e.retry_after_ms, 100) / 1000)
                    continue
                if action.op is plan.Op.INVITE and e.code == NO_ANSWER:
                    logger.info("a server did not answer an invitation; it is left alone")
                    self._answering.discard(server)
                    return self._back_off(server)
                if e.code != 403 or not await self._moot(action):
                    logger.warning("membership action %s failed: %s", membership, e)
                    return self._back_off(key)
            if action.op is plan.Op.INVITE:
                self._answering.add(server)
                self._backoff.pop(server, None)
            self._backoff.pop(key, None)
            return None
        logger.warning(
            "membership action %s still rate limited after %d tries", membership, RATE_LIMIT_RETRIES
        )
        return self._back_off(key)

    def _wait_ms(self, action: _Action) -> int:
        """How long an action still has to wait because it failed, or because the server it
        has to ask did not answer."""
        keys: list[tuple[str, str] | str] = [(action.room_id, action.user_id)]
        if action.op is plan.Op.INVITE:
            keys.append(server_of(action.user_id))
        now = self._clock_ms()
        return max(0, *(self._backoff.get(key, (0, 0))[1] - now for key in keys))

    def _back_off(self, key: tuple[str, str] | str) -> int:
        """Something failed: how long to leave it alone, longer each time."""
        attempts, until = self._backoff.get(key, (0, 0))
        now = self._clock_ms()
        if until > now:  # several invitations at once found that the server does not answer
            return until - now
        delay = min(RETRY_MIN_MS * 2**attempts, RETRY_MAX_MS)
        self._backoff[key] = (attempts + 1, now + delay)
        return delay

    async def _moot(self, action: _Action) -> bool:
        """Whether there is no need any more for what was refused: the user to kick left
        meanwhile (their server deleted its copy, say), the one to invite joined."""
        state = await self._rooms.state(action.room_id, [(plan.MEMBER, action.user_id)])
        event = state.get((plan.MEMBER, action.user_id))
        membership = event.membership if event else None
        if action.op is plan.Op.KICK:
            return membership not in PRESENT
        return action.op is plan.Op.INVITE and membership == "join"

    # -- 5. status ------------------------------------------------------------

    async def _write_status(
        self,
        space_id: str,
        desired: Desired,
        listed: list[plan.ChannelRoom],
        space_state: Mapping[tuple[str, str], StateEvent],
        state: _Community,
    ) -> None:
        processed = _latest_desired(space_state)
        if processed is None:
            return
        order = {spec.key: spec.order for spec in desired.channels.channels}
        pending = sorted(state.pending.items(), key=lambda item: (item[1][0], item[0]))
        rejected = await self._store.rejected(space_id, STATUS_REJECTED)
        status = ev.Status(
            processed_event_id=processed.event_id,
            channels={**state.awaited, **{room.key: room.room_id for room in listed}},
            rejected=tuple(
                ev.Rejected(r.event_id, r.event_type, r.reason, r.state_key) for r in rejected
            ),
            pending=tuple(
                ev.Pending(user, since, tuple(sorted(keys, key=lambda k: (order.get(k, 0), k))))
                for user, (since, keys) in pending[:STATUS_PENDING]
            ),
            pending_total=len(pending),
        )
        content = status.content()
        current = space_state.get((ev.STATUS, ""))
        if current is None or plain(current.content) != content:
            await self._send_state(space_id, space_id, ev.STATUS, "", content)

    def _schedule_mute_expiry(self, space_id: str, desired: Desired, now: int) -> None:
        """``now``: when the pass began. It can have taken minutes, and a mute can have ended
        meanwhile."""
        ends = desired.active_mutes(now).values()
        if ends:
            delay = max(min(ends) - self._clock_ms() + 1, 1)
            self._later(
                f"community_mutes_{space_id}",
                delay,
                lambda: self._expire_mutes(space_id),
            )

    async def _expire_mutes(self, space_id: str) -> None:
        self.schedule(space_id, Scope(settings=True), delay_ms=0)

    # -- dissolution ----------------------------------------------------------

    async def _dissolve(
        self,
        space_id: str,
        row: SpaceRow,
        desired: Desired,
        space_state: Mapping[tuple[str, str], StateEvent],
    ) -> None:
        """Tell the directory, stop everyone writing in the channels and take them out of
        the space. ``delete_ended`` deletes the rooms."""
        now = self._clock_ms()
        if row.state != DISSOLVING:
            await self._store.update_space(space_id, now, state=DISSOLVING)
            if self._on_dissolved is not None:
                await self._on_dissolved(space_id)
        marker = space_state.get((ev.DISSOLVED, ""))
        cause = marker.event_id if marker else ""

        async def end(channel: ChannelRow) -> None:
            room_id = channel.room_id
            if (
                room_id is not None
                and await self._created_ts(room_id) is not None
                and not await self._silence(space_id, room_id, cause)
            ):
                return
            await self._store.mark_channel(channel.channel_id, removed_ts=now, ended_ts=now)

        channels = [row for row in await self._store.channels(space_id) if not row.over]
        await concurrently_execute(end, channels, ROOM_CONCURRENCY)
        erased = True
        if self._knocks is not None:  # while the servers of the members still hear of it
            erased = not await self._knocks.clear(space_id)
            self._or_again(erased, space_id, (space_id, plan.REDACTION), Scope(settings=True))
        before, left = await self._empty(space_id, cause)
        applicants = [user for user, event in before.items() if event.membership == "knock"]
        if self._on_applicant_removed is not None and applicants:
            # Their servers may have nobody in the space to see the removal.
            state = await self._rooms.state(space_id, [(plan.MEMBER, user) for user in applicants])
            for user, removal in _by_user(state).items():
                if removal.membership == "leave" and removal.sender == self.service:
                    try:
                        await self._on_applicant_removed(space_id, user, removal)
                    except Exception:
                        logger.exception("telling a waiting applicant of the dissolution failed")
        silent = all(channel.over for channel in await self._store.channels(space_id))
        if left or not erased or not silent:
            return  # something failed; the pass that tries again comes back here
        await self._store.space_ended(space_id, self._clock_ms())
        self.spaces.discard(space_id)
        if self._on_members is not None:
            await self._on_members(space_id, ())
        logger.info("dissolved a community")


def _latest_desired(space_state: Mapping[tuple[str, str], StateEvent]) -> StateEvent | None:
    return max(
        (e for k, e in space_state.items() if k[0] in ev.DESIRED_TYPES),
        key=lambda e: (e.depth, e.origin_server_ts, e.event_id),
        default=None,
    )


def _member(event: StateEvent | None) -> plan.Member | None:
    if event is None or event.membership is None:
        return None
    return plan.Member(
        membership=event.membership,
        sender=event.sender,
        ts=event.origin_server_ts,
        event_id=event.event_id,
    )


def _by_user(members: Mapping[tuple[str, str], StateEvent]) -> dict[str, StateEvent]:
    return {user: event for (_, user), event in members.items()}


def _content(action: _Action) -> dict[str, Any]:
    """What a membership change says: who the member is, and why it was made."""
    return {
        "displayname": action.profile.get("displayname"),
        "avatar_url": action.profile.get("avatar_url"),
        ev.CAUSE_FIELD: ev.cause(action.cause),
    }


def _profile(event: StateEvent | None) -> dict[str, Any]:
    if event is None:
        return {}
    return {
        "displayname": event.content.get("displayname"),
        "avatar_url": event.content.get("avatar_url"),
    }
