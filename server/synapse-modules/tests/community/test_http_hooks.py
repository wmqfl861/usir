# SPDX-License-Identifier: AGPL-3.0-only
"""Creating communities over HTTP, the hooks of other sub-packages, the room classifier."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest
import yaml
from jsonschema import Draft202012Validator
from synapse.module_api.errors import Codes, SynapseError
from test_reconciler import OWNER, can_write, channels, write
from twisted.internet import defer
from wp2_fakes import CLIENT, SERVICE, Server, start_server

from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeRequest, resolve, started
from usir_synapse.community import events as ev
from usir_synapse.community import plan
from usir_synapse.community.matrix import ActionFailed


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
        {"v": 1, "name": "x", "join_mode": "open", "avatar": "mxc://hs1.usir.test"},
        {"v": 1, "name": "x", "join_mode": "open", "avatar": "mxc://hs1.usir.test/abc\n"},
        {"v": 1, "name": "x", "join_mode": "open", "request_id": 7},
        {"v": 1, "name": "x", "join_mode": "open", "request_id": ""},
        {"v": 1, "name": "x", "join_mode": "open", "request_id": "x" * 65},
        {"v": 1, "name": "x", "join_mode": "open", "request_id": "two words"},
        {"v": 1, "name": "x", "join_mode": "open", "request_id": "x\n"},
        # What no room can be called: U+0000, and half of a surrogate pair.
        {"v": 1, "name": "x\0", "join_mode": "open"},
        {"v": 1, "name": "\ud83d", "join_mode": "open"},
        {"v": 1, "name": "x", "join_mode": "open", "description": "x\0"},
        {"v": 1, "name": "x", "join_mode": "open", "avatar": "mxc://\ud83d/abc"},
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


# -- the same request again ---------------------------------------------------------------


def create(server: Server, request_id: str | None, owner: str = "owner", **fields: Any) -> str:
    return server.create_community(owner, request_id=request_id, **fields)


def spaces(server: Server) -> int:
    return sum(ev.SETTINGS in {t for t, _ in room.state} for room in server.api.rooms.values())


def refusal(server: Server, request_id: str | None, **fields: Any) -> SynapseError:
    with pytest.raises(SynapseError) as raised:
        create(server, request_id, **fields)
    return raised.value


def tune(server: Server, **tunables: int) -> None:
    resolve(server.module.ctx.tunables.update(tunables))


def test_a_request_sent_again_gets_the_community_that_exists() -> None:
    server = start_server()
    first = create(server, "r-1")
    assert create(server, "r-1") == first
    assert create(server, "r-1", name="别的名字") == first
    assert spaces(server) == 1
    # Another number, no number and somebody else's: communities of their own.
    others = {create(server, "r-2"), create(server, None), create(server, None)}
    others.add(create(server, "r-1", owner="other"))
    assert len(others) == 4 and first not in others
    # Also after a restart.
    assert create(server.restart(), "r-1") == first


def test_a_request_sent_again_counts_against_no_limit() -> None:
    server = start_server()
    first = create(server, "r-1", retention_days=30)
    for limit in ({"community.max_owned": 1}, {"community.retention_min_days": 60}):
        tune(server, **limit)
        assert refusal(server, "r-2", retention_days=30).code == 403
        assert create(server, "r-1", retention_days=30) == first


def test_a_late_request_does_not_bring_a_dissolved_community_back() -> None:
    server = start_server()
    first = create(server, "r-1")
    write(server, OWNER, first, ev.DISSOLVED, {"v": 1, "dissolved_ts": server.api.clock.now_ms})
    server.settle()
    assert create(server, "r-1") == first
    assert server.api.room(first).membership(OWNER) != "join"


def test_a_refused_request_is_not_remembered() -> None:
    server = start_server(**{"community.max_owned": 0})
    assert refusal(server, "r-1").code == 403
    tune(server, **{"community.max_owned": 1})
    first = create(server, "r-1")
    assert create(server, "r-1") == first


def stopped_at(step: str) -> Server:
    """A server that stopped while it created a community with the number r-1, started again:
    after Synapse had stored all of the space, or only its first two events."""
    server = start_server(**{"community.max_owned": 1})
    api = server.api
    create_room = api.create_room

    async def stops(*args: Any, **kwargs: Any) -> Any:
        room_id, _ = await create_room(*args, **kwargs)
        if step == "first events":
            api.leave_unfinished(room_id)
        raise RuntimeError("the server stops")

    api.create_room = stops  # type: ignore[method-assign]
    with pytest.raises(ActionFailed):
        create(server, "r-1")
    return server.restart()


def test_a_community_is_there_once_synapse_stored_its_space() -> None:
    server = stopped_at("whole space")
    space_id = create(server, "r-1")
    assert spaces(server) == 1
    assert server.api.room(space_id).membership(OWNER) == "join"
    assert set(channels(server, space_id)) == {"general", "announcements", "files"}


def test_a_space_that_was_never_finished_gives_way_to_a_new_one() -> None:
    server = stopped_at("first events")
    space_id = create(server, "r-1")
    assert spaces(server) == 1
    assert server.api.room(space_id).membership(OWNER) == "join"
    assert create(server, "r-1") == space_id
    assert refusal(server, "r-2").code == 403  # one of one
    # Nobody asks again: a full pass takes it away, and it counts no more.
    server = stopped_at("first events")
    assert refusal(server, "r-2").code == 403
    server.api.advance(60_001)
    resolve(server.community.full_passes())
    assert server.community.reconciler.spaces == set()
    create(server, "r-2")


def test_one_community_of_an_account_is_created_at_a_time() -> None:
    server = start_server()
    held: defer.Deferred[None] = defer.Deferred()
    rooms = server.community.rooms
    create_room = rooms.create_room

    async def slow(*args: Any) -> str:
        await held
        return await create_room(*args)

    rooms.create_room = slow  # type: ignore[method-assign]
    token = server.api.login("owner")
    body = {"v": 1, "name": "读书会", "join_mode": "open", "request_id": "r-1"}
    request = FakeRequest("POST", CLIENT + "/communities", json_body=body, access_token=token)
    first = started(server.module.ctx.router.dispatch(Group.CLIENT, request))
    for request_id in ("r-1", "r-2", None):
        error = refusal(server, request_id)
        assert (error.code, error.errcode) == (429, Codes.LIMIT_EXCEEDED)
        assert error.error_dict(None)["retry_after_ms"] == 2000
        assert error.headers == {"Retry-After": "2"}
    held.callback(None)
    rooms.create_room = create_room  # type: ignore[method-assign]
    _, answer = resolve(first)
    assert create(server, "r-1") == answer["space_id"]
    assert spaces(server) == 1


def test_a_request_is_remembered_for_a_day() -> None:
    server = start_server()
    first = create(server, "r-1")
    server.api.advance(ev.DAY_MS - 1)
    create(server, None)
    assert create(server, "r-1") == first
    # The next creation after that forgets it, so nothing piles up.
    server.api.advance(1)
    create(server, "r-3")

    def left(txn: Any) -> list[Any]:
        txn.execute("SELECT request_id FROM usir_community_requests")
        return list(txn.fetchall())

    assert resolve(server.api.run_db_interaction("test", left)) == [("r-3",)]


# -- limits ------------------------------------------------------------------------------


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
        subpackages=("community", "retention", "media"),
        **{
            "community.max_owned": 3,
            "community.max_members": 100,
            "community.max_muted": 50,
            "community.retention_max_days": 180,
            "media.max_file_bytes": 1000,
        },
    )
    info = server_info(server)
    assert info["limits"] == {
        "owned_communities": 3,
        "joined_communities": 200,
        "members": 100,
        "channels": 30,
        "muted_members": 50,
        "max_file_bytes": 1000,  # from media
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
