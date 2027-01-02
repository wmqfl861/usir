# SPDX-License-Identifier: AGPL-3.0-only
"""What a phone gets of messages that its server missed at first (``common/missed_messages.py``).
``history`` says what of this is Synapse's own."""

from __future__ import annotations

import random
from collections.abc import Iterable

import pytest
from synapse.api.constants import Direction
from synapse.types import RoomStreamToken

from tests.common.history import MESSAGE, NAME, THERE, Server, down, names, to_an_end

__all__ = ["to_an_end"]


def away(server: Server, last: str, name: str = "missed") -> tuple[int, str]:
    """Another server wrote sixty messages while this one was away for long. That is sent the
    latest one then, and gets the ten before it. The place in the stream before these, and the
    latest one."""
    end = server.talk(name, 60, last, here=False)
    gap = server.now()
    server.get(*reversed(down(name, 60, 50)))
    return gap, end


@pytest.mark.parametrize("limit", [1, 7, 60, 100])
def test_a_phone_gets_what_its_server_missed(limit: int) -> None:
    server = Server()
    last = server.talk("old", 3)
    synced = server.now()
    gap, _ = away(server, last)
    assert server.everything(limit, to=synced) == down("missed", 60)
    # Its next sync tells it where the gap is, and has what came after it.
    assert server.everything(limit, start=gap, to=synced) == down("missed", 49)


def test_without_the_repair_it_does_not() -> None:
    """If this fails after an upgrade, Synapse does it by itself: take the repair out."""
    server = Server(repaired=False)
    last = server.talk("old", 3)
    synced = server.now()
    away(server, last)
    assert server.everything(100, to=synced) == down("missed", 60, 50)
    assert server.here >= set(down("missed", 60))  # though this server has got all of them


@pytest.mark.parametrize("limit", [10, 60, 1000])
def test_messages_from_before_the_gap_do_not_hide_it(limit: int) -> None:
    """The phone was off already when its server went away, and there is a page full of what it
    has not heard of. Synapse sees no need to ask the other server before it answers."""
    for repaired in (True, False):
        server = Server(repaired=repaired)
        gap, _ = away(server, server.talk("before", 80))
        got = server.everything(limit, start=gap, to=0)
        assert (got == down("missed", 49) + down("before", 80)) is repaired


@pytest.mark.parametrize("joined", [True, False])
@pytest.mark.parametrize("limit", [1, 5, 10, 11, 100])
def test_what_a_new_room_begins_with_lacks_nothing(limit: int, joined: bool) -> None:
    """Nobody of this server was in the room for a while, and a single message was written. The
    first sync of whoever comes back, and that of a new phone, begin with what came after it, and
    the phone asks for the rest from the end of the sync on."""
    for repaired in (True, False):
        server = Server(repaired=repaired)
        server.talk("missed", 1, server.talk("before", 30), here=False)
        server.talk("after", 10, "missed1")
        everything = [*down("after", 10), "missed1", *down("before", 30)]
        begins = down("after", 10) if repaired else down("after", 10) + down("before", 30)
        assert server.sync(limit, joined=joined) == (begins[:limit], True)
        assert server.everything(100) == everything


@pytest.mark.parametrize("limit", [1, 5, 100])
def test_a_new_phone_hears_that_there_is_more(limit: int) -> None:
    """Synapse says so by itself only where it has written down that there is a gap."""
    server = Server()
    server.talk("after", 5, server.talk("missed", 5, server.talk("before", 5), here=False))
    server.connection.execute("DELETE FROM timeline_gaps")
    assert server.sync(limit, joined=False) == (down("after", 5, max(1, 6 - limit)), True)


def test_nothing_more_is_promised_where_nothing_is() -> None:
    """What was here before has been deleted by the rules of the room, and only its latest message
    is still named as missing."""
    server = Server()
    server.talk("after", 5, server.talk("deleted", 1, here=False))
    server.connection.execute("DELETE FROM timeline_gaps")
    assert server.sync(100, joined=False) == (down("after", 5), False)


