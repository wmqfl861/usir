# SPDX-License-Identifier: AGPL-3.0-only
"""The app's directory routes: forwarded without the account or the address (AC5)."""

from __future__ import annotations

from typing import Any

import pytest
from wp10_directory_fakes import DIRECTORY_URL, Server, card, categories

from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeModuleApi, resolve
from usir_synapse.directory import Directory, DirectorySettings, parse_settings
from usir_synapse.directory.forwarder import (
    CATEGORIES_RETRY_MS,
    CATEGORIES_TTL_MS,
    SEARCH_LIMIT,
)

SEARCH = "/directory/search"
CATEGORIES = "/directory/categories"


def search(server: Server, body: Any, token: str, **kwargs: Any) -> tuple[int, dict[str, Any]]:
    return server.request(
        Group.CLIENT, "POST", SEARCH, json_body=body, access_token=token, **kwargs
    )


def test_search_forwards_only_the_search_fields() -> None:
    server = Server()
    token = server.api.login("alice")
    server.directory_service.answer(
        "/v1/search", (200, {"v": 1, "items": [card(1), card(2)], "next_cursor": "b2"})
    )
    status, body = search(
        server,
        {"v": 1, "q": "桌游", "category": "games", "lang": "zh", "tag": " ", "extra": "x"},
        token,
        headers={"X-Forwarded-For": "198.51.100.1"},
    )
    assert status == 200
    assert body == {"v": 1, "items": [card(1), card(2)], "next_cursor": "b2"}
    [request] = server.directory_service.requests
    assert (request.method, request.path) == ("POST", "/v1/search")
    # Blank filters are left out; no account, no address, no token, no unknown fields.
    assert request.body == {"v": 1, "q": "桌游", "category": "games", "lang": "zh"}
    assert request.headers == {"Content-Type": "application/json"}


def test_search_leaves_out_what_this_server_does_not_deal_with() -> None:
    server = Server()
    token = server.api.login("alice")
    governance = server.module.part("governance")
    blocked_space = card(3)["space_id"]
    resolve(governance.blocked.put("spam.example", None, server.api.clock.now_ms))
    resolve(
        governance.blocked_communities.put(
            blocked_space, "hs3.usir.test", None, None, server.api.clock.now_ms
        )
    )
    cards = [
        card(1),
        {**card(2), "server_name": "spam.example"},
        {**card(3), "server_name": "hs3.usir.test"},
        {**card(4), "server_name": "hs2.usir.test:8448"},
        {**card(5), "server_name": "a.spam.example"},
    ]
    server.directory_service.answer(
        "/v1/search", (200, {"v": 1, "items": cards, "next_cursor": "b2"})
    )
    status, body = search(server, {"v": 1, "q": "桌游"}, token)
    assert status == 200
    # This server's own, and a server not probed yet (allowed until its answer comes).
    assert body == {"v": 1, "items": [cards[0], cards[3], cards[4]], "next_cursor": "b2"}

    # A page can end up empty: the app keeps paging while there is a cursor.
    server.directory_service.answer(
        "/v1/search", (200, {"v": 1, "items": [cards[1], cards[2]], "next_cursor": "b3"})
    )
    assert search(server, {"v": 1, "q": "桌游"}, token) == (
        200,
        {"v": 1, "items": [], "next_cursor": "b3"},
    )


