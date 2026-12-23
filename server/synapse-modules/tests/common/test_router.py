# SPDX-License-Identifier: AGPL-3.0-only
"""The shared router: matching, authentication, the admin session checks, the gate."""

from __future__ import annotations

from ipaddress import ip_network
from typing import Any
from urllib.parse import unquote_to_bytes

import pytest
from synapse.module_api.errors import SynapseError

from usir_synapse.common import constants
from usir_synapse.common.router import (
    ADMIN_SESSION_COOKIE,
    MAX_JSON_BODY_BYTES,
    UNAVAILABLE_RETRY_MS,
    Access,
    AdminSession,
    Call,
    ClientAddressPolicy,
    Gate,
    Group,
    Router,
    _GroupResource,
    compile_template,
    normalize_origin,
    router_for,
)
from usir_synapse.common.testing import FakeModuleApi, FakeRequest, resolve, started

CLIENT = constants.HTTP_CLIENT_V1
ADMIN = constants.HTTP_ADMIN_V1
PUBLIC = constants.HTTP_PUBLIC_V1


class Recorder:
    def __init__(self) -> None:
        self.calls: list[Call] = []

    async def __call__(self, call: Call) -> tuple[int, dict[str, Any]]:
        self.calls.append(call)
        return 200, {"ok": True, "params": call.params}


class Sessions:
    def __init__(self) -> None:
        self.valid = {"good": AdminSession("s1", "operator-1", 2**53 - 1)}
        self.seen: list[str] = []

    async def verify(self, token: str) -> AdminSession | None:
        self.seen.append(token)
        return self.valid.get(token)


@pytest.fixture
def api() -> FakeModuleApi:
    return FakeModuleApi(public_baseurl="https://hs1.usir.test/")


@pytest.fixture
def router(api: FakeModuleApi) -> Router:
    return Router(api)  # type: ignore[arg-type]


def dispatch(router: Router, group: Group, request: FakeRequest) -> tuple[int, dict[str, Any]]:
    return resolve(router.dispatch(group, request))  # type: ignore[arg-type]


def error(router: Router, group: Group, request: FakeRequest) -> SynapseError:
    with pytest.raises(SynapseError) as raised:
        dispatch(router, group, request)
    return raised.value


# -- registration ------------------------------------------------------------


def test_one_leaf_resource_per_group(api: FakeModuleApi, router: Router) -> None:
    assert sorted(api.resources) == sorted([CLIENT, ADMIN, PUBLIC])
    for resource in api.resources.values():
        assert isinstance(resource, _GroupResource)
        assert resource.isLeaf


def test_router_for_shares_one_router_per_api() -> None:
    api = FakeModuleApi()
    first = router_for(api)  # type: ignore[arg-type]
    assert router_for(api) is first  # type: ignore[arg-type]
    assert router_for(FakeModuleApi()) is not first  # type: ignore[arg-type]
    assert len(api.resources) == 3


@pytest.mark.parametrize(
    ("group", "access"),
    [
        (Group.PUBLIC, Access.USER),
        (Group.PUBLIC, Access.ADMIN),
        (Group.ADMIN, Access.NONE),
        (Group.ADMIN, Access.USER),
        (Group.CLIENT, Access.ADMIN),
        (Group.CLIENT, Access.ADMIN_LOGIN),
        (Group.PUBLIC, Access.ADMIN_LOGIN),
    ],
)
def test_group_and_access_must_fit(router: Router, group: Group, access: Access) -> None:
    with pytest.raises(ValueError):
        router.add(group, "GET", "/x", Recorder(), access=access, owner="wp1")


def test_duplicate_routes_and_methods_are_refused(router: Router) -> None:
    router.add(Group.CLIENT, "GET", "/x/{a}", Recorder(), access=Access.USER, owner="wp1")
    with pytest.raises(ValueError, match="registered by wp1"):
        router.add(Group.CLIENT, "get", "/x/{a}", Recorder(), access=Access.USER, owner="wp2")
    with pytest.raises(ValueError, match="unsupported method"):
        router.add(Group.CLIENT, "TRACE", "/y", Recorder(), access=Access.USER, owner="wp1")
    router.add(Group.CLIENT, "POST", "/x/{a}", Recorder(), access=Access.USER, owner="wp1")
    assert [r.method for r in router.routes(Group.CLIENT)] == ["GET", "POST"]


