# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the tests that logs how many member events Synapse reads at once:

    {"module": "event_reads.EventReads", "config": {}}

It registers no callback: with one of another package, Synapse would read every room's whole
state again (``usir_synapse/common/room_state.py``).
"""

from __future__ import annotations

import logging
import re
from typing import Any

from synapse.module_api import ModuleApi

logger = logging.getLogger(__name__)
_LINE = re.compile(r"read (\d+) member events")


class EventReads:
    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        store: Any = api._hs.get_datastores().main
        read = store.get_unredacted_events_from_cache_or_db

        async def counted(event_ids: Any, *args: Any, **kwargs: Any) -> Any:
            found = await read(event_ids, *args, **kwargs)
            members = sum(entry.event.type == "m.room.member" for entry in found.values())
            logger.info("read %d member events", members)
            return found

        store.get_unredacted_events_from_cache_or_db = counted

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        return config


def logged(text: str) -> list[int]:
    """The number of member events of every read in this part of the log."""
    return [int(count) for count in _LINE.findall(text)]
