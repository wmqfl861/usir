# SPDX-License-Identifier: AGPL-3.0-only
"""The governance admin API (admin-governance.yaml), behind the admin session.

Here the block list, ``GET /blocked_servers``, ``PUT`` and ``DELETE
/blocked_servers/{entry}``, and what every route shares (the ``Note`` body, the
session's actor); the accounts are in ``accounts``. A change takes effect at once and
is written to the governance log with the session's actor. A new entry of the block
list also starts the sweep (``sweep``), and removing one tells that server that this
one takes its requests again. Error messages never repeat what the caller sent.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import USIR_ADMIN_SESSION_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.servers import BlockedServers, matches, valid_entry
from usir_synapse.governance.texts import can_store

if TYPE_CHECKING:
    from usir_synapse.common.router import Router
    from usir_synapse.governance.actions import ActionLog

OWNER = "wp10"
NOTE_MAX = 1000


def invalid(name: str) -> SynapseError:
    return SynapseError(400, f"{name} is not valid", Codes.INVALID_PARAM)


def actor(call: Call) -> str:
    if call.admin is None:  # the router checked the session: Access.ADMIN
        raise UsirError(USIR_ADMIN_SESSION_INVALID)
    return call.admin.actor


def query_of(call: Call, name: str) -> str | None:
    """A query parameter; 400 when it is not UTF-8."""
    try:
        return call.query(name)
    except UnicodeDecodeError:
        raise invalid(name) from None


def check_version(body: dict[str, Any]) -> None:
    if "v" not in body:
        raise SynapseError(400, "v is missing", Codes.MISSING_PARAM)
    v = body["v"]
    if not isinstance(v, int) or isinstance(v, bool) or v != 1:
        raise invalid("v")


def note_in(body: dict[str, Any]) -> str | None:
    """The optional ``note`` of a request body (``Note`` in admin-governance.yaml)."""
    note = body.get("note")
    if note is None:
        return None
    if not can_store(note, NOTE_MAX):
        raise invalid("note")
    return note


def note_of(call: Call) -> str | None:
    """The optional ``Note`` body: ``{"v": 1, "note": "..."}``, or no body at all."""
    body = call.json(allow_empty=True)
    if not body:
        return None
    check_version(body)
    return note_in(body)


class BlockedServersAdmin:
    def __init__(
        self,
        server_name: str,
        blocked: BlockedServers,
        log: ActionLog,
        clock_ms: Callable[[], int],
        on_blocked: Callable[[str], None] | None = None,
        on_unblocked: Callable[[str], None] | None = None,
    ) -> None:
        self._server_name = server_name
        self._blocked = blocked
        self._log = log
        self._clock_ms = clock_ms
        self._on_blocked = on_blocked
        self._on_unblocked = on_unblocked

    def register(self, router: Router) -> None:
        for method, path, handler in (
            ("GET", "/blocked_servers", self.list),
            ("PUT", "/blocked_servers/{entry}", self.put),
            ("DELETE", "/blocked_servers/{entry}", self.delete),
        ):
            router.add(Group.ADMIN, method, path, handler, access=Access.ADMIN, owner=OWNER)

    def _entry(self, call: Call) -> str:
        entry = call.params["entry"]
        if not valid_entry(entry):
            raise invalid("entry")
        return entry

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        items = await self._blocked.list()
        return 200, {"v": 1, "items": [item.body() for item in items]}

    async def put(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        entry = self._entry(call)
        if matches(entry, self._server_name):
            raise SynapseError(400, "this server cannot block itself", Codes.INVALID_PARAM)
        note = note_of(call)
        server, added = await self._blocked.put(entry, note, self._clock_ms())
        await self._log.record(who, "server.block" if added else "server.note", entry, note)
        if added and self._on_blocked is not None:
            self._on_blocked(entry)
        return 200, {"v": 1, "server": server.body()}

    async def delete(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        entry = self._entry(call)
        if not await self._blocked.delete(entry):
            raise SynapseError(404, "not on the block list", Codes.NOT_FOUND)
        await self._log.record(who, "server.unblock", entry, None)
        if self._on_unblocked is not None:
            self._on_unblocked(entry)
        return 200, {"v": 1}
