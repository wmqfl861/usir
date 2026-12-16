# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.retention (WP2). Empty shell, filled in by WP2.

Retention: purges messages by the rules of DMs, chat channels, announcements and files;
never decrypts anything.

Tables start with ``usir_retention_``; upgrade scripts go in ``migrations/`` (see
``usir_synapse.common.migrations``). Talks to other sub-packages only through ``common``.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

OWNER = "wp2"


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> None:
    """Define tunables, add routes, register callbacks and hooks. Nothing yet."""
    if config:
        raise ValueError(f"usir_synapse.retention takes no options yet: {sorted(config)}")
