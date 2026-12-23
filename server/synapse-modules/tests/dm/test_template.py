# SPDX-License-Identifier: AGPL-3.0-only
"""The DM template (``dm.template``): which /createRoom bodies are DMs, which rooms."""

from __future__ import annotations

import copy
from typing import Any

import pytest

from tests.dm.fakes import MEGOLM, dm_body
from usir_synapse.dm import template
from usir_synapse.dm.template import Entry

ALICE = "@alice:hs1.usir.test"
BOB = "@bob:hs2.usir.test"
CAROL = "@carol:hs1.usir.test"
SERVICE_LOCALPART = "usir-service"


def problem(body: dict[str, Any], creator: str = ALICE) -> str | None:
    return template.request_problem(body, creator)


def with_state(*entries: dict[str, Any], **extra: Any) -> dict[str, Any]:
    body = dm_body(BOB, **extra)
    body["initial_state"] = [*body["initial_state"], *entries]
    return body


def test_the_body_the_core_library_sends_is_a_dm() -> None:
    assert problem(dm_body(BOB)) is None
    assert problem(dm_body(BOB, preset="trusted_private_chat")) is None
    assert problem(dm_body(BOB, preset="private_chat", visibility="private")) is None
    named = dm_body(BOB, name="x", topic="y", room_version="12")
    named["power_level_content_override"] = {"events_default": 0}
    assert problem(named) is None
    assert problem(dm_body(BOB, creation_content={"additional_creators": [BOB]})) is None
    assert problem(dm_body(BOB, creation_content={"m.federate": True})) is None


@pytest.mark.parametrize(
    ("body", "field"),
    [
        ({"preset": "private_chat"}, "invite"),
        (dm_body(ALICE), "invite"),
        ({**dm_body(BOB), "invite": [BOB, CAROL]}, "invite"),
        ({**dm_body(BOB), "invite": []}, "invite"),
        ({**dm_body(BOB), "invite": BOB}, "invite"),
        (
            dm_body(BOB, invite_3pid=[{"medium": "email", "address": "a@example.invalid"}]),
            "invite_3pid",
        ),
        (dm_body(BOB, preset="public_chat"), "preset"),
        (dm_body(BOB, preset=None), "preset"),
        (dm_body(BOB, preset=["private_chat"]), "preset"),
        (dm_body(BOB, visibility="public"), "visibility"),
        (dm_body(BOB, room_alias_name="chat"), "room_alias_name"),
        (dm_body(BOB, creation_content={"type": "m.space"}), "creation_content"),
        (dm_body(BOB, creation_content={"type": None}), "creation_content"),
        (dm_body(BOB, creation_content=[]), "creation_content"),
        (dm_body(BOB, creation_content={"additional_creators": [CAROL]}), "creation_content"),
        (dm_body(BOB, creation_content={"additional_creators": BOB}), "creation_content"),
        (dm_body(BOB, creation_content={"additional_creators": [[BOB]]}), "creation_content"),
        ({**dm_body(BOB), "initial_state": {}}, "initial_state"),
        ({**dm_body(BOB), "initial_state": [["m.room.name"]]}, "initial_state"),
        ({**dm_body(BOB), "initial_state": [{"type": 1, "content": {}}]}, "initial_state"),
        ({**dm_body(BOB), "initial_state": [{"type": "x", "content": []}]}, "initial_state"),
    ],
)
def test_bodies_that_are_not_dms(body: dict[str, Any], field: str) -> None:
    assert problem(body) == field


def test_the_encryption_and_the_marker_are_required() -> None:
    body = dm_body(BOB)
    no_encryption = copy.deepcopy(body)
    no_encryption["initial_state"] = no_encryption["initial_state"][1:]
    no_marker = copy.deepcopy(body)
    no_marker["initial_state"] = no_marker["initial_state"][:1]
    assert problem(no_encryption) == "initial_state"
    assert problem(no_marker) == "initial_state"
    for content in ({"v": 0}, {"v": True}, {"v": 1.0}, {"v": "1"}, {}):
        bad = copy.deepcopy(body)
        bad["initial_state"][1]["content"] = content
        assert problem(bad) == "initial_state", content
    other = copy.deepcopy(body)
    other["initial_state"][0]["content"] = {"algorithm": "m.olm.v1.curve25519-aes-sha2"}
    assert problem(other) == "initial_state"
    keyed = copy.deepcopy(body)
    keyed["initial_state"][1]["state_key"] = "x"
    assert problem(keyed) == "initial_state"


