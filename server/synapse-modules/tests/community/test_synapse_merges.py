# SPDX-License-Identifier: AGPL-3.0-only
"""A late event in a community, inside a real Synapse 1.167 on SQLite (``wp2_synapse``).

``late_events`` writes the event of a server that was cut off. Synapse works out the state of
the space from both sides then, and ``usir_synapse.community.merges`` has to bring back what
that takes from it. With two servers: tests/e2e/wp2/test_late_events.py.
"""

from __future__ import annotations

import time
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from typing import Any

import closings
import late_events
import pytest
from wp2_synapse import (
    NS,
    SERVER_NAME,
    SERVICE,
    Synapse,
    User,
    create,
    login,
    module_errors,
    q,
    running,
    wait_for,
)

from usir_synapse.community import events as ev
from usir_synapse.community import plan
from usir_synapse.community.merges import MIN_PRICE_MS

pytestmark = pytest.mark.integration

State = dict[tuple[str, str], dict[str, Any]]


class Phone:
    """What an app makes of its syncs. It asks for them the way ours does."""

    def __init__(self, user: User) -> None:
        self.user = user
        self.since: str | None = None
        self.rooms: dict[str, dict[tuple[str, str], str]] = {}
        self.messages: list[dict[str, Any]] = []
        self.read()

    def read(self, timeout_ms: int = 0) -> bool:
        """The next sync, and whether it said something. That of an app that is on waits for
        something new."""
        path = f"/_matrix/client/v3/sync?timeout={timeout_ms}&use_state_after=true"
        if self.since is not None:
            path += f"&since={q(self.since)}"
        status, body = self.user.call("GET", path)
        assert status == 200, body
        since, self.since = self.since, body["next_batch"]
        self.messages += body.get("to_device", {}).get("events", [])
        rooms = body.get("rooms", {})
        for room_id in rooms.get("leave", {}):
            self.rooms.pop(room_id, None)
        for room_id, news in rooms.get("join", {}).items():
            known = self.rooms.setdefault(room_id, {})
            for event in news["state_after"]["events"]:
                known[(event["type"], event["state_key"])] = event["event_id"]
        return since != self.since


@pytest.fixture(scope="module")
def synapse(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Synapse]:
    directory = tmp_path_factory.mktemp("synapse-merges")
    probes = ("late_events.LateEvents", "closings.Closings")
    with running(directory, probes=probes) as srv:
        yield srv


@pytest.fixture(scope="module")
def communities(synapse: Synapse) -> dict[str, HandedOn]:
    """One for each test. They take some seconds to make, so they are made at once."""
    modes = {tag: tag for tag in ("open", "approval", "invite")}
    modes |= {"row": "approval", "closed": "open"}
    with ThreadPoolExecutor(len(modes)) as pool:
        made = pool.map(lambda tag: HandedOn(synapse, tag, modes[tag]), modes)
        return dict(zip(modes, made, strict=True))