def test_it_begins_after_the_latest_of_several_gaps() -> None:
    server = Server()
    last = server.talk("first", 5)
    server.talk("second", 5, server.talk("missed", 5, last, here=False))
    server.talk("third", 5, server.talk("missed", 10, "second5", first=6, here=False))
    assert server.sync(100) == (down("third", 5), True)
    assert server.everything(8) == [
        *down("third", 5),
        *down("missed", 10, 6),
        *down("second", 5),
        *down("missed", 5),
        *down("first", 5),
    ]
    # By now this server has got them all, and so has the next sync.
    assert server.sync(100)[0] == server.everything(100)


@pytest.mark.parametrize("noted", [True, False])
@pytest.mark.parametrize("limit", [1, 3, 4, 5, 100])
def test_whoever_left_and_came_back_since_the_last_sync_hears_that_something_is_missing(
    limit: int, noted: bool
) -> None:
    """Nobody else of this server was in the room meanwhile, and others went on writing there."""
    for repaired in (True, False):
        server = Server(repaired=repaired)
        last = server.talk("before", 5)
        since = server.now()
        server.talk("missed", 3, server.talk("leaves", 1, last), here=False)
        server.talk("back", 4, "missed3")
        if not noted:
            server.connection.execute("DELETE FROM timeline_gaps")
        begins = down("back", 4) + ([] if repaired else ["leaves1", *down("before", 5)])
        assert server.sync(limit, since=since) == (begins[:limit], True)


@pytest.mark.parametrize("limit", [1, 3, 4, 5, 100])
def test_what_came_since_the_last_sync_stays_in_one_piece(limit: int) -> None:
    """Nothing is missing there, and what came late stays where it came. Where something is missing
    from before they left, or right before what came, the page ends."""
    got = []
    for repaired in (True, False):
        server = Server(repaired=repaired)
        server.talk("late", 1, server.talk("before", 5), here=False)
        since = server.now()
        server.talk("back", 4, server.talk("leaves", 1, "before5"))
        server.get("late1")
        got.append(server.sync(limit, since=since))
    assert got[0] == got[1]
    assert got[0][0] == ["late1", *down("back", 4), "leaves1", *down("before", 5)][:limit]

    server = Server()
    server.talk("before", 5, server.talk("missed", 3, server.talk("first", 5), here=False))
    since = server.now()
    server.talk("back", 4, "before5")
    server.get(server.talk("late", 1, "back1", here=False))
    begins = ["late1", *down("back", 4), *down("before", 5)]
    assert server.sync(limit, since=since) == (begins[:limit], True)

    server = Server()
    server.talk("missed", 3, server.talk("before", 5), here=False)
    since = server.now()
    server.talk("back", 4, "missed3")
    assert server.sync(limit, since=since) == (down("back", 4)[:limit], True)


def test_only_whoever_has_come_back_is_looked_at(monkeypatch: pytest.MonkeyPatch) -> None:
    """The syncs of all others, who stayed in the room, ask nothing more of the database."""
    server = Server()
    server.talk("missed", 3, server.talk("before", 5), here=False)
    since = server.now()
    server.talk("after", 4, "missed3")
    server.connection.execute("DELETE FROM timeline_gaps")
    monkeypatch.setattr(server.older_messages._missed, "holes", None)
    assert server.sync(100, joined=False, since=since) == (down("after", 4), False)
    with pytest.raises(TypeError):
        server.sync(100, since=since)


@pytest.mark.parametrize("limit", [1, 10, 29, 30, 100])
def test_what_is_missing_further_back_changes_nothing(limit: int) -> None:
    got = []
    for repaired in (True, False):
        server = Server(repaired=repaired)
        server.talk("m", 30, server.talk("missed", 5, here=False))
        got.append((server.sync(limit), server.sync(limit, joined=False), server.asked))
    assert got[0] == got[1]
    assert got[0][0] == (down("m", 30, max(1, 31 - limit)), True)


@pytest.mark.parametrize("synced", [None, 0])
def test_messages_that_this_server_wrote_meanwhile_do_not_hide_it(synced: int | None) -> None:
    """The connection between the two was cut, and people went on writing on both. As above,
    also for a phone that has nothing yet and asks for the whole room."""
    for repaired in (True, False):
        server = Server(repaired=repaired)
        first = server.say("first")
        own = server.talk("own", 90, first)
        _, end = away(server, first)
        server.say("both", own, end)
        got = server.everything(60, to=synced)
        assert len(got) == len(set(got))
        assert (set(got) == set(server.all)) is repaired


