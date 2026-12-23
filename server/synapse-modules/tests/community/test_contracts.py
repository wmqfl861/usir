# SPDX-License-Identifier: AGPL-3.0-only
"""The HTTP contracts of WP2 against the routes of the module.

Every operation has its route and every route its operation. What the router answers before
a handler has a say (nobody logged in, a path, a query or a body that cannot be read) is in
the contract too: the servers of ``wp2_fakes`` hold every answer against it.
"""

from __future__ import annotations

from typing import Any
from urllib.parse import quote

import pytest
from synapse.module_api.errors import Codes, SynapseError
from wp2_fakes import start_server

from tests import contracts
from tests.contracts import Operation
from usir_synapse.common.router import MAX_JSON_BODY_BYTES, Access, Group
from usir_synapse.common.testing import FakeRequest, resolve

OPERATIONS = tuple(op for op in contracts.operations() if op.owner == "wp2")
TOO_LARGE = b'{"v": 1, "x": "' + b"x" * MAX_JSON_BODY_BYTES + b'"}'


class Caller:
    """A server with every route of WP2, and ann, who owns a community on it."""

    def __init__(self) -> None:
        self.server = start_server(subpackages=("community", "retention", "media"))
        #: A value that each parameter can have.
        self.values = {
            "space_id": self.server.create_community("ann"),
            "server_name": self.server.api.server_name,
            "cursor": "mc_0",
        }
        self.token = self.server.api.login("ann")

    def refusal(
        self,
        operation: Operation,
        *,
        in_path: dict[str, str] | None = None,
        in_query: dict[str, bytes] | None = None,
        body: bytes = b'{"v": 1}',
        logged_in: bool = True,
    ) -> tuple[int, str]:
        """The status and the ``errcode`` of a refused request, which has these contents and
        is in order otherwise."""
        path = {name: quote(self.values[name], safe="") for name in operation.in_path}
        query = {name: self.values[name].encode() for name in operation.in_query}
        request = FakeRequest(
            operation.method,
            operation.path.format_map({**path, **(in_path or {})}),
            body=body if operation.has_body else None,
            headers={"Content-Type": "application/json"},
            access_token=self.token if logged_in else None,
        )
        given = {**query, **(in_query or {})}
        request.args = {name.encode(): [value] for name, value in given.items()}
        router = self.server.module.ctx.router
        with pytest.raises(SynapseError) as refused:
            resolve(router.dispatch(operation.group, request))  # type: ignore[arg-type]
        code = refused.value.errcode
        return refused.value.code, code.value if isinstance(code, Codes) else code


@pytest.fixture(scope="module")
def caller() -> Caller:
    return Caller()


def every(what: str) -> pytest.MarkDecorator:
    chosen = [op for op in OPERATIONS if getattr(op, what)]
    return pytest.mark.parametrize("operation", chosen, ids=lambda op: op.name)


def every_parameter(what: str) -> pytest.MarkDecorator:
    """One case for each parameter ``in_path`` or ``in_query``."""
    cases: list[Any] = [
        pytest.param(op, name, id=f"{op.name}-{name}")
        for op in OPERATIONS
        for name in getattr(op, what)
    ]
    return pytest.mark.parametrize(("operation", "name"), cases)


def test_every_operation_has_its_route_and_every_route_its_operation(caller: Caller) -> None:
    logins = {Access.NONE: "", Access.USER: "matrixAccessToken"}
    routes = {
        (route.method, group.value + route.template): logins[route.access]
        for group in (Group.CLIENT, Group.PUBLIC)  # the one for operators is in WP10's contract
        for route in caller.server.module.ctx.router.routes(group)
        if route.owner == "wp2"
    }
    assert routes == {(op.method, op.path): op.login for op in OPERATIONS}


@every("login")
def test_nobody_logged_in(caller: Caller, operation: Operation) -> None:
    assert caller.refusal(operation, logged_in=False) == (401, "M_MISSING_TOKEN")


@every_parameter("in_path")
def test_a_path_that_is_no_text(caller: Caller, operation: Operation, name: str) -> None:
    for odd in ("%FF", "%00"):
        assert caller.refusal(operation, in_path={name: odd}) == (400, "M_INVALID_PARAM")


@every_parameter("in_query")
def test_a_query_that_is_no_text(caller: Caller, operation: Operation, name: str) -> None:
    for odd in (b"\xff", b"\x00"):
        assert caller.refusal(operation, in_query={name: odd}) == (400, "M_INVALID_PARAM")


@every("has_body")
def test_a_body_that_is_too_large_or_not_json(caller: Caller, operation: Operation) -> None:
    assert caller.refusal(operation, body=TOO_LARGE) == (413, "M_TOO_LARGE")
    assert caller.refusal(operation, body=b'{"v": 1') == (400, "M_NOT_JSON")
    assert caller.refusal(operation, body=b"[1]") == (400, "M_BAD_JSON")
