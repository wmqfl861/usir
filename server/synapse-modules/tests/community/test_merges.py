# SPDX-License-Identifier: AGPL-3.0-only
"""What was decided in a community stays in effect when an event comes late."""

from __future__ import annotations

import logging
from dataclasses import replace
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError
from wp2_fakes import SERVICE, FakeEvent, FakeRoom, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.community import events as ev
from usir_synapse.community import merges, plan, reconciler
from usir_synapse.community.matrix import (
    BATCH,
    JOINT,
    MAX_FOLLOWED,
    ActionFailed,
    ModuleRooms,
    StateChange,
    StateEvent,
)
from usir_synapse.community.merges import (
    CREDIT_MS,
    MAX_WAIT_MS,
    MIN_PRICE_MS,
    PRICE,
    ROUNDS,
    Look,
    Lost,
    Merges,
    lost,
    merged,
)

ADMIN = "@admin:hs1.usir.test"
OWNER = "@owner:hs1.usir.test"
FAR = "@far:hs2.usir.test"
TOPIC = "m.room.topic"
PINNED = "m.room.pinned_events"


# -- what is missing -----------------------------------------------------------


class History:
    """What the state of a room said about one thing, one event after another."""

    def __init__(self, event_type: str = TOPIC, state_key: str = "") -> None:
        self.key = (event_type, state_key)
        self.events: dict[str, StateEvent] = {}
        self.changes: list[StateChange] = []
        self._place = 0
        self._holds: StateEvent | None = None

    def comes(
        self,
        content: dict[str, Any],
        sender: str = ADMIN,
        *,
        depth: int | None = None,
        refused: bool = False,
    ) -> StateEvent:
        """An event comes that does not hold, for now."""
        self._place += 1
        event = StateEvent(
            f"${self._place}",
            *self.key,
            sender,
            content,
            origin_server_ts=0,
            depth=self._place if depth is None else depth,
            stored=self._place,
            refused=refused,
        )
        self.events[event.event_id] = event
        return event

    def decided(self, content: dict[str, Any], sender: str = ADMIN) -> StateEvent:
        event = self.comes(content, sender)
        self._now(event)
        return event

    def member(self, membership: str, sender: str = ADMIN, **content: str) -> StateEvent:
        return self.decided({"membership": membership, **content}, sender)

    def merge(self, event: StateEvent | None) -> None:
        """Something else comes, and with it this event holds, or nothing does."""
        self._place += 1
        self._now(event)

    def _now(self, event: StateEvent | None) -> None:
        ids = [e.event_id if e is not None else None for e in (event, self._holds)]
        self.changes.append(StateChange(self._place, *self.key, *ids))
        self._holds = event

    def lost(self, after: int = 0) -> Lost | None:
        found = lost([c for c in self.changes if c.stored > after], self.events)
        assert found.keys() <= {self.key}
        return found.get(self.key)


def test_what_an_older_event_took_the_place_of_is_missing() -> None:
    topic = History()
    old, new = topic.decided({"topic": "旧"}), topic.decided({"topic": "新"})
    assert topic.lost() is None
    topic.merge(old)
    assert topic.lost() == topic.lost(after=2) == Lost(at=3, ought=new, holds=old)
    topic.merge(new)
    assert topic.lost() is None


def test_what_nobody_took_away_is_missing_when_nothing_holds() -> None:
    topic = History()
    said = topic.decided({"topic": "新"})
    topic.merge(None)
    assert topic.lost(after=1) == Lost(at=2, ought=said, holds=None)
    # Nothing came before, or it came to nothing.
    empty = History()
    empty.decided({})
    empty.merge(None)
    assert empty.lost() is None


def test_it_is_missing_since_it_was_first() -> None:
    topic = History()
    old, new = topic.decided({"topic": "旧"}), topic.decided({"topic": "新"})
    topic.merge(old)
    topic.merge(None)
    assert topic.lost() == Lost(at=3, ought=new, holds=None)


def test_what_is_decided_afterwards_is_in_effect() -> None:
    topic = History()
    old, _ = topic.decided({"topic": "旧"}), topic.decided({"topic": "新"})
    topic.merge(old)
    newest = topic.decided({"topic": "更新"})
    assert topic.lost() is None
    topic.merge(old)
    assert topic.lost() == Lost(at=5, ought=newest, holds=old)


def test_a_decision_that_this_server_learns_of_later_is_in_effect() -> None:
    topic = History()
    topic.decided({"topic": "旧"})
    elsewhere = topic.comes({"topic": "别处定的"}, depth=9)  # while this server was away
    here = topic.decided({"topic": "这里定的"})
    topic.merge(elsewhere)
    assert topic.lost() is None
    topic.merge(here)  # further up in the history of the room: what there was before
    assert topic.lost() == Lost(at=5, ought=elsewhere, holds=here)
    # The first there is of its kind.
    first = History()
    first.merge(first.comes({"topic": "别处定的"}))
    assert first.lost() is None


def test_of_two_that_were_written_at_once_the_one_that_held_stays() -> None:
    topic = History()
    topic.decided({"topic": "旧"})
    one = topic.comes({"topic": "甲"}, depth=5)
    other = topic.comes({"topic": "乙"}, depth=5)
    topic.merge(other)
    assert topic.lost() is None
    topic.merge(one)
    assert topic.lost() == Lost(at=5, ought=other, holds=one)


def test_what_came_with_an_event_is_told_from_what_a_merge_brought_back() -> None:
    """Synapse may store several events at once, and says of all changes that the first one
    brought them."""
    event = History().comes({"topic": "新"}, depth=9)
    change = StateChange(event.stored, TOPIC, "", event.event_id, None)
    assert not merged(change, event)
    assert not merged(replace(change, stored=event.stored - 1), event)
    assert merged(replace(change, stored=event.stored + 1), event)
    assert merged(replace(change, stored=event.stored - 1), replace(event, refused=True))
    assert merged(replace(change, event_id=None), None)
    assert not merged(change, None)  # it is not there any more: nobody can tell


def test_what_this_server_refused_is_not_in_effect() -> None:
    topic = History()
    said = topic.decided({"topic": "旧"})
    refused = topic.comes({"topic": "新"}, depth=9, refused=True)
    topic.merge(refused)
    assert topic.lost() == Lost(at=3, ought=said, holds=refused)


def test_an_event_that_this_server_does_not_have_is_taken_as_it_is() -> None:
    topic = History()
    topic.decided({"topic": "旧"})
    topic.merge(StateEvent("$unknown", *topic.key, ADMIN, {}, 0, 0))
    assert topic.lost() is None


def test_the_same_once_more_is_as_good() -> None:
    levels = History(plan.PL)
    old = levels.decided({"users": {}, ev.CAUSE_FIELD: ev.cause("$a")})
    levels.decided({"users": {}, ev.CAUSE_FIELD: ev.cause("$b")})
    levels.merge(old)
    assert levels.lost() is None


