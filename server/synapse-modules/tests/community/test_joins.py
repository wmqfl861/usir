# SPDX-License-Identifier: AGPL-3.0-only
"""How many members a community takes, and how many communities an account is in."""

from __future__ import annotations

import json
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest
from jsonschema import Draft202012Validator
from synapse.module_api.errors import SynapseError
from test_reconciler import OWNER, channels, member_join
from wp2_fakes import MEMBER, SERVICE, FakeEvent, RoomServer, Server, start_server

from usir_synapse.common.testing import FakeUser, resolve
from usir_synapse.community import events as ev
from usir_synapse.community.joins import RETRY_MS, UNDO_TRIES

HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
CODE = "USIR_COMMUNITY_LIMIT_EXCEEDED"
CAT = f"@cat:{HS1}"
KEY = f"@k{'b' * 32}:{HS1}"
RITA, SAM, TOM = (f"@{name}:{HS2}" for name in ("rita", "sam", "tom"))
CAUSE_SCHEMA = (
    Path(__file__).resolve().parents[4]
    / "contracts/events/community/field.org.usir.cause.schema.json"
)


def refusal(action: Callable[[], Any]) -> dict[str, Any]:
    """The answer's code, limit and max of an action that is refused."""
    with pytest.raises(SynapseError) as raised:
        action()
    assert raised.value.code == 403
    body = raised.value.error_dict(None)
    return {key: body[key] for key in ("errcode", "limit", "max")}


def exceeded(limit: str, most: int) -> dict[str, Any]:
    return {"errcode": CODE, "limit": limit, "max": most}


def tune(server: Server, **values: Any) -> None:
    changes = {f"community.{key}": value for key, value in values.items()}
    resolve(server.module.ctx.tunables.update(changes))


def change(api: RoomServer, sender: str, target: str, room_id: str, action: str) -> FakeEvent:
    return resolve(api.update_room_membership(sender, target, room_id, action))


def rename(server: Server, user_id: str, space_id: str) -> None:
    """The member takes another display name: a join event that replaces a join."""
    if server.api.is_mine(user_id):
        name = {"displayname": "新名字"}
        resolve(server.api.update_room_membership(user_id, user_id, space_id, "join", name))
    else:
        server.api.remote(user_id, user_id, space_id, "join", displayname="新名字")


def join(server: Server, space_id: str, localpart: str) -> str:
    """One of this server's users joins, and the server has taken note of it."""
    user_id = member_join(server, space_id, localpart)
    server.settle()
    return user_id


def removal(server: Server, user_id: str, room_id: str) -> FakeEvent:
    event = server.api.room(room_id).state[(MEMBER, user_id)]
    assert event.membership == "leave"
    return event


def rows(server: Server, user_id: str) -> list[str]:
    return resolve(server.community.store.joined_spaces(user_id))


# -- the members of a community ----------------------------------------------------------


def test_nobody_from_this_server_joins_or_is_invited_into_a_full_community() -> None:
    server = start_server(**{"community.max_members": 2})
    space_id = server.create_community("owner")
    ann = member_join(server, space_id, "ann")
    full = exceeded("members", 2)
    assert refusal(lambda: member_join(server, space_id, "bea")) == full
    bea = f"@bea:{HS1}"
    assert refusal(lambda: change(server.api, OWNER, bea, space_id, "invite")) == full
    assert server.api.room(space_id).membership(bea) is None
    rename(server, ann, space_id)  # in already
    change(server.api, ann, ann, space_id, "leave")
    member_join(server, space_id, "bea")
    server.settle()
    assert server.api.room(space_id).members() == {SERVICE, OWNER, bea}


def test_who_joins_a_full_community_from_another_server_is_removed_again() -> None:
    server = start_server(**{"community.max_members": 2})
    space_id = server.create_community("owner")
    server.api.remote(RITA, RITA, space_id, "join")
    joined = server.api.remote(SAM, SAM, space_id, "join")
    server.settle()
    space = server.api.room(space_id)
    assert space.members() == {SERVICE, OWNER, RITA}
    event = removal(server, SAM, space_id)
    assert event.sender == SERVICE
    assert event.content[ev.CAUSE_FIELD] == {
        "v": 1,
        "event_id": joined.event_id,
        "error": exceeded("members", 2),
    }
    schema = json.loads(CAUSE_SCHEMA.read_text())["properties"]["error"]
    Draft202012Validator(schema).validate(event.content[ev.CAUSE_FIELD]["error"])


def test_of_joins_at_the_same_moment_the_later_ones_are_undone() -> None:
    server = start_server(**{"community.max_members": 3})
    space_id = server.create_community("owner")
    for user_id in (TOM, SAM, RITA):  # nothing in between: the server looks at all three later
        server.api.remote(user_id, user_id, space_id, "join")
    server.settle()
    assert server.api.room(space_id).members() == {SERVICE, OWNER, TOM, SAM}