@pytest.mark.parametrize(
    "template", ["", "x", "/x/", "//x", "/x//y", "/x/{A}", "/x/{a b}", "/x/a?b", "/{1a}", "/x\n"]
)
def test_bad_templates(template: str) -> None:
    with pytest.raises(ValueError):
        compile_template(template)


def test_templates_match_whole_segments() -> None:
    pattern = compile_template("/communities/{space_id}/members")
    match = pattern.match("/communities/abc/members")
    assert match and match.groupdict() == {"space_id": "abc"}
    assert not pattern.match("/communities/a/b/members")
    assert not pattern.match("/communities/abc/members/x")
    assert not pattern.match("/communities//members")


# -- matching ------------------------------------------------------------------


def test_unknown_paths_and_methods(router: Router) -> None:
    router.add(Group.CLIENT, "GET", "/things", Recorder(), access=Access.NONE, owner="wp1")
    for path in (f"{CLIENT}/nothing", CLIENT, f"{CLIENT}/things/", f"{CLIENT}/things/x"):
        e = error(router, Group.CLIENT, FakeRequest("GET", path))
        assert (e.code, e.errcode) == (404, "M_UNRECOGNIZED"), path
    e = error(router, Group.CLIENT, FakeRequest("POST", f"{CLIENT}/things"))
    assert (e.code, e.errcode) == (405, "M_UNRECOGNIZED")


def test_head_is_answered_like_get(router: Router) -> None:
    handler = Recorder()
    router.add(Group.PUBLIC, "GET", "/info", handler, access=Access.NONE, owner="wp10")
    assert dispatch(router, Group.PUBLIC, FakeRequest("HEAD", f"{PUBLIC}/info"))[0] == 200


def test_a_handler_may_write_its_answer_itself(router: Router) -> None:
    """A file, for example. Synapse's resource sends nothing more when it gets None."""
    seen: list[Call] = []

    async def handler(call: Call) -> None:
        seen.append(call)

    router.add(Group.PUBLIC, "GET", "/file", handler, access=Access.NONE, owner="t")
    request = FakeRequest("GET", PUBLIC + "/file")
    assert dispatch(router, Group.PUBLIC, request) is None
    assert [call.request for call in seen] == [request]


def test_path_parameters_are_percent_decoded(router: Router) -> None:
    handler = Recorder()
    router.add(
        Group.CLIENT, "GET", "/rooms/{room_id}/x/{key}", handler, access=Access.NONE, owner="wp2"
    )
    path = f"{CLIENT}/rooms/%21abc%3Ahs1.usir.test/x/%E4%B8%AD"
    status, body = dispatch(router, Group.CLIENT, FakeRequest("GET", path))
    assert status == 200
    assert body["params"] == {"room_id": "!abc:hs1.usir.test", "key": "中"}


#: No text: bytes that are not UTF-8 (the last is half of a surrogate pair), and U+0000,
#: which PostgreSQL refuses even to compare.
NO_TEXT = ("%FF", "a%00", "%ED%A0%80")


@pytest.mark.parametrize("odd", NO_TEXT)
def test_path_parameters_that_are_no_text(router: Router, odd: str) -> None:
    handler = Recorder()
    router.add(
        Group.CLIENT, "GET", "/rooms/{room_id}/x/{key}", handler, access=Access.NONE, owner="wp2"
    )
    for path, name in ((f"/rooms/{odd}/x/y", "room_id"), (f"/rooms/r/x/{odd}", "key")):
        e = error(router, Group.CLIENT, FakeRequest("GET", CLIENT + path))
        assert (e.code, e.errcode, e.msg) == (400, "M_INVALID_PARAM", f"{name} is invalid")
    assert handler.calls == []


def test_query_parameters(router: Router) -> None:
    handler = Recorder()
    router.add(Group.PUBLIC, "GET", "/search", handler, access=Access.NONE, owner="wp10")
    dispatch(router, Group.PUBLIC, FakeRequest("GET", f"{PUBLIC}/search", query={"q": "猫"}))
    assert handler.calls[0].query("q") == "猫"
    assert handler.calls[0].query("missing") is None