def test_what_somebody_else_scrolls_back_to_is_not_missed() -> None:
    """History from before a phone last synced, though this server got it later: from before the
    first of its people joined, and what was missing then already."""
    server = Server()
    server.talk("history", 20, here=False)
    server.say("joined", "history20")
    gap, last = away(server, "joined")
    synced = server.now()
    assert server.everything(100, to=0) == [*down("missed", 60), "joined", *down("history", 20)]
    server.say("new", last)
    assert server.everything(100, to=synced) == ["new"]
    # Somebody who has joined, but does not have what was missing, gets that and no more.
    assert server.everything(100, start=gap, to=1) == down("missed", 49)


@pytest.mark.parametrize("turned", [True, False])
def test_neither_is_what_somebody_answers_later_on(turned: bool) -> None:
    """The phone has heard of that gap. Then a message comes that answers the one before it."""
    server = Server(turned=turned)
    server.talk("missed", 10, server.say("first"), here=False)
    server.say("one", "missed10")
    synced = server.now()
    server.say("two", "missed10")
    assert server.everything(100, to=0) == ["two", "one", *down("missed", 10), "first"]
    assert server.everything(100, to=synced) == ["two"]


@pytest.mark.parametrize("since", [30, 60])
def test_what_is_before_an_invitation_is_missed_too(since: int) -> None:
    """This server signed it, and so has it from before the messages around it: whether that is
    in the middle of the gap, or right after it."""
    server = Server()
    last = server.talk("old", 3)
    synced = server.now()
    server.invite("invitation", server.talk("missed", since, last, here=False))
    missed = ["invitation", *down("missed", since)]
    if since == 60:
        server.get("invitation")
    else:
        server.talk("missed", 60, "invitation", first=since + 1, here=False)
        server.get(*reversed(down("missed", 60, 50)))
        missed = [*down("missed", 60, since + 1), *missed]
    for limit in (1, 10, 100):
        assert server.everything(limit, to=synced) == missed


@pytest.mark.parametrize("after", [0, 40])
def test_what_changed_the_state_of_the_room_comes_in_its_place(after: int) -> None:
    """This server gets that by itself first: it is asked for the state that a message after a gap
    was sent in. No page has it before the messages around it have come, and then every one."""
    server = Server()
    last = server.talk("old", 3)
    synced = server.now()
    last = server.say("name", server.talk("missed", 20, last, here=False), here=False, kind=NAME)
    server.say("last", server.talk("later", after, last, here=False) if after else last, here=False)
    server.away = {THERE}
    server.get("last")
    server.hear_of("name")
    assert server.everything(100, to=synced) == ["last"]
    server.away = set()
    missed = ["last", *down("later", after), "name", *down("missed", 20)]
    for limit in (1, 10, 100):
        assert server.everything(limit, to=synced) == missed


def test_it_does_not_hide_what_was_before_it() -> None:
    """Nobody has the message after it any more, so that it does not come in its place."""
    server = Server()
    server.say("first")
    synced = server.now()
    server.say("missed", "first", here=False)
    server.say("name", "missed", here=False, kind=NAME)
    server.say("gone", "name", here=False)
    server.say("beside", "missed", here=False)
    server.say("last", "gone", "beside")
    server.hear_of("name")
    del server.all["gone"]
    assert server.everything(100, to=synced) == ["last", "beside", "missed"]


@pytest.mark.parametrize("limit", [1, 10, 100, 161, 1000])
def test_there_can_be_two_gaps_on_a_page(limit: int) -> None:
    """The later one is filled first, if the phone begins there."""
    server = Server()
    early, last = away(server, server.say("first"), "early")
    last = server.talk("between", 150, last)
    late, _ = away(server, last, "late")
    want = [*down("late", 49), *down("between", 150), *down("early", 60), "first"]
    assert server.everything(limit, start=late, to=0) == want
    # Who begins before it does not ask for it.
    server = Server()
    early, last = away(server, server.say("first"), "early")
    away(server, server.talk("between", 150, last), "late")
    assert server.everything(limit, start=early, to=0) == [*down("early", 49), "first"]
    assert server.asked[0] == (THERE, ["early49"])


