# SPDX-License-Identifier: AGPL-3.0-only
"""The server's DM rules (``dm.rules``) through Synapse's callbacks, on a fake server.

On a real Synapse: tests/integration/test_dm.py; across two servers in the
development environment: tests/e2e/wp1/dm_rules.py.
"""

from __future__ import annotations

import logging
from typing import Any

import pytest
from synapse.api.errors import Codes, SynapseError
from synapse.api.room_versions import RoomVersions
from synapse.events import make_event_from_dict

from tests.dm.fakes import (
    HERE,
    MEGOLM,
    NOT_SPAM,
    SERVICE,
    THERE,
    CountingChecker,
    FakeEvent,
    Server,
    dm_body,
)
from usir_synapse.common import registry
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.testing import FakePolicy, resolve
from usir_synapse.dm.rules import NUDGE_WINDOW_MS, RECHECK_MS, REQUEST_WINDOW_MS
from usir_synapse.governance.usage import DAY_MS, HOUR_MS
from usir_synapse_dev.module import DmRules

ALICE = f"@alice:{HERE}"
CAROL = f"@carol:{HERE}"
DAVE = f"@dave:{HERE}"
BOB = f"@bob:{THERE}"
ERIN = f"@erin:{THERE}"
SPACE = f"!space:{HERE}"
CHANNEL = f"!channel:{HERE}"


def refused(code: str, **params: Any) -> tuple[Codes, dict[str, Any]]:
    return Codes.FORBIDDEN, {"errcode": code, **params}


@pytest.fixture
def server() -> Server:
    s = Server(
        communities={
            SPACE: RoomClass(RoomKind.SPACE, space_id=SPACE),
            CHANNEL: RoomClass(RoomKind.CHAT, space_id=SPACE, channel_key="general"),
        }
    )
    s.checker = CountingChecker()  # type: ignore[attr-defined]
    s.module.ctx.usage.install(s.checker, owner="test")  # type: ignore[attr-defined]
    return s


def checks(server: Server) -> list[tuple[str, str, dict[str, Any]]]:
    return server.checker.checks  # type: ignore[attr-defined,no-any-return]


def switch(server: Server, **values: bool) -> DmRules:
    """The development package's switch, as usir_synapse_dev provides it."""
    rules = registry.lookup(server.api, registry.DM_RULES)  # type: ignore[arg-type]
    if rules is None:
        rules = DmRules(rooms=True, two_person=True)
        registry.provide(server.api, registry.DM_RULES, rules)  # type: ignore[arg-type]
    for name, value in values.items():
        setattr(rules, name, value)
    return rules


def dm(server: Server, creator: str = ALICE, invitee: str = BOB) -> str:
    answer, room_id = server.create(creator, dm_body(invitee))
    assert answer == NOT_SPAM and room_id is not None
    return room_id


# -- creating rooms -------------------------------------------------------------------


def test_a_dm_is_created_and_counted_once(server: Server) -> None:
    room_id = dm(server)
    assert server.membership(BOB, room_id) == "invite"
    assert checks(server) == [(ALICE, "dm.request", {})]
    kind = resolve(server.module.ctx.rooms.classify(room_id, remote=True))
    assert kind == RoomClass(RoomKind.DM)


@pytest.mark.parametrize(
    "body",
    [
        {"preset": "public_chat", "name": "x"},
        {"preset": "private_chat"},
        {"invite": [BOB], "preset": "private_chat"},
        dm_body(BOB, creation_content={"type": "m.space"}),
        dm_body(BOB, visibility="public"),
        {**dm_body(BOB), "invite": [BOB, CAROL]},
    ],
)
def test_ordinary_accounts_create_dms_only(server: Server, body: dict[str, Any]) -> None:
    answer, room_id = server.create(ALICE, body)
    assert answer == refused("USIR_DM_TEMPLATE_REQUIRED") and room_id is None
    assert checks(server) == []


