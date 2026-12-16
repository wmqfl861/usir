# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.dm (WP1). Empty shell, filled in by WP1.

Server-side DM rules: ordinary accounts only create DM-template rooms, a DM room holds
two accounts, rates of DM requests and nudges; never reads message content.

Tables start with ``usir_dm_``; upgrade scripts go in ``migrations/`` (see
``usir_synapse.common.migrations``). Talks to other sub-packages only through ``common``.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

OWNER = "wp1"


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> None:
    """Define tunables, add routes, register callbacks and hooks. Nothing yet."""
    if config:
        raise ValueError(f"usir_synapse.dm takes no options yet: {sorted(config)}")
