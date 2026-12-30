# SPDX-License-Identifier: AGPL-3.0-only
"""Everything a sub-package gets from ``common``, in one object.

``UsirModule`` builds one ``ModuleContext`` and hands it to every enabled sub-package:

    def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> None:
        # synchronous: define tunables, add routes, register callbacks and hooks
    async def start(ctx: ModuleContext) -> None:
        # optional, after migrations and tunables are loaded: start periodic tasks

Sub-packages talk to each other only through the context (hooks, room kinds, usage,
policy).
``build_context`` also registers what ``common`` itself enforces: the message rate
limit (``messages.py``) and ``GET /_usir/client/v1/server_info``. And it keeps Synapse from
reading a room's whole state for every event (``room_state.py``): event callbacks read
what they need of it with ``state_of``.
"""

from __future__ import annotations

import ipaddress
import re
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import urlsplit

from synapse.module_api import ModuleApi

from usir_synapse.common import room_state
from usir_synapse.common.deliveries import Deliveries
from usir_synapse.common.hooks import Hooks
from usir_synapse.common.messages import MessageLimiter
from usir_synapse.common.policy import Policy
from usir_synapse.common.ratelimit import AddressRateLimiter
from usir_synapse.common.rooms import RoomKinds
from usir_synapse.common.router import (
    Access,
    ClientAddressPolicy,
    Gate,
    Group,
    Router,
    normalize_origin,
    router_for,
)
from usir_synapse.common.server_info import ServerInfo
from usir_synapse.common.service import (
    DEFAULT_LOCALPART,
    HttpSender,
    ServiceAccount,
    SynapseAdminClient,
    SynapseHttpSender,
)
from usir_synapse.common.state import MemoryStateStore, StateStore
from usir_synapse.common.tasks import Tasks
from usir_synapse.common.tunables import Tunables
from usir_synapse.common.usage import Usage

#: Sub-packages that ``UsirModule`` can enable, besides ``common`` which is always on.
FEATURE_SUBPACKAGES: tuple[str, ...] = (
    "auth",
    "relay",
    "dm",
    "community",
    "retention",
    "media",
    "governance",
    "directory",
)
DEFAULT_ADMIN_API_BASE_URL = "http://127.0.0.1:8008"
SERVER_INFO_ROUTE = "/server_info"
_TOP_LEVEL_KEYS = frozenset(
    {
        "service_localpart",
        "admin_api_base_url",
        "subpackages",
        "tunables",
        "admin_origins",
        "client_address_header",
        "trusted_proxies",
    }
)
_HEADER_RE = re.compile(r"[A-Za-z0-9-]{1,64}")
#: Headers Synapse or the proxies themselves interpret; never a source of the address.
_RESERVED_HEADERS = frozenset({"x-forwarded-for", "forwarded", "x-real-ip", "host", "cookie"})
_LOCALPART_RE = re.compile(r"[a-z0-9._=/+\-]{1,64}")
#: contracts/formats/account-id.md: a DNS name or an IP literal, with an optional port, in
#: lower case only.
_SERVER_NAME_RE = re.compile(r"([a-z0-9.-]+|\[[0-9a-f:.]+\])(:[0-9]{1,5})?")
#: An account ID has at most 255 characters; the longest is a key identity's: ``@k``, 32
#: characters and ``:`` before the server name.
_MAX_SERVER_NAME_LENGTH = 255 - 35


@dataclass(frozen=True)
class UsirConfig:
    service_localpart: str = DEFAULT_LOCALPART
    admin_api_base_url: str = DEFAULT_ADMIN_API_BASE_URL
    subpackages: tuple[str, ...] = FEATURE_SUBPACKAGES
    tunables: dict[str, Any] = field(default_factory=dict)
    admin_origins: tuple[str, ...] = ()
    #: Header in which the ingress proxy passes the client's address (router.py).
    client_address_header: str | None = None
    trusted_proxies: tuple[ipaddress.IPv4Network | ipaddress.IPv6Network, ...] = ()
    #: Each sub-package's own section of the module config, unparsed.
    sections: dict[str, dict[str, Any]] = field(default_factory=dict)