def test_the_service_account_and_admins_create_any_room(server: Server) -> None:
    assert server.create(SERVICE, {"preset": "public_chat"})[0] == NOT_SPAM
    # Synapse does not ask for admins, except when they upgrade a room.
    server.api.admins.add(DAVE)
    upgrade = {"creation_content": {"predecessor": {"room_id": "!old:x"}}, "initial_state": []}
    assert server.ask("user_may_create_room", DAVE, upgrade) == NOT_SPAM
    assert server.ask("user_may_create_room", ALICE, upgrade) == refused(
        "USIR_DM_TEMPLATE_REQUIRED"
    )
    assert checks(server) == []


def test_without_the_room_rule_any_room_goes_and_only_dms_count(server: Server) -> None:
    switch(server, rooms=False)
    assert server.create(ALICE, {"preset": "public_chat"})[0] == NOT_SPAM
    assert checks(server) == []
    dm(server)
    assert checks(server) == [(ALICE, "dm.request", {})]


def test_a_dm_with_a_blocked_server_is_refused_before_the_room_exists(server: Server) -> None:
    policy = FakePolicy()
    policy.blocked_servers.add(THERE)
    server.module.ctx.policy.install(policy, owner="test")
    answer, room_id = server.create(ALICE, dm_body(BOB))
    assert answer == refused("USIR_GOVERNANCE_SERVER_BLOCKED") and room_id is None
    assert checks(server) == []
    dm(server, invitee=CAROL)


def test_so_is_one_with_a_server_met_for_the_first_time(server: Server) -> None:
    # It turns out not to work with this one, which the policy learns by asking it.
    policy = FakePolicy()
    policy.strange_servers.add(THERE)
    server.module.ctx.policy.install(policy, owner="test")
    # Over the limit nobody is asked, so an account cannot have this server ask others.
    server.checker.refusing["dm.request"] = 1234  # type: ignore[attr-defined]
    answer, room_id = server.create(ALICE, dm_body(BOB))
    assert answer == refused("USIR_DM_REQUEST_LIMIT_EXCEEDED", retry_in_ms=1234)
    assert room_id is None and policy.strange_servers == {THERE}
    server.checker.refusing.clear()  # type: ignore[attr-defined]
    # The first time it is counted, from then on refused from memory and not counted.
    for _ in range(2):
        answer, room_id = server.create(ALICE, dm_body(BOB))
        assert answer == refused("USIR_GOVERNANCE_SERVER_BLOCKED") and room_id is None
        assert checks(server) == [(ALICE, "dm.request", {})]


def test_too_many_dm_requests(server: Server) -> None:
    server.checker.refusing["dm.request"] = 1234  # type: ignore[attr-defined]
    answer, room_id = server.create(ALICE, dm_body(BOB))
    assert answer == refused("USIR_DM_REQUEST_LIMIT_EXCEEDED", retry_in_ms=1234)
    assert room_id is None
    # A check that knows no retry time: the whole window, after which it counts anew.
    server.checker.refusing["dm.request"] = None  # type: ignore[attr-defined]
    answer, _ = server.create(ALICE, dm_body(BOB))
    assert answer == refused("USIR_DM_REQUEST_LIMIT_EXCEEDED", retry_in_ms=REQUEST_WINDOW_MS)
    assert REQUEST_WINDOW_MS == DAY_MS and NUDGE_WINDOW_MS == HOUR_MS


def test_a_suspended_account_gets_the_checks_answer(server: Server) -> None:
    class Suspended:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            raise SynapseError(403, "suspended", Codes.USER_ACCOUNT_SUSPENDED)

    server.module.ctx.usage._checker = Suspended()  # type: ignore[assignment]
    with pytest.raises(SynapseError) as raised:
        server.create(ALICE, dm_body(BOB))
    assert raised.value.errcode == Codes.USER_ACCOUNT_SUSPENDED


# -- two accounts -----------------------------------------------------------------------


def test_no_third_account_is_invited(server: Server) -> None:
    room_id = dm(server)
    assert server.invite(ALICE, CAROL, room_id) == refused("USIR_DM_THIRD_ACCOUNT")
    assert server.invite(ALICE, ERIN, room_id) == refused("USIR_DM_THIRD_ACCOUNT")
    assert server.join(BOB.replace(THERE, HERE), room_id) == refused("USIR_DM_THIRD_ACCOUNT")
    # Leaving does not free a place: a DM never has had more than two accounts.
    server.join(BOB, room_id)
    server.leave(BOB, room_id)
    assert server.invite(ALICE, CAROL, room_id) == refused("USIR_DM_THIRD_ACCOUNT")
    assert server.membership(CAROL, room_id) is None


