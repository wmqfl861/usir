# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.directory (WP10). Empty shell, filled in by WP10.

Directory: forwarding listings to the directory service and serving listing data.

Tables start with ``usir_directory_``; upgrade scripts go in ``migrations/`` (see
``usir_synapse.common.migrations``). Talks to other sub-packages only through ``common``.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

OWNER = "wp10"


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> None:
    """Define tunables, add routes, register callbacks and hooks. Nothing yet."""
    if config:
        raise ValueError(f"usir_synapse.directory takes no options yet: {sorted(config)}")
