# SPDX-License-Identifier: AGPL-3.0-only
"""The parsers of ``events`` agree with the JSON Schemas of contracts/events/community/.

Each schema's examples, and many contents derived from them (fields removed, replaced
by values of other types, lengths and numbers at and past their bounds), are judged
by the schema and by the parser; both must give the same verdict.
"""

from __future__ import annotations

import copy
import json
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012

from usir_synapse.community import events as ev
from usir_synapse.community.joins import Exceeded

EVENTS = Path(__file__).resolve().parents[4] / "contracts" / "events"
BASE = "https://contracts.invalid/events/"
PARSED = {
    "org.usir.community": ev.parse_settings,
    "org.usir.community.roles": ev.parse_roles,
    "org.usir.community.channels": ev.parse_channels,
    "org.usir.community.listing": ev.parse_listing,
    "org.usir.community.join_question": ev.parse_join_question,
    "org.usir.community.mute": ev.parse_mute,
    "org.usir.community.mute_all": ev.parse_mute_all,
    "org.usir.community.dissolved": ev.parse_dissolved,
    "org.usir.community.frozen": ev.parse_frozen,
    "org.usir.community.status": ev.parse_status,
    "org.usir.channel": ev.parse_channel_marker,
}
REPLACEMENTS: list[Any] = [
    None,
    True,
    0,
    -1,
    1.5,
    2**53,
    "",
    "x",
    "x" * 70,
    "@a:hs1.usir.test",
    "@a:HS1.usir.test",
    "!room:hs1",
    "$event",
    "general",
    "Bad Key",
    [],
    {},
]


def validator(event_type: str) -> Draft202012Validator:
    defs = json.loads((EVENTS / "defs.schema.json").read_text())
    schema = json.loads((EVENTS / "community" / f"{event_type}.schema.json").read_text())
    registry: Registry = Registry().with_resource(
        BASE + "defs.schema.json", Resource.from_contents(defs, default_specification=DRAFT202012)
    )
    return Draft202012Validator(
        {**schema, "$id": f"{BASE}community/{event_type}.schema.json"}, registry=registry
    )


def examples(event_type: str) -> list[Any]:
    schema = json.loads((EVENTS / "community" / f"{event_type}.schema.json").read_text())
    return list(schema["examples"])


def variants(value: Any, depth: int = 0) -> Iterator[Any]:
    """Contents derived from ``value``: each field removed or replaced, recursively."""
    if isinstance(value, dict):
        for key in list(value):
            without = copy.deepcopy(value)
            del without[key]
            yield without
            for replacement in REPLACEMENTS:
                changed = copy.deepcopy(value)
                changed[key] = replacement
                yield changed
            if depth < 3:
                for inner in variants(value[key], depth + 1):
                    changed = copy.deepcopy(value)
                    changed[key] = inner
                    yield changed
        yield {**copy.deepcopy(value), "unknown_field": 1}
    elif isinstance(value, list) and value:
        yield value + copy.deepcopy(value[:1])  # duplicates
        yield value * 40  # long
        for inner in variants(value[0], depth + 1):
            yield [inner, *copy.deepcopy(value[1:])]
    elif isinstance(value, str):
        yield value + "é"
        yield value * 3
    elif isinstance(value, int) and not isinstance(value, bool):
        yield value + 1
        yield value - 1
        yield 0


def accepts(event_type: str, content: Any) -> bool:
    try:
        PARSED[event_type](content)
    except ev.InvalidContent:
        return False
    return True


@pytest.mark.parametrize("event_type", sorted(PARSED))
def test_parsers_agree_with_the_schemas(event_type: str) -> None:
    schema = validator(event_type)
    seen = 0
    for example in examples(event_type):
        assert schema.is_valid(example), example
        assert accepts(event_type, example), example
        for content in variants(example):
            if "\n" in json.dumps(content):
                continue  # Python's re lets "$" match before a newline; ECMA's does not
            verdict = schema.is_valid(content)
            assert accepts(event_type, content) == verdict, (verdict, content)
            seen += 1
    assert seen > 30


@pytest.mark.parametrize(
    ("event_type", "content"),
    [
        ("org.usir.community.roles", {"v": 1, "admins": ["@a:hs1.usir.test\n"]}),
        ("org.usir.channel", {"v": 1, "space_id": "!a\n", "key": "general", "kind": "chat"}),
        (
            "org.usir.community.channels",
            {"v": 1, "channels": [{"key": "a\n", "name": "x", "kind": "chat", "order": 0}]},
        ),
    ],
)
def test_patterns_match_the_whole_value(event_type: str, content: Any) -> None:
    assert not accepts(event_type, content)


def test_a_time_does_not_freeze_a_community() -> None:
    """``frozen`` alone says so. The schema allows a ``dissolves_ts`` beside false."""
    given_back = {"v": 1, "frozen": False, "dissolves_ts": 1_800_000_000_000}
    assert validator("org.usir.community.frozen").is_valid(given_back)
    assert ev.parse_frozen(given_back) == ev.NOT_FROZEN


def test_what_the_module_writes_matches_the_schemas() -> None:
    settings = ev.Settings("@o:hs1.usir.test", "approval", 90, False, "admins")
    written = {
        "org.usir.community": settings.content(),
        "org.usir.community.roles": ev.Roles(("@a:hs2.usir.test",)).content(),
        "org.usir.community.channels": ev.Channels(
            (ev.ChannelSpec("general", "综合聊天", "chat", 0),)
        ).content(),
        "org.usir.community.listing": ev.Listing(False).content(),
        "org.usir.community.mute": ev.Mute(1_800_000_000_000).content(),
        "org.usir.community.mute_all": ev.MuteAll(True).content(),
        "org.usir.community.dissolved": ev.Dissolved(1_800_000_000_000).content(),
        "org.usir.community.frozen": ev.Frozen(1_800_000_000_000).content(),
        "org.usir.channel": ev.ChannelMarker("!s", "general", "chat").content(),
        "org.usir.community.status": ev.Status(
            processed_event_id="$e",
            channels={"general": "!c"},
            rejected=(ev.Rejected("$r", ev.MUTE, "invalid_mute_target", "o:hs1.usir.test"),),
            pending=(ev.Pending("@n:hs2.usir.test", 1, ("announcements", "general")),),
            pending_total=3,
        ).content(),
    }
    for event_type, content in written.items():
        assert validator(event_type).is_valid(content), event_type
        assert accepts(event_type, content)
    assert validator("org.usir.community.mute").is_valid(ev.NO_MUTE.content())
    assert validator("org.usir.community.frozen").is_valid(ev.NOT_FROZEN.content())
    for days in (7, 90, 365):
        assert validator("m.room.retention").is_valid(ev.retention_content(days))
    assert validator("org.usir.community.status").is_valid(ev.Status("$e", {}).content())
    origins = validator("field.org.usir.origin")
    assert origins.is_valid(ev.origin(encrypted=True))
    channel = ev.origin(encrypted=False, channel=ev.ChannelMarker("!s", "general", "chat"))
    assert origins.is_valid(channel)
    # A channel names its space, its key and its kind, or it is a space with none of them.
    for name in ("space_id", "key", "kind"):
        assert not origins.is_valid({k: v for k, v in channel.items() if k != name})
    causes = validator("field.org.usir.cause")
    assert causes.is_valid(ev.cause("$e"))
    assert causes.is_valid(ev.cause("$e", Exceeded("members", 5000).fields()))