def test_inviting_the_other_account_again_is_a_dm_request(server: Server) -> None:
    room_id = dm(server)
    server.leave(BOB, room_id)  # declined
    assert server.invite(ALICE, BOB, room_id) == NOT_SPAM
    assert checks(server) == [(ALICE, "dm.request", {}), (ALICE, "dm.request", {})]
    server.leave(BOB, room_id)
    server.checker.refusing["dm.request"] = 60_000  # type: ignore[attr-defined]
    assert server.invite(ALICE, BOB, room_id) == refused(
        "USIR_DM_REQUEST_LIMIT_EXCEEDED", retry_in_ms=60_000
    )


def test_invites_into_other_rooms_are_not_dm_requests(server: Server) -> None:
    switch(server, rooms=False)
    _, room_id = server.create(ALICE, {"preset": "private_chat"})
    assert room_id is not None
    assert server.invite(ALICE, BOB, room_id) == NOT_SPAM
    assert server.invite(ALICE, CAROL, room_id) == NOT_SPAM
    assert checks(server) == []


def test_without_the_two_account_rule_a_third_account_comes_in(server: Server) -> None:
    room_id = dm(server)
    switch(server, two_person=False)
    assert server.invite(ALICE, CAROL, room_id) == NOT_SPAM
    assert server.join(CAROL, room_id) == NOT_SPAM
    switch(server, two_person=True)
    assert server.invite(ALICE, DAVE, room_id) == refused("USIR_DM_THIRD_ACCOUNT")


def test_a_third_account_invited_by_the_other_server_cannot_join(server: Server) -> None:
    room_id = dm(server)
    server.join(BOB, room_id)
    # Bob's server (or a modified app there) invites one of this server's users.
    invite = FakeEvent(room_id, "m.room.member", BOB, {"membership": "invite"}, CAROL)
    assert server.federated_invite(invite) == refused("USIR_DM_THIRD_ACCOUNT")
    server.remote(invite)
    assert server.join(CAROL, room_id) == refused("USIR_DM_THIRD_ACCOUNT")


# -- which rooms this server's users join ---------------------------------------------


def test_users_join_dms_and_community_rooms(server: Server) -> None:
    room_id = dm(server, invitee=CAROL)
    assert server.join(CAROL, room_id) == NOT_SPAM
    for community_room in (SPACE, CHANNEL):
        server.api.rooms[community_room] = {}
        server.persist(
            server.state_event(community_room, "m.room.create", SERVICE, {"type": "m.space"})
        )
        assert server.join(DAVE, community_room) == NOT_SPAM


def test_users_do_not_join_other_rooms(server: Server) -> None:
    switch(server, rooms=False)
    _, room_id = server.create(ALICE, {"preset": "public_chat"})
    assert room_id is not None
    switch(server, rooms=True)
    assert server.join(CAROL, room_id) == refused("USIR_ROOM_NOT_ALLOWED")
    switch(server, rooms=False)
    assert server.join(CAROL, room_id) == NOT_SPAM


def test_a_room_unknown_before_the_join_is_checked_after_it(server: Server) -> None:
    # A DM of another server: kept.
    room_id = server.remote_room(BOB, members=[CAROL])
    assert server.join(CAROL, room_id) == NOT_SPAM
    server.advance(RECHECK_MS + 1)
    assert server.membership(CAROL, room_id) == "join"
    # Any other room of another server: left once it is still no DM or community
    # room on the second look.
    other = server.remote_room(BOB, dm=False)
    assert server.join(CAROL, other) == NOT_SPAM
    server.advance(1)
    assert server.membership(CAROL, other) == "join"
    server.advance(RECHECK_MS)
    assert server.membership(CAROL, other) == "leave"