class HandedOn:
    """A community in which much was decided by people who have no say in it any more: its
    first owner handed it on, and the new one dismissed the only admin."""

    def __init__(self, synapse: Synapse, tag: str, join_mode: str) -> None:
        self.synapse = synapse

        def named(name: str) -> User:
            return login(synapse, f"{name}-{tag}")

        self.first, self.owner, self.admin = named("first"), named("owner"), named("admin")
        self.far, self.stays = named("far"), named("stays")
        banned, removed, muted = named("banned"), named("removed"), named("muted")
        self.space_id, self.channels = create(self.first)
        self.joins(self.far)
        #: The last event that the server of that member learns of, for now.
        self.known = self.space[(plan.MEMBER, self.far.user_id)]["event_id"]
        for user in (self.owner, self.admin, self.stays, banned, removed, muted):
            self.joins(user)
        roles = f"{NS}.community.roles"
        self.writes(self.first, roles, {"v": 1, "admins": [self.admin.user_id]})
        self.levels_are({self.first.user_id: 90, self.admin.user_id: 50})
        self.acts("ban", banned)
        self.acts("kick", removed)
        until = int(time.time() * 1000) + ev.DAY_MS
        mute_key = ev.mute_state_key(muted.user_id)
        self.writes(self.admin, f"{NS}.community.mute", {"v": 1, "until_ts": until}, mute_key)
        settings = self.space[(f"{NS}.community", "")]["content"]
        settings["owner"] = self.owner.user_id
        self.writes(self.first, f"{NS}.community", settings)
        self.levels_are({self.owner.user_id: 90, self.admin.user_id: 50})
        self.writes(self.owner, roles, {"v": 1, "admins": []})
        out = {banned.user_id, removed.user_id}
        if join_mode != "open":
            settings |= {"join_mode": "approval", "encrypted": True}
            self.writes(self.owner, f"{NS}.community", settings)
            self.rule_is("knock")
        if join_mode == "invite":
            waits = named("waits")
            assert waits.call("POST", f"/_matrix/client/v3/knock/{q(self.space_id)}", {})[0] == 200
            self.writes(self.owner, f"{NS}.community", {**settings, "join_mode": "invite"})
            self.rule_is("invite")
            assert self.space[(plan.MEMBER, waits.user_id)]["content"]["membership"] == "knock"
        self.levels_are({self.owner.user_id: 90})

        def in_effect() -> bool | None:
            """The channels have followed: the reconciler has nothing left to do."""
            for room_id in self.channels.values():
                room = self.first.state(room_id)
                levels = room[(plan.PL, "")]["content"]["users"]
                if levels != {self.owner.user_id: 90, muted.user_id: -1} or inside(room) & out:
                    return None
            return True

        wait_for("the channels follow", in_effect)
        self.decided = wait_for("the end of the last pass", self.quiet)

    @property
    def space(self) -> State:
        """As seen by the first owner, who is a member like the others now."""
        return self.first.state(self.space_id)

    def quiet(self) -> dict[str, State] | None:
        """The state of all rooms, once it does not change any more."""
        before = self.everywhere()
        time.sleep(1)
        after = self.everywhere()
        same = all(holds(after[room_id]) == holds(room) for room_id, room in before.items())
        return after if same else None

    def everywhere(self) -> dict[str, State]:
        rooms = [self.space_id, *self.channels.values()]
        return {room_id: self.first.state(room_id) for room_id in rooms}

    def joins(self, user: User) -> None:
        assert user.call("POST", f"/_matrix/client/v3/join/{q(self.space_id)}", {})[0] == 200
        rooms = {self.space_id, *self.channels.values()}
        wait_for("the member everywhere", lambda: rooms <= user.joined_rooms() or None)

    def acts(self, action: str, user: User) -> None:
        path = f"/_matrix/client/v3/rooms/{q(self.space_id)}/{action}"
        assert self.admin.call("POST", path, {"user_id": user.user_id})[0] == 200

    def writes(self, user: User, event_type: str, content: Any, state_key: str = "") -> None:
        status, body = user.put_state(self.space_id, event_type, state_key, content)
        assert status == 200, body

    def levels_are(self, users: dict[str, int]) -> None:
        wait_for(
            "the levels", lambda: self.space[(plan.PL, "")]["content"]["users"] == users or None
        )

    def rule_is(self, rule: str) -> None:
        def holds_now() -> bool | None:
            return self.space[(plan.JOIN_RULES, "")]["content"]["join_rule"] == rule or None

        wait_for("the join rule", holds_now)

    def late(self, user: User, **content: str) -> str:
        """The server of ``far`` sends an event which follows the last one that it knows of."""
        event = {
            "type": plan.MEMBER,
            "room_id": self.space_id,
            "sender": user.user_id,
            "state_key": user.user_id,
            "content": {"membership": "join", **content},
        }
        status, body = self.synapse.request(
            "POST", late_events.PATH, {"event": event, "follows": [self.known]}
        )
        assert status == 200, body
        return str(body["event_id"])

    def closing(self, dissolves_ts: int | None) -> None:
        """An operator closes the community, or takes that back."""
        body = {"space_id": self.space_id, "dissolves_ts": dissolves_ts}
        status, answer = self.synapse.request("POST", closings.PATH, body)
        assert status == 200, answer


