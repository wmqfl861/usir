# SPDX-License-Identifier: AGPL-3.0-only
"""What was decided in a community stays in effect when a late event comes.

An event says which others it follows. One from a server that was cut off for a while
follows older ones than the latest, and every server then works out the state of the room
from both sides again (Matrix' state resolution). Where the two differ, what was changed is
checked against the levels and the join rule of now, not those of its time, and what does
not pass is lost: what an admin did who is not one any more, the settings of a former owner,
who came in while the community was open and now it is not.

What is in effect in a community is for its own server to say, so it brings that back:

- ``lost`` tells from the changes of a room's state what is missing, and since when: where
  an older event holds again, or nothing does, although nobody changed anything.
- ``Merges.put_back`` has the two sides merged once more, by an event that follows both the
  last ones from before the late event and the latest. Both sides have the same levels then,
  the same join rule, and know the same ones from before (``_by_the_same_rules``). So there
  is nothing to check a change against but those of its own time, and it passes again. All
  servers come to that result, and it takes a few events, however many members there are.
- ``Lost.again``: who is in although they were removed, is removed once more.

All that holds for room version 12, in which every room of a community is made. For another
one, look at its rules for merging first; ``test_synapse_merges`` tries them out.

The event that merges writes the levels as they are, with the late event as their
``org.usir.cause``. It has to be one that apps are shown, because Synapse tells them of a
change of the state only along with an event. The log names the late event too: who runs the
server can look up whose it was. A server that sends one after another does not keep this
one busy: putting back takes a tenth of the time at most, once a credit is used up
(``Merges.wait_ms``). It ends when its member is removed.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Iterable, Mapping
from dataclasses import dataclass, field, replace
from typing import Any

from usir_synapse.community import events as ev
from usir_synapse.community import plan
from usir_synapse.community.matrix import (
    BATCH,
    JOINT,
    Rooms,
    StateChange,
    StateEvent,
    join_ends,
    plain,
)

logger = logging.getLogger(__name__)

StateKey = tuple[str, str]
LEVELS: StateKey = (plan.PL, "")
JOIN_RULE: StateKey = (plan.JOIN_RULES, "")
#: What a change is checked against: when these are the same on both sides, it passes.
RULES = (LEVELS, JOIN_RULE)
#: How far in a membership lets someone. Who is banned is further out than who left.
RANK = {"ban": -1, "leave": 0, "knock": 1, "invite": 2, "join": 3}
#: Late events can keep coming while they are dealt with: tried this often in a row.
ROUNDS = 3
#: Putting back may take a tenth of the time: it is paid for with so many times as long as it
#: took. In a community of thousands every server needs seconds to work out who is in, in a
#: small one no time.
PRICE = 10
MIN_PRICE_MS = 1_000
#: So much can be owed: a server that comes back says several things in a row, a new name of
#: its user in every channel, and all of that is to be put right at once. Whoever owes more
#: waits, but not for longer than this.
CREDIT_MS = 120_000
MAX_WAIT_MS = 60_000


def _rank(member: StateEvent | None) -> int:
    if member is None or member.type != plan.MEMBER:
        return 0
    return RANK.get(member.membership or "", 0)


@dataclass(frozen=True)
class Lost:
    """Something in a room's state that is not in effect any more although nobody changed it."""

    #: The place of the event with which that began, in the order of all events here.
    at: int
    #: The event that ought to be in effect, and the one that is.
    ought: StateEvent | None
    holds: StateEvent | None

    @property
    def again(self) -> plan.Decision:
        """What is to be done about a member who is further in than they ought to be."""
        ought = _rank(self.ought)
        if ought >= _rank(self.holds):
            return plan.NOTHING
        op = plan.Op.BAN if ought < 0 else plan.Op.KICK
        return plan.Decision(op, (self.ought or self.holds).event_id)  # type: ignore[union-attr]


@dataclass(frozen=True)
class Look:
    """What a room lacks of its state, by all changes of it up to a place."""

    place: int
    lost: Mapping[StateKey, Lost] = field(default_factory=dict)
    #: Whether anything was missing before.
    was_lost: bool = False

    @property
    def again(self) -> dict[str, plan.Decision]:
        """What is to be done about members, by user."""
        return {
            user: lost.again for (_, user), lost in self.lost.items() if lost.again != plan.NOTHING
        }


def merged(change: StateChange, now: StateEvent | None) -> bool:
    """Whether a change is not the doing of an event stored just then: a merge brought it
    about. ``now``: the event that holds since."""
    if change.event_id is None:
        return True
    return now is not None and (now.refused or now.stored < change.stored)