def test_a_community_room_known_late_after_the_join_is_kept(server: Server) -> None:
    other = server.remote_room(ERIN, dm=False)
    assert server.join(CAROL, other) == NOT_SPAM
    server.advance(1)
    # WP2's classifier of other servers' rooms knows it on the second look.
    server.communities[other] = RoomClass(RoomKind.SPACE, space_id=other)
    server.advance(RECHECK_MS)
    assert server.membership(CAROL, other) == "join"


def test_a_dm_of_another_server_with_a_third_account_is_left_at_once(server: Server) -> None:
    room_id = server.remote_room(BOB, members=[ERIN, CAROL])
    assert server.join(CAROL, room_id) == NOT_SPAM
    server.advance(1)
    assert server.membership(CAROL, room_id) == "leave"


def test_without_the_room_rule_unknown_rooms_are_kept(server: Server) -> None:
    switch(server, rooms=False)
    other = server.remote_room(BOB, dm=False)
    assert server.join(CAROL, other) == NOT_SPAM
    server.advance(RECHECK_MS + 1)
    assert server.membership(CAROL, other) == "join"


def test_the_service_account_is_not_checked(server: Server) -> None:
    other = server.remote_room(BOB, dm=False)
    assert server.join(SERVICE, other) == NOT_SPAM
    server.advance(RECHECK_MS + 1)
    assert server.membership(SERVICE, other) == "join"


def test_the_logs_name_no_account_or_room(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG, logger="usir_synapse.dm")
    other = server.remote_room(BOB, dm=False)
    server.join(CAROL, other)
    server.advance(1)
    server.advance(RECHECK_MS)
    assert server.membership(CAROL, other) == "leave"
    broken = server.remote_room(BOB, dm=False)
    server.join(DAVE, broken)

    async def fail(room_id: str, *args: Any, **kwargs: Any) -> Any:
        raise RuntimeError(f"no state for {room_id} and {DAVE}")

    server.api.get_room_state = fail  # type: ignore[method-assign]
    server.advance(1)
    messages = [record.getMessage() for record in caplog.records]
    assert "a user of this server left a room that the DM rules do not allow" in messages
    assert "could not check a join against the DM rules: RuntimeError" in messages
    for record in caplog.records:
        assert record.exc_info is None
        assert not any(mark in record.getMessage() for mark in ("@", "!", HERE, THERE))


# -- invites from other servers ---------------------------------------------------------


def test_invites_from_other_servers_by_the_state_they_carry(server: Server) -> None:
    remote_dm = server.remote_room(BOB)
    assert server.federated_invite(server.invite_from_elsewhere(remote_dm, BOB, CAROL)) == NOT_SPAM
    service = f"@usir-service:{THERE}"
    space = server.remote_room(
        service,
        dm=False,
        creation={"type": "m.space"},
        extra=[("org.usir.community", "", {"v": 1})],
    )
    assert server.federated_invite(server.invite_from_elsewhere(space, service, CAROL)) == NOT_SPAM
    channel = server.remote_room(service, dm=False, extra=[("org.usir.channel", "", {"v": 1})])
    assert (
        server.federated_invite(server.invite_from_elsewhere(channel, service, CAROL)) == NOT_SPAM
    )
    other = server.remote_room(BOB, dm=False)
    invite = server.invite_from_elsewhere(other, BOB, CAROL)
    assert server.federated_invite(invite) == refused("USIR_ROOM_NOT_ALLOWED")
    switch(server, rooms=False)
    assert server.federated_invite(invite) == NOT_SPAM


def test_an_invite_in_synapses_own_event_class(server: Server) -> None:
    """As Synapse 1.167 hands the invite over: in its own (Rust) event class, whose
    ``unsigned`` is no ``Mapping`` and whose content is no ``dict``."""

    def invite(room_id: str) -> Any:
        event = {
            "room_id": room_id,
            "type": "m.room.member",
            "sender": BOB,
            "state_key": CAROL,
            "content": {"membership": "invite"},
            "depth": 5,
            "auth_events": [],
            "prev_events": [],
            "origin_server_ts": 0,
            "hashes": {"sha256": "x"},
            "signatures": {},
            "unsigned": {"invite_room_state": server.stripped(room_id)},
        }
        return make_event_from_dict(event, RoomVersions.V10)

    assert server.federated_invite(invite(server.remote_room(BOB))) == NOT_SPAM
    other = server.remote_room(BOB, dm=False)
    assert server.federated_invite(invite(other)) == refused("USIR_ROOM_NOT_ALLOWED")


