# SPDX-License-Identifier: AGPL-3.0-only
"""Community previews: this server's communities, the public join_info that other
servers fetch, and previews of communities on other servers (fetched, checked, or
taken from the Matrix room summary of a server without the module)."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest
import yaml
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012
from synapse.api.errors import HttpResponseException, NotFoundError, RequestSendFailed
from synapse.module_api.errors import SynapseError
from test_reconciler import OWNER, channels, member_join, settings, write
from wp2_fakes import CLIENT, Server, assert_read_in_part, start_server

from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakePolicy, FakeRequest, resolve
from usir_synapse.community import events as ev
from usir_synapse.community import preview as pv

HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
CONTRACTS = Path(__file__).resolve().parents[4] / "contracts"
BASE = "https://contracts.invalid/"
QUESTION = "你是怎么知道这个社群的？"
AVATAR = "mxc://hs1.usir.test/abcdefghijklmnopqrstuvwx"


def preview_validator() -> Draft202012Validator:
    """``Preview`` of client-community.yaml, with the files its references reach."""
    registry: Registry = Registry()
    for name in ("http/client-community.yaml", "http/common.yaml"):
        contents = yaml.safe_load((CONTRACTS / name).read_text())
        registry = registry.with_resource(
            BASE + name, Resource.from_contents(contents, default_specification=DRAFT202012)
        )
    defs = json.loads((CONTRACTS / "events" / "defs.schema.json").read_text())
    registry = registry.with_resource(
        BASE + "events/defs.schema.json",
        Resource.from_contents(defs, default_specification=DRAFT202012),
    )
    ref = {"$ref": BASE + "http/client-community.yaml#/components/schemas/Preview"}
    return Draft202012Validator(ref, registry=registry)


VALID = preview_validator()


def preview(
    server: Server, server_name: str, space_id: str, *, localpart: str = "reader"
) -> dict[str, Any]:
    request = FakeRequest(
        "GET",
        CLIENT + "/communities/preview",
        query={"server_name": server_name, "space_id": space_id},
        access_token=server.api.login(localpart),
    )
    status, answer = resolve(server.module.ctx.router.dispatch(Group.CLIENT, request))
    assert status == 200
    VALID.validate(answer)
    return dict(answer)


def join_info(server: Server, space_id: str, address: str = "198.51.100.2") -> dict[str, Any]:
    request = FakeRequest(
        "GET", pv.JOIN_INFO_PATH + quote(space_id, safe=""), client_address=address
    )
    status, answer = resolve(server.module.ctx.router.dispatch(Group.PUBLIC, request))
    assert status == 200
    VALID.validate(answer)
    return dict(answer)


def refused(call: Any, *args: Any, **kwargs: Any) -> SynapseError:
    with pytest.raises(SynapseError) as raised:
        call(*args, **kwargs)
    return raised.value


def approval_community(server: Server) -> str:
    space_id = server.create_community("owner", join_mode="approval", avatar=AVATAR)
    write(server, OWNER, space_id, ev.JOIN_QUESTION, {"v": 1, "question": QUESTION})
    server.settle()
    return space_id


# -- communities of this server ---------------------------------------------------


def test_a_community_here_shows_name_avatar_members_and_join_mode() -> None:
    server = start_server()
    space_id = server.create_community("owner", avatar=AVATAR)
    assert preview(server, HS1, space_id) == {
        "v": 1,
        "name": "读书会",
        "avatar": AVATAR,
        "member_count": 1,  # the owner; not the service account
        "max_members": 5000,
        "join_mode": "open",
    }


def test_the_join_question_comes_only_while_the_community_takes_applications() -> None:
    server = start_server()
    space_id = approval_community(server)
    assert preview(server, HS1, space_id)["join_question"] == QUESTION
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="invite"))
    server.settle()
    shown = preview(server, HS1, space_id)
    # Invite-only communities show who they are, but there is nothing to apply for.
    assert shown == {
        "v": 1,
        "name": "读书会",
        "avatar": AVATAR,
        "member_count": 1,
        "max_members": 5000,
        "join_mode": "invite",
    }


def test_a_removed_join_question_is_no_longer_shown() -> None:
    server = start_server()
    space_id = approval_community(server)
    write(server, OWNER, space_id, ev.JOIN_QUESTION, {})
    server.settle()
    shown = preview(server, HS1, space_id)
    assert shown["join_mode"] == "approval" and "join_question" not in shown
    write(server, OWNER, space_id, ev.JOIN_QUESTION, {"v": 1, "question": "换一个问题"})
    server.settle()
    assert preview(server, HS1, space_id)["join_question"] == "换一个问题"


def test_a_community_that_is_being_closed_says_when_it_ends() -> None:
    server = start_server()
    space_id = approval_community(server)
    before = preview(server, HS1, space_id)
    assert "dissolves_ts" not in before
    ends = server.api.clock.now_ms + 7 * ev.DAY_MS
    resolve(server.module.ctx.hooks.freeze_community(space_id, ends))
    server.settle()
    # Everything else as ever: it is still there, and may stay.
    assert preview(server, HS1, space_id) == {**before, "dissolves_ts": ends}
    assert join_info(server, space_id) == {**before, "dissolves_ts": ends}
    resolve(server.module.ctx.hooks.unfreeze_community(space_id))
    server.settle()
    assert preview(server, HS1, space_id) == before


def test_what_is_shown_is_what_took_effect() -> None:
    """The space's state can hold a write the reconciler has not checked yet; one its
    rules refuse it writes back over (layer 2). The preview shows the accepted state."""
    server = start_server()
    space_id = approval_community(server)
    room = server.api.room(space_id)
    for event_type, content in (
        (ev.SETTINGS, {**room.content(ev.SETTINGS), "join_mode": "open"}),
        (ev.JOIN_QUESTION, {"v": 1, "question": "改过的问题"}),
    ):
        room.state[(event_type, "")] = server.api._event(room, event_type, OWNER, content, "")
    assert preview(server, HS1, space_id)["join_mode"] == "approval"
    assert preview(server, HS1, space_id)["join_question"] == QUESTION


def test_the_member_count_follows_who_joins_and_leaves() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    assert preview(server, HS1, space_id)["member_count"] == 1
    member_join(server, space_id, "ann")
    bob = member_join(server, space_id, "bob")
    assert preview(server, HS1, space_id)["member_count"] == 3
    resolve(server.api.update_room_membership(bob, bob, space_id, "leave"))
    assert preview(server, HS1, space_id)["member_count"] == 2


def test_a_long_name_is_cut_to_the_contract() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    write(server, OWNER, space_id, "m.room.name", {"name": "书" * 100})
    assert preview(server, HS1, space_id)["name"] == "书" * 64


def test_other_servers_get_the_same_from_join_info_without_logging_in() -> None:
    server = start_server()
    space_id = approval_community(server)
    assert join_info(server, space_id) == preview(server, HS1, space_id)
    paths = [r.template for r in server.module.ctx.router.routes(Group.PUBLIC)]
    assert "/join_info/{space_id}" in paths  # so /version lists the feature join_info


def test_join_info_is_rate_limited_per_client_address() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    for _ in range(pv.JOIN_INFO_LIMIT.burst):
        join_info(server, space_id)
    error = refused(join_info, server, space_id)
    assert (error.code, error.errcode) == (429, "M_LIMIT_EXCEEDED")
    join_info(server, space_id, address="198.51.100.3")


def test_previews_are_rate_limited_per_account() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    for _ in range(pv.PREVIEW_LIMIT.burst):
        preview(server, HS1, space_id)
    error = refused(preview, server, HS1, space_id)
    assert (error.code, error.errcode) == (429, "M_LIMIT_EXCEEDED")
    preview(server, HS1, space_id, localpart="someone-else")


def test_unknown_rooms_and_dissolved_communities() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    general = channels(server, space_id)["general"]
    for room_id in ("!unknown", general):  # a channel is not a community
        error = refused(join_info, server, room_id)
        assert (error.code, error.errcode) == (404, "USIR_COMMUNITY_NOT_FOUND")
        error = refused(preview, server, HS1, room_id)
        assert (error.code, error.errcode) == (404, "USIR_COMMUNITY_NOT_FOUND")
    write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": server.api.clock.now_ms})
    server.settle()
    for call, args in ((join_info, (server, space_id)), (preview, (server, HS1, space_id))):
        error = refused(call, *args)
        assert (error.code, error.errcode) == (410, "USIR_COMMUNITY_DISSOLVED")


@pytest.mark.parametrize(
    "query",
    [
        {"space_id": "!abc"},
        {"server_name": HS1},
        {"server_name": "hs1.usir.test/x", "space_id": "!abc"},
        {"server_name": "HS1.usir.test", "space_id": "!abc"},
        {"server_name": "a" * 256, "space_id": "!abc"},
        {"server_name": HS1, "space_id": "abc"},
        {"server_name": HS1, "space_id": "!a b"},
    ],
)
def test_malformed_queries_are_refused(query: dict[str, str]) -> None:
    server = start_server()
    request = FakeRequest(
        "GET", CLIENT + "/communities/preview", query=query, access_token=server.api.login("x")
    )
    error = refused(resolve, server.module.ctx.router.dispatch(Group.CLIENT, request))
    assert (error.code, error.errcode) == (400, "M_INVALID_PARAM")


def test_previews_need_a_login() -> None:
    server = start_server()
    request = FakeRequest(
        "GET", CLIENT + "/communities/preview", query={"server_name": HS1, "space_id": "!a"}
    )
    error = refused(resolve, server.module.ctx.router.dispatch(Group.CLIENT, request))
    assert error.code == 401


# -- communities of other servers --------------------------------------------------


class Federation:
    """hs2's fetches, answered by hs1's router the way Synapse's federation client
    reports answers: an error answer other than 429 and 5xx is ``RemoteRefused``."""

    def __init__(self, target: Server | None = None) -> None:
        self.target = target
        self.fetched: list[tuple[str, str]] = []
        self.summaries: list[tuple[str, str, str]] = []
        self.answer: Any = None
        self.summary: Any = None

    async def join_info(self, server_name: str, space_id: str) -> Any:
        self.fetched.append((server_name, space_id))
        if isinstance(self.answer, Exception):
            raise self.answer
        if self.target is None:
            return self.answer
        assert server_name == self.target.api.server_name
        path = pv.JOIN_INFO_PATH + quote(space_id, safe="")
        request = FakeRequest("GET", path, client_address="198.51.100.2")
        try:
            _, answer = await self.target.module.ctx.router.dispatch(Group.PUBLIC, request)
        except SynapseError as e:
            if e.code == 429 or e.code >= 500:
                raise pv.RemoteUnreachable(str(e.code)) from None
            raise pv.RemoteRefused(e.code, e.errcode) from None
        return json.loads(json.dumps(answer))

    async def room_summary(self, user_id: str, room_id: str, server_name: str) -> Any:
        self.summaries.append((user_id, room_id, server_name))
        if isinstance(self.summary, Exception):
            raise self.summary
        return self.summary


def federated(target: Server | None = None) -> tuple[Server, Federation]:
    hs2 = start_server(HS2)
    federation = Federation(target)
    endpoint = hs2.community.preview
    endpoint.fetch_join_info = federation.join_info
    endpoint.room_summary = federation.room_summary
    return hs2, federation


def test_a_community_on_another_server_is_fetched_from_its_join_info() -> None:
    hs1 = start_server(HS1)
    space_id = approval_community(hs1)
    hs2, federation = federated(hs1)
    assert preview(hs2, HS1, space_id) == preview(hs1, HS1, space_id)
    assert federation.fetched == [(HS1, space_id)]
    assert preview(hs2, HS1, space_id)["join_question"] == QUESTION


def test_not_found_and_dissolved_over_there_are_passed_on() -> None:
    hs1 = start_server(HS1)
    space_id = hs1.create_community("owner")
    hs2, _ = federated(hs1)
    error = refused(preview, hs2, HS1, "!unknown")
    assert (error.code, error.errcode) == (404, "USIR_COMMUNITY_NOT_FOUND")
    write(hs1, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": hs1.api.clock.now_ms})
    hs1.settle()
    error = refused(preview, hs2, HS1, space_id)
    assert (error.code, error.errcode) == (410, "USIR_COMMUNITY_DISSOLVED")


def test_another_servers_answer_is_checked_and_cut_to_the_contract() -> None:
    hs2, federation = federated()
    federation.answer = {
        "v": 2,
        "name": "长" * 80,
        "avatar": "https://example.invalid/a.png",
        "member_count": 12,
        "join_mode": "approval",
        "join_question": "问" * 600,
        "extra": "not passed on",
    }
    assert preview(hs2, HS1, "!far") == {
        "v": 1,
        "name": "长" * 64,
        "member_count": 12,
        "join_mode": "approval",
        "join_question": "问" * 500,
    }
    federation.answer = {**federation.answer, "join_mode": "invite"}
    assert "join_question" not in preview(hs2, HS1, "!far")
    # How many members it takes is passed on when it says so.
    for said, shown in ((12, 12), (0, 0), ("many", None), (-1, None), (True, None)):
        federation.answer = {**federation.answer, "max_members": said}
        assert preview(hs2, HS1, "!far").get("max_members") == shown
    # So is when it ends, for one that is being closed.
    for said, shown in ((5, 5), ("soon", None), (-1, None), (True, None), (2**53, None)):
        federation.answer = {**federation.answer, "dissolves_ts": said}
        assert preview(hs2, HS1, "!far").get("dissolves_ts") == shown


@pytest.mark.parametrize(
    "answer",
    [
        None,
        [],
        "preview",
        {"name": "x", "member_count": 1, "join_mode": "open"},
        {"v": 1, "member_count": 1, "join_mode": "open"},
        {"v": 1, "name": "x", "member_count": -1, "join_mode": "open"},
        {"v": 1, "name": "x", "member_count": True, "join_mode": "open"},
        {"v": 1, "name": "x", "member_count": 1, "join_mode": "public"},
    ],
)
def test_an_answer_that_is_no_preview_counts_as_no_answer(answer: Any) -> None:
    hs2, federation = federated()
    federation.answer = answer
    error = refused(preview, hs2, HS1, "!far")
    assert (error.code, error.errcode) == (502, "USIR_COMMUNITY_REMOTE_UNREACHABLE")


def test_an_unreachable_server_is_reported_for_a_retry() -> None:
    hs2, federation = federated()
    federation.answer = pv.RemoteUnreachable("RequestSendFailed")
    error = refused(preview, hs2, HS1, "!far")
    assert (error.code, error.errcode) == (502, "USIR_COMMUNITY_REMOTE_UNREACHABLE")
    assert federation.summaries == []


def test_a_server_without_the_module_is_previewed_from_the_matrix_room_summary() -> None:
    hs2, federation = federated()
    federation.answer = pv.RemoteRefused(404, "M_UNRECOGNIZED")
    federation.summary = {
        "room_id": "!far",
        "room_type": "m.space",
        "name": "外面的社群",
        "avatar_url": "mxc://elsewhere.test/abcdef",
        "num_joined_members": 7,
        "join_rule": "knock",
        "topic": "not passed on",
    }
    assert preview(hs2, "elsewhere.test", "!far", localpart="reader") == {
        "v": 1,
        "name": "外面的社群",
        "avatar": "mxc://elsewhere.test/abcdef",
        "member_count": 7,
        "join_mode": "approval",
    }
    assert federation.summaries == [("@reader:hs2.usir.test", "!far", "elsewhere.test")]
    for rule, mode in (("public", "open"), ("knock_restricted", "approval"), ("invite", "invite")):
        federation.summary = {**federation.summary, "join_rule": rule}
        assert preview(hs2, "elsewhere.test", "!far")["join_mode"] == mode


def test_a_server_without_the_module_met_for_the_first_time_is_refused() -> None:
    # The policy lets it through until it is asked again. By default this server does
    # not deal with it: whoever joined from the card would leave again at once.
    hs2, federation = federated()
    federation.answer = pv.RemoteRefused(404, None)  # Synapse answers with a web page
    federation.summary = {"room_id": "!far", "room_type": "m.space", "name": "外面的社群"}
    policy = FakePolicy()
    hs2.module.ctx.policy.install(policy, owner="test")
    policy.strange_servers.add("elsewhere.test")
    error = refused(preview, hs2, "elsewhere.test", "!far")
    assert (error.code, error.errcode) == (403, "USIR_GOVERNANCE_SERVER_BLOCKED")
    assert federation.fetched == [("elsewhere.test", "!far")] and federation.summaries == []
    # Known now, so not even asked for the community.
    error = refused(preview, hs2, "elsewhere.test", "!far")
    assert (error.code, error.errcode) == (403, "USIR_GOVERNANCE_SERVER_BLOCKED")
    assert len(federation.fetched) == 1


def test_a_server_with_the_module_is_not_asked_what_it_is() -> None:
    hs1 = start_server(HS1)
    space_id = hs1.create_community("owner")
    hs2, _ = federated(hs1)
    policy = FakePolicy()
    hs2.module.ctx.policy.install(policy, owner="test")
    policy.strange_servers.add(HS1)  # nobody asks, so this never comes out
    assert preview(hs2, HS1, space_id)["join_mode"] == preview(hs1, HS1, space_id)["join_mode"]
    assert refused(preview, hs2, HS1, "!unknown").errcode == "USIR_COMMUNITY_NOT_FOUND"
    assert policy.strange_servers == {HS1}


def test_a_room_summary_that_is_not_a_space_or_not_there_is_not_found() -> None:
    hs2, federation = federated()
    federation.answer = pv.RemoteRefused(404, "M_UNRECOGNIZED")
    federation.summary = {"room_id": "!far", "name": "一个房间", "num_joined_members": 2}
    error = refused(preview, hs2, "elsewhere.test", "!far")
    assert (error.code, error.errcode) == (404, "USIR_COMMUNITY_NOT_FOUND")
    federation.summary = pv.RemoteRefused(404, "M_NOT_FOUND")
    error = refused(preview, hs2, "elsewhere.test", "!far")
    assert (error.code, error.errcode) == (404, "USIR_COMMUNITY_NOT_FOUND")
    federation.summary = pv.RemoteUnreachable("RequestSendFailed")
    error = refused(preview, hs2, "elsewhere.test", "!far")
    assert (error.code, error.errcode) == (502, "USIR_COMMUNITY_REMOTE_UNREACHABLE")


def test_blocked_servers_and_communities_are_refused_without_asking_them() -> None:
    hs2, federation = federated()
    federation.answer = {"v": 1, "name": "x", "member_count": 1, "join_mode": "open"}
    policy = FakePolicy()
    hs2.module.ctx.policy.install(policy, owner="test")
    policy.blocked_servers.add(HS1)
    error = refused(preview, hs2, HS1, "!far")
    assert (error.code, error.errcode) == (403, "USIR_GOVERNANCE_SERVER_BLOCKED")
    policy.blocked_servers.clear()
    policy.blocked_communities.add("!far")
    error = refused(preview, hs2, HS1, "!far")
    assert (error.code, error.errcode) == (403, "USIR_GOVERNANCE_COMMUNITY_BLOCKED")
    assert federation.fetched == []
    assert preview(hs2, HS1, "!near")["name"] == "x"


# -- the fetchers on Synapse's federation client and room summary handler -----------


class FakeFederationClient:
    def __init__(self, outcome: Any) -> None:
        self.outcome = outcome
        self.calls: list[tuple[str, str, dict[str, Any]]] = []

    async def get_json(self, destination: str, path: str, **kwargs: Any) -> Any:
        self.calls.append((destination, path, kwargs))
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


class FakeSummaryHandler:
    def __init__(self, outcome: Any) -> None:
        self.outcome = outcome
        self.calls: list[tuple[str, str, list[str]]] = []

    async def get_room_summary(self, requester: str, room_id: str, via: list[str]) -> Any:
        self.calls.append((requester, room_id, via))
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


class FakeHs:
    def __init__(self, client: FakeFederationClient, handler: FakeSummaryHandler) -> None:
        self.client = client
        self.handler = handler

    def get_federation_http_client(self) -> FakeFederationClient:
        return self.client

    def get_room_summary_handler(self) -> FakeSummaryHandler:
        return self.handler


class FakeApi:
    def __init__(self, outcome: Any, summary: Any = None) -> None:
        self._hs = FakeHs(FakeFederationClient(outcome), FakeSummaryHandler(summary))


def test_join_info_goes_through_the_federation_client() -> None:
    api = FakeApi({"v": 1})
    fetch, _ = pv.synapse_fetchers(api)
    assert resolve(fetch(HS1, "!a/b+c")) == {"v": 1}
    [(server_name, path, options)] = api._hs.client.calls
    assert (server_name, path) == (HS1, "/_usir/public/v1/join_info/%21a%2Fb%2Bc")
    assert_read_in_part(options.pop("parser"))
    assert options == {"timeout": pv.FETCH_TIMEOUT_MS, "ignore_backoff": True}


@pytest.mark.parametrize(
    ("raised", "expected"),
    [
        (
            HttpResponseException(404, "Not Found", b'{"errcode": "M_UNRECOGNIZED"}'),
            pv.RemoteRefused(404, "M_UNRECOGNIZED"),
        ),
        (
            HttpResponseException(410, "Gone", b'{"errcode": "USIR_COMMUNITY_DISSOLVED"}'),
            pv.RemoteRefused(410, "USIR_COMMUNITY_DISSOLVED"),
        ),
        (HttpResponseException(404, "Not Found", b"<html>"), pv.RemoteRefused(404, "M_UNKNOWN")),
        (HttpResponseException(429, "Too Many", b"{}"), pv.RemoteUnreachable()),
        (RequestSendFailed(ConnectionError(), can_retry=True), pv.RemoteUnreachable()),
        (TimeoutError(), pv.RemoteUnreachable()),
    ],
)
def test_federation_failures_are_told_apart(raised: Exception, expected: Exception) -> None:
    fetch, _ = pv.synapse_fetchers(FakeApi(raised))
    with pytest.raises(type(expected)) as caught:
        resolve(fetch(HS1, "!a"))
    if isinstance(expected, pv.RemoteRefused):
        assert isinstance(caught.value, pv.RemoteRefused)
        assert (caught.value.code, caught.value.errcode) == (expected.code, expected.errcode)


def test_the_room_summary_asks_through_the_server_of_the_link() -> None:
    api = FakeApi(None, {"room_type": "m.space"})
    _, summary = pv.synapse_fetchers(api)
    assert resolve(summary("@reader:hs2.usir.test", "!a", "elsewhere.test")) == {
        "room_type": "m.space"
    }
    assert api._hs.handler.calls == [("@reader:hs2.usir.test", "!a", ["elsewhere.test"])]
    for raised, expected in (
        (NotFoundError("Room not found or is not accessible"), pv.RemoteRefused),
        (SynapseError(400, "Missing via to query remote room"), pv.RemoteUnreachable),
        (RuntimeError(), pv.RemoteUnreachable),
    ):
        api._hs.handler.outcome = raised
        with pytest.raises(expected):
            resolve(summary("@reader:hs2.usir.test", "!a", "elsewhere.test"))


def test_the_contract_lists_every_code_the_endpoints_answer() -> None:
    listed: dict[str, set[str]] = {}
    for name in ("client-community.yaml", "public-community.yaml"):
        spec = yaml.safe_load((CONTRACTS / "http" / name).read_text())
        for operations in spec["paths"].values():
            for operation in operations.values():
                if operation.get("operationId") in ("previewCommunity", "getJoinInfo"):
                    listed[operation["operationId"]] = set(operation["x-usir-errors"])
    used = {value for name, value in vars(pv).items() if name.startswith("USIR_")}
    assert listed["previewCommunity"] == used
    # join_info answers for this server's communities only.
    assert listed["getJoinInfo"] == {"USIR_COMMUNITY_NOT_FOUND", "USIR_COMMUNITY_DISSOLVED"}