def _stands(
    change: StateChange,
    ought: StateEvent | None,
    before: StateEvent | None,
    now: StateEvent | None,
) -> bool:
    """Whether what holds since a change is what ought to: it was decided, not brought back,
    and does not only build on what was. ``ought``: what ought to hold until then."""
    if change.event_id is None:
        return False
    if now is None:
        return True  # Synapse does not have it any more: nobody can tell
    if now.refused:
        return False  # by this server, when it came
    late = merged(change, now)
    if now.type == plan.MEMBER and _rank(ought) < 0:  # only who sees a ban can lift it
        return not late and _rank(before) < 0
    if late:
        # Newer than what ought to hold: this server learnt of it afterwards.
        return ought is None or now.depth > ought.depth
    if now.type != plan.MEMBER or now.sender != now.state_key or now.membership == "leave":
        return True
    # They came in by themselves: by what ought to be, or by what was brought back?
    if now.membership == "knock" and _rank(ought) >= RANK["invite"]:
        return False
    return _rank(before) <= _rank(ought)


def _as_good(ought: StateEvent | None, holds: StateEvent | None) -> bool:
    """Whether what holds comes to the same as what ought to."""
    if (ought or holds) is None:
        return True
    if (ought or holds).type == plan.MEMBER:  # type: ignore[union-attr]
        # Who is invited may come in. A name is their own business.
        wanted, there = _rank(ought), _rank(holds)
        return wanted == there or (wanted, there) == (RANK["invite"], RANK["join"])
    return _said(ought) == _said(holds)


def _said(event: StateEvent | None) -> dict[str, Any]:
    if event is None:
        return {}
    return {k: v for k, v in plain(event.content).items() if k != ev.CAUSE_FIELD}


def lost(changes: Iterable[StateChange], events: Mapping[str, StateEvent]) -> dict[StateKey, Lost]:
    """What merges took back in these changes of a room's state, one after another, and
    nothing brought back since. ``events``: those that the changes name."""
    ought: dict[StateKey, StateEvent | None] = {}
    missing: dict[StateKey, Lost] = {}
    for change in changes:
        key = (change.type, change.state_key)
        before = events.get(change.before) if change.before is not None else None
        now = events.get(change.event_id) if change.event_id is not None else None
        ought.setdefault(key, before)
        if _stands(change, ought[key], before, now):
            ought[key] = now
        if _as_good(ought[key], now):
            missing.pop(key, None)
        else:
            at = missing[key].at if key in missing else change.stored
            missing[key] = Lost(at, ought[key], now)
    return missing