@pytest.mark.parametrize("odd", NO_TEXT)
def test_query_parameters_that_are_no_text(router: Router, odd: str) -> None:
    async def search(call: Call) -> tuple[int, dict[str, Any]]:
        return 200, {"q": call.query("q")}

    router.add(Group.PUBLIC, "GET", "/search", search, access=Access.NONE, owner="wp10")
    request = FakeRequest("GET", f"{PUBLIC}/search")
    request.args = {b"q": [unquote_to_bytes(odd)]}
    e = error(router, Group.PUBLIC, request)
    assert (e.code, e.errcode, e.msg) == (400, "M_INVALID_PARAM", "q is invalid")


def test_request_metrics_are_named_by_route(router: Router) -> None:
    class Metrics:
        name = "_GroupResource"

    router.add(Group.PUBLIC, "GET", "/info/{id}", Recorder(), access=Access.NONE, owner="wp10")
    request = FakeRequest("GET", f"{PUBLIC}/info/7")
    request.request_metrics = Metrics()  # type: ignore[attr-defined]
    dispatch(router, Group.PUBLIC, request)
    assert request.request_metrics.name == "usir public GET /info/{id}"  # type: ignore[attr-defined]


def test_client_address_is_the_caller(router: Router) -> None:
    handler = Recorder()
    router.add(Group.PUBLIC, "GET", "/info", handler, access=Access.NONE, owner="wp10")
    dispatch(
        router, Group.PUBLIC, FakeRequest("GET", f"{PUBLIC}/info", client_address="2001:db8::1")
    )
    assert handler.calls[0].client_address == "2001:db8::1"


PROXY_HEADER = "X-Usir-Client-Address"


def address_seen(router: Router, peer: str, header: str | list[str] | None = None) -> str:
    """The address a handler sees for a request from ``peer`` carrying ``header``."""
    if not any(r.template == "/where" for r in router._routes[Group.PUBLIC]):
        router.add(Group.PUBLIC, "GET", "/where", Recorder(), access=Access.NONE, owner="wp10")
    handler = next(r.handler for r in router._routes[Group.PUBLIC] if r.template == "/where")
    request = FakeRequest("GET", f"{PUBLIC}/where", client_address=peer)
    if header is not None:
        values = [header] if isinstance(header, str) else header
        request.requestHeaders.setRawHeaders(
            PROXY_HEADER.encode(), [v.encode("latin-1") for v in values]
        )
    dispatch(router, Group.PUBLIC, request)
    assert isinstance(handler, Recorder)
    return handler.calls[-1].client_address


def proxied(router: Router, *networks: str) -> Router:
    router.address_policy = ClientAddressPolicy(
        PROXY_HEADER, tuple(ip_network(n) for n in networks)
    )
    return router


def test_without_a_proxy_header_the_header_is_ignored(router: Router) -> None:
    assert address_seen(router, "203.0.113.7", "198.51.100.1") == "203.0.113.7"


def test_the_trusted_proxy_names_the_client(router: Router) -> None:
    proxied(router, "172.30.0.10/32", "fd00::/8")
    assert address_seen(router, "172.30.0.10", "198.51.100.1") == "198.51.100.1"
    assert address_seen(router, "fd00::10", " 2001:db8::5 ") == "2001:db8::5"
    # A proxy reached over IPv6 with a mapped IPv4 address is still the proxy.
    assert address_seen(router, "::ffff:172.30.0.10", "198.51.100.2") == "198.51.100.2"
    # Several copies: the proxy appends its own, last.
    assert address_seen(router, "172.30.0.10", ["192.0.2.66", "198.51.100.3"]) == "198.51.100.3"


def test_other_peers_cannot_name_an_address(router: Router) -> None:
    proxied(router, "172.30.0.10/32")
    assert address_seen(router, "172.30.0.11", "198.51.100.1") == "172.30.0.11"
    assert address_seen(router, "2001:db8::9", "198.51.100.1") == "2001:db8::9"


