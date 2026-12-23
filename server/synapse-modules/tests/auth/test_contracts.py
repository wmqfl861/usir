# SPDX-License-Identifier: AGPL-3.0-only
"""The HTTP contracts of WP1 against the routes of the module.

Every operation has its route and every route its operation. What the router answers
before a handler has a say (nobody logged in, sent by another site, a path, a query or a
body that cannot be read) is in the contract too: ``contracts.dispatch`` checks that with
each answer here, as with those in the other tests.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

import pytest
from synapse.api.errors import SynapseError

from tests import contracts
from tests.auth.harness import errcode, make_server
from tests.contracts import Operation
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, MAX_JSON_BODY_BYTES, Access, Group
from usir_synapse.common.testing import FakeRequest
from usir_synapse_dev.module import DevLoginConfig, DevLoginModule

OPERATIONS = tuple(op for op in contracts.operations() if op.owner == "wp1")
#: A value that each path parameter can have.
VALUES = {"code": "ABCDEFGHJKMNPQRS", "user_id": "@bo:hs1.usir.test"}
TOO_LARGE = b'{"v": 1, "x": "' + b"x" * MAX_JSON_BODY_BYTES + b'"}'


class Caller:
    """A server with every route of the three contracts, someone logged in on it, and an
    operator with a session."""

    def __init__(self) -> None:
        self.server = make_server(admin=True)
        DevLoginModule(DevLoginConfig(120_000), self.server.api)  # type: ignore[arg-type]
        self.token = self.server.api.login("ann")
        self.cookie = self.server.admin_login()

    def routes(self) -> dict[tuple[str, str], Access]:
        """WP1's routes, and who may call them."""
        return {
            (route.method, group.value + route.template): route.access
            for group in Group
            for route in self.server.module.ctx.router.routes(group)
            if route.owner in ("wp1", "dev")
        }

    def call(
        self,
        operation: Operation,
        *,
        values: dict[str, str] | None = None,
        query: dict[bytes, bytes] | None = None,
        body: bytes = b'{"v": 1}',
        headers: dict[str, str] | None = None,
        logged_in: bool = True,
    ) -> tuple[int, str]:
        """The status and the ``errcode`` of a refused request with these contents."""
        request = FakeRequest(
            operation.method,
            operation.path.format_map({**VALUES, **(values or {})}),
            body=body if operation.has_body else None,
            headers={"Content-Type": "application/json", **(headers or {})},
            cookies={ADMIN_SESSION_COOKIE: self.cookie} if logged_in else None,
            access_token=self.token if logged_in else None,
        )
        request.args = {name: [value] for name, value in (query or {}).items()}
        router = self.server.module.ctx.router
        with pytest.raises(SynapseError) as refused:
            contracts.dispatch(router, operation.group, request)
        return refused.value.code, errcode(refused.value)


@pytest.fixture(scope="module")
def caller() -> Caller:
    return Caller()


def every(what: Callable[[Operation], Any]) -> pytest.MarkDecorator:
    chosen = [op for op in OPERATIONS if what(op)]
    return pytest.mark.parametrize("operation", chosen, ids=lambda op: op.name)


def every_parameter(what: str) -> pytest.MarkDecorator:
    """One case for each parameter ``in_path`` or ``in_query``."""
    cases = [
        pytest.param(op, name, id=f"{op.name}-{name}")
        for op in OPERATIONS
        for name in getattr(op, what)
    ]
    return pytest.mark.parametrize(("operation", "name"), cases)


def test_every_operation_has_its_route_and_every_route_its_operation(caller: Caller) -> None:
    logins = {
        Access.NONE: "",
        Access.ADMIN_LOGIN: "",
        Access.USER: "matrixAccessToken",
        Access.ADMIN: "adminSession",
    }
    routes = {key: logins[access] for key, access in caller.routes().items()}
    assert routes == {(op.method, op.path): op.login for op in OPERATIONS}


@every(lambda op: op.login)
def test_nobody_logged_in(caller: Caller, operation: Operation) -> None:
    user = operation.login == "matrixAccessToken"
    code = "M_MISSING_TOKEN" if user else "USIR_ADMIN_SESSION_REQUIRED"
    assert caller.call(operation, logged_in=False) == (401, code)


@every(lambda op: op.group is Group.ADMIN and op.method != "GET")
def test_an_admin_request_from_another_site(caller: Caller, operation: Operation) -> None:
    site = {"Sec-Fetch-Site": "cross-site"}
    assert caller.call(operation, headers=site) == (403, "M_FORBIDDEN")
    if operation.has_body:
        form = {"Content-Type": "text/plain"}
        assert caller.call(operation, headers=form) == (415, "M_NOT_JSON")


@every_parameter("in_path")
def test_a_path_that_is_no_text(caller: Caller, operation: Operation, name: str) -> None:
    for odd in ("%FF", "%00"):
        assert caller.call(operation, values={name: odd}) == (400, "M_INVALID_PARAM")


@every_parameter("in_query")
def test_a_query_that_is_no_text(caller: Caller, operation: Operation, name: str) -> None:
    for odd in (b"\xff", b"\x00"):
        answer = caller.call(operation, query={name.encode(): odd})
        assert answer == (400, "M_INVALID_PARAM")


@every(lambda op: op.has_body)
def test_a_body_that_is_too_large_or_not_json(caller: Caller, operation: Operation) -> None:
    assert caller.call(operation, body=TOO_LARGE) == (413, "M_TOO_LARGE")
    assert caller.call(operation, body=b'{"v": 1') == (400, "M_NOT_JSON")
    assert caller.call(operation, body=b"[1]") == (400, "M_BAD_JSON")
