# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the test that closes communities on a real Synapse: a day of
``governance.closure_days`` lasts a second there, and the server looks every second for
the communities whose days are over.

    {"module": "tests.governance.quick_closures.QuickClosures", "config": {}}
"""

from __future__ import annotations

from typing import Any

from usir_synapse import governance
from usir_synapse.governance import communities


class QuickClosures:
    def __init__(self, config: dict[str, Any], api: Any) -> None:
        pass

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        """Synapse calls this before it makes any module."""
        communities.DAY_MS = 1000
        governance.CLOSURES_INTERVAL_MS = 1000
        return config
