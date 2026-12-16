# SPDX-License-Identifier: AGPL-3.0-only
"""``GET /_usir/public/v1/version``: this server runs the U社 module, with these features.

Other servers' modules ask before their users join a community here or start a DM with
someone here (by default only U社 servers interoperate), and the directory asks before
it lists a community (contracts/http/public-governance.yaml). Used for compatibility
decisions only: anyone can forge the answer.

The features are the public APIs that the enabled sub-packages registered: the first
path segment of each route of the public group, so ``/listing/{space_id}`` (directory)
is ``listing``, ``/reports/...`` (governance) ``reports`` and ``/join_info/{space_id}``
(community) ``join_info``. Read on every request, because sub-packages register their
routes after this one.
"""

from __future__ import annotations

import re
from collections.abc import Callable
from typing import Any

from usir_synapse.common.ratelimit import AddressRateLimiter, Limit
from usir_synapse.common.router import Call, Group, Router

ROUTE = "/version"
#: Callers remember the answer for up to a day; this is for retries and abuse.
VERSION_LIMIT = Limit(per_second=1.0, burst=60)
MAX_FEATURES = 64
_FEATURE_RE = re.compile(r"[a-z][a-z0-9_.]{0,63}")


def public_features(router: Router) -> list[str]:
    segments = {route.template.split("/")[1] for route in router.routes(Group.PUBLIC)}
    segments.discard(ROUTE.strip("/"))
    return sorted(s for s in segments if _FEATURE_RE.fullmatch(s))[:MAX_FEATURES]


class VersionEndpoint:
    def __init__(
        self, router: Router, limiter: AddressRateLimiter, version: Callable[[], str]
    ) -> None:
        self._router = router
        self._limiter = limiter
        self._version = version

    async def __call__(self, call: Call) -> tuple[int, dict[str, Any]]:
        await self._limiter.check("governance.version", call.client_address, VERSION_LIMIT)
        return 200, {
            "v": 1,
            "module_version": self._version()[:64],
            "features": public_features(self._router),
        }
