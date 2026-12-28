# SPDX-License-Identifier: AGPL-3.0-only
"""Wakes a phone, or another server, once more when Synapse woke it a step too early.

The id of a stream -- a message to a device, the device list, account data, a read receipt,
a push rule -- is claimed before it is written, and a reader only reads up to the id before
which everything is written. Synapse wakes the readers the moment its own write is done
(``Notifier.on_new_event``); if a lower id is still on its way, they wake, find nothing past
the gap, and sleep again. Whoever finishes the lower id wakes only its own readers, so the
first is not told again until its ``/sync`` times out and comes back on the same position --
up to twice the timeout, about a minute, unless something else wakes it in between. The
server busier, the oftener it happens. Nothing is lost, only late; messages in a room are
not affected, nor is a deployment split into several processes (see issue #1163).

Messages in a room do not have this: Synapse holds their notification until the earlier
writes are done (``_notify_pending_new_room_events``). To-device messages to another server
are the same -- ``send_device_messages`` reads nothing yet and does not send, until the next
thing for that server or the once-a-minute catch-up.

The repair is Synapse's own for room messages: when it wakes too early, note the id that was
written but is not to be read yet, and wake again once it is. ``add_replication_callback``
runs after every id is written, so the note is looked at then; it is almost always empty.
The token that ``on_new_event`` is given cannot be used to tell: for a device message or
account data it is the position that could be read at the time, not the id just written.

Not part of the module API: it uses Synapse's internals, pinned together with Synapse
1.167.1 (requirements-dev.txt). ``tests/common/test_wakeups.py`` keeps the names it needs
across an upgrade.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from synapse.types import StreamKeyType

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

#: The streams whose readers Synapse may wake too early, each by its id generator on the store.
STREAM_GENERATORS = {
    StreamKeyType.TO_DEVICE: "_to_device_msg_id_gen",
    StreamKeyType.DEVICE_LIST: "_device_list_id_gen",
    StreamKeyType.ACCOUNT_DATA: "_account_data_id_gen",
    StreamKeyType.RECEIPT: "_receipts_id_gen",
    StreamKeyType.PUSH_RULES: "_push_rules_stream_id_gen",
}


class Wakeups:
    """Wraps the notifier and the federation sender so that a reader woken before its id is
    readable is woken once more when it is. Installed from ``module.py`` on each process."""

    def __init__(self, ctx: ModuleContext) -> None:
        self._ctx = ctx
        self._hs: Any = getattr(ctx.api, "_hs", None)
        #: (id generator, the id written but not readable yet, how to wake again).
        self._early: list[tuple[Any, int, Callable[[], Any]]] = []
        #: How many too-early wakeups were made good; the test reads it.
        self.again = 0

    def install(self) -> None:
        hs = self._hs
        if not hasattr(hs, "get_notifier"):
            return  # a test double of ModuleApi
        store = hs.get_datastores().main
        streams = {key: getattr(store, name, None) for key, name in STREAM_GENERATORS.items()}
        if None in streams.values():
            return  # a store double without the id generators (another package's tests)
        self._streams = streams
        notifier = hs.get_notifier()
        self._wake = notifier.on_new_event
        notifier.on_new_event = self._on_new_event
        sender = hs.get_federation_sender()
        self._send = sender.send_device_messages
        sender.send_device_messages = self._send_device_messages
        hs.get_replication_notifier().add_replication_callback(self._look)

    def _on_new_event(
        self, stream_key: Any, new_token: Any, users: Any = None, rooms: Any = None
    ) -> None:
        self._wake(stream_key, new_token, users=users, rooms=rooms)
        self._note(
            self._streams.get(stream_key),
            lambda: self._wake(stream_key, new_token, users=users, rooms=rooms),
        )

    async def _send_device_messages(self, destinations: Any, immediate: bool = True) -> None:
        destinations = list(destinations)
        await self._send(destinations, immediate)
        self._note(
            self._streams[StreamKeyType.TO_DEVICE],
            lambda: self._hs.run_as_background_process(
                "usir_wakeups", self._send, destinations, immediate
            ),
        )

    def _note(self, stream: Any, again: Callable[[], Any]) -> None:
        # Written, and not to be read yet: wake again once it is.
        if stream is not None and stream._finished_ids:
            self._early.append((stream, max(stream._finished_ids), again))

    def _look(self) -> None:
        if not self._early:
            return
        due = [early for early in self._early if early[0].get_current_token() >= early[1]]
        if due:
            self._early = [early for early in self._early if early not in due]
            for _, _, again in due:
                self.again += 1
                again()