def test_the_last_entry_of_a_type_wins_as_in_synapse() -> None:
    overwritten = with_state(
        {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": "none"}}
    )
    assert problem(overwritten) == "initial_state"
    fixed = {"type": "m.room.encryption", "content": {"algorithm": MEGOLM}}
    bad_first = dm_body(BOB)
    bad_first["initial_state"] = [
        {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": "none"}},
        *bad_first["initial_state"][1:],
        fixed,
    ]
    assert problem(bad_first) is None


@pytest.mark.parametrize(
    "entry",
    [
        {"type": "m.room.member", "state_key": CAROL, "content": {"membership": "invite"}},
        {"type": "m.room.third_party_invite", "state_key": "t", "content": {}},
        {"type": "m.space.child", "state_key": "!c:hs1.usir.test", "content": {"via": []}},
        {"type": "m.space.parent", "state_key": "!s:hs1.usir.test", "content": {"via": []}},
        {"type": "org.usir.community", "state_key": "", "content": {"v": 1}},
        {"type": "org.usir.community.channels", "state_key": "", "content": {"v": 1}},
        {"type": "org.usir.channel", "state_key": "", "content": {"v": 1}},
        {"type": "m.room.join_rules", "state_key": "", "content": {"join_rule": "public"}},
        {"type": "m.room.join_rules", "state_key": "", "content": {"join_rule": "knock"}},
        {
            "type": "m.room.history_visibility",
            "state_key": "",
            "content": {"history_visibility": "world_readable"},
        },
    ],
)
def test_state_that_a_dm_cannot_have(entry: dict[str, Any]) -> None:
    assert problem(with_state(entry)) == "initial_state"


def test_state_a_dm_may_have() -> None:
    allowed = with_state(
        {"type": "m.room.join_rules", "content": {"join_rule": "invite"}},
        {"type": "m.room.history_visibility", "content": {"history_visibility": "joined"}},
        {"type": "m.room.name", "content": {"name": "x"}},
        {"type": "m.room.power_levels", "content": {"users_default": 0}},
        {"type": "org.usir.community.x", "state_key": "", "content": {}},
    )
    # org.usir.community.* is a community's: refused like the settings themselves.
    assert problem(allowed) == "initial_state"
    allowed["initial_state"] = allowed["initial_state"][:-1]
    assert problem(allowed) is None


def dm_state(**override: Entry | None) -> dict[tuple[str, str], Entry]:
    state: dict[tuple[str, str], Entry | None] = {
        ("m.room.create", ""): Entry(ALICE, {"room_version": "12"}),
        ("m.room.encryption", ""): Entry(ALICE, {"algorithm": MEGOLM}),
        ("org.usir.dm", ""): Entry(ALICE, {"v": 1}),
    }
    names = {"create": "m.room.create", "encryption": "m.room.encryption", "marker": "org.usir.dm"}
    for name, entry in override.items():
        state[(names[name], "")] = entry
    return {key: entry for key, entry in state.items() if entry is not None}


def test_a_room_is_a_dm_by_its_creator_encryption_and_marker() -> None:
    assert template.is_dm(dm_state(), SERVICE_LOCALPART)
    service = "@usir-service:hs2.usir.test"
    not_dms = [
        dm_state(create=None),
        dm_state(create=Entry(ALICE, {"type": "m.space"})),
        dm_state(create=Entry(ALICE, {"type": None})),
        dm_state(create=Entry(service, {}), marker=Entry(service, {"v": 1})),
        dm_state(encryption=None),
        dm_state(encryption=Entry(ALICE, {"algorithm": "x"})),
        dm_state(marker=None),
        dm_state(marker=Entry(BOB, {"v": 1})),
        dm_state(marker=Entry(ALICE, {"v": 0})),
    ]
    for state in not_dms:
        assert not template.is_dm(state, SERVICE_LOCALPART), state
    # The encryption may come from anyone allowed to send it, the marker only from the creator.
    assert template.is_dm(dm_state(encryption=Entry(BOB, {"algorithm": MEGOLM})), "usir-service")


def test_the_state_an_invite_carries() -> None:
    stripped = [
        {"type": "m.room.create", "state_key": "", "content": {}, "sender": BOB},
        {
            "type": "m.room.encryption",
            "state_key": "",
            "content": {"algorithm": MEGOLM},
            "sender": BOB,
        },
        {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}, "sender": BOB},
        {"type": "m.room.name", "state_key": "", "content": "not a mapping", "sender": BOB},
        "not an event",
        {"type": "org.usir.x", "content": {}, "sender": BOB},
    ]
    entries = template.stripped_entries(stripped)
    assert set(entries) == {("m.room.create", ""), ("m.room.encryption", ""), ("org.usir.dm", "")}
    assert template.is_dm(entries, SERVICE_LOCALPART)
    assert not template.is_community(entries)
    assert template.stripped_entries(None) == {}
    assert template.stripped_entries({"type": "m.room.create"}) == {}


def test_community_rooms_by_what_their_server_writes() -> None:
    service = "@usir-service:hs2.usir.test"
    space = {
        ("m.room.create", ""): Entry(service, {"type": "m.space"}),
        ("org.usir.community", ""): Entry(service, {"v": 1}),
    }
    assert template.is_community(space)
    assert not template.is_community({("m.room.create", ""): Entry(service, {"type": "m.space"})})
    channel = {
        ("m.room.create", ""): Entry(service, {}),
        ("org.usir.channel", ""): Entry(service, {"v": 1}),
    }
    assert template.is_community(channel)
    channel[("org.usir.channel", "")] = Entry(BOB, {"v": 1})
    assert not template.is_community(channel)
    assert not template.is_community({})


def test_accounts_are_everyone_with_a_membership() -> None:
    state = [
        ("m.room.member", ALICE),
        ("m.room.member", BOB),
        ("m.room.name", ""),
        ("m.room.member", CAROL),
    ]
    assert template.accounts(state) == {ALICE, BOB, CAROL}
