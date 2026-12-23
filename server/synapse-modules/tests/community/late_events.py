# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the tests that writes an event which follows older ones than the latest, as
one does that comes from a server which was cut off for a while:

    {"module": "late_events.LateEvents", "config": {}}

``POST /_test/late_event`` with the ``event`` (``room_id``, ``sender``, ``type``, ``content``,
``state_key``) and the IDs of the events that it ``follows`` answers with its ``event_id``.
Synapse then works out the state of the room from both sides, as every server does.
"""

from __future__ import annotations

import json
from typing import Any

from synapse.module_api import ModuleApi
from synapse.types import create_requester
from synapse.types.state import StateFilter
from twisted.web.resource import Resource
from twisted.web.server import NOT_DONE_YET, Request

PATH = "/_test/late_event"


class LateEvents(Resource):
    isLeaf = True

    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        super().__init__()
        self._api = api
        self._events: Any = api._hs.get_event_creation_handler()
        self._state = api._hs.get_storage_controllers().state
        api.register_web_resource(PATH, self)

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        return config

    def render_POST(self, request: Request) -> int:
        assert request.content is not None
        asked = json.loads(request.content.read())

        async def write() -> None:
            try:
                answer = {"event_id": await self._write(asked["event"], asked["follows"])}
            except Exception as e:
                request.setResponseCode(400)
                answer = {"error": repr(e)}
            request.setHeader(b"Content-Type", b"application/json")
            request.write(json.dumps(answer).encode())
            request.finish()

        self._api.run_as_background_process("late_event", write)
        return NOT_DONE_YET

    async def _write(self, content: dict[str, Any], follows: list[str]) -> str:
        requester = create_requester(content["sender"])
        # What allows it is what that server knows. Left to itself, Synapse adds what this one
        # has learned of the sender since.
        types = ("m.room.create", "m.room.power_levels", "m.room.join_rules")
        keys = [*((kind, "") for kind in types), ("m.room.member", content["sender"])]
        known = await self._state.get_state_ids_for_event(follows[0], StateFilter.from_types(keys))
        event, unpersisted = await self._events.create_event(
            requester, content, prev_event_ids=follows, auth_event_ids=list(known.values())
        )
        context = await unpersisted.persist(event)
        written = await self._events.handle_new_client_event(
            requester, [(event, context)], ratelimit=False
        )
        return str(written.event_id)