@pytest.mark.parametrize("limit", [1, 10, 100])
def test_there_can_be_many(limit: int) -> None:
    """One message is missing here, and one there. A page does not pass over any of them."""
    server = Server(batch=5)
    last = server.say("first")
    for n in range(40):
        last = server.say(f"here{n}", last, server.say(f"missed{n}", last, here=False))
    got = server.everything(limit, to=0)
    assert len(got) == len(set(got))
    assert set(got) == set(server.all)


@pytest.mark.parametrize("to", [None, 0])
def test_an_answer_that_has_no_room_for_it_is_not_the_last(to: int | None) -> None:
    """Other servers give a hundred messages at a time, the latest of those that they were asked
    for. Here it is five, and many others are missing next to the one that the page needs."""
    server = Server(batch=5)
    first = server.say("first")
    server.say("missed", first, here=False)
    server.say("own", server.talk("other", 24, first, here=False))
    gap = server.now()
    server.say("both", "own", "missed")
    got = server.everything(100, start=gap, to=to)
    assert got[0] == "own"
    assert sorted([*got, "both"]) == sorted(server.all)


@pytest.mark.parametrize("to", [None, 0])
def test_others_are_asked_once_for_a_page(to: int | None) -> None:
    server = Server()
    away(server, server.talk("before", 30))
    page = down("missed", 60) + down("before", 30)
    assert server.pages(100, to=to)[0] == page
    assert len(server.asked) == 1
    assert server.pages(100, to=to)[0] == page
    assert len(server.asked) == 1


def test_nobody_is_asked_if_nothing_is_missing() -> None:
    """Synapse would get history from before, which the phone has not asked for."""
    server = Server()
    server.talk("history", 20, here=False)
    server.talk("new", 5, "history20")
    assert server.everything(100, to=1) == down("new", 5, 2)
    assert server.asked == []


def test_a_full_page_has_the_next_one_got_ahead() -> None:
    """As Synapse does it: who scrolls on does not have to wait then."""
    server = Server()
    away(server, server.say("first"))
    page = server.answer(RoomStreamToken(stream=server.now()), 5, to=0)
    assert names(page) == down("missed", 60, 56)
    assert len(server.asked) == 1
    assert server.here == set(server.all)


@pytest.mark.parametrize("lost", [True, False])
@pytest.mark.parametrize("limit", [1, 10, 100])
@pytest.mark.parametrize("to", [None, 0])
def test_what_cannot_be_had_holds_nothing_up(lost: bool, limit: int, to: int | None) -> None:
    """The other server cannot be reached; or it has deleted what is missing."""
    server = Server()
    away(server, server.talk("before", 30))
    if lost:
        for name in down("missed", 49):
            del server.all[name]
    else:
        server.away = {THERE}
    pages = server.pages(limit, to=to)
    assert [name for page in pages for name in page] == down("missed", 60, 50) + down("before", 30)
    if limit == 100:
        assert len(pages[0]) == 41
        assert len(server.asked) == 1


@pytest.mark.parametrize("own", [30, 90])
@pytest.mark.parametrize("limit", [1, 10])
def test_a_page_with_a_message_that_synapse_leaves_out_ends_where_it_should(
    own: int, limit: int
) -> None:
    """It has fewer messages then than there is room for."""
    server = Server()
    first = server.say("first")
    synced = server.now()
    server.talk("own", own, first)
    server.rejected = {"own25", "own85", "missed55", "missed5"}
    away(server, first)
    got = server.everything(limit, to=synced)
    assert len(got) == len(set(got))
    assert set(got) == set(server.all) - server.rejected - {first}


@pytest.mark.parametrize("limit", [1, 10, 100])
def test_a_phone_that_asks_for_one_kind_gets_all_of_it(limit: int) -> None:
    """There is none near the gap: only what changed the state of the room."""
    server = Server(batch=10)
    first = server.say("first")
    synced = server.now()
    last = server.talk("missed", 5, first, here=False)
    for n in range(30):
        last = server.say(f"name{n}", last, here=False, kind=NAME)
    server.get(last)
    server.say("last", last)
    assert server.everything(limit, to=synced, kind=MESSAGE) == ["last", *down("missed", 5)]