def test_an_invite_without_state_is_refused(server: Server) -> None:
    invite = FakeEvent(f"!x:{THERE}", "m.room.member", BOB, {"membership": "invite"}, CAROL)
    assert server.federated_invite(invite) == refused("USIR_ROOM_NOT_ALLOWED")
    invite.unsigned["invite_room_state"] = "nonsense"
    assert server.federated_invite(invite) == refused("USIR_ROOM_NOT_ALLOWED")


# -- state that breaks a DM -------------------------------------------------------------


@pytest.mark.parametrize(
    ("event_type", "content", "key"),
    [
        ("m.room.join_rules", {"join_rule": "public"}, ""),
        ("m.room.encryption", {"algorithm": "x"}, ""),
        ("m.room.history_visibility", {"history_visibility": "world_readable"}, ""),
        ("org.usir.dm", {"v": 0}, ""),
        ("m.space.parent", {"via": [HERE]}, SPACE),
        ("org.usir.channel", {"v": 1}, ""),
        ("org.usir.community", {"v": 1}, ""),
    ],
)
def test_users_do_not_break_a_dm(
    server: Server, event_type: str, content: dict[str, Any], key: str
) -> None:
    room_id = dm(server, invitee=CAROL)
    server.join(CAROL, room_id)
    for sender in (ALICE, CAROL):
        with pytest.raises(UsirError) as raised:
            server.send(sender, room_id, event_type, content, key)
        assert (raised.value.code, raised.value.errcode) == (403, "USIR_DM_TEMPLATE_REQUIRED")
    switch(server, rooms=False)
    assert server.send(ALICE, room_id, event_type, content, key)


def test_state_that_keeps_a_dm(server: Server) -> None:
    room_id = dm(server, invitee=CAROL)
    server.join(CAROL, room_id)
    assert server.send(ALICE, room_id, "m.room.name", {"name": "us"}, "")
    assert server.send(ALICE, room_id, "m.room.encryption", {"algorithm": MEGOLM}, "")
    assert server.send(ALICE, room_id, "org.usir.dm", {"v": 2}, "")
    assert server.send(CAROL, room_id, "m.room.join_rules", {"join_rule": "invite"}, "")
    with pytest.raises(UsirError):
        server.send(CAROL, room_id, "org.usir.dm", {"v": 1}, "")  # not the creator


def test_the_rules_do_not_touch_other_rooms_or_other_servers(server: Server) -> None:
    switch(server, rooms=False)
    _, room_id = server.create(ALICE, {"preset": "private_chat"})
    assert room_id is not None
    switch(server, rooms=True)
    assert server.send(ALICE, room_id, "m.room.join_rules", {"join_rule": "public"}, "")
    remote_dm = server.remote_room(BOB, members=[CAROL])
    server.join(CAROL, remote_dm)
    public = FakeEvent(remote_dm, "m.room.join_rules", BOB, {"join_rule": "public"}, "")
    assert server.allowed(public)  # their server's to stop


# -- nudges ------------------------------------------------------------------------------


def test_a_nudge_counts_towards_the_other_account(server: Server) -> None:
    room_id = dm(server)
    server.join(BOB, room_id)
    assert server.send(ALICE, room_id, "org.usir.dm.nudge", {"v": 1})
    assert checks(server)[-1] == (ALICE, "dm.nudge", {"target": BOB})
    server.checker.refusing["dm.nudge"] = 5000  # type: ignore[attr-defined]
    with pytest.raises(UsirError) as raised:
        server.send(ALICE, room_id, "org.usir.dm.nudge", {"v": 1})
    assert (raised.value.code, raised.value.errcode) == (403, "USIR_DM_NUDGE_LIMIT_EXCEEDED")
    assert raised.value.params == {"retry_in_ms": 5000}
    server.checker.refusing["dm.nudge"] = None  # type: ignore[attr-defined]
    with pytest.raises(UsirError) as raised:
        server.send(ALICE, room_id, "org.usir.dm.nudge", {"v": 1})
    assert raised.value.params == {"retry_in_ms": NUDGE_WINDOW_MS}


