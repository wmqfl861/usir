# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.auth (WP1): registration and login.

The five login methods, proof of work and invite codes before registration, the login
grants and the login check that refuses every login the module did not allow, single-
device takeover; later the second verification, the login guard passphrase, key
rotation and deactivation. ``service.py`` puts the parts together.

Tables start with ``usir_auth_``; upgrade scripts go in ``migrations/`` (see
``usir_synapse.common.migrations``). Talks to other sub-packages only through ``common``.
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

from usir_synapse.auth.service import AuthService, parse_config

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

OWNER = "wp1"


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> AuthService:
    """Define tunables, add routes, register the login check; ``start`` comes later."""
    service = AuthService(ctx, parse_config(config))
    service.setup()
    return service
