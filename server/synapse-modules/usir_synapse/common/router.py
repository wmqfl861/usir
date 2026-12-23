# SPDX-License-Identifier: AGPL-3.0-only
"""One entry point for the /_usir HTTP APIs: routing, authentication, error format.

Synapse's resource tree stops at the first leaf: a module resource registered at
``/_usir/client/v1`` would swallow ``/_usir/client/v1/auth/dev/login`` registered by
another module. So there is exactly one ``Router`` per homeserver (``router_for``),
which registers one leaf resource per group and dispatches inside it. Every
sub-package, and the development module, adds its routes here::

    router = router_for(api)
    router.add(Group.CLIENT, "POST", "/auth/challenge", handler, access=Access.NONE, owner="auth")

Handlers receive a ``Call`` and return ``(status, json_dict)``; they raise ``UsirError``
(or a Synapse error) to answer with an error. Errors use the Matrix structure. A handler
whose answer is no JSON, such as a file, writes it to ``call.request``, finishes the
request and returns ``None``.

Synapse logs every request's method and path, and the message of every error. So no
personal data (phone numbers, email addresses, codes, tokens) ever goes into a path, a
query string or an error message; it goes into the JSON body, which ``Call.json`` reads
without logging it, even when it is malformed.

Access:

- ``Access.NONE``: no credentials (endpoints before login, the public group).
- ``Access.USER``: a Matrix access token (``Authorization: Bearer``), checked by Synapse.
- ``Access.ADMIN``: the governance session cookie ``usir_admin_session``, checked by the
  verifier that ``auth`` installs (WP1). Until one is installed every admin call fails.
  State-changing admin calls must carry ``Content-Type: application/json`` and must not
  come from another site (``Sec-Fetch-Site``, ``Origin``), which keeps forms on other
  sites from using the cookie. The cookie is ``HttpOnly``, ``Secure`` and
  ``SameSite=Strict`` on the path ``/_usir/admin/`` (usir_synapse.auth.admin).
- ``Access.ADMIN_LOGIN``: the one admin route without a session, the exchange of a login
  link for one. The same checks against other sites apply, so that no other site can
  log a browser into a session of its choosing.

Until the module finished starting (migrations, tunables), requests wait at the gate;
if start-up failed, they answer 503 ``USIR_SERVICE_UNAVAILABLE``.
"""

from __future__ import annotations

import enum
import ipaddress
import json
import logging
import re
import weakref
from collections.abc import Awaitable, Callable
from dataclasses import dataclass, field
from typing import Any, NoReturn, Protocol
from urllib.parse import unquote_to_bytes, urlsplit

# PreserveLoggingContext is not part of the stable module API, but has been in this
# place for years; it is how Synapse itself wakes up waiters from another context.
from synapse.logging.context import PreserveLoggingContext
from synapse.module_api import (
    DirectServeJsonResource,
    ModuleApi,
    Requester,
    SynapseRequest,
    make_deferred_yieldable,
)
from synapse.module_api.errors import Codes, SynapseError
from twisted.internet import defer

from usir_synapse.common import constants
from usir_synapse.common.error_codes import (
    USIR_ADMIN_SESSION_INVALID,
    USIR_ADMIN_SESSION_REQUIRED,
    USIR_SERVICE_UNAVAILABLE,
)
from usir_synapse.common.errors import UsirError

logger = logging.getLogger(__name__)

ADMIN_SESSION_COOKIE = "usir_admin_session"
#: A module that failed to start answers 503 and asks clients to retry after this.
UNAVAILABLE_RETRY_MS = 30_000
#: Request bodies of the /_usir APIs are small JSON objects; larger ones get 413.
MAX_JSON_BODY_BYTES = 64 * 1024
_UNSAFE_METHODS = frozenset({"POST", "PUT", "PATCH", "DELETE"})
_METHODS = frozenset({"GET", "POST", "PUT", "PATCH", "DELETE"})
_SEGMENT_RE = re.compile(r"\{(?P<param>[a-z][a-z0-9_]*)\}|[A-Za-z0-9._~-]+")


class Group(enum.Enum):
    CLIENT = constants.HTTP_CLIENT_V1
    PUBLIC = constants.HTTP_PUBLIC_V1
    ADMIN = constants.HTTP_ADMIN_V1


class Access(enum.Enum):
    NONE = "none"
    USER = "user"
    ADMIN = "admin"
    ADMIN_LOGIN = "admin_login"


@dataclass(frozen=True)
class AdminSession:
    session_id: str
    #: Who acts: written into the governance log by the handlers.
    actor: str
    expires_ts: int