@pytest.mark.parametrize("value", ["", "not-an-address", "198.51.100.1, 192.0.2.1", "\xff", None])
def test_a_bad_or_missing_header_counts_as_the_proxy(router: Router, value: str | None) -> None:
    # Fails closed: every such request shares the proxy's address and its limits.
    proxied(router, "172.30.0.10/32")
    assert address_seen(router, "172.30.0.10", value) == "172.30.0.10"


# -- user access ---------------------------------------------------------------


def test_user_routes_need_a_valid_access_token(api: FakeModuleApi, router: Router) -> None:
    handler = Recorder()
    router.add(Group.CLIENT, "GET", "/me", handler, access=Access.USER, owner="wp1")
    e = error(router, Group.CLIENT, FakeRequest("GET", f"{CLIENT}/me"))
    assert (e.code, e.errcode) == (401, "M_MISSING_TOKEN")
    e = error(router, Group.CLIENT, FakeRequest("GET", f"{CLIENT}/me", access_token="nope"))
    assert (e.code, e.errcode) == (401, "M_UNKNOWN_TOKEN")
    # Synapse reads the header as ASCII.
    e = error(router, Group.CLIENT, FakeRequest("GET", f"{CLIENT}/me", access_token="é"))
    assert (e.code, e.errcode) == (401, "M_UNKNOWN_TOKEN")
    assert handler.calls == []

    token = api.login("alice")
    dispatch(router, Group.CLIENT, FakeRequest("GET", f"{CLIENT}/me", access_token=token))
    call = handler.calls[0]
    assert call.user_id == "@alice:hs1.usir.test"
    assert call.device_id and call.admin is None


def test_unauthenticated_routes_get_no_identity(api: FakeModuleApi, router: Router) -> None:
    handler = Recorder()
    router.add(Group.CLIENT, "POST", "/auth/start", handler, access=Access.NONE, owner="wp1")
    token = api.login("alice")
    request = FakeRequest("POST", f"{CLIENT}/auth/start", json_body={}, access_token=token)
    dispatch(router, Group.CLIENT, request)
    assert handler.calls[0].user_id is None


# -- admin access --------------------------------------------------------------


def admin_request(method: str = "POST", **kwargs: Any) -> FakeRequest:
    kwargs.setdefault("cookies", {ADMIN_SESSION_COOKIE: "good"})
    if method != "GET" and "json_body" not in kwargs and "body" not in kwargs:
        kwargs["json_body"] = {"v": 1}
    return FakeRequest(method, f"{ADMIN}/accounts", **kwargs)


@pytest.fixture
def admin_router(router: Router) -> tuple[Router, Recorder, Sessions]:
    handler, sessions = Recorder(), Sessions()
    for method in ("GET", "POST", "DELETE"):
        router.add(Group.ADMIN, method, "/accounts", handler, access=Access.ADMIN, owner="wp10")
    router.install_admin_sessions(sessions, owner="wp1")
    return router, handler, sessions


def test_admin_session_cookie(admin_router: tuple[Router, Recorder, Sessions]) -> None:
    router, handler, sessions = admin_router
    e = error(router, Group.ADMIN, admin_request(cookies={}))
    assert (e.code, e.errcode) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    e = error(router, Group.ADMIN, admin_request(cookies={ADMIN_SESSION_COOKIE: "expired"}))
    assert (e.code, e.errcode) == (401, "USIR_ADMIN_SESSION_INVALID")
    assert dispatch(router, Group.ADMIN, admin_request())[0] == 200
    assert handler.calls[0].admin == AdminSession("s1", "operator-1", 2**53 - 1)
    assert sessions.seen == ["expired", "good"]


def test_admin_calls_fail_until_sessions_are_installed(router: Router) -> None:
    router.add(Group.ADMIN, "GET", "/accounts", Recorder(), access=Access.ADMIN, owner="wp10")
    e = error(router, Group.ADMIN, admin_request("GET"))
    assert e.errcode == "USIR_ADMIN_SESSION_INVALID"


def test_admin_sessions_are_installed_once(router: Router) -> None:
    router.install_admin_sessions(Sessions(), owner="wp1")
    with pytest.raises(RuntimeError, match="wp1"):
        router.install_admin_sessions(Sessions(), owner="wp10")