@pytest.mark.parametrize("forwards", [True, False])
def test_other_pages_are_those_of_synapse(forwards: bool) -> None:
    """Forwards; and up to a place in a page before, not to where a sync ended."""
    got = []
    for repaired in (True, False):
        server = Server(repaired=repaired)
        away(server, server.talk("before", 30))
        if forwards:
            begin = RoomStreamToken(topological=85, stream=0)
            page = names(server.answer(begin, 50, direction=Direction.FORWARDS))
            assert page == [f"missed{n}" for n in range(55, 61)]
        else:
            end = RoomStreamToken(topological=20, stream=20)
            page = names(server.answer(RoomStreamToken(stream=server.now()), 100, to=end))
            assert page == down("missed", 60) + down("before", 30, 21)
        got.append((page, server.asked))
    assert got[0] == got[1]


def before(server: Server, names: Iterable[str]) -> set[str]:
    """These, and all that was before them."""
    found: set[str] = set()
    todo = list(names)
    while todo:
        name = todo.pop()
        if name not in found:
            found.add(name)
            todo += server.all[name].before
    return found


class Two:
    """Two servers of a room that both write, now connected and now not. ``server`` is one."""

    def __init__(self, chance: random.Random) -> None:
        self.chance = chance
        self.server = Server(batch=chance.choice([3, 10, 100]), turned=chance.random() < 0.5)
        self.connected = True
        self.count = 0
        #: What nobody has answered yet, here and there, and what is not here yet.
        self.ours: list[str] = [self.server.say("first")]
        self.theirs: list[str] = list(self.ours)
        self.pending: list[str] = []
        #: What this server has by itself, without the messages around it.
        self.heard_of: set[str] = set()
        #: Where the syncs of phones ended, and what was here by then.
        self.syncs: list[tuple[int, set[str]]] = [(0, set())]
        #: The same for the places before which something was missing, with what came after it.
        self.gaps: list[tuple[int, set[str]]] = []

    def step(self) -> None:
        steps = {"we": 6, "they": 6, "invite": 1, "cut": 1, "connect": 2, "sync": 2, "page": 1}
        step = getattr(self, self.chance.choices(list(steps), list(steps.values()))[0])
        # Sometimes somebody has a lot to say.
        long = step in (self.we, self.they) and self.server.batch == 100
        for _ in range(150 if long and self.chance.random() < 0.03 else 1):
            step()

    def say(self, name: str, before: list[str], *, here: bool) -> str:
        kind = self.chance.choices([MESSAGE, NAME], [5, 1])[0]
        if self.chance.random() < 0.05:
            self.server.rejected.add(name)
        return self.server.say(name, *before, here=here, kind=kind)

    def tips(self, names: Iterable[str]) -> list[str]:
        names = set(names)
        answered = {one for name in names for one in self.server.all[name].before}
        return sorted(names - answered)

    def last(self, tips: list[str]) -> list[str]:
        """What a new message comes after: all that is there, unless its server has not heard of
        the latest yet."""
        if self.chance.random() < 0.2:
            old = [one for tip in tips for one in self.server.all[tip].before]
            return [self.chance.choice(old)] if old else tips
        return tips

    def arrives(self, name: str) -> None:
        if not set(self.server.all[name].before) <= self.server.here:
            self.gaps.append(
                (self.server.now(), {*self.server.here, *self.server.all[name].before})
            )
            for one in sorted(before(self.server, [name]) - self.server.here - self.heard_of):
                if self.server.all[one].type == NAME and one != name and self.chance.random() < 0.5:
                    self.heard_of.add(one)
                    self.server.hear_of(one)
        self.server.get(name)
        self.ours = self.tips(self.server.here)

    def we(self) -> None:
        self.count += 1
        name = self.say(f"we{self.count}", self.last(self.ours), here=True)
        self.ours = self.tips(self.server.here)
        if self.connected:
            self.theirs = self.tips([*self.theirs, *before(self.server, [name])])

    def they(self) -> None:
        self.count += 1
        self.sent(self.say(f"they{self.count}", self.last(self.theirs), here=False))

    def sent(self, name: str) -> None:
        self.theirs = self.tips([*self.theirs, *before(self.server, [name])])
        if self.connected:
            self.arrives(name)
        else:
            self.pending.append(name)

    def invite(self) -> None:
        """This server signs an invitation, and gets it once more with the other messages."""
        if self.connected:
            self.count += 1
            name = self.server.invite(f"invite{self.count}", *self.theirs)
            self.connected = self.chance.random() < 0.5
            self.sent(name)

    def cut(self) -> None:
        self.connected = False

    def connect(self) -> None:
        if self.connected:
            return
        self.connected = True
        self.theirs = self.tips([*before(self.server, self.theirs), *self.server.here])
        # After a short time this server is sent everything, after a long one the latest.
        some = len(self.pending) if self.chance.random() < 0.3 else self.chance.randint(1, 4)
        for name in self.pending[-some:]:
            self.arrives(name)
        self.pending = []

    def sync(self) -> None:
        if any(name.startswith("invite") for name in set(self.server.all) - self.server.here):
            return  # Synapse keeps the place it has, which is before this sync
        self.syncs.append((self.server.now(), set(self.server.here)))

    def page(self) -> None:
        """Somebody scrolls back for a while."""
        start = self.chance.randint(1, self.server.now())
        self.server.pages(
            self.chance.choice(self.limits()), start=start, most=self.chance.randint(1, 5)
        )

    def limits(self) -> list[int]:
        """How long pages are: none is so short that a test takes long."""
        return [1, 2, 5, 20, 100] if len(self.server.all) < 100 else [20, 100]