@pytest.mark.parametrize(
    ("body", "errcode"),
    [
        ({"q": "桌游"}, "M_MISSING_PARAM"),
        ({"v": 0}, "M_INVALID_PARAM"),
        ({"v": True}, "M_INVALID_PARAM"),
        ({"v": 1, "q": "长" * 101}, "M_INVALID_PARAM"),
        ({"v": 1, "q": 7}, "M_INVALID_PARAM"),
        ({"v": 1, "category": "Not A Key"}, "M_INVALID_PARAM"),
        ({"v": 1, "category": "games\n"}, "M_INVALID_PARAM"),
        ({"v": 1, "lang": "zh\n"}, "M_INVALID_PARAM"),
        ({"v": 1, "tag": "标" * 33}, "M_INVALID_PARAM"),
        ({"v": 1, "tag": "标\x00"}, "M_INVALID_PARAM"),
        ({"v": 1, "tag": "\ud83c"}, "M_INVALID_PARAM"),
        ({"v": 1, "q": "\ud83c"}, "M_INVALID_PARAM"),
        ({"v": 1, "lang": "chinese"}, "M_INVALID_PARAM"),
        ({"v": 1, "cursor": "c" * 513}, "M_INVALID_PARAM"),
    ],
)
def test_search_fields_are_checked(body: dict[str, Any], errcode: str) -> None:
    server = Server()
    status, answer = search(server, body, server.api.login("alice"))
    assert (status, answer["errcode"]) == (400, errcode)
    # Synapse logs error messages: they never repeat what was sent.
    for value in body.values():
        if isinstance(value, str):
            assert value not in answer["error"]
    assert server.directory_service.requests == []


def test_search_text_stays_out_of_the_url() -> None:
    server = Server()
    status, answer = server.request(
        Group.CLIENT, "GET", SEARCH, query={"q": "桌游"}, access_token=server.api.login("a")
    )
    assert (status, answer["errcode"]) == (405, "M_UNRECOGNIZED")


def test_directory_routes_need_an_access_token() -> None:
    server = Server()
    assert search(server, {"v": 1}, "not-a-token")[0] == 401
    assert server.get(Group.CLIENT, CATEGORIES)[0] == 401


def test_search_is_rate_limited_per_account() -> None:
    server = Server()
    alice, bob = server.api.login("alice"), server.api.login("bob")
    for _ in range(SEARCH_LIMIT.burst):
        assert search(server, {"v": 1}, alice)[0] == 200
    status, answer = search(server, {"v": 1}, alice)
    assert (status, answer["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    assert search(server, {"v": 1}, bob)[0] == 200


@pytest.mark.parametrize(
    ("answer", "status", "errcode"),
    [
        (ConnectionRefusedError(), 503, "USIR_DIRECTORY_UNAVAILABLE"),
        ((500, {"errcode": "M_UNKNOWN"}), 503, "USIR_DIRECTORY_UNAVAILABLE"),
        ((200, b"<html>"), 503, "USIR_DIRECTORY_UNAVAILABLE"),
        ((200, {"v": 1}), 503, "USIR_DIRECTORY_UNAVAILABLE"),
        ((400, {"errcode": "M_INVALID_PARAM"}), 400, "M_INVALID_PARAM"),
        ((429, {"errcode": "M_LIMIT_EXCEEDED", "retry_after_ms": 3000}), 429, "M_LIMIT_EXCEEDED"),
    ],
)
def test_directory_failures(answer: Any, status: int, errcode: str) -> None:
    server = Server()
    server.directory_service.answer("/v1/search", answer)
    got_status, got = search(server, {"v": 1, "cursor": "b2"}, server.api.login("alice"))
    assert (got_status, got["errcode"]) == (status, errcode)
    if status == 429:
        assert got["retry_after_ms"] == 3000


def test_cards_that_name_no_community_are_dropped() -> None:
    server = Server()
    items = [card(1), "not a card", {"name": "no ids"}, card(2)]
    server.directory_service.answer("/v1/search", (200, {"v": 1, "items": items}))
    status, body = search(server, {"v": 1}, server.api.login("alice"))
    assert (status, body) == (200, {"v": 1, "items": [card(1), card(2)]})


def test_categories_are_cached_and_refreshed_in_the_background() -> None:
    server = Server()
    token = server.api.login("alice")
    service = server.directory_service
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(1))
    server.api.clock.advance(CATEGORIES_TTL_MS - 1)
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(1))
    assert service.paths() == ["/v1/categories"]
    # After an hour the old copy is served and a new one fetched in the background.
    service.answer("/v1/categories", (200, categories(2)))
    server.api.clock.advance(1)
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(1))
    server.api.advance(0)
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(2))
    assert service.paths() == ["/v1/categories"] * 2


