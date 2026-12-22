# SPDX-License-Identifier: AGPL-3.0-only
"""The governance admin API: the block list (AC8) and the governance log."""

from __future__ import annotations

from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest
import yaml
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import Governance

HERE = "hs1.usir.test"
COOKIE = "session-of-ak"


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class Admin:
    def __init__(self) -> None:
        self.api = FakeModuleApi()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        self.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        assert resolve(self.module.started)

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    def call(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        cookie: str | None = COOKIE,
        raw: bytes | None = None,
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            body=raw,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, {"errcode": e.errcode}

    def block(self, entry: str, note: str | None = None) -> tuple[int, dict[str, Any]]:
        body = {"v": 1} if note is None else {"v": 1, "note": note}
        return self.call("PUT", "/blocked_servers/" + quote(entry, safe=""), body)

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]


@pytest.fixture
def admin() -> Admin:
    return Admin()


def test_blocking_takes_effect_at_once_and_is_logged(admin: Admin) -> None:
    assert admin.governance.servers.allowed("spam.example")
    st, res = admin.block("spam.example", "sends spam")
    assert st == 200
    assert res["server"]["entry"] == "spam.example" and res["server"]["note"] == "sends spam"
    assert isinstance(res["server"]["blocked_ts"], int)
    assert not admin.governance.servers.allowed("spam.example:8448")
    assert admin.actions() == [("ak", "server.block", "spam.example", "sends spam")]


def test_the_list_is_sorted_by_entry(admin: Admin) -> None:
    for entry in ("zz.example", "*.spam.example", "aa.example"):
        assert admin.block(entry)[0] == 200
    st, res = admin.call("GET", "/blocked_servers")
    assert st == 200
    assert [item["entry"] for item in res["items"]] == [
        "*.spam.example",
        "aa.example",
        "zz.example",
    ]
    assert all("note" not in item for item in res["items"])


def test_blocking_again_changes_only_the_note(admin: Admin) -> None:
    _, first = admin.block("spam.example", "first")
    admin.api.advance(60_000)
    st, again = admin.block("spam.example", "second")
    assert st == 200
    assert again["server"]["blocked_ts"] == first["server"]["blocked_ts"]
    assert again["server"]["note"] == "second"
    assert [a[1] for a in admin.actions()] == ["server.block", "server.note"]


def test_a_put_without_a_body_blocks_without_a_note(admin: Admin) -> None:
    st, res = admin.call("PUT", "/blocked_servers/spam.example", raw=b"")
    assert st == 200 and "note" not in res["server"]


def test_wildcards_block_the_names_below_the_domain(admin: Admin) -> None:
    assert admin.block("*.spam.example")[0] == 200
    servers = admin.governance.servers
    assert not servers.allowed("a.spam.example") and not servers.allowed("b.a.spam.example")
    assert servers.allowed("spam.example")


@pytest.mark.parametrize("entry", ["hs1.usir.test", "*.usir.test"])
def test_this_server_cannot_block_itself(admin: Admin, entry: str) -> None:
    st, res = admin.block(entry)
    assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")
    assert admin.actions() == []


@pytest.mark.parametrize(
    "entry", ["Spam.Example", "spam.example:8448", "spam example", "*", "*.", "a" * 256, "@x"]
)
def test_malformed_entries_are_refused(admin: Admin, entry: str) -> None:
    st, res = admin.block(entry)
    assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")


def test_ipv6_literals_can_be_blocked(admin: Admin) -> None:
    assert admin.block("[2001:db8::1]")[0] == 200
    assert not admin.governance.servers.allowed("[2001:db8::1]:8448")


@pytest.mark.parametrize(
    ("body", "errcode"),
    [
        ({"note": "x"}, "M_MISSING_PARAM"),
        ({"v": 2}, "M_INVALID_PARAM"),
        ({"v": True}, "M_INVALID_PARAM"),
        ({"v": 1, "note": 5}, "M_INVALID_PARAM"),
        ({"v": 1, "note": "x" * 1001}, "M_INVALID_PARAM"),
        ({"v": 1, "note": "x\x00"}, "M_INVALID_PARAM"),
        ({"v": 1, "note": "\ud800"}, "M_INVALID_PARAM"),
    ],
)
def test_bad_bodies_are_refused(admin: Admin, body: dict[str, Any], errcode: str) -> None:
    st, res = admin.call("PUT", "/blocked_servers/spam.example", body)
    assert (st, res["errcode"]) == (400, errcode)
    assert resolve(admin.governance.blocked.list()) == []


def test_unblocking_takes_effect_at_once_and_is_logged(admin: Admin) -> None:
    admin.block("spam.example")
    st, res = admin.call("DELETE", "/blocked_servers/spam.example")
    assert (st, res) == (200, {"v": 1})
    assert admin.governance.servers.allowed("spam.example")
    assert [a[1] for a in admin.actions()] == ["server.block", "server.unblock"]
    st, res = admin.call("DELETE", "/blocked_servers/spam.example")
    assert (st, res["errcode"]) == (404, "M_NOT_FOUND")


@pytest.mark.parametrize(
    ("method", "path"),
    [
        ("GET", "/blocked_servers"),
        ("PUT", "/blocked_servers/spam.example"),
        ("DELETE", "/blocked_servers/spam.example"),
    ],
)
def test_the_block_list_needs_an_admin_session(admin: Admin, method: str, path: str) -> None:
    body = {"v": 1} if method == "PUT" else None
    st, res = admin.call(method, path, body, cookie=None)
    assert (st, res["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    st, res = admin.call(method, path, body, cookie="someone-else")
    assert (st, res["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")
    assert admin.actions() == []


def test_the_list_is_read_back_from_the_database(admin: Admin) -> None:
    # What a restart does: memory starts empty and start() loads the table.
    admin.block("spam.example")
    blocked = admin.governance.blocked
    blocked.replace([])
    assert admin.governance.servers.allowed("spam.example")
    resolve(blocked.load())
    assert not admin.governance.servers.allowed("spam.example")


def test_every_admin_route_of_governance_is_in_the_contract(admin: Admin) -> None:
    contract = Path(__file__).resolve().parents[4] / "contracts/http/admin-governance.yaml"
    paths = yaml.safe_load(contract.read_text())["paths"]
    operations = {
        (method.upper(), path.removeprefix(constants.HTTP_ADMIN_V1))
        for path, item in paths.items()
        for method in item
        if method in ("get", "put", "post", "delete", "patch")
    }
    routes = {
        (route.method, route.template)
        for route in admin.module.ctx.router.routes(Group.ADMIN)
        if route.owner == "wp10"
    }
    assert len(routes) > 20
    assert routes - operations == set()