class AdminSessions(Protocol):
    async def verify(self, token: str) -> AdminSession | None:
        """The session for this cookie value, or None when it is unknown or expired."""


@dataclass
class Call:
    """One request, as a handler sees it."""

    request: SynapseRequest
    params: dict[str, str]
    user_id: str | None = None
    device_id: str | None = None
    admin: AdminSession | None = None
    _body: dict[str, Any] | None = field(default=None, repr=False)
    #: Set by the router from the trusted proxy's header (``ClientAddressPolicy``).
    _address: str | None = field(default=None, repr=False)

    @property
    def client_address(self) -> str:
        """The caller's address, for rate limits only: never log or store it."""
        if self._address is not None:
            return self._address
        return peer_address(self.request)

    def json(
        self, *, allow_empty: bool = False, max_bytes: int = MAX_JSON_BODY_BYTES
    ) -> dict[str, Any]:
        """The body as a JSON object; ``{}`` for an empty body when ``allow_empty``."""
        if self._body is None:
            self._body = parse_json_body(self.request, allow_empty=allow_empty, max_bytes=max_bytes)
        return self._body

    def query(self, name: str) -> str | None:
        """A query parameter; 400 when it is no text (``_text``)."""
        values = self.request.args.get(name.encode("ascii"))
        return _text(name, values[0]) if values else None


#: The status and the JSON of an answer; ``None`` when the handler wrote it itself.
Answer = tuple[int, dict[str, Any]] | None
Handler = Callable[[Call], Awaitable[Answer]]


def _text(name: str, raw: bytes) -> str:
    """The value of a path or query parameter: UTF-8, without U+0000, which no parameter has
    a use for and which PostgreSQL refuses even to compare."""
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        text = "\x00"
    if "\x00" in text:
        raise SynapseError(400, f"{name} is invalid", Codes.INVALID_PARAM)
    return text


def _reject_constant(name: str) -> NoReturn:
    raise ValueError(f"{name} is not valid JSON")


def _object_without_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate key")
        result[key] = value
    return result


_JSON_DECODER = json.JSONDecoder(
    parse_constant=_reject_constant, object_pairs_hook=_object_without_duplicates
)


def parse_json_body(request: Any, *, allow_empty: bool, max_bytes: int) -> dict[str, Any]:
    """Parse a request body as a JSON object, strictly, and without ever logging it.

    Synapse's own ``parse_json_object_from_request`` logs the body when it is not
    valid JSON, which could put personal data into the logs. Rejects NaN and Infinity,
    duplicate keys, bodies over ``max_bytes`` (413) and anything but an object.
    """
    content = request.content
    raw = b""
    if content is not None:
        content.seek(0)
        raw = content.read(max_bytes + 1)
    if len(raw) > max_bytes:
        raise SynapseError(413, "request body too large", Codes.TOO_LARGE)
    if not raw:
        if allow_empty:
            return {}
        raise SynapseError(400, "request body missing", Codes.NOT_JSON)
    try:
        value = _JSON_DECODER.decode(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError, RecursionError):
        raise SynapseError(400, "Content not JSON.", Codes.NOT_JSON) from None
    if not isinstance(value, dict):
        raise SynapseError(400, "Content must be a JSON object.", Codes.BAD_JSON)
    return value


@dataclass(frozen=True)
class Route:
    group: Group
    method: str
    template: str
    pattern: re.Pattern[str]
    handler: Handler
    access: Access
    owner: str

    @property
    def metrics_name(self) -> str:
        """The ``servlet`` label of Synapse's request metrics for this route."""
        return f"usir {self.group.name.lower()} {self.method} {self.template}"


def compile_template(template: str) -> re.Pattern[str]:
    """``/communities/{space_id}/members`` -> a regex with one group per parameter."""
    if not template.startswith("/") or template.endswith("/") or "//" in template:
        raise ValueError(f"route {template!r} must start with '/' and not end with one")
    parts = []
    for segment in template[1:].split("/"):
        match = _SEGMENT_RE.fullmatch(segment)
        if not match:
            raise ValueError(f"route {template!r}: bad segment {segment!r}")
        param = match.group("param")
        parts.append(f"(?P<{param}>[^/]+)" if param else re.escape(segment))
    return re.compile("^/" + "/".join(parts) + "$")


