# SPDX-License-Identifier: AGPL-3.0-only
"""GET /_usir/public/v1/listing/{space_id}: the card and the create event (AC1, AC2)."""

from __future__ import annotations

import hashlib
from types import SimpleNamespace
from typing import Any

import pytest
from wp10_directory_fakes import DIRECTORY_URL, SERVER, Server, listing, space_id

from usir_synapse.common.router import Group
from usir_synapse.common.signing import b64url
from usir_synapse.common.testing import resolve
from usir_synapse.directory.asks import Asks
from usir_synapse.directory.listing import (
    AVATAR,
    DISSOLVED,
    FROZEN,
    LISTING,
    MEMBER_COUNT_TTL_MS,
    NAME,
    SETTINGS,
    TOPIC,
    ModuleSpaces,
    SpaceEvent,
    build_card,
    is_listed,
)


def state(**events: dict[str, Any]) -> dict[tuple[str, str], SpaceEvent]:
    types = {
        "name": NAME,
        "topic": TOPIC,
        "avatar": AVATAR,
        "settings": SETTINGS,
        "listing": LISTING,
        "dissolved": DISSOLVED,
        "frozen": FROZEN,
    }
    return {
        (types[k], ""): SpaceEvent(types[k], content, ts)
        for ts, (k, content) in enumerate(events.items(), start=100)
    }


def listed_state(**overrides: dict[str, Any]) -> dict[tuple[str, str], SpaceEvent]:
    events: dict[str, dict[str, Any]] = {
        "name": {"name": "  上海桌游俱乐部 "},
        "topic": {"topic": "周末一起玩"},
        "settings": {"v": 1, "join_mode": "approval"},
        "listing": listing(True),
    }
    events.update(overrides)
    return state(**events)


def test_card_from_the_space_state() -> None:
    sid = space_id(1)
    s = listed_state(avatar={"url": "mxc://hs1.usir.test/abcDEF_123-x"})
    card = build_card(SERVER, sid, s, member_count=42)
    assert card == {
        "server_name": SERVER,
        "space_id": sid,
        "name": "上海桌游俱乐部",
        "description": "周末一起玩",
        "avatar": "mxc://hs1.usir.test/abcDEF_123-x",
        "category": "games",
        "tags": ["桌游", "周末"],
        "lang": "zh-Hans",
        "join_mode": "approval",
        "member_count": 42,
        # The newest of the card's events: the avatar, written last.
        "updated_ts": 104,
    }


def test_card_text_is_cut_to_the_card_limits() -> None:
    s = listed_state(name={"name": "名" * 70}, topic={"topic": "述" * 1200})
    card = build_card(SERVER, space_id(1), s, member_count=1)
    assert card is not None
    assert card["name"] == "名" * 64
    assert card["description"] == "述" * 1000


@pytest.mark.parametrize(
    "overrides",
    [
        {"topic": {"topic": "   "}},
        {"topic": {"m.topic": [{"body": "rich text only"}]}},
        {"avatar": {"url": "https://example.org/a.png"}},
        {"avatar": {"url": "mxc://hs1.usir.test/has/slash"}},
        {"avatar": {"url": "mxc://hs1.usir.test/abc\n"}},
    ],
)
def test_optional_fields_are_left_out_when_unusable(overrides: dict[str, Any]) -> None:
    card = build_card(SERVER, space_id(1), listed_state(**overrides), member_count=1)
    assert card is not None
    assert "avatar" not in card
    if "topic" in overrides:
        assert "description" not in card


def test_a_space_without_a_name_is_served_with_an_empty_one() -> None:
    """The directory refuses it with card_invalid and says so to the submitter."""
    s = listed_state()
    del s[(NAME, "")]
    card = build_card(SERVER, space_id(1), s, member_count=1)
    assert card is not None and card["name"] == ""


def test_a_category_key_is_passed_on_for_the_directory_to_check() -> None:
    """Whether the key is one of its categories is for the directory to say."""
    key = "not_one_of_the_directory_s"
    s = listed_state(listing={**listing(True), "category": key})
    card = build_card(SERVER, space_id(1), s, member_count=1)
    assert card is not None and card["category"] == key


@pytest.mark.parametrize(
    "category",
    ["Not A Key", "Games", "1games", "_games", "games-night", "games\n", "桌游", "a" * 33],
)
def test_a_category_that_is_not_a_key_is_not_listed(category: str) -> None:
    """org.usir.community.listing allows only the directory's key format (#187)."""
    s = listed_state(listing={**listing(True), "category": category})
    assert not is_listed(s)
    assert build_card(SERVER, space_id(1), s, member_count=1) is None


def test_the_longest_category_key_is_listed() -> None:
    s = listed_state(listing={**listing(True), "category": "a" * 32})
    assert is_listed(s)


