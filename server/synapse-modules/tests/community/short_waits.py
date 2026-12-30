# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the tests with which Synapse goes on after a second with what it had not
finished when it was killed (writing a new name into every room), instead of after a minute:

    {"module": "short_waits.ShortWaits", "config": {}}
"""

from __future__ import annotations

from typing import Any

from synapse.module_api import ModuleApi
from synapse.util.duration import Duration
from synapse.util.task_scheduler import TaskScheduler


class ShortWaits:
    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        pass

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        """Synapse calls this for every module before it makes the scheduler."""
        TaskScheduler.SCHEDULE_INTERVAL = Duration(seconds=1)
        return config