class Gate:
    """Requests wait here until the module finished starting (migrations, tunables)."""

    def __init__(self) -> None:
        self._open = False
        self._failed = False
        self._waiters: list[defer.Deferred[None]] = []

    @property
    def is_open(self) -> bool:
        return self._open

    def open(self, *, failed: bool = False) -> None:
        self._open, self._failed = True, failed
        waiters, self._waiters = self._waiters, []
        # Each waiter resumes in its own request's log context, not in ours.
        with PreserveLoggingContext():
            for waiter in waiters:
                waiter.callback(None)

    async def wait(self) -> None:
        if not self._open:
            waiter: defer.Deferred[None] = defer.Deferred()
            self._waiters.append(waiter)
            await make_deferred_yieldable(waiter)
        if self._failed:
            raise UsirError(
                USIR_SERVICE_UNAVAILABLE,
                "module failed to start",
                retry_in_ms=UNAVAILABLE_RETRY_MS,
            )


class Router:
    def __init__(self, api: ModuleApi) -> None:
        self._api = api
        self._routes: dict[Group, list[Route]] = {group: [] for group in Group}
        self._admin_sessions: AdminSessions | None = None
        self._admin_sessions_owner: str | None = None
        self.gate: Gate | None = None
        #: Extra origins allowed to make state-changing admin calls (besides same-origin).
        self.admin_origins: set[str] = set()
        #: Where the caller's address comes from (the connection, or the trusted proxy).
        self.address_policy = ClientAddressPolicy()
        for group in Group:
            api.register_web_resource(group.value, _GroupResource(self, group))

    def add(
        self,
        group: Group,
        method: str,
        template: str,
        handler: Handler,
        *,
        access: Access,
        owner: str,
    ) -> Route:
        method = method.upper()
        if method not in _METHODS:
            raise ValueError(f"unsupported method {method}")
        if group is Group.PUBLIC and access is not Access.NONE:
            raise ValueError("the public group has no authentication")
        if group is Group.ADMIN and access not in (Access.ADMIN, Access.ADMIN_LOGIN):
            raise ValueError("every admin route needs the admin session")
        if group is not Group.ADMIN and access in (Access.ADMIN, Access.ADMIN_LOGIN):
            raise ValueError("only the admin group uses the admin session")
        route = Route(group, method, template, compile_template(template), handler, access, owner)
        for existing in self._routes[group]:
            if existing.method == method and existing.template == template:
                raise ValueError(f"{method} {group.value}{template} registered by {existing.owner}")
        self._routes[group].append(route)
        return route

    def routes(self, group: Group) -> list[Route]:
        return list(self._routes[group])

    def install_admin_sessions(self, verifier: AdminSessions, *, owner: str) -> None:
        if self._admin_sessions_owner is not None:
            raise RuntimeError(f"admin sessions already installed by {self._admin_sessions_owner}")
        self._admin_sessions, self._admin_sessions_owner = verifier, owner

    def _match(self, group: Group, path: str, method: str) -> tuple[Route, dict[str, str]]:
        allowed: set[str] = set()
        for route in self._routes[group]:
            match = route.pattern.match(path)
            if not match:
                continue
            if route.method != method:
                allowed.add(route.method)
                continue
            return route, {k: _text(k, unquote_to_bytes(v)) for k, v in match.groupdict().items()}
        if allowed:
            raise SynapseError(405, "method not allowed", Codes.UNRECOGNIZED)
        raise SynapseError(404, "unknown endpoint", Codes.UNRECOGNIZED)

    async def dispatch(self, group: Group, request: SynapseRequest) -> Answer:
        method = request.method.decode("ascii")
        if method == "HEAD":
            method = "GET"
        raw_path = request.path.decode("utf-8", "replace")
        prefix = group.value
        path = raw_path[len(prefix) :] if raw_path.startswith(prefix + "/") else ""
        route, params = self._match(group, path, method)
        metrics = getattr(request, "request_metrics", None)
        if metrics is not None:
            metrics.name = route.metrics_name
        if self.gate is not None:
            await self.gate.wait()
        call = Call(request=request, params=params, _address=self.address_policy.resolve(request))
        if route.access is Access.USER:
            requester = await self._requester(request)
            call.user_id = requester.user.to_string()
            call.device_id = requester.device_id
        elif route.access is Access.ADMIN:
            self._check_admin_request(request, method)
            call.admin = await self._admin_session(request)
        elif route.access is Access.ADMIN_LOGIN:
            self._check_admin_request(request, method)
        return await route.handler(call)

    async def _requester(self, request: SynapseRequest) -> Requester:
        try:
            return await self._api.get_user_by_req(request)
        except UnicodeDecodeError:
            # Synapse reads the token as ASCII before it looks for it, and would answer 500.
            raise SynapseError(401, "Unrecognised access token", Codes.UNKNOWN_TOKEN) from None

    async def _admin_session(self, request: SynapseRequest) -> AdminSession:
        cookie = request.getCookie(ADMIN_SESSION_COOKIE.encode("ascii"))
        if not cookie:
            raise UsirError(USIR_ADMIN_SESSION_REQUIRED)
        session = None
        if self._admin_sessions is not None:
            session = await self._admin_sessions.verify(cookie.decode("ascii", "replace"))
        if session is None:
            raise UsirError(USIR_ADMIN_SESSION_INVALID)
        return session

    def _check_admin_request(self, request: SynapseRequest, method: str) -> None:
        if method not in _UNSAFE_METHODS:
            return
        headers = request.requestHeaders
        site = (headers.getRawHeaders(b"Sec-Fetch-Site") or [b""])[0].decode("ascii", "replace")
        if site == "cross-site":
            raise SynapseError(403, "cross-site admin request refused", Codes.FORBIDDEN)
        origin = (headers.getRawHeaders(b"Origin") or [b""])[0].decode("ascii", "replace")
        if origin and not self._origin_allowed(origin):
            # Includes "null", which sandboxed frames on any site can send.
            raise SynapseError(403, "admin request from another origin refused", Codes.FORBIDDEN)
        has_body = request.content is not None and request.content.seek(0, 2) > 0
        if request.content is not None:
            request.content.seek(0)
        raw_type = (headers.getRawHeaders(b"Content-Type") or [b""])[0].decode("ascii", "replace")
        is_json = raw_type.split(";")[0].strip().lower() == "application/json"
        if (has_body or method != "DELETE") and not is_json:
            raise SynapseError(415, "admin requests must be JSON", Codes.NOT_JSON)

    def _origin_allowed(self, origin: str) -> bool:
        normalized = normalize_origin(origin)
        if normalized is None:
            return False
        allowed = {normalize_origin(o) for o in self.admin_origins}
        allowed.add(normalize_origin(self._api.public_baseurl))
        return normalized in allowed


