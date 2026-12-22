# SPDX-License-Identifier: AGPL-3.0-only
"""The leave events that follow from a block say so (``org.usir.cause``, C4)."""

from __future__ import annotations

import json
from collections.abc import Iterable
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012

from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_COMMUNITY_BLOCKED,
    USIR_GOVERNANCE_SERVER_BLOCKED,
)
from usir_synapse.common.testing import resolve
from usir_synapse.governance.causes import CAUSE_FIELD, because_of, leave, undoing

EVENTS = Path(__file__).resolve().parents[4] / "contracts/events"
BASE = "https://usir.example/contracts/events/"
ALICE, ROOM = "@alice:hs1.usir.test", "!" + "r" * 43
EVENT = "$" + "e" * 43


def contract() -> Draft202012Validator:
    defs = json.loads((EVENTS / "defs.schema.json").read_text(encoding="utf-8"))
    name = f"community/field.{CAUSE_FIELD}.schema.json"
    schema = json.loads((EVENTS / name).read_text(encoding="utf-8"))
    registry = Registry().with_resource(
        BASE + "defs.schema.json", Resource.from_contents(defs, default_specification=DRAFT202012)
    )
    return Draft202012Validator({**schema, "$id": BASE + name}, registry=registry)


class Api:
    def __init__(self, membership: str | None) -> None:
        self.membership = membership
        self.changes: list[tuple[str, str, str, str, dict[str, Any]]] = []

    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]]
    ) -> dict[tuple[str, str], Any]:
        assert (room_id, list(event_filter)) == (ROOM, [("m.room.member", ALICE)])
        if self.membership is None:
            return {}
        event = SimpleNamespace(event_id=EVENT, content={"membership": self.membership})
        return {("m.room.member", ALICE): event}

    async def update_room_membership(
        self, sender: str, target: str, room_id: str, action: str, content: dict[str, Any]
    ) -> None:
        self.changes.append((sender, target, room_id, action, content))


@pytest.mark.parametrize(
    "errcode", [USIR_GOVERNANCE_SERVER_BLOCKED, USIR_GOVERNANCE_COMMUNITY_BLOCKED]
)
def test_who_leaves_because_of_a_block_says_which_join_it_undoes_and_why(errcode: str) -> None:
    api = Api("join")
    resolve(leave(api, ALICE, ROOM, errcode))  # type: ignore[arg-type]
    ((sender, target, room_id, action, content),) = api.changes
    assert (sender, target, room_id, action) == (ALICE, ALICE, ROOM, "leave")
    assert content == {CAUSE_FIELD: {"v": 1, "event_id": EVENT, "error": {"errcode": errcode}}}
    contract().validate(content[CAUSE_FIELD])


@pytest.mark.parametrize("membership", ["invite", "leave", None])
def test_without_a_join_there_is_none_to_name(membership: str | None) -> None:
    """They left meanwhile; what Synapse answers then is the caller's business."""
    api = Api(membership)
    resolve(leave(api, ALICE, ROOM, USIR_GOVERNANCE_SERVER_BLOCKED))  # type: ignore[arg-type]
    assert api.changes == [(ALICE, ALICE, ROOM, "leave", {})]


def test_an_event_that_follows_from_another_names_only_that_one() -> None:
    assert because_of(EVENT) == {CAUSE_FIELD: {"v": 1, "event_id": EVENT}}
    contract().validate(because_of(EVENT)[CAUSE_FIELD])


def test_the_contract_lists_both_codes() -> None:
    """The app knows a code by the contract; any other it shows without a reason."""
    codes = contract().schema["properties"]["error"]["properties"]["errcode"]["description"]
    for code in (USIR_GOVERNANCE_SERVER_BLOCKED, USIR_GOVERNANCE_COMMUNITY_BLOCKED):
        assert code in codes
        contract().validate(undoing(EVENT, code)[CAUSE_FIELD])
