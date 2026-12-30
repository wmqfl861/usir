# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the tests that tells Synapse where other servers are, instead of the DNS:

{"module": "known_servers.KnownServers", "config": {"hs2.usir.test": "localhost:8449"}}
"""

from __future__ import annotations

from typing import Any

from synapse.module_api import ModuleApi


class KnownServers:
    def __init__(self, config: dict[str, str], api: ModuleApi) -> None:
        hs: Any = api._hs
        # What Synapse keeps of the ``.well-known`` of a server.
        known = hs.get_federation_http_client().agent._agent._well_known_resolver._well_known_cache
        for name, place in config.items():
            known.set(name.encode(), place.encode(), 1e9)

    @staticmethod
    def parse_config(config: dict[str, str]) -> dict[str, str]:
        return config