def test_a_removed_member_leaves_the_channels_too() -> None:
    server = start_server(**{"community.max_members": 2})
    space_id = server.create_community("owner")
    general = channels(server, space_id)["general"]
    ann = member_join(server, space_id, "ann")
    server.api.remote(SAM, SAM, space_id, "join")
    server.api.remote(SAM, SAM, general, "join")  # quicker than the removal
    server.settle()
    assert removal(server, SAM, general).sender == SERVICE
    assert server.api.room(general).membership(ann) == "join"


def test_lowering_the_limit_removes_nobody() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    ann = member_join(server, space_id, "ann")
    server.api.remote(RITA, RITA, space_id, "join")
    tune(server, max_members=1)
    for user_id in (ann, RITA, OWNER):
        rename(server, user_id, space_id)
    resolve(server.community.full_passes())
    server.settle()
    assert server.api.room(space_id).members() == {SERVICE, OWNER, ann, RITA}
    assert refusal(lambda: member_join(server, space_id, "bea")) == exceeded("members", 1)
    server.api.remote(SAM, SAM, space_id, "join")
    server.settle()
    assert removal(server, SAM, space_id).sender == SERVICE
    # Raised again, it lets people in at once.
    tune(server, max_members=5)
    member_join(server, space_id, "bea")
    server.api.remote(SAM, SAM, space_id, "join")
    server.settle()
    assert server.api.room(space_id).membership(SAM) == "join"


def test_undoing_a_join_is_tried_again() -> None:
    server = start_server(**{"community.max_members": 1})
    space_id = server.create_community("owner")
    failure = (lambda s, t, room, m: t == SAM and m == "kick", SynapseError(500, "busy"))
    server.api.membership_failures.append(failure)
    server.api.remote(SAM, SAM, space_id, "join")
    server.api.advance(0)
    server.api.advance(RETRY_MS - 1)
    assert server.api.room(space_id).membership(SAM) == "join"
    server.api.advance(1)
    assert server.api.room(space_id).membership(SAM) == "leave"
    # It gives up in the end, and does not keep the next one from being removed.
    server.api.membership_failures.extend([failure] * UNDO_TRIES)
    server.api.remote(SAM, SAM, space_id, "join")
    server.settle()
    assert server.api.room(space_id).membership(SAM) == "join"
    server.api.remote(TOM, TOM, space_id, "join")
    server.settle()
    assert server.api.room(space_id).membership(TOM) == "leave"


# -- the communities of an account -------------------------------------------------------


def test_an_account_joins_at_most_so_many_communities() -> None:
    server = start_server(**{"community.max_joined": 2})
    spaces = [server.create_community(f"owner{i}") for i in range(3)]
    for space_id in spaces[:2]:
        join(server, space_id, "cat")
    assert rows(server, CAT) == sorted(spaces[:2])
    full = exceeded("joined_communities", 2)
    assert refusal(lambda: member_join(server, spaces[2], "cat")) == full
    assert refusal(lambda: server.create_community("cat")) == full  # the owner is in it too
    rename(server, CAT, spaces[0])  # in already
    change(server.api, CAT, CAT, spaces[0], "leave")
    server.settle()
    join(server, spaces[2], "cat")
    assert rows(server, CAT) == sorted(spaces[1:])
    # An invitation does not count, and accepting it is a join.
    change(server.api, f"@owner0:{HS1}", CAT, spaces[0], "invite")
    assert refusal(lambda: change(server.api, CAT, CAT, spaces[0], "join")) == full


def test_being_removed_or_banned_makes_room_for_another_community() -> None:
    server = start_server(**{"community.max_joined": 1})
    first, second = (server.create_community(f"owner{i}") for i in range(2))
    join(server, first, "cat")
    change(server.api, f"@owner0:{HS1}", CAT, first, "kick")
    server.settle()
    join(server, second, "cat")
    change(server.api, f"@owner1:{HS1}", CAT, second, "ban")
    server.settle()
    join(server, first, "cat")
    assert rows(server, CAT) == [first]


def test_joining_two_communities_at_the_same_moment_passes_no_limit() -> None:
    server = start_server(**{"community.max_joined": 1})
    first, second = (server.create_community(f"owner{i}") for i in range(2))
    member_join(server, first, "cat")
    member_join(server, second, "cat")  # before the server took note of the first one
    server.settle()
    assert server.api.room(first).membership(CAT) == "join"
    event = removal(server, CAT, second)
    assert event.sender == SERVICE
    assert event.content[ev.CAUSE_FIELD]["error"] == exceeded("joined_communities", 1)
    assert rows(server, CAT) == [first]


def test_dissolving_a_community_makes_room_for_another() -> None:
    server = start_server(**{"community.max_joined": 1})
    space_id = server.create_community("cat")
    server.settle()
    assert refusal(lambda: server.create_community("cat")) == exceeded("joined_communities", 1)
    resolve(server.module.ctx.hooks.close_community(space_id))
    server.settle()
    assert rows(server, CAT) == []
    assert server.create_community("cat") != space_id


def other_servers_communities(server: Server, number: int) -> list[str]:
    """Spaces of another server's communities that ``server`` has a copy of, as after
    one of its users joined."""
    there = start_server(HS2)
    spaces = [there.create_community(f"owner{i}") for i in range(number)]
    server.api.copy_rooms(there.api, spaces)
    return spaces


