# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the test that wakes phones from a real Synapse: the push gateway of the app is
at the given address there.

    {"module": "tests.governance.own_gateway.OwnGateway", "config": {"url": "http://..."}}
"""

from __future__ import annotations

from typing import Any

from usir_synapse.governance import pushes


class OwnGateway:
    def __init__(self, config: dict[str, Any], api: Any) -> None:
        pass

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        """Synapse calls this before it makes any module."""
        pushes.PUSH_GATEWAY_URL = config["url"]
        return config
