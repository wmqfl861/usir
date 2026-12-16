# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.relay (WP1): temporary credentials for the TURN relay.

The traffic caps come in the third phase; the module never touches the relayed data.
Details in ``service.py``. Tables start with ``usir_relay_``; upgrade scripts go in
``migrations/`` (see ``usir_synapse.common.migrations``). Talks to other sub-packages
only through ``common``.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

from usir_synapse.relay.service import OWNER, RelayService, parse_config

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

__all__ = ["OWNER", "RelayService", "setup"]


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> RelayService:
    """Define tunables, add the route and the ``server_info`` part."""
    service = RelayService(ctx, parse_config(config))
    service.setup()
    return service