class Merges:
    def __init__(self, rooms: Rooms, *, service_user_id: str, clock_ms: Callable[[], int]) -> None:
        self._rooms = rooms
        self._service = service_user_id
        self._clock_ms = clock_ms
        #: When all is paid for, by budget (``put_back``), and the rooms that wait for that.
        self._paid: dict[str, int] = {}
        self._waiting: set[str] = set()
        #: Up to where ``changed_with`` has read the changes of a room.
        self._read: dict[str, int] = {}

    async def look(self, room_id: str, place: int) -> Look:
        """What the room lacks now of all that was in effect at that place or decided since."""
        changes = await self._rooms.changes(room_id, place)
        if not changes:
            return Look(place)
        last = changes[-1].stored
        events = await self._events(change.event_id for change in changes)
        if not any(merged(c, events.get(c.event_id or "")) for c in changes):
            return Look(last)
        events |= await self._events(c.before for c in changes if c.before not in events)
        return Look(last, lost(changes, events))

    async def changed_with(self, event: Any) -> tuple[int, set[StateKey] | None]:
        """What a merge changed in a room when an event came that was just stored, of which
        Synapse tells the module nothing, and a place before that. None: the database does not
        tell now."""
        room_id = event.room_id
        place = int(event.internal_metadata.stream_ordering or 0)
        before = max(self._read.get(room_id, 0), place - BATCH)
        if not self._rooms.may_have_changed(room_id, before):
            return before, set()
        try:
            changes = await self._rooms.changes(room_id, before)
            events = await self._events(change.event_id for change in changes)
        except Exception as e:
            logger.warning("cannot tell what a merge changed: %s", type(e).__name__)
            return before, None
        if changes:
            self._read[room_id] = max(changes[-1].stored, self._read.get(room_id, 0))
        found = {(c.type, c.state_key) for c in changes if merged(c, events.get(c.event_id or ""))}
        return before, found

    async def _events(self, event_ids: Iterable[str | None]) -> dict[str, StateEvent]:
        return await self._rooms.events({event_id for event_id in event_ids if event_id})

    def wait_ms(self, budget: str) -> int:
        """How long until something may be put back again in the rooms that share the budget."""
        return max(0, self._paid.get(budget, 0) - CREDIT_MS - self._clock_ms())

    async def put_back(self, room_id: str, place: int, budget: str) -> Look | None:
        """Bring back what the room lacks of all that was in effect at that place or decided
        since. Returns what it lacks then, or nothing if that has to wait (``wait_ms``): once
        makes up for all late events until then."""
        if self.wait_ms(budget) > 0 and room_id in self._waiting:
            return None
        self._waiting.discard(room_id)
        found = await self.look(room_id, place)
        if not found.lost:
            return found
        if self.wait_ms(budget) > 0:
            self._waiting.add(room_id)
            return None
        started = self._clock_ms()
        since = min(lost.at for lost in found.lost.values())
        ends = await self._rooms.ends(room_id, since)
        first = late = await self._rooms.stray(room_id, since, ends)
        for _ in range(ROUNDS):
            joined = await self._merge(room_id, ends, late)
            ends, since = [joined.event_id], joined.stored + 1
            if await self._rooms.ends(room_id, self._rooms.last_stored() + 1) == ends:
                left = await self.look(room_id, place)
                break  # nothing came in between
            late = await self._rooms.stray(room_id, since, ends)
        else:
            left = None
        now = self._clock_ms()
        paid = max(self._paid.get(budget, 0), now) + max((now - started) * PRICE, MIN_PRICE_MS)
        self._paid[budget] = min(paid, now + CREDIT_MS + MAX_WAIT_MS)
        logger.warning(
            "event %s took back %d changes in a community; it took %d ms, and %s",
            first or "(unknown)",
            len(found.lost),
            now - started,
            "more such events came"
            if left is None
            else f"{len(left.lost)} are not in effect again",
        )
        return replace(left, was_lost=True) if left is not None else None

    async def _merge(self, room_id: str, ends: list[str], late: str | None) -> StateEvent:
        """Merge the state after these events, the last ones before the late event, with the one
        that the room has now."""
        end = await join_ends(self._rooms, self._service, room_id, ends)
        good = await self._by_the_same_rules(room_id, end)
        latest = (await self._write(room_id, JOINT, None, {}, None)).event_id
        levels = (await self._rooms.state(room_id, [LEVELS]))[LEVELS]
        cause = _with_cause(levels, late or latest)
        return await self._write(room_id, *LEVELS, cause, [good, latest])

    async def _by_the_same_rules(self, room_id: str, end: str) -> str:
        """Go on from that event until its side has the levels and the join rule of the other
        one, and knows every join rule by which somebody came in there; the other side is to
        follow this, and to know as much. What only one side knew, all changes would be
        checked against once the two meet, whatever holds by then."""
        this, other = [await self._rooms.state_ids(room_id, after) for after in (end, None)]
        apart = await self._rooms.allowed_by_one(room_id, this.values(), other.values())
        rules = await self._and_before({this.get(JOIN_RULE), other.get(JOIN_RULE)})
        me = (plan.MEMBER, self._service)
        now = await self._rooms.state(room_id, [*RULES, me])
        levels, member = now[LEVELS], now[me]
        # What levels there were before, the latest know. A join rule is known through those who
        # came in by it, so this account comes in by each of them once more.
        for rule in rules:
            if rule.event_id in apart:
                by = [levels.event_id, rule.event_id, member.event_id]
                again = _with_cause(member, rule.event_id)
                member = await self._write(room_id, *me, again, [end], by)
                end = member.event_id
        for key in RULES:
            if key in other and other[key] != this.get(key):
                by = [levels.event_id, member.event_id]
                again = _with_cause(now[key], now[key].event_id)
                written = await self._write(room_id, *key, again, [end], by)
                end = written.event_id
                levels = written if key == LEVELS else levels
        return end

    async def _and_before(self, event_ids: set[str | None]) -> list[StateEvent]:
        """These state events, those that they took the place of, and so on."""
        found: dict[str, StateEvent] = {}
        while event_ids:
            events = await self._events(event_ids)
            found |= events
            event_ids = {event.replaced for event in events.values()} - found.keys()
        return list(found.values())

    async def _write(
        self,
        room_id: str,
        event_type: str,
        state_key: str | None,
        content: Mapping[str, Any],
        ends: list[str] | None,
        allowed_by: list[str] | None = None,
    ) -> StateEvent:
        return await self._rooms.follow(
            self._service, room_id, event_type, state_key, content, ends, allowed_by
        )


def _with_cause(event: StateEvent, cause: str) -> dict[str, Any]:
    """The same once more. Synapse drops an event that says no more than the one before."""
    return {**plain(event.content), ev.CAUSE_FIELD: ev.cause(cause)}