def inside(room: State) -> set[str]:
    return {
        user
        for (kind, user), event in room.items()
        if kind == plan.MEMBER and event["content"]["membership"] == "join"
    }


def holds(room: State) -> dict[tuple[str, str], str]:
    """The event for each key."""
    return {key: event["event_id"] for key, event in room.items()}


def ids(room: State) -> dict[tuple[str, str], str]:
    """The same without the levels, which are said once more."""
    return {key: event_id for key, event_id in holds(room).items() if key != (plan.PL, "")}


def says(room: State) -> State:
    """The content for each key, without why it was written, and without how far the
    reconciler is."""
    return {
        key: {k: v for k, v in event["content"].items() if k != ev.CAUSE_FIELD}
        for key, event in room.items()
        if key != (ev.STATUS, "")
    }


def said_again(space: State, late: str) -> State | None:
    """The space, once an event of its server has joined the two sides again."""
    levels = space[(plan.PL, "")]
    if levels["content"].get(ev.CAUSE_FIELD) != ev.cause(late):
        return None
    assert levels["sender"] == SERVICE
    return space


@pytest.mark.parametrize("join_mode", ["open", "approval", "invite"])
def test_a_late_event_changes_nothing_that_was_decided(
    synapse: Synapse, communities: dict[str, HandedOn], join_mode: str
) -> None:
    community = communities[join_mode]
    space_id, decided = community.space_id, community.decided
    on, off = Phone(community.owner), Phone(community.stays)
    while on.read(timeout_ms=200):
        pass
    with ThreadPoolExecutor(1) as pool:
        waits = pool.submit(on.read, timeout_ms=20_000)
        time.sleep(0.2)
        late = community.late(community.far, displayname="又连上了")
        space = wait_for("everything back", lambda: said_again(community.space, late))
        assert waits.result(timeout=5)
    levels, before = (state[(plan.PL, "")]["content"] for state in (space, decided[space_id]))
    assert {**levels, ev.CAUSE_FIELD: None} == {**before, ev.CAUSE_FIELD: None}
    # What a member is called is their own business: that is the only difference. The service
    # account has come in again by a rule that only one side knew.
    others = {(plan.MEMBER, community.far.user_id): late}
    if join_mode == "invite":
        others[(plan.MEMBER, SERVICE)] = space[(plan.MEMBER, SERVICE)]["event_id"]
    assert ids(space) == {**ids(decided[space_id]), **others}
    # Nothing followed from it in the channels, then or later.
    time.sleep(2 * MIN_PRICE_MS / 1000)
    now = community.everywhere()
    assert holds(now.pop(space_id)) == holds(space)
    for room_id, room in now.items():
        assert holds(room) == holds(decided[room_id])
    # Apps learn of it, whether they were on meanwhile or not.
    for phone in (on, off):
        phone.read()
        assert phone.rooms[space_id] == holds(space)
    assert module_errors(synapse) == []


def test_late_events_in_a_row_change_nothing_either(
    synapse: Synapse, communities: dict[str, HandedOn]
) -> None:
    """And nobody is in who comes in by what held when their server was last heard of."""
    community = communities["row"]
    newcomer = login(synapse, "newcomer-row")
    decided = ids(community.decided[community.space_id])
    late = community.late(newcomer)
    for name in ("一", "二", "三"):
        late = community.late(community.far, displayname=name)

    def back() -> bool | None:
        space = ids(community.space)
        came = space.pop((plan.MEMBER, newcomer.user_id), None)
        if came is not None and community.space_id in newcomer.joined_rooms():
            return None
        return space == {**decided, (plan.MEMBER, community.far.user_id): late} or None

    wait_for("everything back", back)
    time.sleep(2 * MIN_PRICE_MS / 1000)
    assert back()
    for room_id in community.channels.values():
        assert holds(community.first.state(room_id)) == holds(community.decided[room_id])
    assert module_errors(synapse) == []


