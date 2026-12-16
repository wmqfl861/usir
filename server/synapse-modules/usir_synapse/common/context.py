# SPDX-License-Identifier: AGPL-3.0-only
"""Everything a sub-package gets from ``common``, in one object.

``UsirModule`` builds one ``ModuleContext`` and hands it to every enabled sub-package:

    def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> None:
        # synchronous: define tunables, add routes, register callbacks and hooks
    async def start(ctx: ModuleContext) -> None:
        # optional, after migrations and tunables are loaded: start periodic tasks

Sub-packages talk to each other only through the context (hooks, room kinds, usage).
"""

from __future__ import annotations

import re
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import urlsplit

from synapse.module_api import ModuleApi

from usir_synapse.common.hooks import Hooks
from usir_synapse.common.ratelimit import AddressRateLimiter
from usir_synapse.common.rooms import RoomKinds
from usir_synapse.common.router import Gate, Router, normalize_origin, router_for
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
_TOP_LEVEL_KEYS = frozenset(
    {"service_localpart", "admin_api_base_url", "subpackages", "tunables", "admin_origins"}
)
_LOCALPART_RE = re.compile(r"^[a-z0-9._=/+\-]{1,64}$")


@dataclass(frozen=True)
class UsirConfig:
    service_localpart: str = DEFAULT_LOCALPART
    admin_api_base_url: str = DEFAULT_ADMIN_API_BASE_URL
    subpackages: tuple[str, ...] = FEATURE_SUBPACKAGES
    tunables: dict[str, Any] = field(default_factory=dict)
    admin_origins: tuple[str, ...] = ()
    #: Each sub-package's own section of the module config, unparsed.
    sections: dict[str, dict[str, Any]] = field(default_factory=dict)


def parse_config(raw: dict[str, Any] | None) -> UsirConfig:
    raw = dict(raw or {})
    unknown = sorted(set(raw) - _TOP_LEVEL_KEYS - set(FEATURE_SUBPACKAGES))
    if unknown:
        raise ValueError(f"unknown usir_synapse options: {unknown}")
    localpart = raw.get("service_localpart", DEFAULT_LOCALPART)
    if not isinstance(localpart, str) or not _LOCALPART_RE.match(localpart):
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
    sections = {}
    for sub in FEATURE_SUBPACKAGES:
        section = raw.get(sub, {})
        if not isinstance(section, dict):
            raise ValueError(f"the {sub} section must be a mapping")
        sections[sub] = section
    ordered = tuple(sub for sub in FEATURE_SUBPACKAGES if sub in subpackages)
    return UsirConfig(localpart, base_url, ordered, dict(tunables), tuple(origins), sections)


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
    rooms: RoomKinds
    hooks: Hooks
    service: ServiceAccount
    admin: SynapseAdminClient
    tasks: Tasks

    @property
    def is_main_process(self) -> bool:
        """Migrations and the service account set-up run only here."""
        return self.api.worker_name is None


def build_context(
    api: ModuleApi,
    config: UsirConfig,
    *,
    state: StateStore | None = None,
    http: HttpSender | None = None,
) -> ModuleContext:
    def clock_ms() -> int:
        return int(api.get_current_time_msec())

    router = router_for(api)
    if router.gate is not None:
        raise RuntimeError("usir_synapse.UsirModule is configured twice")
    router.admin_origins.update(config.admin_origins)
    gate = Gate()
    router.gate = gate
    state = state if state is not None else MemoryStateStore()
    service = ServiceAccount(api, config.service_localpart, clock_ms)
    return ModuleContext(
        api=api,
        config=config,
        clock_ms=clock_ms,
        router=router,
        gate=gate,
        state=state,
        limiter=AddressRateLimiter(state, clock_ms),
        tunables=Tunables(api, clock_ms),
        usage=Usage(),
        rooms=RoomKinds(),
        hooks=Hooks(),
        service=service,
        admin=SynapseAdminClient(
            service, config.admin_api_base_url, http if http is not None else SynapseHttpSender(api)
        ),
        tasks=Tasks(api),
    )