def test_admin_user_tokens_do_not_count(
    api: FakeModuleApi, admin_router: tuple[Router, Recorder, Sessions]
) -> None:
    router, handler, _ = admin_router
    token = api.login("root", admin=True)
    e = error(router, Group.ADMIN, admin_request("GET", cookies={}, access_token=token))
    assert e.errcode == "USIR_ADMIN_SESSION_REQUIRED"
    assert handler.calls == []


@pytest.mark.parametrize(
    "headers",
    [
        {"Sec-Fetch-Site": "cross-site"},
        {"Origin": "https://evil.example"},
        {"Origin": "null"},
        {"Origin": "http://hs1.usir.test"},  # another scheme is another origin
        {"Origin": "https://hs1.usir.test:8448"},
        {"Origin": "not an origin"},
    ],
)
def test_state_changes_from_other_sites_are_refused(
    admin_router: tuple[Router, Recorder, Sessions], headers: dict[str, str]
) -> None:
    router, handler, _ = admin_router
    e = error(router, Group.ADMIN, admin_request(headers=headers))
    assert (e.code, e.errcode) == (403, "M_FORBIDDEN")
    assert handler.calls == []


@pytest.mark.parametrize(
    "headers",
    [
        {},
        {"Sec-Fetch-Site": "same-origin", "Origin": "https://hs1.usir.test"},
        {"Origin": "https://HS1.usir.test:443"},
        {"Sec-Fetch-Site": "same-site", "Origin": "https://admin.usir.test"},
    ],
)
def test_state_changes_from_allowed_origins(
    admin_router: tuple[Router, Recorder, Sessions], headers: dict[str, str]
) -> None:
    router, _, _ = admin_router
    router.admin_origins.add("https://admin.usir.test")
    assert dispatch(router, Group.ADMIN, admin_request(headers=headers))[0] == 200


def test_reads_skip_the_origin_checks(admin_router: tuple[Router, Recorder, Sessions]) -> None:
    router, _, _ = admin_router
    request = admin_request("GET", headers={"Sec-Fetch-Site": "cross-site"})
    assert dispatch(router, Group.ADMIN, request)[0] == 200


@pytest.mark.parametrize(
    ("method", "body", "content_type", "status"),
    [
        ("POST", b"{}", "application/json", 200),
        ("POST", b"{}", "application/json; charset=utf-8", 200),
        ("POST", b"{}", "text/plain", 415),
        ("POST", b"{}", None, 415),
        ("POST", b"", None, 415),
        ("POST", b"a=b", "application/x-www-form-urlencoded", 415),
        ("DELETE", b"", None, 200),
        ("DELETE", b"{}", "text/plain", 415),
        ("DELETE", b"{}", "application/json", 200),
    ],
)
def test_state_changes_must_be_json(
    admin_router: tuple[Router, Recorder, Sessions],
    method: str,
    body: bytes,
    content_type: str | None,
    status: int,
) -> None:
    router, _, _ = admin_router
    headers = {"Content-Type": content_type} if content_type else {}
    request = admin_request(method, body=body, headers=headers)
    if status == 200:
        assert dispatch(router, Group.ADMIN, request)[0] == 200
    else:
        e = error(router, Group.ADMIN, request)
        assert (e.code, e.errcode) == (415, "M_NOT_JSON")


@pytest.mark.parametrize(
    ("url", "origin"),
    [
        ("https://a.example", "https://a.example"),
        ("https://A.Example:443/path", "https://a.example"),
        ("http://a.example:80/", "http://a.example"),
        ("http://a.example:8008", "http://a.example:8008"),
        ("https://[2001:db8::1]:8448", "https://[2001:db8::1]:8448"),
        ("null", None),
        ("", None),
        ("ftp://a.example", None),
        ("https://", None),
        ("https://a.example:99999", None),
    ],
)
def test_normalize_origin(url: str, origin: str | None) -> None:
    assert normalize_origin(url) == origin


# -- JSON bodies -----------------------------------------------------------------


@pytest.fixture
def body_router(router: Router) -> tuple[Router, list[Any]]:
    seen: list[Any] = []

    async def strict(call: Call) -> tuple[int, dict[str, Any]]:
        seen.append(call.json())
        return 200, {}

    async def lenient(call: Call) -> tuple[int, dict[str, Any]]:
        seen.append(call.json(allow_empty=True))
        seen.append(call.json())  # cached: parsed once
        return 200, {}

    router.add(Group.CLIENT, "POST", "/strict", strict, access=Access.NONE, owner="wp1")
    router.add(Group.CLIENT, "POST", "/lenient", lenient, access=Access.NONE, owner="wp1")
    return router, seen


