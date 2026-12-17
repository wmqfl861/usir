# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.dm (WP1): the server's DM rules. Never reads message content.

- ``template``: the DM template that ordinary accounts create rooms with, and what
  makes a room a DM. ``dm`` registers that judgement as a room classifier
  (``common.rooms``): ``retention`` keeps DMs by ``retention.dm_days``.
- ``rules``: the rules in Synapse's callbacks. Ordinary accounts create DM rooms only;
  this server's users join DMs and community rooms only (before the join, or right
  after it when the room was unknown here); a DM has two accounts at most; DM requests
  and nudges are counted by the usage check (``dm.request``, ``dm.nudge``).

A development server can turn the room rules and the two-account rule off through
``usir_synapse_dev`` (``registry.DM_RULES``). No tables, no tunables of its own: the
limits are WP10's (``governance.dm_requests_per_day``, ``governance.nudges_per_hour``).
"""

from __future__ import annotations

from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

from usir_synapse.dm.rules import OWNER, DmRules

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

__all__ = ["OWNER", "DmRules", "setup"]


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> DmRules:
    """Register the callbacks and the room classifier."""
    if config:
        raise ValueError(f"usir_synapse.dm takes no options: {sorted(config)}")
    rules = DmRules(ctx)
    rules.register()
    return rules
