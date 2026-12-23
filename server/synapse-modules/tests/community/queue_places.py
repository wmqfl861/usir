# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the tests that takes a place in Synapse's queue of events and announces
nothing, as Synapse does while it completes a room it has joined on another server:

    {"module": "queue_places.QueuePlaces", "config": {}}

``POST /_test/queue_place`` with ``{"seconds": 2}`` answers once the place is taken.
"""

from __future__ import annotations

import json
from typing import Any

from synapse.module_api import ModuleApi
from twisted.web.resource import Resource
from twisted.web.server import NOT_DONE_YET, Request

PATH = "/_test/queue_place"


class QueuePlaces(Resource):
    isLeaf = True

    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        super().__init__()
        self._api = api
        self._places: Any = api._hs.get_datastores().main._stream_id_gen
        api.register_web_resource(PATH, self)

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        return config

    def render_POST(self, request: Request) -> int:
        assert request.content is not None
        seconds = json.loads(request.content.read())["seconds"]

        async def hold() -> None:
            async with self._places.get_next():
                request.setHeader(b"Content-Type", b"application/json")
                request.write(b"{}")
                request.finish()
                await self._api.sleep(seconds)

        self._api.run_as_background_process("hold_a_queue_place", hold)
        return NOT_DONE_YET
