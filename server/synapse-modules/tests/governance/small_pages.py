# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the test that fetches an account's own data from a real Synapse: two files or
messages fill a page there, and a page looks at no more than five events.

    {"module": "tests.governance.small_pages.SmallPages", "config": {}}
"""

from __future__ import annotations

from typing import Any

from usir_synapse.governance import own_data


class SmallPages:
    def __init__(self, config: dict[str, Any], api: Any) -> None:
        pass

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        """Synapse calls this before it makes any module."""
        own_data.PAGE = 2
        own_data.LOOK_AT = 5
        return config