def test_categories_survive_an_unreachable_directory() -> None:
    server = Server()
    token = server.api.login("alice")
    service = server.directory_service
    service.answer("/v1/categories", ConnectionRefusedError())
    status, body = server.get(Group.CLIENT, CATEGORIES, access_token=token)
    assert (status, body["errcode"]) == (503, "USIR_DIRECTORY_UNAVAILABLE")
    # Not asked again at once: the next users get 503 without waiting.
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token)[0] == 503
    assert len(service.requests) == 1
    service.answer("/v1/categories", (200, categories(1)))
    server.api.clock.advance(CATEGORIES_RETRY_MS)
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(1))
    # Once there is a copy, an unreachable directory serves the copy.
    service.answer("/v1/categories", (503, {}))
    server.api.clock.advance(CATEGORIES_TTL_MS)
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(1))
    server.api.advance(0)
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(1))
    # ... and asks again after the retry time, not on every request.
    asked = len(service.requests)
    server.api.advance(0)
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token) == (200, categories(1))
    server.api.advance(0)
    assert len(service.requests) == asked
    server.api.clock.advance(CATEGORIES_RETRY_MS)
    server.get(Group.CLIENT, CATEGORIES, access_token=token)
    server.api.advance(0)
    assert len(service.requests) == asked + 1


@pytest.mark.parametrize(
    "answer",
    [
        {"v": 1, "version": 0, "categories": []},
        {
            "v": 1,
            "version": 1,
            "categories": [{"key": "Games", "names": {"zh-Hans": "", "en": ""}}],
        },
        {"v": 1, "version": 1, "categories": [{"key": "games", "names": {"en": "Games"}}]},
        {"v": 1, "version": 1, "categories": "games"},
    ],
)
def test_categories_that_break_the_contract_are_not_served(answer: dict[str, Any]) -> None:
    server = Server()
    server.directory_service.answer("/v1/categories", (200, answer))
    status, body = server.get(Group.CLIENT, CATEGORIES, access_token=server.api.login("a"))
    assert (status, body["errcode"]) == (503, "USIR_DIRECTORY_UNAVAILABLE")


def test_a_server_without_a_directory() -> None:
    server = Server(url=None)
    token = server.api.login("alice")
    info = server.get(Group.CLIENT, "/server_info")[1]
    assert info["directory"] is False
    assert server.get(Group.CLIENT, CATEGORIES, access_token=token)[0] == 503
    assert search(server, {"v": 1}, token)[0] == 503
    assert server.directory_service.requests == []
    assert Server().get(Group.CLIENT, "/server_info")[1]["directory"] is True


def test_settings() -> None:
    assert parse_settings({}) == DirectorySettings()
    assert parse_settings({"url": DIRECTORY_URL + "/"}) == DirectorySettings(DIRECTORY_URL)
    assert parse_settings({"url": "http://directory:8090/base"}).url == "http://directory:8090/base"
    for bad in (
        "ftp://directory.usir.test",
        "https://",
        "https://user:pw@directory.usir.test",
        "https://directory.usir.test/?a=1",
        "https://directory.usir.test/#x",
        "https://[::1",
        7,
    ):
        with pytest.raises(ValueError, match="base URL"):
            parse_settings({"url": bad})
    with pytest.raises(ValueError, match="no options"):
        parse_settings({"url": DIRECTORY_URL, "timeout": 5})


def test_the_directory_needs_governance() -> None:
    from usir_synapse.common.context import build_context, parse_config

    ctx = build_context(FakeModuleApi(), parse_config({"subpackages": ["directory"]}))  # type: ignore[arg-type]
    with pytest.raises(ValueError, match="governance"):
        Directory(ctx, DirectorySettings(DIRECTORY_URL))
    Directory(ctx, DirectorySettings())  # without a directory it is not needed
    resolve(Directory(ctx, DirectorySettings()).start())