def test_nudges_go_into_dms_only(server: Server) -> None:
    switch(server, rooms=False)
    _, room_id = server.create(ALICE, {"preset": "private_chat", "invite": [BOB, CAROL]})
    assert room_id is not None
    assert not server.send(ALICE, room_id, "org.usir.dm.nudge", {"v": 1})
    assert checks(server) == []


def test_nudges_of_other_servers_are_theirs_to_count(server: Server) -> None:
    room_id = dm(server)
    server.join(BOB, room_id)
    nudge = FakeEvent(room_id, "org.usir.dm.nudge", BOB, {"v": 1})
    assert server.allowed(nudge)
    assert checks(server) == [(ALICE, "dm.request", {})]


# -- the kind of a room -------------------------------------------------------------------


def test_the_kind_follows_the_state(server: Server) -> None:
    room_id = dm(server, invitee=CAROL)
    kinds = server.module.ctx.rooms
    assert resolve(kinds.classify(room_id)) == RoomClass(RoomKind.DM)
    # The creator's own server could rewrite the marker; the kind changes at once.
    server.remote(FakeEvent(room_id, "org.usir.dm", ALICE, {"v": "x"}, ""))
    assert resolve(kinds.classify(room_id)).kind is RoomKind.NONE
    server.remote(FakeEvent(room_id, "org.usir.dm", ALICE, {"v": 1}, ""))
    assert resolve(kinds.classify(room_id)) == RoomClass(RoomKind.DM)
    assert resolve(kinds.classify(SPACE)).kind is RoomKind.SPACE


# -- the devices of someone on another server -------------------------------------------------


def joins(user_id: str, room_id: str) -> FakeEvent:
    return FakeEvent(room_id, "m.room.member", user_id, {"membership": "join"}, user_id)


def test_the_devices_of_the_other_are_asked_for_anew(server: Server) -> None:
    lists = server.api.device_lists
    lists.current = {BOB, ERIN}
    room_id = dm(server)  # ALICE invites BOB
    assert lists.current == {ERIN}
    lists.current.add(BOB)  # an app asked
    server.remote(joins(BOB, room_id))
    assert lists.current == {ERIN}


def test_they_are_marked_before_the_invite_is_made(server: Server) -> None:
    """Synapse answers the app without waiting for ``on_new_event``."""
    lists = server.api.device_lists
    lists.current = {BOB}
    server.api.module_callbacks["on_new_event"].clear()
    room_id = dm(server)
    assert lists.current == set()
    lists.current = {BOB, ERIN}
    assert server.invite(ALICE, BOB, room_id) == NOT_SPAM  # asks again
    assert lists.current == {ERIN}
    # A refused invite marks nobody.
    assert server.invite(ALICE, ERIN, room_id) == refused("USIR_DM_THIRD_ACCOUNT")
    server.checker.refusing["dm.request"] = 1000  # type: ignore[attr-defined]
    lists.current = {BOB, ERIN}
    assert server.invite(ALICE, BOB, room_id) != NOT_SPAM
    assert lists.current == {BOB, ERIN}


def test_whom_another_server_invites_is_not_asked_for(server: Server) -> None:
    """Else an account here, in a DM with its own account elsewhere, could have this
    server ask anyone's: one question per invite."""
    lists = server.api.device_lists
    room_id = dm(server)
    server.remote(joins(BOB, room_id))
    lists.current = {BOB, ERIN}
    event = FakeEvent(room_id, "m.room.member", BOB, {"membership": "invite"}, ERIN)
    server.remote(event)  # BOB's server lets it out
    assert lists.current == {ERIN}


def test_so_are_those_of_who_started_a_dm_from_elsewhere(server: Server) -> None:
    lists = server.api.device_lists
    lists.current = {BOB, ERIN}
    room_id = server.remote_room(BOB, members=[CAROL])
    assert server.federated_invite(server.invite_from_elsewhere(room_id, BOB, CAROL)) == NOT_SPAM
    assert lists.current == {ERIN}
    lists.current.add(BOB)
    server.join(CAROL, room_id)  # right after the invite: the room was not known then
    assert lists.current == {ERIN}