@pytest.mark.parametrize(
    ("ought", "holds", "again"),
    [
        ("leave", "join", plan.Op.KICK),
        ("leave", "invite", plan.Op.KICK),
        ("leave", "knock", plan.Op.KICK),
        ("knock", "join", plan.Op.KICK),
        (None, "join", plan.Op.KICK),
        ("ban", "join", plan.Op.BAN),
        ("ban", "leave", plan.Op.BAN),
        ("ban", None, plan.Op.BAN),
        # Only a merge can bring them back in.
        ("join", None, None),
        ("join", "leave", None),
        ("invite", None, None),
        ("invite", "knock", None),
        ("knock", None, None),
        ("knock", "leave", None),
    ],
)
def test_who_is_further_in_than_they_ought_to_be_is_taken_out_again(
    ought: str | None, holds: str | None, again: plan.Op | None
) -> None:
    member = History(plan.MEMBER, FAR)
    before = member.member(holds) if holds is not None else None
    said = member.member(ought) if ought is not None else None
    found = Lost(3, said, before)
    cause = said if said is not None else before
    assert cause is not None
    decision = plan.NOTHING if again is None else plan.Decision(again, cause.event_id)
    assert found.again == decision
    assert Look(3, {member.key: found}).again == ({} if again is None else {FAR: decision})


def test_who_was_taken_out_stays_out() -> None:
    member = History(plan.MEMBER, FAR)
    joined = member.member("join", FAR)
    kicked = member.member("leave")
    member.merge(joined)
    assert member.lost() == Lost(3, kicked, joined)
    member.member("leave", FAR)  # they went by themselves
    assert member.lost() is None


def test_who_leaves_after_they_were_brought_back_has_left() -> None:
    member = History(plan.MEMBER, FAR)
    joined = member.member("join", FAR)
    member.member("leave", FAR)
    member.member("knock", FAR)
    member.merge(joined)
    member.member("leave", FAR)
    assert member.lost() is None


def test_who_was_invited_again_may_be_in_by_what_held_before() -> None:
    member = History(plan.MEMBER, FAR)
    joined = member.member("join", FAR)
    member.member("leave")
    member.member("invite")
    member.merge(joined)
    assert member.lost() is None


def test_a_name_is_no_matter_and_who_was_invited_may_come_in() -> None:
    member = History(plan.MEMBER, FAR)
    invited = member.member("invite")
    joined = member.member("join", FAR, displayname="远")
    member.member("join", FAR, displayname="小远")
    member.merge(joined)
    assert member.lost() is None
    member.merge(invited)
    assert member.lost() is not None
    member.member("join", FAR)  # by the invitation that they had all the same
    assert member.lost() is None


def test_who_comes_in_by_what_was_brought_back_is_not_in() -> None:
    member = History(plan.MEMBER, FAR)
    invited = member.member("invite")
    withdrawn = member.member("leave")
    member.merge(invited)
    joined = member.member("join", FAR)
    assert member.lost() == Lost(3, withdrawn, joined)
    member.member("invite")  # invited once more, after all
    member.member("join", FAR)
    assert member.lost() is None


def test_who_comes_in_by_themselves_is_in() -> None:
    member = History(plan.MEMBER, FAR)
    member.member("join", FAR)
    assert member.lost() is None
    member.member("leave", FAR)
    member.merge(None)
    member.member("join", FAR)
    assert member.lost() is None


def test_who_was_invited_does_not_have_to_ask() -> None:
    member = History(plan.MEMBER, FAR)
    invited = member.member("invite")
    member.merge(None)
    asked = member.member("knock", FAR)
    assert member.lost() == Lost(2, invited, asked)


def test_a_ban_stays_until_someone_lifts_it_who_sees_it() -> None:
    member = History(plan.MEMBER, FAR)
    joined = member.member("join", FAR)
    banned = member.member("ban")
    member.merge(joined)
    left = member.member("leave", FAR)
    assert member.lost() == Lost(3, banned, left)
    invited = member.member("invite")  # nobody told that admin
    assert member.lost() == Lost(3, banned, invited)
    member.member("ban")
    assert member.lost() is None
    member.member("leave")
    member.member("join", FAR)
    assert member.lost() is None


# -- bringing it back ----------------------------------------------------------


class Kept:
    """A room of the service account in which a topic was set, and another one after it."""

    def __init__(self) -> None:
        self.server = start_server()
        self.api = self.server.api
        self.room_id, _ = resolve(self.api.create_room(SERVICE, {"room_version": "12"}))
        self.room: FakeRoom = self.api.room(self.room_id)
        self.rooms = ModuleRooms(self.api)  # type: ignore[arg-type]
        self.merges = Merges(
            self.rooms, service_user_id=SERVICE, clock_ms=lambda: self.api.clock.now_ms
        )
        self.old = self.says(TOPIC, {"topic": "旧"})
        self.new = self.says(TOPIC, {"topic": "新"})
        #: The place up to which everything is known.
        self.place = self.rooms.last_stored()

    def says(self, event_type: str, content: dict[str, Any], state_key: str = "") -> FakeEvent:
        event = {"type": event_type, "room_id": self.room_id, "sender": SERVICE}
        return resolve(
            self.api.create_and_send_event_into_room(
                {**event, "content": content, "state_key": state_key}
            )
        )

    def late(self, **fields: Any) -> FakeEvent:
        """An event of a server that did not know of the second topic."""
        after = fields.pop("after", self.old.event_id)
        return self.api.late(FAR, self.room_id, {(TOPIC, ""): self.old}, after=after, **fields)

    @staticmethod
    def count_looks(monkeypatch: pytest.MonkeyPatch) -> list[str]:
        """The rooms whose changes are read from now on, one after another."""
        looked = []
        changes = ModuleRooms.changes

        async def counted(rooms: ModuleRooms, room_id: str, place: int) -> list[StateChange]:
            looked.append(room_id)
            return await changes(rooms, room_id, place)

        monkeypatch.setattr(ModuleRooms, "changes", counted)
        return looked

    def put_back(self) -> Look | None:
        return resolve(self.merges.put_back(self.room_id, self.place, "budget"))

    def written(self, after: FakeEvent) -> list[FakeEvent]:
        """What came after that event."""
        return self.room.timeline[self.room.timeline.index(after) + 1 :]


def test_nothing_is_written_where_nothing_is_missing() -> None:
    kept = Kept()
    assert kept.put_back() == Look(kept.place)
    message = kept.api.message(FAR, kept.room_id, beside=True)
    third = kept.says(TOPIC, {"topic": "第三个"})
    assert kept.put_back() == Look(third.internal_metadata.stream_ordering or 0)
    assert kept.written(message) == [third]


