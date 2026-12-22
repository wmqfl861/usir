# SPDX-License-Identifier: AGPL-3.0-only
"""Creating communities over HTTP, the hooks of other sub-packages, the room classifier."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest
import yaml
from jsonschema import Draft202012Validator
from synapse.module_api.errors import SynapseError
from test_reconciler import OWNER, can_write, channels, write
from wp2_fakes import SERVICE, start_server

from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeRequest, resolve
from usir_synapse.community import events as ev
from usir_synapse.community import plan


def post(body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
    server = start_server()
    return server.post("/communities", body, server.api.login("owner"))


def test_the_answer_names_the_space_and_its_server() -> None:
    server = start_server()
    token = server.api.login("owner")
    body = {
        "v": 1,
        "name": "摄影",
        "description": "拍照",
        "avatar": "mxc://hs1.usir.test/abc",
        "join_mode": "invite",
        "retention_days": 30,
    }
    status, answer = server.post("/communities", body, token)
    assert status == 200
    assert answer == {"v": 1, "space_id": answer["space_id"], "server_name": "hs1.usir.test"}
    space = server.api.room(answer["space_id"])
    assert space.content(plan.NAME) == {"name": "摄影"}
    assert space.content("m.room.topic") == {"topic": "拍照"}
    assert space.content("m.room.avatar") == {"url": "mxc://hs1.usir.test/abc"}
    assert space.content(plan.JOIN_RULES) == {"join_rule": "invite"}
    assert space.content(ev.SETTINGS) == {
        "v": 1,
        "owner": OWNER,
        "join_mode": "invite",
        "retention_days": 30,
        "history_visible": True,
        "file_uploaders": "members",
    }
    assert space.membership(OWNER) == "join"
    general = server.api.room(channels(server, answer["space_id"])["general"])
    assert general.content(plan.ENCRYPTION_TYPE) == plan.ENCRYPTION
    assert general.content(ev.RETENTION) == {"max_lifetime": 30 * ev.DAY_MS}


@pytest.mark.parametrize(
    "body",
    [
        {"name": "x", "join_mode": "open"},
        {"v": 1, "join_mode": "open"},
        {"v": 1, "name": "", "join_mode": "open"},
        {"v": 1, "name": "x" * 65, "join_mode": "open"},
        {"v": 1, "name": "x", "join_mode": "public"},
        {"v": 1, "name": "x", "join_mode": "open", "avatar": "https://example.org/a.png"},
        {"v": 1, "name": "x", "join_mode": "open", "description": "x" * 1001},
        {"v": 1, "name": "x", "join_mode": "open", "retention_days": True},
    ],
)
def test_malformed_requests_get_400(body: dict[str, Any]) -> None:
    with pytest.raises(SynapseError) as raised:
        post(body)
    assert raised.value.code == 400


def test_retention_outside_the_servers_range_is_a_limit() -> None:
    with pytest.raises(UsirError) as raised:
        post({"v": 1, "name": "x", "join_mode": "open", "retention_days": 400})
    assert raised.value.errcode == "USIR_COMMUNITY_LIMIT_EXCEEDED"
    assert raised.value.params == {"limit": "retention_days", "max": 365}


def test_an_account_owns_at_most_the_configured_number() -> None:
    server = start_server(**{"community.max_owned": 2})
    server.create_community("owner")
    server.create_community("owner")
    with pytest.raises(UsirError) as raised:
        server.create_community("owner")
    assert raised.value.params == {"limit": "owned_communities", "max": 2}
    server.create_community("other")


def test_the_usage_check_comes_first() -> None:
    server = start_server()
    asked: list[tuple[str, str]] = []

    class Checker:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            asked.append((user_id, action))

    server.module.ctx.usage.install(Checker(), owner="test")
    server.create_community("owner")
    assert asked == [(OWNER, "community.create")]


def test_owners_cannot_deactivate_their_account() -> None:
    server = start_server()
    server.create_community("owner")
    with pytest.raises(UsirError) as raised:
        resolve(server.module.ctx.hooks.before_deactivate(OWNER))
    assert raised.value.errcode == "USIR_AUTH_OWNS_COMMUNITIES"
    assert raised.value.params == {"count": 1}
    resolve(server.module.ctx.hooks.before_deactivate("@nobody:hs1.usir.test"))


def test_closing_a_community_dissolves_it() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    resolve(server.module.ctx.hooks.close_community(space_id))
    # The operator gets the answer before the members are out: many take many minutes.
    assert server.api.room(space_id).membership(OWNER) == "join"
    server.settle()
    assert server.api.room(space_id).members() == {server.module.ctx.service.user_id}
    assert not any(can_write(server, OWNER, room_id) for room_id in rooms.values())
    assert resolve(server.module.ctx.hooks.before_deactivate(OWNER)) is None
    # It cannot be closed again: this server no longer has such a community.
    assert resolve(server.module.ctx.rooms.classify(space_id)).kind is RoomKind.NONE


def test_the_classifier_knows_this_servers_community_rooms() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    classify = server.module.ctx.rooms.classify
    assert resolve(classify(space_id)) == RoomClass(RoomKind.SPACE, space_id=space_id)
    assert resolve(classify(rooms["files"])) == RoomClass(
        RoomKind.FILES, space_id=space_id, channel_key="files"
    )
    assert resolve(classify(rooms["general"])).kind is RoomKind.CHAT
    assert resolve(classify("!elsewhere")).kind is RoomKind.NONE


def test_a_restart_finds_the_communities_again() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    restarted = server.restart()
    assert restarted.community.reconciler.spaces == {space_id}
    assert set(restarted.community.reconciler.channel_spaces) == set(rooms.values())
    # The full pass after start-up finds nothing to do.
    before = len(restarted.api.state_calls) + len(restarted.api.membership_calls)
    resolve(restarted.community.reconciler.run_full(space_id))
    assert len(restarted.api.state_calls) + len(restarted.api.membership_calls) == before


def test_a_status_is_written_only_when_it_changes() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    statuses = [e for e in server.api.room(space_id).timeline if e.type == ev.STATUS]
    resolve(server.community.reconciler.run_full(space_id))
    server.settle()
    assert [e for e in server.api.room(space_id).timeline if e.type == ev.STATUS] == statuses
    write(server, OWNER, space_id, ev.JOIN_QUESTION, {"v": 1, "question": "你读过哪些书？"})
    server.settle()
    newest = [e for e in server.api.room(space_id).timeline if e.type == ev.STATUS][-1]
    assert newest.sender == SERVICE
    assert (
        newest.content["processed_event_id"]
        == server.api.room(space_id).state[(ev.JOIN_QUESTION, "")].event_id
    )


def server_info(server: Any) -> dict[str, Any]:
    request = FakeRequest("GET", "/_usir/client/v1/server_info")
    status, answer = resolve(server.module.ctx.router.dispatch(Group.CLIENT, request))
    assert status == 200, answer
    return dict(answer)


def contract_schema(section: str) -> dict[str, Any]:
    """The schema client-community.yaml gives WP2's part of a server_info section."""
    path = Path(__file__).resolve().parents[4] / "contracts" / "http" / "client-community.yaml"
    schema: dict[str, Any] = yaml.safe_load(path.read_text())["x-usir-server-info"][section]
    return schema


def test_server_info_carries_the_community_limits_and_retention() -> None:
    server = start_server(
        subpackages=("community", "retention"),
        **{
            "community.max_owned": 3,
            "community.max_members": 100,
            "community.retention_max_days": 180,
        },
    )
    info = server_info(server)
    assert info["limits"] == {
        "owned_communities": 3,
        "joined_communities": 200,
        "members": 100,
        "channels": 30,
    }
    assert info["retention"] == {
        "community_days_default": 90,
        "community_days_min": 7,
        "community_days_max": 180,
        "dm_days": 3,  # from retention
    }
    for section in ("limits", "retention"):
        schema = contract_schema(section)
        Draft202012Validator(schema).validate(info[section])
        assert set(info[section]) == set(schema["properties"])


def test_a_retention_range_set_the_wrong_way_round_stays_usable() -> None:
    server = start_server(
        **{
            "community.retention_min_days": 30,
            "community.retention_max_days": 10,
            "community.retention_default_days": 90,
        }
    )
    assert server_info(server)["retention"] == {
        "community_days_default": 30,
        "community_days_min": 30,
        "community_days_max": 30,
    }
    space_id = server.create_community("owner")
    assert server.api.room(space_id).content(ev.SETTINGS)["retention_days"] == 30
