# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.governance (WP10): governance of this server.

Reports, suspending accounts and closing communities, blocked servers, usage limits;
never keeps users' IP addresses. So far:

- ``version``: ``GET /_usir/public/v1/version``, which other servers and the directory
  ask to tell whether this server runs the U社 module.

``setup`` returns the ``Governance``. Takes no options yet.

Tables start with ``usir_governance_``; upgrade scripts go in ``migrations/`` (see
``usir_synapse.common.migrations``). Talks to other sub-packages only through ``common``.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

from usir_synapse.common.router import Access, Group
from usir_synapse.common.server_info import module_version
from usir_synapse.governance.version import ROUTE as VERSION_ROUTE
from usir_synapse.governance.version import VersionEndpoint

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

OWNER = "wp10"


class Governance:
    def __init__(self, ctx: ModuleContext) -> None:
        self.ctx = ctx
        self.version = VersionEndpoint(ctx.router, ctx.limiter, module_version)

    def register(self) -> None:
        self.ctx.router.add(
            Group.PUBLIC, "GET", VERSION_ROUTE, self.version, access=Access.NONE, owner=OWNER
        )


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> Governance:
    """Add the routes. Takes no options yet."""
    if config:
        raise ValueError(f"usir_synapse.governance takes no options yet: {sorted(config)}")
    governance = Governance(ctx)
    governance.register()
    return governance
