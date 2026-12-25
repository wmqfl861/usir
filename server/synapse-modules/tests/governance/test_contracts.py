# SPDX-License-Identifier: AGPL-3.0-only
"""The three HTTP contracts of WP10 against the routes of the module.

Every operation of client-governance.yaml, public-governance.yaml and
admin-governance.yaml has its route, and each of them answers a path, a query or a body
that cannot be read with a Matrix error and a status that its contract lists.
"""

from __future__ import annotations

import base64
import re
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import pytest
import yaml
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, Access, AdminSession, Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.reports import Report

CONTRACTS = Path(__file__).resolve().parents[4] / "contracts" / "http"
FILES = ("client-governance.yaml", "public-governance.yaml", "admin-governance.yaml")
METHODS = ("get", "put", "post", "patch", "delete")
COOKIE = "session-of-ak"
#: Larger than any body the module reads.
TOO_LARGE = b'{"v": 1, "x": "' + b"x" * 1024 * 1024 + b'"}'
#: A value that each path parameter can have.
VALUES = {
    "report_id": "r_" + "A" * 22,
    "user_id": "@bo:hs1.usir.test",
    "space_id": "!" + "s" * 43,
    "room_id": "!" + "r" * 43,
    "event_id": "$" + "e" * 43,
    "server_name": "hs1.usir.test",
    "media_id": "AbCdEf",
    "entry": "spam.example",
    "announcement_id": "A" * 22,
}


@dataclass(frozen=True)
class Operation:
    name: str
    method: str
    path: str
    in_path: tuple[str, ...]
    in_query: tuple[str, ...]
    has_body: bool
    answers: frozenset[int]

    @property
    def group(self) -> Group:
        return next(group for group in Group if self.path.startswith(group.value + "/"))


def operations() -> Iterator[Operation]:
    files = {path.name: yaml.safe_load(path.read_text()) for path in CONTRACTS.glob("*.yaml")}

    def parameter(name: str, given: dict[str, Any]) -> dict[str, Any]:
        if "$ref" not in given:
            return given
        file, pointer = given["$ref"].split("#")
        found = files[file or name]
        for part in pointer.strip("/").split("/"):
            found = found[part]
        return found

    for name in FILES:
        for path, item in files[name]["paths"].items():
            for method in METHODS:
                if method not in item:
                    continue
                given = [parameter(name, p) for p in item[method].get("parameters", [])]
                yield Operation(
                    name=item[method]["operationId"],
                    method=method.upper(),
                    path=path,
                    in_path=tuple(p["name"] for p in given if p["in"] == "path"),
                    in_query=tuple(p["name"] for p in given if p["in"] == "query"),
                    has_body="requestBody" in item[method],
                    answers=frozenset(int(status) for status in item[method]["responses"]),
                )


OPERATIONS = tuple(operations())


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="0123456789abcdef", actor="ak", expires_ts=2**50)
        return None


class Server:
    """The official server: all routes of the three contracts."""

    def __init__(self) -> None:
        self.api = FakeModuleApi()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config(
                {
                    # The list of a community's files is answered by the media package (WP2).
                    "subpackages": ["governance", "directory", "media"],
                    "directory": {"url": "https://directory.usir.test"},
                    "governance": {
                        "directory_assertion_key": base64.b64encode(bytes(range(32))).decode()
                    },
                }
            ),
            self.api,
            http=FakeAdminApi(self.api),
        )
        self.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        assert resolve(self.module.started)
        self.token = self.api.login("ann")
        # An operation on a report looks it up before it reads the body.
        governance = self.module.part("governance")
        assert isinstance(governance, Governance)
        community = {"space_id": VALUES["space_id"], "via": ["hs2.usir.test"], "name": "Books"}
        report = Report(
            report_id=VALUES["report_id"],
            origin="local",
            from_server=self.api.server_name,
            created_ts=0,
            received_ts=0,
            target={"kind": "community", "community": community},
            reason="spam",
            evidence=[],
            recipients=[],
        )
        resolve(governance.reports.store.insert(report))

    def call(
        self,
        operation: Operation,
        *,
        values: dict[str, str] | None = None,
        query: dict[bytes, bytes] | None = None,
        body: bytes = b'{"v": 1}',
    ) -> tuple[int, str]:
        """The status and the ``errcode`` of a request with these contents."""
        request = FakeRequest(
            operation.method,
            operation.path.format_map({**VALUES, **(values or {})}),
            body=body if operation.has_body else None,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: COOKIE},
            access_token=self.token,
        )
        request.args = {name: [value] for name, value in (query or {}).items()}
        try:
            return resolve(
                self.module.ctx.router.dispatch(operation.group, request)  # type: ignore[arg-type]
            )[0], ""
        except SynapseError as e:
            return e.code, e.errcode