def test_other_rooms_leave_the_lists_alone(server: Server) -> None:
    lists = server.api.device_lists
    lists.current = {BOB, ERIN}
    server.remote(joins(BOB, CHANNEL))
    channel = server.remote_room(ERIN, dm=False, extra=[("org.usir.channel", "", {"v": 1})])
    assert server.federated_invite(server.invite_from_elsewhere(channel, ERIN, CAROL)) == NOT_SPAM
    server.join(CAROL, channel)
    server.leave(BOB, dm(server, invitee=DAVE))
    assert lists.current == {BOB, ERIN}


def test_a_join_is_checked_also_when_the_devices_cannot_be(
    server: Server, caplog: pytest.LogCaptureFixture
) -> None:
    async def fail(user_ids: Any) -> Any:
        raise RuntimeError(f"no connection for {BOB}")

    server.api.device_lists.get_users_whose_devices_are_cached = fail  # type: ignore[method-assign]
    crowded = server.remote_room(BOB, members=[CAROL, ERIN])
    server.join(CAROL, crowded)
    server.advance(1)
    assert server.membership(CAROL, crowded) == "leave"  # the third account
    errors = [r.getMessage() for r in caplog.records if r.levelno >= logging.ERROR]
    assert errors == ["could not recheck the devices of a DM: RuntimeError"]
    caplog.clear()
    assert server.membership(BOB, dm(server)) == "invite"  # an invite goes out as well
    errors = [r.getMessage() for r in caplog.records if r.levelno >= logging.ERROR]
    assert set(errors) == {"could not recheck the devices of a DM: RuntimeError"}


# -- with WP10's usage check --------------------------------------------------------------


def dm_state(room_id: str, creator: str, other: str) -> dict[tuple[str, str], FakeEvent]:
    events = [
        FakeEvent(room_id, "m.room.create", creator, {}, ""),
        FakeEvent(room_id, "m.room.encryption", creator, {"algorithm": MEGOLM}, ""),
        FakeEvent(room_id, "org.usir.dm", creator, {"v": 1}, ""),
        FakeEvent(room_id, "m.room.member", creator, {"membership": "join"}, creator),
        FakeEvent(room_id, "m.room.member", creator, {"membership": "join"}, other),
    ]
    return {(e.type, str(e.state_key)): e for e in events}


def test_the_limits_of_governance() -> None:
    server = Server(subpackages=("dm", "governance"))
    tunables = {"governance.dm_requests_per_day": 2, "governance.nudges_per_hour": 1}
    resolve(server.module.ctx.tunables.update(tunables))
    rules = server.dm
    for _ in range(2):
        assert resolve(rules.user_may_create_room(ALICE, dm_body(BOB))) == NOT_SPAM
    errcode, fields = resolve(rules.user_may_create_room(ALICE, dm_body(BOB)))
    assert (errcode, fields["errcode"]) == (Codes.FORBIDDEN, "USIR_DM_REQUEST_LIMIT_EXCEEDED")
    assert 0 < fields["retry_in_ms"] <= DAY_MS
    assert resolve(rules.user_may_create_room(CAROL, dm_body(BOB))) == NOT_SPAM
    server.advance(DAY_MS)
    assert resolve(rules.user_may_create_room(ALICE, dm_body(BOB))) == NOT_SPAM

    room_id = server.new_room_id()
    state = dm_state(room_id, ALICE, BOB)
    nudge = FakeEvent(room_id, "org.usir.dm.nudge", ALICE, {"v": 1})
    assert resolve(rules.check_event_allowed(nudge, state)) == (True, None)
    with pytest.raises(UsirError) as raised:
        resolve(rules.check_event_allowed(nudge, state))
    assert raised.value.errcode == "USIR_DM_NUDGE_LIMIT_EXCEEDED"
    assert 0 < raised.value.params["retry_in_ms"] <= HOUR_MS
    # Per contact: another DM of the same account has its own count.
    other = dm_state(room_id, ALICE, ERIN)
    assert resolve(rules.check_event_allowed(nudge, other)) == (True, None)
