# SPDX-License-Identifier: AGPL-3.0-only
"""The admin back end: login links, the session cookie, invite codes, tunables."""

from __future__ import annotations

import base64
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any
from urllib.parse import quote

import pytest

from tests import contracts
from tests.auth.harness import ADMIN_LINK_KEY, Server, make_server
from usir_synapse.auth.admin import (
    LINK_LIMIT,
    LINK_TTL_MS,
    SESSION_TTL_MS,
    AdminLinkKey,
    config_body,
    make_link_token,
    read_link_token,
)
from usir_synapse.common import constants
from usir_synapse.common.router import Group
from usir_synapse.common.signing import b64url, b64url_decode
from usir_synapse.common.testing import FakeRequest, resolve
from usir_synapse.common.tunables import LOWER_WAIT_MS, Tunables

KEY = AdminLinkKey.parse(ADMIN_LINK_KEY)
OTHER = AdminLinkKey(b"\x09" * 32)
NOW = 1_800_000_000_000
SERVER = "hs1.usir.test"


@pytest.fixture
def server() -> Server:
    return make_server(admin=True)


def errcode(answer: dict[str, Any]) -> str:
    return str(answer.get("errcode"))


def exchange(server: Server, token: str, **kwargs: Any) -> tuple[int, dict[str, Any], Any]:
    return server.admin_request("POST", "/session", {"v": 1, "link_token": token}, **kwargs)


def link(server: Server, actor: str = "ak", **kwargs: Any) -> str:
    return make_link_token(KEY, SERVER, actor, server.api.clock.now_ms, **kwargs)


# -- login links ------------------------------------------------------------------------


def test_links_round_trip() -> None:
    token = make_link_token(KEY, SERVER, "ak", NOW)
    found = read_link_token(KEY, SERVER, token, NOW + LINK_TTL_MS - 1)
    assert (found.actor, found.expires_ts) == ("ak", NOW + LINK_TTL_MS)
    assert len(found.nonce) == 16
    assert make_link_token(KEY, SERVER, "ak", NOW) != token  # a new nonce each time


@pytest.mark.parametrize(
    ("key", "server_name", "at"),
    [
        (OTHER, SERVER, NOW),  # another key
        (KEY, "hs2.usir.test", NOW),  # another server
        (KEY, SERVER, NOW + LINK_TTL_MS),  # expired
    ],
)
def test_links_check_key_server_and_time(key: AdminLinkKey, server_name: str, at: int) -> None:
    token = make_link_token(KEY, SERVER, "ak", NOW)
    with pytest.raises(ValueError):
        read_link_token(key, server_name, token, at)


def test_tampered_links_fail() -> None:
    raw = bytearray(b64url_decode(make_link_token(KEY, SERVER, "ak", NOW)))
    for i in (0, 5, 20, len(raw) - 1):
        changed = bytearray(raw)
        changed[i] ^= 1
        with pytest.raises(ValueError):
            read_link_token(KEY, SERVER, b64url(bytes(changed)), NOW)
    for broken in ("", "x", "a+b/", b64url(b"\x01" * 20)):
        with pytest.raises(ValueError):
            read_link_token(KEY, SERVER, broken, NOW)


@pytest.mark.parametrize("actor", ["", "Ak", "-ak", "a" * 33, "a b", "ä"])
def test_actor_names(actor: str) -> None:
    with pytest.raises(ValueError):
        make_link_token(KEY, SERVER, actor, NOW)


def test_link_lifetimes() -> None:
    make_link_token(KEY, SERVER, "ak", NOW, ttl_ms=24 * 3600 * 1000)
    for ttl in (0, 24 * 3600 * 1000 + 1):
        with pytest.raises(ValueError):
            make_link_token(KEY, SERVER, "ak", NOW, ttl_ms=ttl)


# -- the session ------------------------------------------------------------------------


