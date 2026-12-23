# SPDX-License-Identifier: AGPL-3.0-only
"""What the ingress proxy asks about federation requests: blocked servers are refused (AC8).

The proxy's side is tested in the dev environment.
"""

from __future__ import annotations

import inspect
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import HttpResponseException, SynapseError
from synapse.federation.transport.server._base import Authenticator, _parse_auth_header
from twisted.web.http_headers import Headers

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_SERVER_BLOCKED,
    USIR_SERVICE_UNAVAILABLE,
)
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Gate, Group
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    resolve,
    started,
)
from usir_synapse.governance import PROBE_TIMEOUT_MS
from usir_synapse.governance.federation import SMALL_ANSWER_BYTES
from usir_synapse.governance.ingress import PATH, FederationCheck, origins

HERE = "hs1.usir.test"
REST = ',key="ed25519:a",sig="AAAA"'
SPAM = f'X-Matrix origin="spam.example"{REST}'
GOOD = f'X-Matrix origin="good.example"{REST}'


class Request:
    method = b"GET"
    uri = b"/_matrix/federation/v1/version"

    def __init__(self, *authorization: str) -> None:
        values = [value.encode() for value in authorization]
        self.requestHeaders = Headers({b"Authorization": values} if values else {})
        self.requester: str | None = None


# ---- Reading the header -----------------------------------------------------------------


@pytest.mark.parametrize(
    ("header", "named"),
    [
        (SPAM, ["spam.example"]),
        ("X-Matrix origin=spam.example,key=ed25519:a,sig=AAAA", ["spam.example"]),
        ('X-Matrix   key="ed25519:a" ,\torigin="spam.example" , sig="AAAA"', ["spam.example"]),
        (f'X-Matrix ORIGIN="spam.example"{REST}', ["spam.example"]),
        (f'X-Matrix origin="spam\\.example"{REST}', ["spam.example"]),
        (f'X-Matrix origin="spam.example:8448"{REST}', ["spam.example:8448"]),
        # Named twice in one header: Synapse goes by the last one.
        (f'X-Matrix origin="good.example",origin="spam.example"{REST}', ["spam.example"]),
        ("Bearer syt_x", []),
        # Synapse takes the scheme in exactly this spelling only.
        (SPAM.replace("X-Matrix", "x-matrix"), []),
        ("X-Matrix", []),
        ("X-Matrix origin", []),
        ('X-Matrix origin="spam.example"', []),
        (f'X-Matrix origin="spam example"{REST}', []),
        (f'X-Matrix origin="spam.example."{REST}', []),
    ],
)
def test_the_servers_a_header_names(header: str, named: list[str]) -> None:
    assert origins([header.encode()]) == named


def test_a_header_that_is_not_utf_8_names_nobody() -> None:
    assert origins([b'X-Matrix origin="\xff",key="ed25519:a",sig="AAAA"']) == []


def test_every_header_counts() -> None:
    assert origins([GOOD.encode(), b"Bearer syt_x", SPAM.encode()]) == [
        "good.example",
        "spam.example",
    ]


def taken_for(*authorization: str) -> str | None:
    """The server whose signature Synapse checks for these headers; None if it refuses them."""
    checked: list[str] = []

    class Clock:
        def time_msec(self) -> int:
            return 1

    class Keyring:
        async def verify_json_for_server(self, name: str, _json: Any, _now: int) -> None:
            checked.append(name)

    class Store:
        async def get_destination_retry_timings(self, _name: str) -> None:
            return None

    authenticator = Authenticator.__new__(Authenticator)
    authenticator._clock = Clock()  # type: ignore[assignment]
    authenticator.keyring = Keyring()  # type: ignore[assignment]
    authenticator.server_name = HERE
    authenticator._is_mine_server_name = lambda name: name == HERE
    authenticator.store = Store()  # type: ignore[assignment]
    authenticator.federation_domain_whitelist = None
    try:
        origin = resolve(authenticator.authenticate_request(Request(*authorization), None))  # type: ignore[arg-type]
    except SynapseError:
        return None
    assert checked == [origin]
    return origin


@pytest.mark.parametrize(
    ("headers", "server"),
    [
        ((SPAM,), "spam.example"),
        ((GOOD, SPAM), "spam.example"),
        ((SPAM, GOOD), "good.example"),
        (("Bearer syt_x", SPAM), "spam.example"),
        ((SPAM, "Bearer syt_x"), "spam.example"),
        ((f'X-Matrix origin="good.example",origin="spam.example"{REST}',), "spam.example"),
        ((f'X-Matrix ORIGIN="spam\\.example"{REST}',), "spam.example"),
        ((SPAM.replace("X-Matrix", "x-matrix"),), None),
        ((SPAM.replace("X-Matrix ", "X-Matrix\t"),), None),
        (("X-Matrix origin", SPAM), None),
        ((), None),
    ],
)
def test_synapse_takes_a_request_for_one_of_the_servers_found(
    headers: tuple[str, ...], server: str | None
) -> None:
    # Fails here first when an upgrade of Synapse reads more spellings than the check.
    assert taken_for(*headers) == server
    if server is not None:
        assert server in origins(header.encode() for header in headers)


def test_the_private_parser_still_looks_as_expected() -> None:
    assert list(inspect.signature(_parse_auth_header).parameters) == ["header_bytes"]
    assert _parse_auth_header(SPAM.encode())[0] == "spam.example"


# ---- The answer to the proxy --------------------------------------------------------------


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        return AdminSession("s1", "ak", 2**50) if token == "cookie" else None