def peer_address(request: Any) -> str:
    """The address of the connection's other end: the client, or the ingress proxy."""
    return str(getattr(request.getClientAddress(), "host", ""))


@dataclass
class ClientAddressPolicy:
    """Which address rate limits see.

    The ingress proxy never forwards client addresses to Synapse, so that Synapse's
    logs and its ``user_ips`` table only ever see the proxy. For the two path groups
    that are rate limited by address (``/_usir/client/v1/auth/`` and ``/_usir/public/``)
    it writes the client's address into a header of its own, ``header``, which Synapse
    does not read; it strips that header on every other path. The module only believes
    the header on connections from ``trusted_proxies``; without a ``header`` (the
    development environment, no proxy) the connection's address is the client's.
    """

    header: str | None = None
    trusted_proxies: tuple[ipaddress.IPv4Network | ipaddress.IPv6Network, ...] = ()

    def resolve(self, request: Any) -> str:
        peer = peer_address(request)
        if self.header is None or not self._trusted(peer):
            return peer
        values = request.requestHeaders.getRawHeaders(self.header.encode("ascii")) or []
        if not values:
            return peer
        try:
            return str(ipaddress.ip_address(values[-1].decode("ascii").strip()))
        except (UnicodeDecodeError, ValueError):
            return peer

    def _trusted(self, peer: str) -> bool:
        try:
            ip = ipaddress.ip_address(peer)
        except ValueError:
            return False
        if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped is not None:
            ip = ip.ipv4_mapped
        return any(ip in network for network in self.trusted_proxies)


def normalize_origin(url: str) -> str | None:
    """``scheme://host[:port]`` in lower case without the default port, or None."""
    try:
        parts = urlsplit(url.strip())
        port = parts.port
    except ValueError:
        return None
    scheme = parts.scheme.lower()
    host = parts.hostname
    if scheme not in ("http", "https") or not host:
        return None
    if ":" in host:
        host = f"[{host}]"
    default = 443 if scheme == "https" else 80
    return f"{scheme}://{host}" + (f":{port}" if port not in (None, default) else "")


class _GroupResource(DirectServeJsonResource):
    """The leaf resource of one group; everything below it goes through the router."""

    isLeaf = True

    def __init__(self, router: Router, group: Group) -> None:
        super().__init__()
        self._router = router
        self._group = group

    async def _async_render(self, request: SynapseRequest) -> Answer:
        return await self._router.dispatch(self._group, request)


_ROUTERS: weakref.WeakKeyDictionary[ModuleApi, Router] = weakref.WeakKeyDictionary()


def router_for(api: ModuleApi) -> Router:
    """The router of this homeserver. Synapse hands every module the same ``ModuleApi``,
    so every module gets the same router; the first caller registers the resources, which
    must happen while modules load (before Synapse starts listening)."""
    router = _ROUTERS.get(api)
    if router is None:
        router = _ROUTERS[api] = Router(api)
    return router
