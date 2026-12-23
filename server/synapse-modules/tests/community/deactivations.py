# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the tests through which the operator deactivates an account, as Synapse's
admin API does it:

    {"module": "deactivations.Deactivations", "config": {}}

``POST /_test/deactivate`` with ``{"user_id": "@name:server"}`` answers once it is done.
"""

from __future__ import annotations

import json
from typing import Any

from synapse.module_api import ModuleApi
from synapse.types import create_requester
from twisted.web.resource import Resource
from twisted.web.server import NOT_DONE_YET, Request

PATH = "/_test/deactivate"


class Deactivations(Resource):
    isLeaf = True

    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        super().__init__()
        self._api = api
        api.register_web_resource(PATH, self)

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        return config

    def render_POST(self, request: Request) -> int:
        assert request.content is not None
        user_id = json.loads(request.content.read())["user_id"]

        async def deactivate() -> None:
            handler = self._api._hs.get_deactivate_account_handler()
            await handler.deactivate_account(
                user_id, erase_data=True, requester=create_requester(user_id), by_admin=True
            )
            request.setHeader(b"Content-Type", b"application/json")
            request.write(b"{}")
            request.finish()

        self._api.run_as_background_process("deactivate_an_account", deactivate)
        return NOT_DONE_YET