@dataclass
class FederationClient:
    failure: Exception | None = None
    calls: list[tuple[str, str, dict[str, Any]]] = field(default_factory=list)

    async def get_json(self, destination: str, path: str, **kwargs: Any) -> Any:
        self.calls.append((destination, path, kwargs))
        if self.failure is not None:
            raise self.failure
        return {"server": {"name": "Synapse"}}


class Server:
    """A server with the governance module, its admin API and its federation client."""

    def __init__(self, failure: Exception | None = None) -> None:
        self.api = FakeModuleApi()
        self.federation = client = FederationClient(failure)
        homeserver = type("HomeServer", (), {"get_federation_http_client": lambda _: client})
        self.api._hs = homeserver()  # type: ignore[attr-defined]
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        self.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        assert resolve(self.module.started)

    def _admin(self, method: str, entry: str) -> None:
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + "/blocked_servers/" + quote(entry, safe=""),
            json_body={"v": 1},
            cookies={ADMIN_SESSION_COOKIE: "cookie"},
        )
        status, _ = resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        assert status == 200
        self.api.advance(0)

    def block(self, entry: str) -> None:
        self._admin("PUT", entry)

    def unblock(self, entry: str) -> None:
        self._admin("DELETE", entry)

    def check(self, *authorization: str) -> tuple[int, dict[str, Any]]:
        resource = self.api.resources[PATH]
        assert isinstance(resource, FederationCheck)
        try:
            return resolve(resource._async_render_GET(Request(*authorization)))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, {"errcode": e.errcode}


REFUSED = (403, {"errcode": USIR_GOVERNANCE_SERVER_BLOCKED})
PASSED: tuple[int, dict[str, Any]] = (200, {})


def test_blocking_and_unblocking_take_effect_at_once() -> None:
    server = Server()
    assert server.check(SPAM) == PASSED
    server.block("spam.example")
    assert server.check(SPAM) == REFUSED
    assert server.check(GOOD) == PASSED
    server.unblock("spam.example")
    assert server.check(SPAM) == PASSED


def test_an_entry_covers_what_the_contract_says() -> None:
    server = Server()
    server.block("spam.example")
    server.block("*.bad.example")
    for name, refused in {
        "spam.example:8448": True,
        "SPAM.example": True,
        "a.spam.example": False,
        "a.bad.example": True,
        "bad.example": False,
    }.items():
        answer = server.check(f'X-Matrix origin="{name}"{REST}')
        assert answer == (REFUSED if refused else PASSED), name


def test_a_request_is_refused_when_any_of_its_headers_names_a_blocked_server() -> None:
    server = Server()
    server.block("spam.example")
    assert server.check(GOOD, SPAM) == REFUSED
    assert server.check(SPAM, GOOD) == REFUSED
    assert server.check("Bearer syt_x", SPAM) == REFUSED


def test_requests_that_name_nobody_pass() -> None:
    # Synapse answers what needs no signature, such as /version, and refuses the rest.
    server = Server()
    server.block("spam.example")
    assert server.check() == PASSED
    assert server.check("X-Matrix origin") == PASSED
    assert server.check("Bearer syt_x") == PASSED


def test_a_server_without_the_module_is_not_refused() -> None:
    # It answers /version like any Matrix server: this server's users cannot join rooms
    # there, but its requests are not refused.
    server = Server()
    governance = server.module.part("governance")
    assert resolve(governance.probe.probe("good.example")) is False
    assert not governance.servers.allowed("good.example")
    assert server.check(GOOD) == PASSED


def test_requests_wait_until_the_list_is_read() -> None:
    gate = Gate()
    check = FederationCheck(gate, lambda name: name == "spam.example")
    waiting = started(check._async_render_GET(Request(GOOD)))  # type: ignore[arg-type]
    assert not waiting.called
    gate.open()
    assert resolve(waiting) == PASSED


def test_nothing_passes_when_the_module_failed_to_start() -> None:
    gate = Gate()
    gate.open(failed=True)
    check = FederationCheck(gate, lambda _name: False)
    with pytest.raises(SynapseError) as failure:
        resolve(check._async_render_GET(Request(GOOD)))  # type: ignore[arg-type]
    assert (failure.value.code, failure.value.errcode) == (503, USIR_SERVICE_UNAVAILABLE)


# ---- After an unblock ---------------------------------------------------------------------


def test_an_unblocked_server_is_told_with_a_signed_request() -> None:
    server = Server()
    server.block("spam.example")
    assert server.federation.calls == []
    server.unblock("spam.example")
    assert len(server.federation.calls) == 1
    destination, path, kwargs = server.federation.calls[0]
    assert (destination, path) == ("spam.example", "/_matrix/federation/v1/version")
    assert kwargs["timeout"] == PROBE_TIMEOUT_MS and kwargs["ignore_backoff"] is True
    # Read with a size limit: the wake answer is small.
    assert kwargs["parser"].MAX_RESPONSE_SIZE == SMALL_ANSWER_BYTES


def test_nobody_is_told_when_no_server_is_named_or_it_is_still_blocked() -> None:
    server = Server()
    server.block("*.spam.example")
    server.block("a.spam.example")
    server.unblock("a.spam.example")
    server.unblock("*.spam.example")
    assert server.federation.calls == []


def test_an_unblocked_server_that_does_not_answer_is_let_be(
    caplog: pytest.LogCaptureFixture,
) -> None:
    server = Server(HttpResponseException(403, "no", b"{}"))
    server.block("spam.example")
    with caplog.at_level("INFO"):
        server.unblock("spam.example")
        server.block("other.example")
        server.unblock("other.example")
    assert [call[0] for call in server.federation.calls] == ["spam.example", "other.example"]
    told = [r.getMessage() for r in caplog.records if "unblocked server" in r.getMessage()]
    assert told == ["an unblocked server gave no answer (HttpResponseException)"] * 2
