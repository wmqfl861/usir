# SPDX-License-Identifier: AGPL-3.0-only
"""``common.unstored``: what another server sends while the database can store nothing is not lost.

The disk is full for a moment, or the database is started again. Synapse answers that it has what
came meanwhile, whatever went wrong, and the other server never sends it again. People here get it
only once somebody *there* writes again in the same room, as Synapse then asks for what came before
that. In a quiet channel this can take weeks, and nobody knows that something is missing.

An event comes in two steps, and here both can wait for the database:

* It is noted, and the other server hears that this one has it. If that fails, the other one is
  refused instead, as Synapse does when it cannot store the messages for single devices that come
  with the events. Then it sends all of them again. What was noted the first time is not stored
  twice.
* It is checked and becomes part of the room. If that fails, Synapse forgets it. Here it is tried
  again until it works, and what comes after it in the same room waits. If this server stops
  meanwhile, it goes on after the start: the event is still noted.

Who is refused again and again leaves this server alone for longer and longer. So
``common.reconnect`` hears of every failure, and has all of them go on once there are no more.

Only what the database says about itself counts as its failure. Whatever it has against an event,
it would say again.

Not part of the module API: pinned together with Synapse 1.167.1 (requirements-dev.txt).
tests/community/test_synapse_unstored.py runs it on real servers.
"""

from __future__ import annotations

import logging
from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from synapse.api.errors import SynapseError

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

#: How long an event waits before it is tried again: twice as long each time, up to the last.
AGAIN_MIN_S = 1.0
AGAIN_MAX_S = 60.0

#: How PostgreSQL's codes begin that are about itself: connections, other transactions in the way,
#: no space or memory left, going down or coming up, errors of the disk.
ITS_OWN = ("08", "40", "53", "57P", "58")


class Unstored:
    def __init__(self, ctx: ModuleContext, tell: Callable[[], None]) -> None:
        self._ctx = ctx
        #: Who wants to know that the database failed.
        self._tell = tell
        self._hs: Any = getattr(ctx.api, "_hs", None)
        #: Who sent something just now that could not be noted, and why it could not.
        self._unnoted: dict[str, Exception] = {}

    def install(self) -> None:
        getters = ("get_federation_server", "get_federation_event_handler")
        if not all(hasattr(self._hs, getter) for getter in getters):
            return  # a test double of ModuleApi
        federation = self._hs.get_federation_server()
        if not hasattr(federation, "_handle_received_pdu"):
            return  # a double without it (another package's tests)
        events, registry = self._hs.get_federation_event_handler(), federation.registry
        self._note_one = federation._handle_received_pdu
        federation._handle_received_pdu = self._note
        self._note_all = federation._handle_pdus_in_txn
        federation._handle_pdus_in_txn = self._transaction
        self._take_edu = registry.on_edu
        registry.on_edu = self._edu
        self._store = events.on_receive_pdu
        events.on_receive_pdu = self._until_stored

    def _failed(self, error: BaseException | None) -> bool:
        """Whether this is, or comes from, a failure of the database itself."""
        database = self._hs.get_datastores().main.database_engine.module
        while error is not None:
            if isinstance(error, database.OperationalError | database.InterfaceError):
                # Without a code: it cannot be reached, or went away meanwhile.
                code = getattr(error, "pgcode", None)
                if code is None or code.startswith(ITS_OWN):
                    self._tell()
                    return True
                return False
            error = error.__cause__
        return False

    async def _note(self, origin: str, event: Any) -> None:
        try:
            await self._note_one(origin, event)
        except Exception as e:
            if self._failed(e):
                self._unnoted[origin] = e
            raise

    async def _transaction(self, origin: str, transaction: Any, request_time: int) -> Any:
        """All events that another server sends at once. Synapse takes the next of these only when
        it is done with the last."""
        self._unnoted.pop(origin, None)
        results = await self._note_all(origin, transaction, request_time)
        if error := self._unnoted.pop(origin, None):
            raise SynapseError(503, "The database failed here; please send this again") from error
        return results

    async def _edu(self, edu_type: str, origin: str, content: Any) -> None:
        try:
            await self._take_edu(edu_type, origin, content)
        except Exception as e:
            self._failed(e)
            raise  # Synapse refuses the whole transaction

    async def _until_stored(self, origin: str, event: Any) -> None:
        wait_s = AGAIN_MIN_S
        while True:
            try:
                return await self._store(origin, event)
            except Exception as e:
                if not self._failed(e):
                    raise
                logger.warning(
                    "the database failed at an event of another server (%s); once more in %d s",
                    type(e).__name__,
                    wait_s,
                )
            await self._ctx.api.sleep(wait_s)
            wait_s = min(wait_s * 2, AGAIN_MAX_S)