def test_an_event_that_follows_both_sides_brings_it_back(caplog: Any) -> None:
    kept = Kept()
    levels = kept.room.content(plan.PL)
    late = kept.late()
    assert kept.room.content(TOPIC) == {"topic": "旧"}
    with caplog.at_level(logging.WARNING):
        look = kept.put_back()
    assert look == Look(kept.rooms.last_stored(), was_lost=True)
    assert kept.room.state[(TOPIC, "")] is kept.new
    joint, last = kept.written(late)
    assert (joint.type, joint.state_key, joint.content) == (JOINT, None, {})
    assert joint.follows == [late.event_id, kept.new.event_id]
    # Apps are shown this one, and with it what changed.
    assert (last.type, last.state_key, last.sender) == (plan.PL, "", SERVICE)
    assert last.content == {**(levels or {}), ev.CAUSE_FIELD: ev.cause(late.event_id)}
    assert last.follows == [kept.new.event_id, joint.event_id]
    assert kept.room.ends() == [last]
    # The log says what it was, for whoever runs the server, and not whose it was.
    [line] = [record.getMessage() for record in caplog.records]
    assert late.event_id in line and "took back 1 changes" in line and "0 are not in" in line
    assert not any(name in line for name in (FAR, SERVICE, kept.room_id, "hs2"))


def test_the_rules_are_the_same_on_both_sides_before_they_meet() -> None:
    """Else what was changed is checked against those of now, and is lost once more."""
    kept = Kept()
    old = kept.says(plan.JOIN_RULES, {"join_rule": "public"})
    before = kept.says("m.room.avatar", {"url": "mxc://hs1.usir.test/a"})
    kept.place = kept.rooms.last_stored()
    kept.late()
    rule = kept.says(plan.JOIN_RULES, {"join_rule": "knock"})
    levels = kept.says(plan.PL, {"users": {ADMIN: 50}, ev.CAUSE_FIELD: ev.cause("$settings")})
    assert kept.put_back() == Look(kept.rooms.last_stored(), was_lost=True)
    known, known_too, same_levels, same_rule, joint, last = kept.written(levels)
    assert known.follows == [before.event_id] and known_too.follows == [known.event_id]
    assert {old.event_id, rule.event_id} <= {*known.allowed_by, *known_too.allowed_by}
    assert same_levels.follows == [known_too.event_id]
    assert same_levels.content == {**levels.content, ev.CAUSE_FIELD: ev.cause(levels.event_id)}
    # Who writes that may do so by the latest levels: these know all that there were.
    assert levels.event_id in same_levels.allowed_by
    assert same_rule.follows == [same_levels.event_id]
    assert same_rule.content == {"join_rule": "knock", ev.CAUSE_FIELD: ev.cause(rule.event_id)}
    assert same_levels.event_id in same_rule.allowed_by
    assert last.follows == [same_rule.event_id, joint.event_id]
    assert kept.room.state[(TOPIC, "")] is kept.new
    assert (kept.room.content(plan.PL) or {})["users"] == {ADMIN: 50}
    assert old.event_id not in kept.room.state_ids().values()


def test_a_join_rule_by_which_somebody_came_in_is_known_on_both_sides() -> None:
    """Even if it does not hold any more: one that only one side knew would hold for everybody
    while the two are put together."""
    kept = Kept()
    kept.says(plan.JOIN_RULES, {"join_rule": "public"})
    came = kept.api.remote(FAR, FAR, kept.room_id, "join")
    asks = kept.says(plan.JOIN_RULES, {"join_rule": "knock"})
    waits = "@waits:hs2.usir.test"
    asked = kept.api.remote(waits, waits, kept.room_id, "knock")
    now = kept.says(plan.JOIN_RULES, {"join_rule": "invite"})
    kept.place = kept.rooms.last_stored()
    back = {(TOPIC, ""): kept.old, (plan.MEMBER, waits): None}
    late = kept.api.late(FAR, kept.room_id, back, after=came.event_id)
    assert kept.put_back() == Look(kept.rooms.last_stored(), was_lost=True)
    again, joint, last = kept.written(late)
    member = (plan.MEMBER, SERVICE)
    assert (again.type, again.state_key, again.sender) == (*member, SERVICE)
    assert again.content == {"membership": "join", ev.CAUSE_FIELD: ev.cause(asks.event_id)}
    assert again.follows == [now.event_id]
    levels = kept.room.state_ids(now)[(plan.PL, "")]
    assert again.allowed_by == [levels, asks.event_id, kept.room.state_ids(now)[member]]
    assert last.follows == [again.event_id, joint.event_id]
    assert kept.room.state[(plan.MEMBER, waits)] is asked and kept.room.state[member] is again
    assert kept.room.content(plan.JOIN_RULES) == {"join_rule": "invite"}
    # Once is enough.
    kept.api.advance(MIN_PRICE_MS)
    late = kept.api.late(FAR, kept.room_id, back, after=came.event_id)
    kept.put_back()
    assert [event.type for event in kept.written(late)] == [JOINT, plan.PL]


def test_the_events_that_nothing_followed_yet_come_together_first() -> None:
    kept = Kept()
    beside = kept.api.message(FAR, kept.room_id, beside=True)
    late = kept.late()
    kept.put_back()
    ends, joint, last = kept.written(late)
    assert (ends.type, ends.state_key) == (JOINT, None)
    assert ends.follows == [beside.event_id, kept.new.event_id]
    assert last.follows == [ends.event_id, joint.event_id]
    assert kept.room.state[(TOPIC, "")] is kept.new


def test_an_event_follows_no_more_than_ten_others() -> None:
    kept = Kept()
    for _ in range(12):
        kept.api.message(FAR, kept.room_id, beside=True)
    late = kept.late()
    kept.put_back()
    first, second, joint, last = kept.written(late)
    assert len(first.follows) == MAX_FOLLOWED and kept.new.event_id not in first.follows
    assert second.follows[0] == first.event_id and second.follows[-1] == kept.new.event_id
    assert last.follows == [second.event_id, joint.event_id]
    assert kept.room.state[(TOPIC, "")] is kept.new


def test_the_end_from_before_is_found_behind_everything_that_was_refused() -> None:
    kept = Kept()
    for _ in range(BATCH + 5):
        kept.api.refused_message(FAR, kept.room_id, ts=kept.api.clock.now_ms)
    late = kept.late()
    kept.put_back()
    assert kept.written(late)[-1].follows[0] == kept.new.event_id
    assert kept.room.state[(TOPIC, "")] is kept.new


def test_the_log_names_what_the_late_event_followed_if_that_was_refused(caplog: Any) -> None:
    """Their server went on from there: that is the one to ask about."""
    kept = Kept()
    refused = kept.api.refused_message(FAR, kept.room_id, ts=kept.api.clock.now_ms)
    late = kept.late(after=refused.event_id)
    with caplog.at_level(logging.WARNING):
        kept.put_back()
    assert f"event {refused.event_id} took back" in caplog.text
    assert late.event_id not in caplog.text