@pytest.fixture(scope="module")
def server() -> Server:
    return Server()


def with_(what: str) -> list[Any]:
    """The operations that have this kind of input, one case for each parameter."""
    if what == "has_body":
        return [pytest.param(op, id=op.name) for op in OPERATIONS if op.has_body]
    return [
        pytest.param(op, name, id=f"{op.name}-{name}")
        for op in OPERATIONS
        for name in getattr(op, what)
    ]


def test_every_operation_has_its_route_and_every_route_its_operation(server: Server) -> None:
    wanted = {(op.method, op.path) for op in OPERATIONS}
    routes = {
        (route.method, group.value + route.template): route.owner
        for group in Group
        for route in server.module.ctx.router.routes(group)
    }
    assert wanted - set(routes) == set()
    assert {key for key, owner in routes.items() if owner == "wp10"} - wanted == set()


def test_no_route_of_the_backend_answers_without_a_session() -> None:
    """With every package on, whichever of them has the route. The one exception is the
    exchange of a login link, which is how a session begins."""
    api = FakeModuleApi()
    key = base64.b64encode(bytes(range(32))).decode()
    module = UsirModule(  # type: ignore[arg-type]
        UsirModule.parse_config(
            {
                "auth": {"admin_link_key": key},
                "directory": {"url": "https://directory.usir.test"},
                "governance": {"directory_assertion_key": key},
            }
        ),
        api,
        http=FakeAdminApi(api),
    )
    assert resolve(module.started)
    routes = module.ctx.router.routes(Group.ADMIN)
    assert {route.owner for route in routes} >= {"wp1", "wp2", "wp10"}
    without = {(route.method, route.template) for route in routes if route.access != Access.ADMIN}
    assert without == {("POST", "/session")}
    for route in routes:
        if route.access != Access.ADMIN:
            continue
        path = Group.ADMIN.value + re.sub(r"\{\w+\}", "x", route.template)
        headers = {"Content-Type": "application/json"}
        request = FakeRequest(route.method, path, body=b'{"v": 1}', headers=headers)
        with pytest.raises(SynapseError) as refused:
            resolve(module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        answer = (refused.value.code, refused.value.errcode)
        assert answer == (401, "USIR_ADMIN_SESSION_REQUIRED"), (route.method, route.template)


@pytest.mark.parametrize(("operation", "name"), with_("in_path"))
def test_a_path_that_is_not_utf_8(server: Server, operation: Operation, name: str) -> None:
    assert server.call(operation, values={name: "%FF"}) == (400, "M_INVALID_PARAM")
    assert 400 in operation.answers


@pytest.mark.parametrize(("operation", "name"), with_("in_query"))
def test_a_query_that_is_not_utf_8(server: Server, operation: Operation, name: str) -> None:
    # An operation may miss another parameter first (M_MISSING_PARAM).
    query = {other.encode(): b"open" for other in operation.in_query}
    status, code = server.call(operation, query={**query, name.encode(): b"\xff"})
    assert (status, code) == (400, "M_INVALID_PARAM")
    assert 400 in operation.answers


@pytest.mark.parametrize("operation", with_("has_body"))
def test_a_body_that_is_too_large_or_not_json(server: Server, operation: Operation) -> None:
    assert server.call(operation, body=TOO_LARGE) == (413, "M_TOO_LARGE")
    assert server.call(operation, body=b'{"v": 1') == (400, "M_NOT_JSON")
    assert {400, 413} <= operation.answers