def a_room(seed: int) -> tuple[Two, set[str]]:
    """A room with everything that anybody wrote there; all of it is before the last message."""
    two = Two(random.Random(seed))  # noqa: S311
    for _ in range(two.chance.randint(5, 80)):
        two.step()
    two.connect()
    two.sent(two.server.say("last", *two.theirs, here=False))
    return two, before(two.server, two.server.here) - two.server.rejected


@pytest.mark.parametrize("seed", range(60))
def test_whoever_pages_back_gets_everything(seed: int) -> None:
    two, everything = a_room(seed)
    server = two.server
    for place, had in two.chance.sample(two.syncs, min(4, len(two.syncs))):
        limit = two.chance.choice(two.limits())
        kind = two.chance.choice([None, None, MESSAGE])
        got = server.everything(limit, to=place, kind=kind)
        want = everything - before(server, had)
        assert len(got) == len(set(got))
        assert set(got) == {name for name in want if kind in (None, server.all[name].type)}
        depths = [server.all[name].depth for name in got]
        assert depths == sorted(depths, reverse=True)
    assert set(server.everything(two.chance.choice(two.limits()))) == everything


@pytest.mark.parametrize("seed", range(60))
def test_a_new_room_begins_after_what_is_missing(seed: int) -> None:
    two, everything = a_room(seed)
    server = two.server
    for joined in (True, False):
        lacks = [name for name in server.here if not {*server.all[name].before} <= server.here]
        depth = max((server.all[name].depth for name in lacks), default=0)
        there = {name for name in server.here - server.rejected if server.all[name].depth >= depth}
        limit = two.chance.choice(two.limits())
        begins, more = server.sync(limit, joined=joined)
        assert len(begins) == min(limit, len(there))
        assert {*begins} <= there
        assert min(server.all[name].depth for name in begins) >= max(
            (server.all[name].depth for name in there - {*begins}), default=0
        )
        assert more or {*begins} == everything
        since = two.chance.randint(0, server.now())
        begins, more = server.sync(limit, since=since)
        assert {*begins} <= there
        assert more or {*begins} == everything
        two.page()  # some of what is missing may come before the next one asks


@pytest.mark.parametrize("seed", range(60))
def test_so_does_who_begins_at_a_gap(seed: int) -> None:
    """A sync gives what came after the last gap, and the place of that to page back from."""
    two, _ = a_room(seed)
    server = two.server
    asked = []
    for start, there in two.gaps:
        place, had = two.chance.choice([sync for sync in two.syncs if sync[0] <= start])
        want = before(server, there) - before(server, had) - server.rejected
        asked.append((start, place, want))
        # The end of a page does not tell where the first one began. So the next ones may have
        # more than what was asked for: later messages that are not as deep. The phone has them.
        got = set(server.everything(two.chance.choice(two.limits()), start=start, to=place))
        assert want <= got and not got & before(server, had), (start, place)
    server.everything(100)  # by now this server has got all that was missing
    for start, place, want in asked:
        page = set(server.pages(1000, start=start, to=place)[0])
        # Synapse puts an invitation where this server signed it.
        assert not [name for name in page ^ want if not name.startswith("invite")], (start, place)