def test_the_log_names_no_event_that_came_along_with_the_late_one(caplog: Any) -> None:
    """Synapse stored them at once: the change is told of the first of them."""
    kept = Kept()
    for _ in range(3):
        kept.api.message(FAR, kept.room_id)
    late = kept.late()
    kept.room.changes[-1].stream_id -= 3
    with caplog.at_level(logging.WARNING):
        kept.put_back()
    assert f"event {late.event_id} took back" in caplog.text
    assert kept.room.state[(TOPIC, "")] is kept.new


def test_what_a_merge_changed_is_told_once(monkeypatch: pytest.MonkeyPatch) -> None:
    kept = Kept()
    before = kept.rooms.last_stored()
    late = kept.late()
    last = SimpleNamespace(
        room_id=kept.room_id,
        internal_metadata=SimpleNamespace(stream_ordering=before + BATCH),
    )  # of those that Synapse stored at once, and told of together
    place, changed = resolve(kept.merges.changed_with(last))
    assert place <= before and changed == {(TOPIC, "")}
    assert resolve(kept.merges.changed_with(late)) == (before + 1, set())
    kept.says(TOPIC, {"topic": "第三个"})
    message = kept.api.message(FAR, kept.room_id)
    assert resolve(kept.merges.changed_with(message))[1] == set()


def test_what_comes_late_in_between_is_dealt_with_as_well() -> None:
    kept = Kept()
    first = kept.late()
    creation = kept.api._hs.get_event_creation_handler()
    creation.meanwhile = [lambda: None, kept.late]
    look = kept.put_back()
    assert look is not None and not look.lost
    joint, second, last, joint_again, last_again = kept.written(first)
    assert second.sender == FAR
    assert last.follows == [kept.new.event_id, joint.event_id]
    assert joint_again.follows == [last.event_id, second.event_id]
    assert last_again.follows == [last.event_id, joint_again.event_id]
    assert kept.room.ends() == [last_again]
    assert kept.room.state[(TOPIC, "")] is kept.new