def test_communities_of_other_servers_count_and_the_first_join_there_is_undone() -> None:
    server = start_server(**{"community.max_joined": 2})
    server.api.login("cat")
    here = server.create_community("owner")
    first, second = other_servers_communities(server, 2)
    join(server, here, "cat")
    server.api.join_copy(CAT, first)
    server.settle()
    assert rows(server, CAT) == sorted([here, first])
    # Nobody from here was in the second one: Synapse asks no module before this join.
    joined = server.api.join_copy(CAT, second)
    server.settle()
    event = next(e for e in reversed(server.api.room(second).timeline) if e.state_key == CAT)
    assert (event.sender, event.membership) == (CAT, "leave")
    assert event.content[ev.CAUSE_FIELD] == {
        "v": 1,
        "event_id": joined.event_id,
        "error": exceeded("joined_communities", 2),
    }
    assert rows(server, CAT) == sorted([here, first])


def test_joining_a_known_community_of_another_server_is_refused_at_the_limit() -> None:
    server = start_server()
    server.api.login("cat")
    dan = f"@dan:{HS1}"
    server.api.login("dan")
    first, second = other_servers_communities(server, 2)
    for space_id in (first, second):
        server.api.join_copy(dan, space_id)
    server.settle()
    tune(server, max_joined=1)
    change(server.api, CAT, CAT, first, "join")
    server.settle()
    full = exceeded("joined_communities", 1)
    assert refusal(lambda: change(server.api, CAT, CAT, second, "join")) == full
    # Who was in both before the limit was lowered stays, also with a new name.
    rename(server, dan, second)
    server.settle()
    assert rows(server, dan) == sorted([first, second])
    assert server.api.room(second).membership(dan) == "join"


def test_rooms_that_are_no_community_do_not_count() -> None:
    server = start_server(**{"community.max_joined": 1})
    server.api.login("cat")
    there = start_server(HS2)
    chat, _ = resolve(there.api.create_room(RITA, {"room_version": "12"}))
    server.api.copy_rooms(there.api, [chat])
    server.api.join_copy(CAT, chat)
    server.settle()
    join(server, server.create_community("owner"), "cat")
    assert server.api.room(chat).membership(CAT) == "join"
    assert len(rows(server, CAT)) == 1


def test_a_new_account_of_the_key_identity_has_the_low_tier() -> None:
    tunables = {"community.max_joined": 10, "community.max_owned": 5}
    server = start_server(subpackages=("community", "governance"), **tunables)
    spaces = [server.create_community(f"owner{i}") for i in range(3)]
    server.api.users[KEY] = FakeUser(creation_ts=server.api.clock.now_ms // 1000)
    localpart = KEY[1:].split(":")[0]
    server.create_community(localpart)  # a fifth of 5 is 1
    refused = refusal(lambda: server.create_community(localpart))
    assert refused == exceeded("owned_communities", 1)
    join(server, spaces[0], localpart)  # a fifth of 10 is 2
    refused = refusal(lambda: member_join(server, spaces[1], localpart))
    assert refused == exceeded("joined_communities", 2)
    server.api.advance(8 * ev.DAY_MS)
    join(server, spaces[1], localpart)
    server.create_community(localpart)


# -- the rows ----------------------------------------------------------------------------


def test_rows_that_are_out_of_date_do_not_keep_an_account_out() -> None:
    server = start_server(**{"community.max_joined": 2})
    server.api.login("cat")
    spaces = [server.create_community(f"owner{i}") for i in range(2)]
    (elsewhere,) = other_servers_communities(server, 1)
    server.api.join_copy(CAT, elsewhere)
    join(server, spaces[0], "cat")
    assert refusal(lambda: member_join(server, spaces[1], "cat"))["max"] == 2
    # The copy of the other server's community went away without a member event.
    del server.api.rooms[elsewhere]
    join(server, spaces[1], "cat")
    assert rows(server, CAT) == sorted(spaces)


def test_a_removal_that_does_not_hold_changes_no_row() -> None:
    """As when whoever bans them loses that right in the same moment."""
    server = start_server()
    space_id = server.create_community("owner")
    join(server, space_id, "cat")
    for membership in ("ban", "leave"):
        server.api.in_vain(CAT, space_id, membership)
        server.settle()
        assert rows(server, CAT) == [space_id]


def test_a_full_pass_corrects_the_rows_of_its_community() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    join(server, space_id, "cat")
    store = server.community.store
    resolve(store.remove_joined(CAT, space_id))  # a crash before the row was written
    resolve(store.add_joined(f"@gone:{HS1}", space_id))  # and one before it was removed
    server.api.remote(RITA, RITA, space_id, "join")
    server = server.restart()
    assert rows(server, CAT) == [space_id] == rows(server, OWNER)
    assert rows(server, f"@gone:{HS1}") == []
    assert rows(server, RITA) == rows(server, SERVICE) == []  # this server's accounts only
