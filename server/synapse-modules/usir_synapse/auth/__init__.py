# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.auth (WP1). Empty shell, filled in by WP1.

Registration and login: the five login methods, two-step verification, single-device
takeover, invite codes, captcha; and the module's check that lets every login through.

Tables start with ``usir_auth_``; upgrade scripts go in ``migrations/`` (see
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
        raise ValueError(f"usir_synapse.auth takes no options yet: {sorted(config)}")