def test_events_that_keep_coming_late_do_not_keep_the_server_busy(
    caplog: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    kept = Kept()
    first = kept.late()
    kept.api._hs.get_event_creation_handler().meanwhile = [kept.late] * (2 * ROUNDS)
    with caplog.at_level(logging.WARNING):
        assert kept.put_back() is None
    assert "more such events came" in caplog.text
    assert len(kept.written(first)) == 4 * ROUNDS
    for _ in range(CREDIT_MS // MIN_PRICE_MS - 1):
        assert kept.merges.wait_ms("budget") == 0
        kept.late()
        assert kept.put_back() is not None
    kept.api.advance(MIN_PRICE_MS // 2)
    kept.late()
    assert kept.put_back() is not None
    assert kept.merges.wait_ms("budget") == MIN_PRICE_MS // 2
    # One time makes up for all that come until then, and nobody looks meanwhile.
    last = kept.late()
    assert kept.put_back() is None
    looked = kept.count_looks(monkeypatch)
    for _ in range(20):
        last = kept.late()
        assert kept.put_back() is None and kept.written(last) == []
    assert looked == []
    kept.api.advance(MIN_PRICE_MS // 2)
    look = kept.put_back()
    assert look is not None and look.was_lost and not look.lost
    assert [event.type for event in kept.written(last)] == [JOINT, plan.PL]
    assert kept.room.state[(TOPIC, "")] is kept.new


def test_a_quiet_time_leaves_no_more_credit_than_there_was() -> None:
    kept = Kept()
    kept.late()
    kept.put_back()
    kept.api.advance(10 * CREDIT_MS)
    for wait_ms in [0] * (CREDIT_MS // MIN_PRICE_MS) + [MIN_PRICE_MS]:
        assert kept.merges.wait_ms("budget") == 0
        kept.late()
        assert kept.put_back() is not None
        assert kept.merges.wait_ms("budget") == wait_ms


@pytest.mark.parametrize(
    ("took_ms", "wait_ms"),
    [
        (0, 0),
        (CREDIT_MS // PRICE, 0),
        (CREDIT_MS // PRICE + 1_000, 1_000 * PRICE),
        ((CREDIT_MS + MAX_WAIT_MS) // PRICE + 1_000, MAX_WAIT_MS),
    ],
)
def test_the_room_is_left_alone_for_a_time_after(took_ms: int, wait_ms: int) -> None:
    kept = Kept()
    kept.late()
    kept.api._hs.get_event_creation_handler().meanwhile = [lambda: kept.api.advance(took_ms)]
    assert kept.put_back() is not None
    assert kept.merges.wait_ms("budget") == wait_ms
    # Where nothing is missing there is nothing to wait for.
    look = kept.put_back()
    assert look is not None and look.was_lost is False
    last = kept.late()
    if wait_ms:
        assert kept.put_back() is None and kept.written(last) == []
        kept.api.advance(wait_ms - 1)
        assert kept.put_back() is None and kept.written(last) == []
        kept.api.advance(1)
    assert kept.put_back() is not None and len(kept.written(last)) == 2
    assert kept.put_back() is not None and len(kept.written(last)) == 2
    # Others have a time of their own.
    assert kept.merges.wait_ms("another") == 0


def test_what_cannot_be_brought_back_is_told() -> None:
    kept = Kept()
    kept.late(beyond_repair=[(TOPIC, "")])
    look = kept.put_back()
    assert look is not None and look.was_lost
    [missing] = look.lost.values()
    assert missing.ought is not None and missing.ought.event_id == kept.new.event_id
    assert look.again == {}  # that is about members only


def test_a_write_that_fails_is_reported() -> None:
    kept = Kept()
    kept.late()

    def fail() -> None:
        raise RuntimeError("no database")

    kept.api._hs.get_event_creation_handler().meanwhile = [fail]
    with pytest.raises(ActionFailed):
        kept.put_back()
    assert kept.put_back() is not None
    assert kept.room.state[(TOPIC, "")] is kept.new


# -- in a community ------------------------------------------------------------


class HandedOn:
    """A community in which much was decided by people who have no say in it any more: its
    first owner handed it on, and the new one dismissed the only admin."""

    def __init__(self, join_mode: str = "open") -> None:
        self.server = start_server()
        self.api = self.server.api
        self.space_id = self.server.create_community("owner")
        self.server.settle()
        self.comes(FAR)
        #: The last event that the server of that member learns of, for now.
        self.known = self.space.timeline[-1].event_id
        for name in ("bob", "paul", "gone", "quiet", "expelled", "stays"):
            self.api.login(name)
            self.comes(here(name))
        early = dict(self.space.state)
        self.writes(OWNER, ev.ROLES, {"v": 1, "admins": [BOB]})
        self.acts(BOB, here("expelled"), "ban")
        self.acts(BOB, here("gone"), "kick")
        until = self.api.clock.now_ms + 30 * ev.DAY_MS
        self.writes(BOB, ev.MUTE, {"v": 1, "until_ts": until}, ev.mute_state_key(here("quiet")))
        self.writes(OWNER, ev.SETTINGS, {**self.settings, "owner": PAUL})
        self.writes(PAUL, ev.ROLES, {"v": 1, "admins": []})
        if join_mode != "open":
            changes = {"join_mode": join_mode, "encrypted": True}
            self.writes(PAUL, ev.SETTINGS, {**self.settings, **changes})
        assert self.settings["owner"] == PAUL and self.settings["join_mode"] == join_mode
        self.decided = dict(self.space.state)
        self.levels = self.space.content(plan.PL)
        self.in_channels = {room.room_id: members(room) for room in self.channels}
        #: What a late event takes back: what they did, and, where not everybody can come in
        #: any more, whoever did while that was so.
        self.back = {
            key: early.get(key)
            for key, event in self.decided.items()
            if event.sender in (OWNER, BOB) and event.sender != key[1]
        }
        if join_mode != "open":
            came = {e.sender for e in early.values() if e.sender == e.state_key}
            self.back |= {(plan.MEMBER, user): None for user in came - {OWNER, SERVICE}}

    @property
    def space(self) -> FakeRoom:
        return self.api.room(self.space_id)

    @property
    def settings(self) -> dict[str, Any]:
        return self.space.content(ev.SETTINGS) or {}

    @property
    def channels(self) -> list[FakeRoom]:
        status = self.space.content(ev.STATUS) or {}
        return [self.api.room(room_id) for room_id in status["channels"].values()]

    def comes(self, user: str) -> None:
        if user == FAR:
            for room_id in (self.space_id, *(room.room_id for room in self.channels)):
                self.api.remote(user, user, room_id, "join")
                self.server.settle()
        else:
            self.acts(user, user, "join")

    def acts(self, sender: str, user: str, action: str) -> None:
        resolve(self.api.update_room_membership(sender, user, self.space_id, action))
        self.server.settle()

    def writes(self, sender: str, event_type: str, content: Any, state_key: str = "") -> None:
        event = {"type": event_type, "room_id": self.space_id, "sender": sender}
        event |= {"state_key": state_key, "content": content}
        resolve(self.api.create_and_send_event_into_room(event))
        self.server.settle()

    def late(self, **fields: Any) -> FakeEvent:
        """That server sends an event which follows the last one that it knows of."""
        self.api.membership_calls.clear()
        self.api.state_calls.clear()
        event = self.api.late(FAR, self.space_id, self.back, after=self.known, **fields)
        assert self.space.state != self.decided
        return event

    def stands(self) -> bool:
        """Whether everything is as it was decided, in the space and in the channels."""
        state = {key: event for key, event in self.space.state.items() if key != (plan.PL, "")}
        levels = {**(self.space.content(plan.PL) or {}), ev.CAUSE_FIELD: None}
        return (
            state == {key: event for key, event in self.decided.items() if key != (plan.PL, "")}
            and levels == {**(self.levels or {}), ev.CAUSE_FIELD: None}
            and self.in_channels == {room.room_id: members(room) for room in self.channels}
        )


BOB, PAUL = "@bob:hs1.usir.test", "@paul:hs1.usir.test"


def here(name: str) -> str:
    return f"@{name}:hs1.usir.test"


def members(room: FakeRoom) -> dict[str, FakeEvent]:
    return {user: event for (kind, user), event in room.state.items() if kind == plan.MEMBER}


@pytest.mark.parametrize("join_mode", ["open", "approval", "invite"])
def test_a_late_event_changes_nothing_that_was_decided(join_mode: str) -> None:
    community = HandedOn(join_mode)
    late = community.late()
    community.server.settle()
    assert community.stands()
    # Nobody was taken out of a channel or let in, and nothing was written anywhere, except
    # for the two events that join both sides.
    assert community.api.membership_calls == [] and community.api.state_calls == []
    timeline = community.space.timeline
    assert len(timeline) - timeline.index(late) == 3
    # It is over with that.
    resolve(community.server.community.full_passes())
    assert len(timeline) - timeline.index(late) == 3 and community.stands()


def test_nothing_is_written_when_a_late_event_takes_nothing_back() -> None:
    community = HandedOn()
    community.back = {}
    community.decided = {}
    late = community.late()
    community.server.settle()
    resolve(community.server.community.full_passes())
    assert community.space.timeline[-1] is late
    assert community.api.membership_calls == [] and community.api.state_calls == []


@pytest.mark.parametrize("came_with_the_state", [False, True])
def test_what_the_merge_does_not_bring_back_is_done_again(came_with_the_state: bool) -> None:
    community = HandedOn()
    old = community.back[ev.SETTINGS, ""]
    if came_with_the_state and old is not None:  # as another server gave it, and not in order
        old.internal_metadata.stream_ordering = -1
    late = community.late(beyond_repair=community.back)
    community.server.settle()
    space = community.space
    for user, membership in (("expelled", "ban"), ("gone", "leave")):
        event = space.state[(plan.MEMBER, here(user))]
        before = community.decided[(plan.MEMBER, here(user))]
        assert (event.sender, event.membership) == (SERVICE, membership)
        assert event.content[ev.CAUSE_FIELD] == ev.cause(before.event_id)
    # What is in effect did not depend on what the space said meanwhile.
    for key in ((ev.SETTINGS, ""), (ev.MUTE, ev.mute_state_key(here("quiet")))):
        assert space.state[key].sender == SERVICE
        assert space.state[key].content == community.decided[key].content
    row = resolve(community.server.community.store.space(community.space_id))
    assert row is not None and row.owner == PAUL
    assert (space.content(plan.PL) or {})["users"] == {PAUL: 90}
    assert community.in_channels == {room.room_id: members(room) for room in community.channels}
    # Once is enough.
    count = len(space.timeline)
    resolve(community.server.community.full_passes())
    community.server.settle()
    assert len(space.timeline) == count > space.timeline.index(late)


def test_what_cannot_be_brought_back_is_let_go() -> None:
    """Who is out then has to come in again by themselves, everywhere."""
    community = HandedOn("approval")
    stays = here("stays")
    pinned = {(PINNED, ""): None}
    channel = community.channels[0]
    event = {"type": PINNED, "room_id": channel.room_id, "sender": PAUL, "state_key": ""}
    event["content"] = {"pinned": ["$a"]}
    resolve(community.api.create_and_send_event_into_room(event))
    known = channel.timeline[1].event_id
    community.api.late(FAR, channel.room_id, pinned, after=known, beyond_repair=pinned)
    community.late(beyond_repair=[(plan.MEMBER, stays)])
    community.server.settle()
    rooms = [community.space, *community.channels]
    assert [room.membership(stays) for room in rooms] == [None, "leave", "leave", "leave"]
    count = [len(room.timeline) for room in rooms]
    community.api.advance(MAX_WAIT_MS)
    resolve(community.server.community.full_passes())
    community.server.settle()
    assert [len(room.timeline) for room in rooms] == count


def deaf(community: HandedOn, monkeypatch: pytest.MonkeyPatch) -> None:
    """Nothing tells the reconciler of what a merge changed."""

    async def nothing(space_id: str, event: Any) -> None:
        pass

    monkeypatch.setattr(community.server.community.reconciler, "follow_merge", nothing)


def test_what_a_pass_does_not_get_to_is_done_after_it(monkeypatch: pytest.MonkeyPatch) -> None:
    """A late event comes while someone is about to be taken out of the channels."""
    community = HandedOn()
    deaf(community, monkeypatch)
    stays = here("stays")
    rooms = community.server.community.rooms
    state = rooms.state
    came = []

    async def and_meanwhile(room_id: str, state_filter: Any) -> Any:
        wanted = list(state_filter)
        if wanted == [(plan.MEMBER, stays)] and room_id != community.space_id and not came:
            came.append(community.late())
        return await state(room_id, wanted)

    monkeypatch.setattr(rooms, "state", and_meanwhile)
    community.acts(PAUL, stays, "kick")
    assert came and [room.membership(stays) for room in community.channels] == ["leave"] * 3
    assert community.space.membership(here("expelled")) == "ban"


@pytest.fixture
def no_credit(monkeypatch: pytest.MonkeyPatch) -> None:
    """After one late event the next has to wait."""
    monkeypatch.setattr(merges, "CREDIT_MS", 0)


@pytest.mark.usefixtures("no_credit")
def test_what_waited_is_done_also_when_nothing_is_missing_any_more() -> None:
    community = HandedOn()
    community.late()
    community.server.settle()
    late = community.late()
    stays = here("stays")
    resolve(community.api.update_room_membership(PAUL, stays, community.space_id, "kick"))
    community.api.advance(500)  # the pass for that had to wait
    assert community.channels[0].membership(stays) == "join"
    [(_, taken)] = community.space.taken
    community.space.taken = []
    for key, event in taken.items():  # another server put it back first
        community.space.change(late.internal_metadata.stream_ordering or 0, key, event)
    community.server.settle()
    assert [room.membership(stays) for room in community.channels] == ["leave"] * 3
    assert [event.sender for event in community.space.timeline[-2:]] == [FAR, PAUL]


def test_whoever_is_out_for_good_is_out_of_the_channels_whatever_told_of_it(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    community = HandedOn("approval")
    stays = here("stays")
    deaf(community, monkeypatch)
    community.late(beyond_repair=[(plan.MEMBER, stays)])
    community.server.settle()
    assert [room.membership(stays) for room in community.channels] == ["join"] * 3
    # Something else happens in the community.
    community.acts(OWNER, OWNER, "join")
    assert [room.membership(stays) for room in community.channels] == ["leave"] * 3


def test_one_pass_does_it(monkeypatch: pytest.MonkeyPatch) -> None:
    community = HandedOn("approval")
    scopes = []
    one_pass = reconciler.Reconciler._pass

    async def counted(self: Any, space_id: str, scope: Any, state: Any) -> None:
        scopes.append(scope)
        await one_pass(self, space_id, scope, state)

    monkeypatch.setattr(reconciler.Reconciler, "_pass", counted)
    community.late()
    community.server.settle()
    assert len(scopes) == 1 and community.stands()


def test_a_removal_that_fails_is_tried_again() -> None:
    community = HandedOn()
    community.api.membership_failures.append(
        (lambda sender, *_: sender == SERVICE, SynapseError(500, "no database"))
    )
    community.late(beyond_repair=community.back)
    community.api.advance(0)
    out = [community.space.membership(here(name)) for name in ("expelled", "gone")]
    assert sorted(map(str, out)) in (["ban", "join"], ["join", "leave"])
    community.server.settle()
    out = [community.space.membership(here(name)) for name in ("expelled", "gone")]
    assert out == ["ban", "leave"]


@pytest.mark.parametrize("where", ["space", "channel"])
@pytest.mark.parametrize("step", ["changes", "events"])
def test_what_the_database_did_not_tell_is_looked_at_soon(
    monkeypatch: pytest.MonkeyPatch, where: str, step: str
) -> None:
    """It is gone for a moment just when a late event was stored."""
    community = HandedOn()
    channel = community.channels[0]
    pinned = {"type": PINNED, "room_id": channel.room_id, "sender": PAUL, "state_key": ""}
    pinned["content"] = {"pinned": ["$a"]}
    resolve(community.api.create_and_send_event_into_room(pinned))
    rooms = community.server.community.rooms
    there = getattr(rooms, step)
    gone_until = community.api.clock.now_ms + 1_000

    async def gone(*args: Any) -> Any:
        if community.api.clock.now_ms < gone_until:
            raise RuntimeError("no database")
        return await there(*args)

    monkeypatch.setattr(rooms, step, gone)
    if where == "space":
        community.late()
    else:
        back = {(PINNED, ""): None, (plan.MEMBER, here("stays")): None}
        community.api.late(FAR, channel.room_id, back, after=channel.timeline[1].event_id)
        assert channel.content(PINNED) is None
    community.server.settle(horizon_ms=2 * reconciler.RETRY_MIN_MS)
    assert community.stands() and channel.content(PINNED) == {"pinned": ["$a"]}


def test_a_late_event_that_came_before_a_restart_is_dealt_with_after_it() -> None:
    community = HandedOn("approval")
    community.late()
    community.server = community.server.restart()  # before anything followed from it
    community.api = community.server.api
    assert community.stands()
    assert community.api.membership_calls == []


def test_a_community_from_before_this_was_kept_goes_on_from_what_it_says() -> None:
    community = HandedOn()
    store = community.server.community.store
    community.api.db.query("UPDATE usir_community_spaces SET state_seen = NULL")
    resolve(community.server.community.full_passes())
    row = resolve(store.space(community.space_id))
    assert row is not None and row.state_seen == community.api._stored
    community.late()
    community.server.settle()
    assert community.stands()


def test_nothing_follows_from_a_late_event_that_comes_during_a_pass(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A pass that began before it looks at the members of the space after it."""
    community = HandedOn("approval")
    rooms = community.server.community.rooms
    joined_users = rooms.joined_users
    came = []

    async def and_meanwhile(room_id: str) -> frozenset[str]:
        if not came:
            came.append(community.late())
        return await joined_users(room_id)

    monkeypatch.setattr(rooms, "joined_users", and_meanwhile)
    resolve(community.server.community.full_passes())
    community.server.settle()
    assert came and community.stands()
    assert community.api.membership_calls == [] and community.api.state_calls == []


def comes_during_a_pass(
    monkeypatch: pytest.MonkeyPatch, community: HandedOn, channel: FakeRoom, user: str
) -> list[FakeEvent]:
    """When the next pass looks who is in the channel, a late event has just taken this member
    out of it."""
    rooms, came = community.server.community.rooms, []

    def and_before(name: str) -> None:
        asks = getattr(rooms, name)

        async def asked(room_id: str, *what: Any, **how: Any) -> Any:
            if room_id == channel.room_id and not came:
                known, back = channel.timeline[1].event_id, {(plan.MEMBER, user): None}
                came.append(community.api.late(FAR, room_id, back, after=known))
            return await asks(room_id, *what, **how)

        monkeypatch.setattr(rooms, name, asked)

    for name in ("joined_users", "state"):
        and_before(name)
    community.api.membership_calls.clear()
    community.api.state_calls.clear()
    return came


@pytest.mark.parametrize("everyone", [True, False])
@pytest.mark.parametrize("join_mode", ["open", "approval"])
def test_nothing_follows_from_one_that_comes_in_a_channel_during_a_pass(
    monkeypatch: pytest.MonkeyPatch, join_mode: str, everyone: bool
) -> None:
    """Whoever is missing there for the moment is not let in again, or said to be waiting."""
    community = HandedOn(join_mode)
    stays = here("stays")
    came = comes_during_a_pass(monkeypatch, community, community.channels[1], stays)
    scope = reconciler.Scope(everything=everyone, members={stays})
    community.server.community.reconciler.schedule(community.space_id, scope)
    community.server.settle()
    assert came and community.stands()
    assert community.api.membership_calls == [] and community.api.state_calls == []


@pytest.mark.parametrize("everyone", [True, False])
def test_what_that_pass_was_to_do_is_done_by_the_next(
    monkeypatch: pytest.MonkeyPatch, everyone: bool
) -> None:
    community = HandedOn()
    stays, quiet = here("stays"), here("quiet")
    came = comes_during_a_pass(monkeypatch, community, community.channels[1], quiet)
    resolve(community.api.update_room_membership(PAUL, stays, community.space_id, "kick"))
    if everyone:
        resolve(community.server.community.full_passes())
    community.server.settle()
    assert came and [room.membership(stays) for room in community.channels] == ["leave"] * 3
    assert [room.membership(quiet) for room in community.channels] == ["join"] * 3


def test_one_that_comes_while_a_channel_is_put_right_is_dealt_with_as_well(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    community = HandedOn()
    channel = community.channels[1]
    back = {(PINNED, ""): None}
    event = {"type": PINNED, "room_id": channel.room_id, "sender": PAUL, "state_key": ""}
    event["content"] = {"pinned": ["$a"]}
    resolve(community.api.create_and_send_event_into_room(event))
    known, look, came = channel.timeline[1].event_id, Merges.look, []

    async def and_afterwards(self: Merges, room_id: str, place: int) -> Look:
        found = await look(self, room_id, place)
        if room_id == channel.room_id and not found.lost and not came:
            came.append(community.api.late(FAR, room_id, back, after=known))
        return found

    monkeypatch.setattr(Merges, "look", and_afterwards)
    community.api.late(FAR, channel.room_id, back, after=known)
    community.server.settle()
    assert came and channel.content(PINNED) == {"pinned": ["$a"]}


def test_what_comes_late_in_a_row_is_put_right_as_it_comes() -> None:
    """A server that was cut off has more than one thing to say once it is back."""
    community = HandedOn()
    for _ in range(CREDIT_MS // MIN_PRICE_MS + 1):
        community.late()
        community.api.advance(0)
        assert community.stands()
    community.late()
    community.api.advance(0)
    assert not community.stands()
    community.server.settle()
    assert community.stands()


def pins(community: HandedOn) -> list[Any]:
    """What is pinned in the channels: an admin says so there, nothing follows from it."""
    return [(room.content(PINNED) or {}).get("pinned") for room in community.channels]


def late_in_two_channels(community: HandedOn) -> None:
    """One after another: the second has to wait, without credit."""
    for room in community.channels:
        event = {"type": PINNED, "room_id": room.room_id, "sender": PAUL, "state_key": ""}
        event["content"] = {"pinned": ["$a"]}
        resolve(community.api.create_and_send_event_into_room(event))
    for room in community.channels[:2]:
        known = room.timeline[1].event_id
        community.api.late(FAR, room.room_id, {(PINNED, ""): None}, after=known)
        community.api.advance(0)
    assert pins(community) == [["$a"], None, ["$a"]]


@pytest.mark.usefixtures("no_credit")
def test_the_channels_wait_for_each_other_and_the_space_for_none_of_them() -> None:
    community = HandedOn()
    late_in_two_channels(community)
    community.late()
    community.api.advance(0)
    assert community.stands() and pins(community)[1] is None
    community.server.settle()
    assert community.stands() and pins(community) == [["$a"]] * 3


@pytest.mark.usefixtures("no_credit")
def test_nothing_else_waits_for_a_channel() -> None:
    community = HandedOn()
    late_in_two_channels(community)
    stays = here("stays")
    resolve(community.api.update_room_membership(PAUL, stays, community.space_id, "kick"))
    community.api.advance(MIN_PRICE_MS - 1)
    assert [room.membership(stays) for room in community.channels] == ["leave"] * 3
    assert pins(community)[1] is None
    community.server.settle()
    assert pins(community) == [["$a"]] * 3


@pytest.mark.usefixtures("no_credit")
def test_while_a_community_is_left_alone_nothing_follows_from_what_it_says() -> None:
    community = HandedOn()
    community.late()
    community.server.settle()
    community.late()
    community.late()
    # Meanwhile the owner of now takes someone out.
    stays = here("stays")
    resolve(community.api.update_room_membership(PAUL, stays, community.space_id, "kick"))
    community.api.advance(MIN_PRICE_MS - 1)
    assert community.api.membership_calls == [(PAUL, stays, community.space_id, "kick")]
    assert [event.sender for event in community.space.timeline][-3:] == [FAR, FAR, PAUL]
    community.server.settle()
    assert sorted(community.api.membership_calls[1:]) == sorted(
        (SERVICE, stays, room.room_id, "kick") for room in community.channels
    )
    community.decided[(plan.MEMBER, stays)] = community.space.state[(plan.MEMBER, stays)]
    for room in community.channels:
        community.in_channels[room.room_id][stays] = room.state[(plan.MEMBER, stays)]
    assert community.stands()


@pytest.mark.usefixtures("no_credit")
def test_what_is_pinned_in_a_channel_stays_pinned() -> None:
    community = HandedOn()
    channel = community.channels[0]
    known = channel.timeline[-1].event_id
    pinned = {"type": PINNED, "room_id": channel.room_id, "sender": PAUL, "state_key": ""}
    pinned["content"] = {"pinned": ["$a"]}
    resolve(community.api.create_and_send_event_into_room(pinned))
    before = {key: event for key, event in channel.state.items() if key != (plan.PL, "")}
    back = {(PINNED, ""): None, (plan.MEMBER, here("stays")): None, (plan.JOIN_RULES, ""): None}
    late = community.api.late(FAR, channel.room_id, back, after=known)
    community.server.settle()
    levels = channel.state[(plan.PL, "")]
    assert levels.content[ev.CAUSE_FIELD] == ev.cause(late.event_id)
    assert channel.state == {**before, (plan.PL, ""): levels}
    # The space had no part in that.
    assert community.space.state == community.decided
    # The next one comes while the channel is left alone.
    community.api.late(FAR, channel.room_id, {(PINNED, ""): None}, after=known)
    community.api.advance(MIN_PRICE_MS - 1)
    assert channel.content(PINNED) is None
    community.server.settle()
    assert channel.state[(PINNED, "")] is before[(PINNED, "")]


def taken_back(community: HandedOn, *keys: tuple[str, str]) -> None:
    """A late event for each of these keys in the first channel, right after one another."""
    channel = community.channels[0]
    for key in keys:
        community.api.late(FAR, channel.room_id, {key: None}, after=channel.timeline[1].event_id)


@pytest.mark.usefixtures("no_credit")
def test_what_the_first_of_two_events_took_back_in_a_channel_is_put_back_as_well() -> None:
    """Both come before a pass looks at the channel."""
    community = HandedOn()
    channel = community.channels[0]
    pinned = {"type": PINNED, "room_id": channel.room_id, "sender": PAUL, "state_key": ""}
    pinned["content"] = {"pinned": ["$a"]}
    resolve(community.api.create_and_send_event_into_room(pinned))
    taken_back(community, (PINNED, ""), (plan.JOIN_RULES, ""))
    community.server.settle()
    assert channel.content(PINNED) == {"pinned": ["$a"]}


@pytest.mark.usefixtures("no_credit")
def test_nor_is_it_forgotten_if_the_second_comes_while_a_pass_looks_at_the_first(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The channel had been put right just before that, and has to wait."""
    community = HandedOn()
    channel = community.channels[0]
    pinned = {"type": PINNED, "room_id": channel.room_id, "sender": PAUL, "state_key": ""}
    pinned["content"] = {"pinned": ["$a"]}
    resolve(community.api.create_and_send_event_into_room(pinned))
    taken_back(community, (PINNED, ""))
    community.server.settle()
    merges = community.server.community.reconciler._merges
    look, looked = merges.look, []

    async def look_and_get_another(room_id: str, place: int) -> Any:
        found = await look(room_id, place)
        if room_id == channel.room_id and not looked:
            looked.append(place)
            taken_back(community, (plan.JOIN_RULES, ""))
        return found

    monkeypatch.setattr(merges, "look", look_and_get_another)
    taken_back(community, (PINNED, ""))
    community.server.settle()
    assert looked and channel.content(PINNED) == {"pinned": ["$a"]}


def test_what_follows_from_the_space_is_put_right_in_a_channel_all_the_same() -> None:
    community = HandedOn()
    channel = community.channels[0]
    known, stays = channel.timeline[1].event_id, here("stays")
    old_levels = next(e for e in channel.timeline if e.type == plan.PL)
    levels = channel.content(plan.PL) or {}
    assert old_levels.content != levels
    back = {(plan.MEMBER, stays): None, (plan.PL, ""): old_levels}
    community.api.late(FAR, channel.room_id, back, after=known, beyond_repair=back)
    community.server.settle()
    assert channel.membership(stays) == "join"
    assert {**(channel.content(plan.PL) or {}), ev.CAUSE_FIELD: levels[ev.CAUSE_FIELD]} == levels


def test_a_channel_that_was_taken_down_is_left_as_it_is() -> None:
    community = HandedOn()
    channels = community.space.content(ev.CHANNELS) or {}
    more = {"key": "more", "kind": "chat", "name": "闲聊", "order": 9}
    community.writes(PAUL, ev.CHANNELS, {**channels, "channels": [*channels["channels"], more]})
    room = community.api.room((community.space.content(ev.STATUS) or {})["channels"]["more"])
    community.writes(PAUL, ev.CHANNELS, channels)
    levels = room.content(plan.PL) or {}
    assert {key: levels[key] for key in plan.SILENCE} == plan.SILENCE
    back = {(plan.MEMBER, here("stays")): None}
    late = community.api.late(FAR, room.room_id, back, after=room.timeline[1].event_id)
    community.server.settle()
    assert room.timeline[-1] is late


def test_when_a_merge_changed_much_everyone_is_looked_at(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(reconciler, "MANY", 2)
    community = HandedOn()
    channel = community.channels[0]
    known = channel.timeline[1].event_id
    came = [user for user in members(channel) if user not in (SERVICE, FAR)]
    assert len(came) > 2
    back: dict[Any, None] = {(plan.MEMBER, user): None for user in came}
    community.api.late(FAR, channel.room_id, back, after=known, beyond_repair=back)
    community.server.settle()
    assert members(channel).keys() >= set(came) - {here("gone"), here("expelled")}


def test_messages_cost_no_look_at_the_state(monkeypatch: pytest.MonkeyPatch) -> None:
    community = HandedOn()
    general = community.channels[0].room_id
    looked = Kept.count_looks(monkeypatch)
    for _ in range(3):
        community.api.message(PAUL, general)
    assert looked == []
    community.api.message(FAR, general)
    looked.clear()
    for _ in range(3):  # the state is as it was with the last one
        community.api.message(FAR, general)
    assert looked == []


def test_a_look_that_fails_does_not_stop_what_follows_from_the_event(
    monkeypatch: pytest.MonkeyPatch, caplog: Any
) -> None:
    community = HandedOn()

    async def fail(self: ModuleRooms, room_id: str, place: int) -> list[StateChange]:
        raise RuntimeError("no database")

    with monkeypatch.context() as patch:
        patch.setattr(ModuleRooms, "changes", fail)
        community.api.remote(FAR, FAR, community.space_id, "leave")
        assert "cannot tell what a merge changed: RuntimeError" in caplog.text
    community.server.settle()
    assert all(room.membership(FAR) == "leave" for room in community.channels)


def test_the_log_names_no_member_and_no_community(caplog: Any) -> None:
    community = HandedOn()
    with caplog.at_level(logging.INFO):
        late = community.late(beyond_repair=community.back)
        community.server.settle()
    assert late.event_id in caplog.text
    names = [community.space_id, "hs2", *(user for user in members(community.space))]
    assert not [name for name in names if name in caplog.text]
