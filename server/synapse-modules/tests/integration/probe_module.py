# SPDX-License-Identifier: AGPL-3.0-only
"""A Synapse module that only the integration test loads: routes that exercise common.

It adds one route per access kind, a rate-limited public route and a route that calls
the local Synapse admin API as the service account, so that the test sees the router,
the admin session checks and the admin API client working inside a real Synapse.
"""

from __future__ import annotations

from typing import Any

from synapse.module_api import ModuleApi

from usir_synapse.common.ratelimit import AddressRateLimiter, Limit
from usir_synapse.common.router import Access, AdminSession, Call, Group, router_for
from usir_synapse.common.service import (
    AdminApiError,
    ServiceAccount,
    SynapseAdminClient,
    SynapseHttpSender,
)
from usir_synapse.common.state import MemoryStateStore

ADMIN_COOKIE_VALUE = "probe-session"


class _Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == ADMIN_COOKIE_VALUE:
            return AdminSession("probe", "probe-operator", 2**53 - 1)
        return None


class ProbeModule:
    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        self._api = api
        clock = api.get_current_time_msec
        self._limiter = AddressRateLimiter(MemoryStateStore(), clock)
        service = ServiceAccount(api, config["service_localpart"], clock)
        self._admin = SynapseAdminClient(
            service, config["admin_api_base_url"], SynapseHttpSender(api)
        )
        router = router_for(api)
        router.install_admin_sessions(_Sessions(), owner="probe")
        router.add(
            Group.CLIENT, "GET", "/probe/whoami", self._whoami, access=Access.USER, owner="probe"
        )
        router.add(
            Group.ADMIN, "POST", "/probe/echo", self._echo, access=Access.ADMIN, owner="probe"
        )
        router.add(
            Group.PUBLIC, "GET", "/probe/limited", self._limited, access=Access.NONE, owner="probe"
        )
        router.add(
            Group.CLIENT,
            "GET",
            "/probe/admin_api",
            self._admin_api,
            access=Access.USER,
            owner="probe",
        )

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        return config

    async def _whoami(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, {"user_id": call.user_id, "device_id": call.device_id}

    async def _echo(self, call: Call) -> tuple[int, dict[str, Any]]:
        assert call.admin is not None
        return 200, {"actor": call.admin.actor, "body": call.json()}

    async def _limited(self, call: Call) -> tuple[int, dict[str, Any]]:
        await self._limiter.check("probe.limited", call.client_address, Limit(0.01, 2))
        return 200, {}

    async def _admin_api(self, call: Call) -> tuple[int, dict[str, Any]]:
        assert call.user_id is not None
        devices = await self._admin.list_devices(call.user_id)
        destination = await self._admin.destination("hs2.usir.test")
        try:
            await self._admin.purge_status("no-such-purge")
            missing = None
        except AdminApiError as e:
            missing = e.code
        return 200, {"devices": devices, "destination": destination, "missing": missing}