def test_a_frozen_community_stays_frozen_and_is_given_back_as_it_was(
    synapse: Synapse, communities: dict[str, HandedOn]
) -> None:
    """While it is frozen nobody may come in, and most came in while everybody could."""
    community = communities["closed"]
    space_id, decided = community.space_id, community.decided
    member = (plan.MEMBER, community.far.user_id)
    dissolves_ts = int(time.time() * 1000) + 7 * ev.DAY_MS
    community.closing(dissolves_ts)
    community.rule_is("invite")
    frozen = wait_for("the end of the last pass", community.quiet)
    late = community.late(community.far, displayname="又连上了")
    space = wait_for("everything back", lambda: said_again(community.space, late))
    assert space[(ev.FROZEN, "")]["content"] == ev.Frozen(dissolves_ts).content()
    assert ids(space) == {**ids(frozen[space_id]), member: late}
    time.sleep(2 * MIN_PRICE_MS / 1000)
    for room_id in community.channels.values():
        assert holds(community.first.state(room_id)) == holds(frozen[room_id])

    # The operator takes it back just when the next one comes.
    community.late(community.far, displayname="又断了一次")
    community.closing(None)
    expected = {room_id: says(room) for room_id, room in decided.items()}
    expected[space_id][(ev.FROZEN, "")] = ev.NOT_FROZEN.content()
    expected[space_id][member] = {"membership": "join", "displayname": "又断了一次"}

    def given_back() -> bool | None:
        now = community.everywhere()
        return {room_id: says(room) for room_id, room in now.items()} == expected or None

    wait_for("all of it given back", given_back)
    time.sleep(2 * MIN_PRICE_MS / 1000)
    assert given_back()
    assert module_errors(synapse) == []


def test_the_log_says_which_event_it_was_and_not_whose(synapse: Synapse) -> None:
    lines = [line for line in synapse.log.read_text().splitlines() if "took back" in line]
    assert len(lines) >= 4
    for line in lines:
        assert " WARNING event $" in line and SERVER_NAME not in line and "!" not in line


def test_who_applies_just_as_they_are_banned_is_told(synapse: Synapse) -> None:
    """Their application is there, and by the state of the room they are banned."""
    owner, ann = login(synapse, "owner-vain"), login(synapse, "ann-vain")
    phone = Phone(ann)
    space_id, _ = create(owner, join_mode="approval")
    path = f"/_matrix/client/v3/rooms/{q(space_id)}"
    _, latest = owner.call("GET", f"{path}/messages?dir=b&limit=1")
    status, answer = owner.call("POST", f"{path}/ban", {"user_id": ann.user_id, "reason": "广告"})
    assert status == 200, answer
    member = {"type": plan.MEMBER, "sender": ann.user_id, "state_key": ann.user_id}
    event = {**member, "room_id": space_id, "content": {"membership": "knock"}}
    follows = [latest["chunk"][0]["event_id"]]
    asked = {"event": event, "follows": follows}
    status, answer = synapse.request("POST", late_events.PATH, asked)
    assert status == 200, answer
    ban = owner.state(space_id)[(plan.MEMBER, ann.user_id)]
    assert ban["content"]["membership"] == "ban"

    def told() -> list[dict[str, Any]] | None:
        phone.read(timeout_ms=1000)
        return phone.messages or None

    [message] = wait_for("the answer", told)
    assert message["type"] == ev.APPLICATION_CLOSED
    said = message["content"]
    assert (said["outcome"], said["event_id"]) == ("banned", ban["event_id"])
    assert (said["ts"], said["reason"]) == (ban["origin_server_ts"], "广告")
    assert module_errors(synapse) == []
