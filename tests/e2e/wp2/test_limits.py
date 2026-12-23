# SPDX-License-Identifier: AGPL-3.0-only
"""The limits of communities (R10-02) that need the second development server.

A server refuses what its own users do with USIR_COMMUNITY_LIMIT_EXCEEDED before it
happens. No server is asked before a member of another server joins a community of its
own, nor before one of its users joins a community on another server through that
server, as they do while their own server has nobody in it or does not have its full
state yet: such a join succeeds and is undone at once, and the leave event names the
limit in ``org.usir.cause`` (``error``). How many are muted at the same time is up to the
community's server as well: what an admin of another server writes beyond that is undone.
"""

from __future__ import annotations

from collections.abc import Iterator
from typing import Any

import pytest

from harness import (
    HS1,
    HS2,
    MEMBER,
    MUTE,
    PL,
    ROLES,
    Homeserver,
    User,
    now_ms,
    q,
    set_tunable,
    wait_for,
)

SETTLE_S = 60


def limit(name: str, most: int) -> dict[str, Any]:
    return {"errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "limit": name, "max": most}


def refused(answer: tuple[int, Any]) -> dict[str, Any]:
    status, body = answer
    assert status == 403, body
    return {key: body.get(key) for key in ("errcode", "limit", "max")}


def joins(user: User, space_id: str) -> None:
    status, body = user.join(space_id, HS1.name)
    assert status == 200, body


def undone(user: User, space_id: str) -> dict[str, Any]:
    """The user's own server shows the user the leave event that undid the join."""

    def left() -> dict[str, Any] | None:
        event = user.state(space_id).get((MEMBER, user.user_id))
        return event if event is not None and event["content"]["membership"] == "leave" else None

    return wait_for("the join undone", left, SETTLE_S)


def preview(user: User, space_id: str) -> dict[str, Any]:
    query = f"server_name={q(HS1.name)}&space_id={q(space_id)}"
    answer = user.ok("GET", f"/_usir/client/v1/communities/preview?{query}")
    return dict(answer)


@pytest.fixture
def two_members() -> Iterator[None]:
    """Communities of hs1 take two members."""
    set_tunable(HS1, "community.max_members", 2)
    try:
        yield
    finally:
        set_tunable(HS1, "community.max_members", None)


@pytest.fixture
def one_community() -> Iterator[None]:
    """Accounts of hs2 are in one community at most."""
    set_tunable(HS2, "community.max_joined", 1)
    try:
        yield
    finally:
        set_tunable(HS2, "community.max_joined", None)


@pytest.fixture
def two_muted() -> Iterator[None]:
    """In communities of hs1, two members can be muted at the same time."""
    set_tunable(HS1, "community.max_muted", 2)
    try:
        yield
    finally:
        set_tunable(HS1, "community.max_muted", None)


@pytest.mark.usefixtures("two_members")
def test_a_full_community_takes_nobody_from_either_server(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community()
    channels = owner.channels(space_id)
    cat, dan = hs2.login(f"cat{stamp}"), hs2.login(f"dan{stamp}")
    joins(cat, space_id)
    wait_for("the member here", lambda: owner.membership(space_id, cat.user_id), SETTLE_S)
    assert preview(dan, space_id)["max_members"] == 2

    here = hs1.login(f"bob{stamp}")
    assert refused(here.join(space_id)) == limit("members", 2)
    assert refused(owner.act(space_id, "invite", here.user_id)) == limit("members", 2)

    joins(dan, space_id)
    removal = undone(dan, space_id)
    assert removal["sender"] == owner.state(space_id)[("m.room.create", "")]["sender"]
    assert removal["content"]["org.usir.cause"]["error"] == limit("members", 2)
    assert owner.membership(space_id, dan.user_id) == "leave"
    for room_id in channels.values():
        assert owner.membership(room_id, dan.user_id) in (None, "leave")
    assert owner.membership(space_id, cat.user_id) == "join"

    # Someone leaves, and there is room again.
    status, body = cat.leave(space_id)
    assert status == 200, body

    def gone() -> bool | None:
        return True if owner.membership(space_id, cat.user_id) == "leave" else None

    wait_for("the member gone here", gone, SETTLE_S)
    status, body = here.join(space_id)
    assert status == 200, body


@pytest.mark.usefixtures("one_community")
def test_an_account_at_its_limit_gets_into_no_community_of_the_other_server(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner = hs1.login(f"owner{stamp}")
    first, second = owner.create_community(), owner.create_community()
    eve, fay = hs2.login(f"eve{stamp}"), hs2.login(f"fay{stamp}")
    joins(eve, first)

    # hs2 has nobody in the second one yet: it learns what this room is with the join.
    joins(eve, second)
    leave = undone(eve, second)
    assert leave["sender"] == eve.user_id
    assert leave["content"]["org.usir.cause"]["error"] == limit("joined_communities", 1)

    def left() -> bool | None:
        return True if owner.membership(second, eve.user_id) == "leave" else None

    wait_for("the leave on the community's server", left, SETTLE_S)
    assert eve.membership(first, eve.user_id) == "join"

    # Now somebody from hs2 is in it, and hs2 refuses the join itself. This request
    # answers once hs2 has the full state: until then a join goes through hs1 as well.
    joins(fay, second)
    fay.ok("GET", f"/_matrix/client/v3/rooms/{q(second)}/joined_members")
    assert refused(eve.join(second, HS1.name)) == limit("joined_communities", 1)
    body = {"v": 1, "name": "第二个", "join_mode": "open"}
    created = eve.call("POST", "/_usir/client/v1/communities", body)
    assert refused(created) == limit("joined_communities", 1)

    status, answer = eve.leave(first)
    assert status == 200, answer

    def room_again() -> bool | None:
        return True if eve.join(second, HS1.name)[0] == 200 else None

    wait_for("room for another community", room_again, SETTLE_S)


@pytest.mark.usefixtures("two_muted")
def test_an_admin_of_the_other_server_mutes_only_as_many_as_the_community_may_have(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community()
    channels = owner.channels(space_id)
    rita = hs2.login(f"rita{stamp}")
    joins(rita, space_id)
    ann, bea, cat = (hs1.login(f"{name}{stamp}") for name in ("ann", "bea", "cat"))
    for user in (ann, bea, cat):
        joins(user, space_id)

    def level(viewer: User, room_id: str, user: User) -> int:
        levels = viewer.content(room_id, PL) or {}
        return int(levels.get("users", {}).get(user.user_id, 0))

    def appoint(*admins: User) -> None:
        content = {"v": 1, "admins": [admin.user_id for admin in admins]}
        status, body = owner.put_state(space_id, ROLES, "", content)
        assert status == 200, body

    def everywhere(user: User, expected: int) -> bool:
        return all(level(owner, room_id, user) == expected for room_id in channels.values())

    until = now_ms() + 3_600_000

    def mute(by: User, user: User) -> tuple[int, Any]:
        return by.put_state(space_id, MUTE, user.state_key, {"v": 1, "until_ts": until})

    wait_for("the member here", lambda: owner.membership(space_id, rita.user_id), SETTLE_S)
    appoint(rita)
    wait_for("an admin on hs2", lambda: level(rita, space_id, rita) == 50, SETTLE_S)
    for user in (ann, bea):
        status, body = mute(rita, user)
        assert status == 200, body
    wait_for("both muted", lambda: everywhere(ann, -1) and everywhere(bea, -1), SETTLE_S)
    assert refused(mute(owner, cat)) == limit("muted_members", 2)

    # hs2 does not know how many another server allows.
    status, body = mute(rita, cat)
    assert status == 200, body
    wait_for(
        "one too many undone, for hs2 as well",
        lambda: all(v.content(space_id, MUTE, cat.state_key) == {} for v in (owner, rita)),
        SETTLE_S,
    )
    assert everywhere(cat, 0) and everywhere(ann, -1) and everywhere(bea, -1)

    # An admin who is dismissed has no say in the channels any more, whatever they wrote.
    appoint()
    wait_for("nobody's admin", lambda: everywhere(rita, 0), SETTLE_S)