@pytest.mark.parametrize(
    "overrides",
    [
        {"listing": listing(False)},
        {"listing": {"v": 1, "listed": "yes", "category": "games", "tags": ["a"], "lang": "en"}},
        {"settings": {"v": 1, "join_mode": "invite"}},
        {"settings": {"v": 1}},
        {"dissolved": {"v": 1, "dissolved_ts": 5}},
        {"frozen": {"v": 1, "frozen": True, "dissolves_ts": 5}},
        {"listing": {**listing(True), "lang": "chinese simplified"}},
        {"listing": {**listing(True), "lang": "zh-Hans\n"}},
        {"listing": {**listing(True), "tags": []}},
        {"listing": {**listing(True), "tags": ["a", "b", "c", "d", "e", "f"]}},
        {"listing": {**listing(True), "tags": ["桌游", "桌游"]}},
        {"listing": {**listing(True), "tags": ["长" * 33]}},
        {"listing": {**listing(True), "category": ""}},
        {"listing": {"v": 1, "listed": True, "tags": ["a"], "lang": "en"}},
    ],
)
def test_not_listed(overrides: dict[str, Any]) -> None:
    s = listed_state(**overrides)
    assert not is_listed(s)
    assert build_card(SERVER, space_id(1), s, member_count=1) is None


def test_a_community_that_is_no_longer_being_closed_is_listed_like_any_other() -> None:
    s = listed_state()
    released = {**s, **state(frozen={"v": 1, "frozen": False})}
    assert is_listed(released)
    assert build_card(SERVER, space_id(1), released, 1) == build_card(SERVER, space_id(1), s, 1)


def test_listing_endpoint_serves_card_and_create_event() -> None:
    server = Server()
    sid = server.community(1)
    server.spaces.spaces[sid].members = 7
    status, body = server.get(Group.PUBLIC, f"/listing/{sid}")
    assert status == 200
    assert body["v"] == 1
    assert body["create_event"] == server.spaces.spaces[sid].create_event
    assert body["card"]["space_id"] == sid
    assert body["card"]["server_name"] == SERVER
    assert body["card"]["member_count"] == 7
    assert body["card"]["join_mode"] == "open"


def test_the_listing_shows_whose_the_submissions_are() -> None:
    """The directory tells more to whoever submits with the secret behind this hash."""
    server = Server()
    one, other = server.community(1), server.community(2)
    hashes = [server.get(Group.PUBLIC, f"/listing/{sid}")[1]["ask_sha256"] for sid in (one, other)]
    asks = [resolve(server.directory.asks.of(sid)) for sid in (one, other)]  # type: ignore[union-attr]
    assert [b64url(hashlib.sha256(ask.encode()).digest()) for ask in asks] == hashes
    assert len({*asks, *hashes}) == 4

    # The same after a restart, another one at another directory, and on another server.
    again = Asks(server.api, DIRECTORY_URL)  # type: ignore[arg-type]
    assert resolve(again.of(one)) == asks[0]
    moved = Asks(server.api, "https://directory.elsewhere.test")  # type: ignore[arg-type]
    assert resolve(moved.of(one)) not in asks
    assert resolve(Server().directory.asks.of(one)) not in asks  # type: ignore[union-attr]


def test_listing_endpoint_answers_404_for_everything_else() -> None:
    server = Server()
    unlisted = server.community(2, listed=False)
    invite_only = server.community(3, join_mode="invite")
    dissolved = server.community(4)
    server.dissolve(dissolved)
    frozen = server.community(7)
    server.freeze(frozen)
    listed = server.community(6)
    remote = space_id(5)
    server.spaces.add(remote)  # a listed space this server knows but did not create
    server.spaces.spaces[remote].state = server.spaces.spaces[listed].state.copy()
    odd = (f"{unlisted}%0A", "!short", "!x:hs1.usir.test")
    for sid in (unlisted, invite_only, dissolved, frozen, remote, *odd):
        status, body = server.get(Group.PUBLIC, f"/listing/{sid}")
        assert (status, body["errcode"]) == (404, "USIR_DIRECTORY_NOT_LISTED"), sid


def test_listing_endpoint_is_rate_limited_by_address() -> None:
    server = Server()
    sid = server.community(1)
    for _ in range(60):
        assert server.get(Group.PUBLIC, f"/listing/{sid}")[0] == 200
    status, body = server.get(Group.PUBLIC, f"/listing/{sid}")
    assert (status, body["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    other = server.get(Group.PUBLIC, f"/listing/{sid}", client_address="198.51.100.20")
    assert other[0] == 200


def test_member_count_is_counted_once_every_ten_minutes() -> None:
    server = Server()
    sid = server.community(1)
    server.get(Group.PUBLIC, f"/listing/{sid}")
    server.spaces.spaces[sid].members = 9
    status, body = server.get(Group.PUBLIC, f"/listing/{sid}")
    assert body["card"]["member_count"] == 1
    assert server.spaces.member_counts == 1
    server.api.clock.advance(MEMBER_COUNT_TTL_MS)
    status, body = server.get(Group.PUBLIC, f"/listing/{sid}")
    assert (status, body["card"]["member_count"]) == (200, 9)
    assert server.spaces.member_counts == 2


def test_the_service_account_is_no_member() -> None:
    class Store:
        async def get_number_joined_users_in_room(self, room_id: str) -> int:
            return {space_id(1): 6}[room_id]

    hs = SimpleNamespace(get_datastores=lambda: SimpleNamespace(main=Store()))
    spaces = ModuleSpaces(SimpleNamespace(_hs=hs))  # type: ignore[arg-type]
    assert resolve(spaces.joined_count(space_id(1))) == 5


def test_no_listing_route_without_a_directory() -> None:
    server = Server(url=None)
    sid = server.community(1)
    status, body = server.get(Group.PUBLIC, f"/listing/{sid}")
    assert (status, body["errcode"]) == (404, "M_UNRECOGNIZED")
