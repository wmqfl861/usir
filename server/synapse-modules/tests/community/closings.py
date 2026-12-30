# SPDX-License-Identifier: AGPL-3.0-only
"""A module for the tests that closes a community the way ``governance`` does for an operator,
which freezes it first, and takes that back, or ends it:

    {"module": "closings.Closings", "config": {}}

``POST /_test/closing`` with the ``space_id`` and when it ``dissolves_ts``, null to take it
back, or 0 to end it now. Without an operator who has to sign in: how that goes is for
tests/governance.
"""

from __future__ import annotations

import json
from typing import Any

from synapse.module_api import ModuleApi
from twisted.web.resource import Resource
from twisted.web.server import NOT_DONE_YET, Request

from usir_synapse.common.hooks import Hooks

PATH = "/_test/closing"

_made: list[Hooks] = []


class Closings(Resource):
    isLeaf = True

    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        super().__init__()
        self._api = api
        api.register_web_resource(PATH, self)

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        """Synapse calls this for every module before it makes the first. ``UsirModule`` shows
        its hooks to nobody else, so they are noted when it makes them."""
        first = Hooks.__init__

        def init(hooks: Hooks) -> None:
            first(hooks)
            _made.append(hooks)

        Hooks.__init__ = init  # type: ignore[method-assign]
        return config

    def render_POST(self, request: Request) -> int:
        assert request.content is not None
        asked = json.loads(request.content.read())

        async def write() -> None:
            [hooks] = _made
            if asked["dissolves_ts"] is None:
                await hooks.unfreeze_community(asked["space_id"])
            elif asked["dissolves_ts"] == 0:
                await hooks.close_community(asked["space_id"])
            else:
                await hooks.freeze_community(asked["space_id"], asked["dissolves_ts"])
            request.setHeader(b"Content-Type", b"application/json")
            request.write(b"{}")
            request.finish()

        self._api.run_as_background_process("closing", write)
        return NOT_DONE_YET