def test_a_link_gives_a_session_once(server: Server) -> None:
    token = link(server)
    status, answer, request = exchange(server, token)
    assert status == 200
    assert answer == {"v": 1, "expires_ts": server.api.clock.now_ms + SESSION_TTL_MS}
    cookie = request.set_cookies["usir_admin_session"]
    assert cookie["path"] == "/_usir/admin/"
    assert (cookie["secure"], cookie["httpOnly"], cookie["sameSite"]) == (True, True, "strict")
    assert cookie["max_age"] == str(SESSION_TTL_MS // 1000)
    status, answer, _ = exchange(server, token)
    assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID")
    status, answer, _ = server.admin_request("GET", "/config", cookie=cookie["value"])
    assert status == 200


def test_bad_links_are_refused(server: Server) -> None:
    for token in ("nonsense", make_link_token(OTHER, SERVER, "ak", server.api.clock.now_ms)):
        status, answer, request = exchange(server, token)
        assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID")
        assert request.set_cookies == {}
    expired = link(server)
    server.api.clock.advance(LINK_TTL_MS)
    assert exchange(server, expired)[0] == 401


def test_only_refusals_are_rate_limited(server: Server) -> None:
    for _ in range(LINK_LIMIT.burst):
        assert exchange(server, "nonsense")[0] == 401
    status, answer, _ = exchange(server, "nonsense")
    assert (status, errcode(answer)) == (429, "M_LIMIT_EXCEEDED")
    assert answer["retry_after_ms"] > 0
    assert exchange(server, link(server))[0] == 200  # a good link still works
    assert exchange(server, "nonsense", address="198.51.100.9")[0] == 401  # per address


def test_other_sites_cannot_log_a_browser_in(server: Server) -> None:
    for headers in ({"Origin": "https://evil.example"}, {"Sec-Fetch-Site": "cross-site"}):
        status, answer, request = exchange(server, link(server), headers=headers)
        assert (status, errcode(answer)) == (403, "M_FORBIDDEN")
        assert request.set_cookies == {}
    status, _, _ = exchange(server, link(server), headers={"Origin": "https://hs1.usir.test"})
    assert status == 200


def test_without_a_link_key_no_session_starts() -> None:
    server = make_server()
    token = make_link_token(KEY, SERVER, "ak", server.api.clock.now_ms)
    status, answer, _ = exchange(server, token)
    assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID")


def test_sessions_end(server: Server) -> None:
    cookie = server.admin_login()
    server.api.clock.advance(SESSION_TTL_MS - 1)
    assert server.admin_request("GET", "/config", cookie=cookie)[0] == 200
    server.api.clock.advance(1)
    status, answer, _ = server.admin_request("GET", "/config", cookie=cookie)
    assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID")
    server.run_sweep()
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_admin_sessions") == [(0,)]


def test_who_is_logged_in(server: Server) -> None:
    cookie = server.admin_login("ak")
    status, answer, _ = server.admin_request("GET", "/session", cookie=cookie)
    assert status == 200
    assert answer == {
        "v": 1,
        "actor": "ak",
        "expires_ts": server.api.clock.now_ms + SESSION_TTL_MS,
    }


def test_logging_out(server: Server) -> None:
    cookie = server.admin_login()
    other = server.admin_login("someone-else")
    status, _, request = server.admin_request("DELETE", "/session", cookie=cookie)
    assert status == 200
    assert request.set_cookies["usir_admin_session"]["max_age"] == "0"
    assert server.admin_request("GET", "/config", cookie=cookie)[0] == 401
    assert server.admin_request("GET", "/config", cookie=other)[0] == 200


def test_who_else_is_logged_in(server: Server) -> None:
    first = server.admin_login("install")
    server.api.clock.advance(60_000)
    cookie = server.admin_login("ak")
    status, answer, _ = server.admin_request("GET", "/sessions", cookie=cookie)
    now = server.api.clock.now_ms

    def session(actor: str, started: int, current: bool) -> dict[str, Any]:
        expires = started + SESSION_TTL_MS
        return {"actor": actor, "created_ts": started, "expires_ts": expires, "current": current}

    assert status == 200
    # The newest first; nothing in it helps to take a session over.
    assert answer == {
        "v": 1,
        "items": [session("ak", now, True), session("install", now - 60_000, False)],
    }
    _, answer, _ = server.admin_request("GET", "/sessions", cookie=first)
    assert [(s["actor"], s["current"]) for s in answer["items"]] == [
        ("ak", False),
        ("install", True),
    ]
    # Neither one that has logged out nor one that has expired is there any more.
    server.admin_request("DELETE", "/session", cookie=cookie)
    third = server.admin_login("bea")
    server.api.clock.advance(SESSION_TTL_MS - 60_000)
    _, answer, _ = server.admin_request("GET", "/sessions", cookie=third)
    assert [s["actor"] for s in answer["items"]] == ["bea"]


def test_ending_every_session(server: Server) -> None:
    """For when somebody else may have got in: the caller's own ends too, because it may be
    the one that they have."""
    server.admin_login("gone")
    server.api.clock.advance(SESSION_TTL_MS)  # over by itself: not counted below
    cookie, other = server.admin_login("ak"), server.admin_login("install")
    status, answer, request = server.admin_request("DELETE", "/sessions", cookie=cookie)
    assert (status, answer) == (200, {"v": 1, "ended": 1})
    cleared = request.set_cookies["usir_admin_session"]
    assert (cleared["value"], cleared["max_age"], cleared["path"]) == ("", "0", "/_usir/admin/")
    for ended in (cookie, other):
        status, answer, _ = server.admin_request("GET", "/session", cookie=ended)
        assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID")
    assert governance_log(server) == [("ak", "session.end_all", "1", None)]
    # With a new link one is in again, and alone.
    server.api.clock.advance(1)
    cookie = server.admin_login("ak")
    assert server.admin_request("DELETE", "/sessions", cookie=cookie)[1]["ended"] == 0


def test_ending_every_session_voids_the_links_made_before(server: Server) -> None:
    unused = link(server, "install", ttl_ms=24 * 3600 * 1000)
    server.api.clock.advance(1)
    cookie = server.admin_login("ak")
    server.admin_request("DELETE", "/sessions", cookie=cookie)
    same_moment = link(server)
    for token in (unused, same_moment):
        status, answer, request = exchange(server, token)
        assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID")
        assert answer["error"] == "every login was ended after the link was made"
        assert request.set_cookies == {}
    server.api.clock.advance(1)
    assert exchange(server, link(server))[0] == 200
    server.api.clock.advance(12 * 3600 * 1000)
    assert exchange(server, unused)[0] == 401


def test_a_clock_that_was_fast_locks_nobody_out(server: Server) -> None:
    """Every session was ended while the clock was a day ahead; put right, it would refuse
    each new link for a day."""
    server.admin_request("DELETE", "/sessions", cookie=server.admin_login("ak"))
    server.api.clock.advance(-24 * 3600 * 1000)
    assert exchange(server, link(server))[0] == 200


def test_replacing_the_link_key_ends_the_sessions(server: Server) -> None:
    """Whoever had the old key could make a link until it was replaced, and log in with it."""
    cookie = server.admin_login("ak")
    restarted = make_server(admin=True, restart_of=server)
    assert restarted.admin_request("GET", "/session", cookie=cookie)[0] == 200
    other_key = base64.b64encode(bytes(range(32))).decode("ascii")
    replaced = make_server({"auth": {"admin_link_key": other_key}}, restart_of=server)
    status, answer, _ = replaced.admin_request("GET", "/session", cookie=cookie)
    assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID")
    # Nor is it listed or counted any more.
    own = replaced.admin_login("bea")
    _, answer, _ = replaced.admin_request("GET", "/sessions", cookie=own)
    assert [session["actor"] for session in answer["items"]] == ["bea"]
    without_a_key = make_server(restart_of=server)
    for ended in (cookie, own):
        assert without_a_key.admin_request("GET", "/session", cookie=ended)[0] == 401
    assert replaced.admin_request("DELETE", "/sessions", cookie=own)[1]["ended"] == 0


def test_the_database_holds_neither_cookie_nor_key(server: Server) -> None:
    cookie = server.admin_login()
    dump = "\n".join(server.api.db.conn.iterdump())
    assert KEY.fingerprint in dump
    key = base64.b64decode(ADMIN_LINK_KEY)
    for secret in (cookie, ADMIN_LINK_KEY, b64url(key), key.hex()):
        assert secret not in dump


# -- invite codes -------------------------------------------------------------------------


def test_issuing_listing_and_revoking_invite_codes(server: Server) -> None:
    cookie = server.admin_login()
    expires_ts = server.api.clock.now_ms + 86_400_000
    status, invite, _ = server.admin_request(
        "POST", "/invite_codes", {"v": 1, "max_uses": 3, "expires_ts": expires_ts}, cookie=cookie
    )
    assert status == 200
    assert (invite["uses"], invite["max_uses"], invite["expires_ts"]) == (0, 3, expires_ts)
    assert invite["revoked"] is False
    status, page, _ = server.admin_request("GET", "/invite_codes", cookie=cookie)
    assert [item["code"] for item in page["items"]] == [invite["code"]]
    assert "next_cursor" not in page
    status, _, _ = server.admin_request("DELETE", f"/invite_codes/{invite['code']}", cookie=cookie)
    assert status == 200
    status, page, _ = server.admin_request("GET", "/invite_codes", cookie=cookie)
    assert page["items"][0]["revoked"] is True
    status, answer, _ = server.admin_request(
        "DELETE", "/invite_codes/ZZZZ-ZZZZ-ZZZZ", cookie=cookie
    )
    assert (status, errcode(answer)) == (404, "M_NOT_FOUND")


def test_invite_pages(server: Server) -> None:
    cookie = server.admin_login()
    for _ in range(101):
        server.invite()
    status, first, _ = server.admin_request("GET", "/invite_codes", cookie=cookie)
    assert len(first["items"]) == 100 and first["next_cursor"]
    status, second, _ = server.admin_request(
        "GET", "/invite_codes", cookie=cookie, query={"cursor": first["next_cursor"]}
    )
    assert len(second["items"]) == 1
    codes = {item["code"] for item in first["items"] + second["items"]}
    assert len(codes) == 101
    status, answer, _ = server.admin_request(
        "GET", "/invite_codes", cookie=cookie, query={"cursor": "a/b"}
    )
    assert (status, errcode(answer)) == (400, "M_INVALID_PARAM")


@pytest.mark.parametrize(
    "body",
    [
        {"v": 1, "max_uses": 0},
        {"v": 1, "max_uses": "3"},
        {"v": 1, "max_uses": True},
        {"v": 1, "expires_ts": 5},
        {"v": 2},
    ],
)
def test_bad_invite_requests(server: Server, body: dict[str, Any]) -> None:
    cookie = server.admin_login()
    status, answer, _ = server.admin_request("POST", "/invite_codes", body, cookie=cookie)
    assert (status, errcode(answer)) == (400, "M_INVALID_PARAM")


def test_admin_calls_need_the_session(server: Server) -> None:
    for method, path in (
        ("GET", "/invite_codes"),
        ("POST", "/invite_codes"),
        ("DELETE", "/invite_codes/AAAA-AAAA-AAAA"),
        ("GET", "/config"),
        ("PATCH", "/config"),
        ("GET", "/session"),
        ("DELETE", "/session"),
        ("GET", "/sessions"),
        ("DELETE", "/sessions"),
    ):
        body = {"v": 1} if method in ("POST", "PATCH") else None
        status, answer, _ = server.admin_request(method, path, body)
        assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_REQUIRED"), path
        status, answer, _ = server.admin_request(method, path, body, cookie="made-up")
        assert (status, errcode(answer)) == (401, "USIR_ADMIN_SESSION_INVALID"), path


# -- the governance log --------------------------------------------------------------------


def governance_log(server: Server, *, logins: bool = False) -> list[tuple[Any, ...]]:
    """What the operators changed, or with ``logins`` who logged in and out."""
    rows = server.api.db.query(
        "SELECT actor, action, target, note FROM usir_governance_actions ORDER BY action_id"
    )
    return [row for row in rows if (row[1] in ("session.start", "session.end")) == logins]


def test_who_logs_in_and_out_is_in_the_governance_log(server: Server) -> None:
    """Whoever got hold of a link and only looks around is seen as well."""
    cookies = [server.admin_login("ak"), server.admin_login("bea"), server.admin_login("ak")]
    server.admin_request("GET", "/config", cookie=cookies[1])
    server.admin_request("DELETE", "/session", cookie=cookies[2])
    entries = governance_log(server, logins=True)
    assert [(actor, action) for actor, action, _, _ in entries] == [
        ("ak", "session.start"),
        ("bea", "session.start"),
        ("ak", "session.start"),
        ("ak", "session.end"),
    ]
    # Which of the two logins of that name ended, and nothing that helps to take one over.
    ids = [target for _, _, target, _ in entries]
    assert ids[3] == ids[2]
    assert len(set(ids)) == 3
    assert not any(target in cookie for target in ids for cookie in cookies)
    assert {note for *_, note in entries} == {None}


def test_links_that_let_nobody_in_are_not_in_the_governance_log(server: Server) -> None:
    """Anybody can send those, and the log is kept for good."""
    used = link(server)
    assert exchange(server, used)[0] == 200
    for token in (used, "nonsense", make_link_token(OTHER, SERVER, "ak", NOW)):
        assert exchange(server, token)[0] == 401
    assert len(governance_log(server, logins=True)) == 1


def test_nobody_gets_in_when_the_login_cannot_be_recorded(server: Server) -> None:
    async def broken(*_: Any) -> None:
        raise RuntimeError("the database is gone")

    record = server.module.ctx.hooks.admin_action._handlers
    working, record[:] = record[:], [("test", broken)]
    token = link(server)
    request = FakeRequest(
        "POST", constants.HTTP_ADMIN_V1 + "/session", json_body={"v": 1, "link_token": token}
    )
    with pytest.raises(RuntimeError):
        contracts.dispatch(server.module.ctx.router, Group.ADMIN, request)
    assert request.set_cookies == {}
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_admin_sessions") == [(0,)]
    record[:] = working
    assert exchange(server, token)[0] == 401  # the link is used up all the same
    assert exchange(server, link(server))[0] == 200


def test_changes_go_into_the_governance_log(server: Server) -> None:
    cookie = server.admin_login("ak")
    _, invite, _ = server.admin_request("POST", "/invite_codes", {"v": 1}, cookie=cookie)
    group = invite["code"].split("-")[0]
    # The code as someone may type it: the log still has its first group.
    typed = invite["code"].replace("-", "").lower()
    status, _, _ = server.admin_request("DELETE", f"/invite_codes/{typed}", cookie=cookie)
    assert status == 200
    values = {"auth.registration_key": False, "auth.pow_difficulty_key": 3}
    server.admin_request("PATCH", "/config", {"v": 1, "values": values}, cookie=cookie)
    assert governance_log(server) == [
        ("ak", "invite.create", group, None),
        ("ak", "invite.revoke", group, None),
        ("ak", "config.set", "auth.pow_difficulty_key", "3"),
        ("ak", "config.set", "auth.registration_key", "false"),
    ]


def test_what_changes_nothing_is_not_in_the_governance_log(server: Server) -> None:
    cookie = server.admin_login()
    for method, path, body in (
        ("GET", "/invite_codes", None),
        ("GET", "/config", None),
        ("GET", "/sessions", None),
        ("POST", "/invite_codes", {"v": 1, "max_uses": 0}),
        ("DELETE", "/invite_codes/ZZZZ-ZZZZ-ZZZZ", None),
        ("PATCH", "/config", {"v": 1, "values": {"auth.pow_difficulty_key": 99}}),
        ("PATCH", "/config", {"v": 1, "values": {}}),
    ):
        server.admin_request(method, path, body, cookie=cookie)
    assert governance_log(server) == []


#: What the database says when the log takes no row. The module knows of no such error.
FULL = "this takes no row"


@contextmanager
def full_log(server: Server) -> Iterator[None]:
    """The governance log takes no row, and the caller gets to see that."""
    server.api.db.conn.execute(
        "CREATE TRIGGER full BEFORE INSERT ON usir_governance_actions"
        f" BEGIN SELECT RAISE(ABORT, '{FULL}'); END"
    )
    with pytest.raises(Exception, match=FULL):
        yield
    server.api.db.conn.execute("DROP TRIGGER full")


def changeable(server: Server) -> tuple[Any, ...]:
    """All that the changes below are about, as it is now."""
    tables = ("usir_auth_invite_codes", "usir_common_tunables", "usir_auth_login_guards")
    rows = [server.api.db.query(f"SELECT * FROM {table}") for table in tables]  # noqa: S608
    return rows, server.module.ctx.tunables.snapshot()


def issue_a_code(_: Server) -> tuple[str, str, Any]:
    return "POST", "/invite_codes", {"v": 1}


def revoke_a_code(server: Server) -> tuple[str, str, Any]:
    return "DELETE", f"/invite_codes/{server.invite().code}", None


def change_tunables(_: Server) -> tuple[str, str, Any]:
    values = {"auth.registration_key": False, "auth.pow_difficulty_key": 3}
    return "PATCH", "/config", {"v": 1, "values": values}


def remove_a_passphrase(server: Server) -> tuple[str, str, Any]:
    user_id = "@someone:hs1.usir.test"
    resolve(server.auth.login_guard.guards.set(user_id, None, (), "a hash", None))
    return "DELETE", f"/accounts/{quote(user_id)}/login_guard", None


#: operationId -> the request, on a server where it has something to do, and what the log
#: gets of it.
CHANGES: dict[str, tuple[Callable[[Server], tuple[str, str, Any]], list[str]]] = {
    "createInviteCode": (issue_a_code, ["invite.create"]),
    "revokeInviteCode": (revoke_a_code, ["invite.revoke"]),
    "updateConfig": (change_tunables, ["config.set", "config.set"]),
    "removeLoginGuard": (remove_a_passphrase, ["account.remove_login_guard"]),
}


def test_no_change_is_left_out() -> None:
    """Those of the sessions have tests of their own."""
    changing = {
        operation.name
        for operation in contracts.operations()
        if operation.group is Group.ADMIN and operation.owner == "wp1" and operation.method != "GET"
    }
    sessions = {"createAdminSession", "deleteAdminSession", "endAdminSessions"}
    assert changing == CHANGES.keys() | sessions


@pytest.mark.parametrize("operation", CHANGES)
def test_what_cannot_be_logged_is_not_done(server: Server, operation: str) -> None:
    prepare, logged = CHANGES[operation]
    cookie = server.admin_login()
    method, path, body = prepare(server)
    before = changeable(server)
    with full_log(server):
        server.admin_request(method, path, body, cookie=cookie)
    assert changeable(server) == before
    # Doing it again later is safe.
    assert server.admin_request(method, path, body, cookie=cookie)[0] == 200
    assert changeable(server) != before
    assert [action for _, action, _, _ in governance_log(server)] == logged


@pytest.mark.parametrize("path", ["/session", "/sessions"])
def test_sessions_end_also_when_that_cannot_be_logged(server: Server, path: str) -> None:
    """Whoever is not to be in the back end has to go."""
    cookie = server.admin_login()
    with full_log(server):
        server.admin_request("DELETE", path, cookie=cookie)
    assert server.admin_request("GET", "/session", cookie=cookie)[0] == 401


def test_the_admin_endpoints_work_without_governance() -> None:
    server = make_server({"subpackages": ["auth"]}, admin=True)
    cookie = server.admin_login()
    assert server.admin_request("POST", "/invite_codes", {"v": 1}, cookie=cookie)[0] == 200
    assert server.admin_request("DELETE", "/sessions", cookie=cookie)[0] == 200


# -- tunables ---------------------------------------------------------------------------


def test_reading_the_tunables(server: Server) -> None:
    cookie = server.admin_login()
    status, config, _ = server.admin_request("GET", "/config", cookie=cookie)
    assert status == 200
    values = config["values"]
    required = values["auth.invite_code_required"]
    assert (required["value"], required["default"], required["type"]) == (False, False, "boolean")
    assert required["description"]
    difficulty = values["auth.pow_difficulty_key"]
    assert {k: v for k, v in difficulty.items() if k != "description"} == {
        "value": 2,
        "default": 8,
        "type": "integer",
        "min": 0,
        "max": 24,
    }
    definitions = server.module.ctx.tunables.definitions()
    assert set(values) == {t.key for t in definitions if not t.tests_only}
    kinds = {entry["type"] for entry in values.values()}
    assert kinds <= {"boolean", "integer", "number", "string"}


def test_the_config_body_describes_each_kind() -> None:
    tunables = Tunables(None, lambda: NOW)  # type: ignore[arg-type]  # define() needs no db
    tunables.define("demo.mode", "slow", doc="How fast.", choices=("slow", "fast"))
    tunables.define("demo.share", 0.5, doc="A share.", minimum=0.0, maximum=1.0)
    tunables.define("demo.on", True, doc="A switch.")
    tunables.define("demo.days", 30, doc="Days kept.", lowering_deletes=True)
    tunables.define("demo.day_ms", 1000, doc="A day.", tests_only=True)
    assert config_body(tunables) == {
        "v": 1,
        "values": {
            "demo.days": {
                "value": 30,
                "default": 30,
                "type": "integer",
                "description": "Days kept.",
                "lower_after_days": 7,
            },
            "demo.mode": {
                "value": "slow",
                "default": "slow",
                "type": "string",
                "description": "How fast.",
                "choices": ["slow", "fast"],
            },
            "demo.on": {
                "value": True,
                "default": True,
                "type": "boolean",
                "description": "A switch.",
            },
            "demo.share": {
                "value": 0.5,
                "default": 0.5,
                "type": "number",
                "description": "A share.",
                "min": 0.0,
                "max": 1.0,
            },
        },
    }


def test_changing_tunables_takes_effect_at_once(server: Server) -> None:
    cookie = server.admin_login()
    status, config, _ = server.admin_request(
        "PATCH",
        "/config",
        {"v": 1, "values": {"auth.registration_key": False, "auth.pow_difficulty_key": 3}},
        cookie=cookie,
    )
    assert status == 200
    assert config["values"]["auth.registration_key"]["value"] is False
    registration = server.request("GET", "/server_info")[1]["registration"]
    assert registration["methods"] == []
    assert registration["challenge"]["key"]["difficulty"] == 3


def test_keeping_something_for_less_time_waits_a_week() -> None:
    server = make_server({"subpackages": ["auth", "governance", "retention"]}, admin=True)
    cookie = server.admin_login("ak")

    def change(days: int) -> dict[str, Any]:
        body = {"v": 1, "values": {"retention.dm_days": days}}
        status, config, _ = server.admin_request("PATCH", "/config", body, cookie=cookie)
        assert status == 200
        entry = config["values"]["retention.dm_days"]
        return {k: v for k, v in entry.items() if k == "value" or k.startswith("next_")}

    waits_until = server.api.clock.now_ms + LOWER_WAIT_MS
    assert change(1) == {"value": 3, "next_value": 1, "next_from_ts": waits_until}
    assert change(3) == {"value": 3}  # taken back
    assert change(30) == {"value": 30}
    assert governance_log(server) == [
        ("ak", "config.set", "retention.dm_days", days) for days in ("1", "3", "30")
    ]


def test_what_only_tests_change_is_neither_listed_nor_changed() -> None:
    server = make_server({"subpackages": ["auth", "retention"]}, admin=True)
    cookie = server.admin_login()
    _, config, _ = server.admin_request("GET", "/config", cookie=cookie)
    assert "retention.dm_days" in config["values"]
    assert "retention.day_ms" not in config["values"]
    before = server.module.ctx.tunables.get("retention.day_ms")
    body = {"v": 1, "values": {"retention.day_ms": 1000}}
    status, answer, _ = server.admin_request("PATCH", "/config", body, cookie=cookie)
    assert (status, errcode(answer)) == (400, "M_INVALID_PARAM")
    assert server.module.ctx.tunables.get("retention.day_ms") == before


@pytest.mark.parametrize(
    ("values", "expected"),
    [
        (None, "M_MISSING_PARAM"),
        ([], "M_INVALID_PARAM"),
        ({"auth.no_such_thing": 1}, "M_INVALID_PARAM"),
        ({"auth.pow_difficulty_key": 99}, "M_INVALID_PARAM"),
        ({"auth.registration_key": "no"}, "M_INVALID_PARAM"),
    ],
)
def test_bad_changes_change_nothing(server: Server, values: Any, expected: str) -> None:
    cookie = server.admin_login()
    before = server.module.ctx.tunables.snapshot()
    body: dict[str, Any] = {"v": 1}
    if values is not None:
        body["values"] = values
    if isinstance(values, dict):
        body["values"] = {"auth.invite_code_required": True, **values}
    status, answer, _ = server.admin_request("PATCH", "/config", body, cookie=cookie)
    assert (status, errcode(answer)) == (400, expected)
    assert server.module.ctx.tunables.snapshot() == before