def parse_config(raw: dict[str, Any] | None) -> UsirConfig:
    raw = dict(raw or {})
    unknown = sorted(set(raw) - _TOP_LEVEL_KEYS - set(FEATURE_SUBPACKAGES))
    if unknown:
        raise ValueError(f"unknown usir_synapse options: {unknown}")
    localpart = raw.get("service_localpart", DEFAULT_LOCALPART)
    if not isinstance(localpart, str) or not _LOCALPART_RE.fullmatch(localpart):
        raise ValueError("service_localpart must be a localpart made of [a-z0-9._=/+-]")
    base_url = raw.get("admin_api_base_url", DEFAULT_ADMIN_API_BASE_URL)
    if not isinstance(base_url, str) or not base_url.startswith(("http://", "https://")):
        raise ValueError("admin_api_base_url must be an http(s) URL of the local listener")
    subpackages = raw.get("subpackages", list(FEATURE_SUBPACKAGES))
    if not isinstance(subpackages, list) or not all(
        isinstance(sub, str) and sub in FEATURE_SUBPACKAGES for sub in subpackages
    ):
        raise ValueError(f"subpackages must be a list taken from {list(FEATURE_SUBPACKAGES)}")
    tunables = raw.get("tunables", {})
    if not isinstance(tunables, dict):
        raise ValueError("tunables must be a mapping of tunable keys to values")
    raw_origins = raw.get("admin_origins", [])
    if not isinstance(raw_origins, list):
        raise ValueError("admin_origins must be a list of origins like https://admin.example")
    origins = []
    for value in raw_origins:
        origin = normalize_origin(value) if isinstance(value, str) else None
        if origin is None or urlsplit(value).path not in ("", "/"):
            raise ValueError(
                f"admin_origins: {value!r} is not an origin like https://admin.example"
            )
        origins.append(origin)
    header = raw.get("client_address_header")
    if header is not None and (
        not isinstance(header, str)
        or not _HEADER_RE.fullmatch(header)
        or header.lower() in _RESERVED_HEADERS
    ):
        raise ValueError(
            "client_address_header must be a header name of the proxy's own,"
            " like X-Usir-Client-Address (not X-Forwarded-For)"
        )
    raw_proxies = raw.get("trusted_proxies", [])
    if not isinstance(raw_proxies, list):
        raise ValueError("trusted_proxies must be a list of addresses or networks")
    proxies = []
    for value in raw_proxies:
        try:
            proxies.append(ipaddress.ip_network(str(value), strict=False))
        except ValueError:
            raise ValueError(f"trusted_proxies: {value!r} is not an address or network") from None
    if header is not None and not proxies:
        raise ValueError("client_address_header needs trusted_proxies: the proxy's addresses")
    sections = {}
    for sub in FEATURE_SUBPACKAGES:
        section = raw.get(sub, {})
        if not isinstance(section, dict):
            raise ValueError(f"the {sub} section must be a mapping")
        sections[sub] = section
    ordered = tuple(sub for sub in FEATURE_SUBPACKAGES if sub in subpackages)
    return UsirConfig(
        service_localpart=localpart,
        admin_api_base_url=base_url,
        subpackages=ordered,
        tunables=dict(tunables),
        admin_origins=tuple(origins),
        client_address_header=header,
        trusted_proxies=tuple(proxies),
        sections=sections,
    )


@dataclass
class ModuleContext:
    api: ModuleApi
    config: UsirConfig
    clock_ms: Callable[[], int]
    router: Router
    gate: Gate
    state: StateStore
    limiter: AddressRateLimiter
    tunables: Tunables
    usage: Usage
    #: Whether this server deals with another server or a community (``governance``).
    policy: Policy
    rooms: RoomKinds
    hooks: Hooks
    service: ServiceAccount
    admin: SynapseAdminClient
    tasks: Tasks
    #: Parts of ``GET /_usir/client/v1/server_info``, contributed by the sub-packages.
    server_info: ServerInfo
    #: The message rate limit; registered with Synapse by ``build_context``.
    messages: MessageLimiter
    #: Whether what this server needs of others gets there: codes by email and SMS, the keys
    #: of Google and Apple (``auth``), the relay (``relay``), the community directory
    #: (``directory``), for ``governance`` to tell.
    deliveries: Deliveries

    @property
    def is_main_process(self) -> bool:
        """Migrations and the service account set-up run only here."""
        return self.api.worker_name is None


def check_server_name(server_name: str) -> None:
    """Refuse to start under a server name that account-id.md does not allow, such as one
    with capital letters. The apps put the name into what they sign at a key login and into
    the nonce of Google and Apple logins, and never in another spelling, so nobody could log
    in; and once there are accounts, a server cannot change its name any more."""
    if len(server_name) > _MAX_SERVER_NAME_LENGTH or _SERVER_NAME_RE.fullmatch(server_name) is None:
        raise ValueError(
            "server_name must be a domain name or an IP address, with an optional port,"
            f" in lower case and at most {_MAX_SERVER_NAME_LENGTH} characters long"
        )


def build_context(
    api: ModuleApi,
    config: UsirConfig,
    *,
    state: StateStore | None = None,
    http: HttpSender | None = None,
) -> ModuleContext:
    check_server_name(api.server_name)

    def clock_ms() -> int:
        return int(api.get_current_time_msec())

    router = router_for(api)
    if router.gate is not None:
        raise RuntimeError("usir_synapse.UsirModule is configured twice")
    router.admin_origins.update(config.admin_origins)
    router.address_policy = ClientAddressPolicy(
        config.client_address_header, config.trusted_proxies
    )
    gate = Gate()
    router.gate = gate
    state = state if state is not None else MemoryStateStore()
    service = ServiceAccount(api, config.service_localpart)
    server_info = ServerInfo(api.server_name)
    router.add(
        Group.CLIENT, "GET", SERVER_INFO_ROUTE, server_info.handle, access=Access.NONE, owner="wp1"
    )
    tunables = Tunables(api, clock_ms)
    usage = Usage()
    messages = MessageLimiter(
        state, tunables, usage, clock_ms, is_mine=api.is_mine, is_exempt=service.is_service
    )
    room_state.install(api)
    api.register_third_party_rules_callbacks(check_event_allowed=messages.check_event_allowed)
    return ModuleContext(
        api=api,
        config=config,
        clock_ms=clock_ms,
        router=router,
        gate=gate,
        state=state,
        limiter=AddressRateLimiter(state, clock_ms),
        tunables=tunables,
        usage=usage,
        policy=Policy(),
        rooms=RoomKinds(),
        hooks=Hooks(),
        service=service,
        admin=SynapseAdminClient(
            service, config.admin_api_base_url, http if http is not None else SynapseHttpSender(api)
        ),
        tasks=Tasks(api),
        server_info=server_info,
        messages=messages,
        deliveries=Deliveries(),
    )