@pytest.mark.parametrize(
    ("body", "status", "errcode"),
    [
        (b"", 400, "M_NOT_JSON"),
        (b"{", 400, "M_NOT_JSON"),
        (b"\xff", 400, "M_NOT_JSON"),
        (b'{"a": NaN}', 400, "M_NOT_JSON"),
        (b'{"a": Infinity}', 400, "M_NOT_JSON"),
        (b'{"a": 1, "a": 2}', 400, "M_NOT_JSON"),
        (b"[1]", 400, "M_BAD_JSON"),
        (b'"x"', 400, "M_BAD_JSON"),
        (b"[" * 100_000, 413, "M_TOO_LARGE"),
        (b"[" * 30_000 + b"]" * 30_000, 400, "M_NOT_JSON"),
        (b'{"a": "' + b"x" * MAX_JSON_BODY_BYTES + b'"}', 413, "M_TOO_LARGE"),
    ],
)
def test_bad_bodies(
    body_router: tuple[Router, list[Any]], body: bytes, status: int, errcode: str
) -> None:
    router, seen = body_router
    request = FakeRequest("POST", f"{CLIENT}/strict", body=body)
    e = error(router, Group.CLIENT, request)
    assert (e.code, e.errcode) == (status, errcode)
    assert seen == []


def test_good_bodies(body_router: tuple[Router, list[Any]]) -> None:
    router, seen = body_router
    dispatch(router, Group.CLIENT, FakeRequest("POST", f"{CLIENT}/strict", json_body={"a": [1]}))
    dispatch(router, Group.CLIENT, FakeRequest("POST", f"{CLIENT}/lenient", body=b""))
    assert seen == [{"a": [1]}, {}, {}]


def test_malformed_bodies_are_not_logged(
    body_router: tuple[Router, list[Any]], caplog: pytest.LogCaptureFixture
) -> None:
    router, _ = body_router
    secret = b'{"phone": "+64210000000",'
    with caplog.at_level("DEBUG"):
        error(router, Group.CLIENT, FakeRequest("POST", f"{CLIENT}/strict", body=secret))
    assert "+64210000000" not in caplog.text


# -- the gate ------------------------------------------------------------------


def test_requests_wait_until_the_module_started(router: Router) -> None:
    handler = Recorder()
    router.add(Group.PUBLIC, "GET", "/info", handler, access=Access.NONE, owner="wp10")
    router.gate = Gate()
    pending = started(router.dispatch(Group.PUBLIC, FakeRequest("GET", f"{PUBLIC}/info")))  # type: ignore[arg-type]
    assert not pending.called and handler.calls == []
    router.gate.open()
    assert pending.called and handler.calls
    assert resolve(pending)[0] == 200


def test_unknown_paths_do_not_wait(router: Router) -> None:
    router.gate = Gate()
    e = error(router, Group.PUBLIC, FakeRequest("GET", f"{PUBLIC}/nothing"))
    assert e.code == 404


def test_failed_start_answers_503(router: Router) -> None:
    router.add(Group.PUBLIC, "GET", "/info", Recorder(), access=Access.NONE, owner="wp10")
    router.gate = Gate()
    waiting = started(router.dispatch(Group.PUBLIC, FakeRequest("GET", f"{PUBLIC}/info")))  # type: ignore[arg-type]
    router.gate.open(failed=True)
    for outcome in (waiting, router.dispatch(Group.PUBLIC, FakeRequest("GET", f"{PUBLIC}/info"))):  # type: ignore[arg-type]
        with pytest.raises(SynapseError) as raised:
            resolve(outcome)
        e = raised.value
        assert (e.code, e.errcode) == (503, "USIR_SERVICE_UNAVAILABLE")
        assert e.error_dict(None)["retry_in_ms"] == UNAVAILABLE_RETRY_MS
        assert e.headers == {"Retry-After": str(UNAVAILABLE_RETRY_MS // 1000)}
