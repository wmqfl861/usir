# SPDX-License-Identifier: AGPL-3.0-only
"""Deleting messages that were reported (admin-governance.yaml, ``deleteReportedMessages``).

In a community its owner and admins delete what does not belong there. Where they do not, or
wrote it themselves, an operator can: from the channels of a community created on this
server, and only the messages that a report cites and that this server itself found to be
real (``Report.real_messages``). So every deletion has a report behind it that keeps what was
deleted, and somebody who got hold of an operator's session cannot empty the channels.

The service account, which created the channel, deletes the message (``m.room.redaction``).
Every server in the channel drops what it said, and the apps show that the operator of a
server deleted it. Its files go too (WP2's ``media.deletions``); what was kept for the report
stays (``kept``). Phones that have an end-to-end encrypted message already keep it (ADR 0033,
point 11): if they deleted one on the server's word, a server could make any of them
disappear. None of this can be undone.

Why is for the sender, who asks with ``GET
/_usir/client/v1/messages/{room_id}/{event_id}/deletion`` (client-governance.yaml): the
operator can name the rule that was broken and write them a few words (``Told``). An operator
who calls ``deleteReportedMessages`` again for a message changes these. The note is for the
operators alone. A sender from another server cannot ask here.

Synapse knows whether a message is there. So the governance log gets its row first, then
Synapse is asked to delete, and what was written is stored last: whatever fails in between,
the operator gets an error, and doing it again does the rest. Our log carries no message.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, Any, Protocol

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import (
    USIR_COMMUNITY_DISSOLVED,
    USIR_COMMUNITY_NOT_FOUND,
    USIR_GOVERNANCE_NOT_LOCAL,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import CHANNEL_KINDS, RoomKind
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, actor, invalid
from usir_synapse.governance.communities import DISSOLVED, valid_room_id
from usir_synapse.governance.evidence import MAX_CITED, valid_event_id
from usir_synapse.governance.told import NOTHING, Told, note_and_told

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.rooms import RoomKinds
    from usir_synapse.common.router import Router
    from usir_synapse.governance.actions import ActionLog, Entry
    from usir_synapse.governance.reports import Report, Reports

logger = logging.getLogger(__name__)

REDACTION = "m.room.redaction"


class Events(Protocol):
    async def event(self, room_id: str, event_id: str) -> dict[str, Any] | None: ...


@dataclass(frozen=True)
class Deleted:
    """One row of ``usir_governance_deleted_messages``."""

    event_id: str
    room_id: str
    sender: str
    deleted_ts: int
    note: str | None = None
    told: Told = NOTHING

    def body(self) -> dict[str, Any]:
        """``DeletedMessage`` of admin-governance.yaml."""
        body: dict[str, Any] = {"event_id": self.event_id, "deleted_ts": self.deleted_ts}
        if self.note is not None:
            body["note"] = self.note
        if self.told != NOTHING:
            body["told"] = self.told.body()
        return body

    def for_sender(self) -> dict[str, Any]:
        """``MessageDeletion`` of client-governance.yaml."""
        return {"deleted_ts": self.deleted_ts, **self.told.body()}


_COLUMNS = "event_id, room_id, sender, deleted_ts, note, told_reason, told_message"


class DeletedMessages:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def write(
        self, messages: Sequence[Deleted], *, along: DatabaseRunner | None = None
    ) -> list[tuple[Deleted, Deleted | None]]:
        """Each as it is now and as it was before: of one that an operator deleted already,
        only what was written about it changes. ``along`` as for ``ReportStore.resolve``."""
        return await (along or self._db).run_db_interaction(
            "usir_governance_deleted_messages_write", _write_txn, messages
        )

    async def get(self, event_ids: Sequence[str]) -> dict[str, Deleted]:
        return await self._db.run_db_interaction(
            "usir_governance_deleted_messages_get", _get_txn, event_ids
        )

    async def of_sender(self, sender: str) -> list[Deleted]:
        """Those that one account wrote, the newest first."""
        return await self._db.run_db_interaction(
            "usir_governance_deleted_messages_of_sender", _of_sender_txn, sender
        )


def _get_txn(txn: Any, event_ids: Sequence[str]) -> dict[str, Deleted]:
    if not event_ids:
        return {}
    places = ", ".join("?" * len(event_ids))
    txn.execute(
        f"SELECT {_COLUMNS} FROM usir_governance_deleted_messages"  # noqa: S608
        f" WHERE event_id IN ({places})",
        tuple(event_ids),
    )
    return {deleted.event_id: deleted for deleted in map(_deleted, txn.fetchall())}


def _of_sender_txn(txn: Any, sender: str) -> list[Deleted]:
    txn.execute(
        f"SELECT {_COLUMNS} FROM usir_governance_deleted_messages"  # noqa: S608
        " WHERE sender = ? ORDER BY deleted_ts DESC, event_id",
        (sender,),
    )
    return [_deleted(row) for row in txn.fetchall()]


def _deleted(row: tuple[Any, ...]) -> Deleted:
    event_id, room_id, sender, ts, note, reason, message = row
    return Deleted(str(event_id), str(room_id), str(sender), int(ts), note, Told(reason, message))


def _write_txn(txn: Any, messages: Sequence[Deleted]) -> list[tuple[Deleted, Deleted | None]]:
    known = _get_txn(txn, [message.event_id for message in messages])
    written = []
    for message in messages:
        before = known.get(message.event_id)
        if before is not None:
            message = replace(message, deleted_ts=before.deleted_ts)
        written.append((message, before))
    # Another operator may write about the same message at the same time.
    txn.executemany(
        f"INSERT INTO usir_governance_deleted_messages ({_COLUMNS})"  # noqa: S608
        " VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT (event_id) DO UPDATE SET"
        " note = excluded.note, told_reason = excluded.told_reason,"
        " told_message = excluded.told_message",
        [
            (m.event_id, m.room_id, m.sender, m.deleted_ts, m.note, m.told.reason, m.told.message)
            for m, _before in written
        ],
    )
    return written


def _what_changed(report_id: str, written: Sequence[tuple[Deleted, Deleted | None]]) -> list[Entry]:
    """What the log gets of ``DeletedMessages.write``, once for all the messages that it says
    the same about. The row about the deletion itself has the note already."""
    entries: list[Entry] = []
    for message, before in written:
        was = before if before is not None else replace(message, told=NOTHING)
        if message.note != was.note:
            entries.append(("report.note_deletion", report_id, message.note))
        if message.told != was.told:
            entries.append(("report.tell_sender", report_id, message.told.for_the_log()))
    return list(dict.fromkeys(entries))


def _event_ids(call: Call) -> list[str]:
    """``event_ids`` of the body, each once."""
    event_ids = call.json().get("event_ids")
    if not isinstance(event_ids, list) or not 0 < len(event_ids) <= MAX_CITED:
        raise invalid("event_ids")
    if not all(valid_event_id(event_id) for event_id in event_ids):
        raise invalid("event_ids")
    return list(dict.fromkeys(event_ids))


def _deleted_by(event: Mapping[str, Any]) -> str | None:
    """Who deleted an event, as the admin API shows it; None while it is there."""
    unsigned = event.get("unsigned")
    redaction = unsigned.get("redacted_because") if isinstance(unsigned, Mapping) else None
    if redaction is None:
        return None
    return str(redaction.get("sender")) if isinstance(redaction, Mapping) else ""


class MessagesAdmin:
    def __init__(
        self,
        api: ModuleApi,
        events: Events,
        rooms: RoomKinds,
        reports: Reports,
        log: ActionLog,
        clock_ms: Callable[[], int],
        service_user_id: str,
    ) -> None:
        self._api = api
        self._events = events
        self._rooms = rooms
        self._reports = reports
        self._log = log
        self._clock_ms = clock_ms
        self._service_user_id = service_user_id
        self.deleted = DeletedMessages(api)

    def register(self, router: Router) -> None:
        router.add(
            Group.ADMIN,
            "POST",
            "/reports/{report_id}/deletions",
            self.delete,
            access=Access.ADMIN,
            owner=OWNER,
        )
        router.add(
            Group.CLIENT,
            "GET",
            "/messages/{room_id}/{event_id}/deletion",
            self.for_sender,
            access=Access.USER,
            owner=OWNER,
        )

    async def of_report(self, report: Report) -> list[dict[str, Any]]:
        """``deleted_messages`` of a report: which of the messages it cites are deleted,
        whichever report they were deleted for."""
        cited = list(report.real_messages())
        deleted = await self.deleted.get(cited)
        return [deleted[event_id].body() for event_id in cited if event_id in deleted]

    async def delete(self, call: Call) -> tuple[int, dict[str, Any]]:
        """``deleteReportedMessages``."""
        who = actor(call)
        report = await self._reports.find(call.params["report_id"])
        note, told = note_and_told(call)
        event_ids = _event_ids(call)
        rooms = await self._in_channels(report)
        if not rooms.keys() >= set(event_ids):
            raise invalid("event_ids")
        now = self._clock_ms()
        there: list[Deleted] = []
        done: list[Deleted] = []
        gone: list[str] = []
        known = await self.deleted.get(event_ids)
        for event_id in event_ids:
            room_id = rooms[event_id]
            event = await self._events.event(room_id, event_id)
            if event_id in known:
                done.append(replace(known[event_id], note=note, told=told))
                continue
            by = None if event is None else _deleted_by(event)
            if event is None or by not in (None, self._service_user_id):
                gone.append(event_id)
                continue
            if "state_key" in event:  # the channel's name, for example
                raise invalid("event_ids")
            message = Deleted(event_id, room_id, str(event["sender"]), now, note, told)
            # Deleted by the service account: the last call came as far as that.
            (there if by is None else done).append(message)
        if there:
            await self._log.record(who, "report.delete_messages", report.report_id, note)
        error: Exception | None = None
        for message in there:
            try:
                await self._delete(message)
            except Exception as e:
                error = e
                break
            done.append(message)
        if done:
            log = self._log.along(who, lambda written: _what_changed(report.report_id, written))
            await self.deleted.write(done, along=log)
        if error is not None:  # what is not deleted yet is so when the operator tries again
            raise error
        return 200, {"v": 1, "gone": gone}

    async def _in_channels(self, report: Report) -> dict[str, str]:
        """The messages of a report that can be deleted here, with their rooms: those in the
        channels of a community created on this server."""
        target = report.target
        if target["kind"] != "community":
            raise invalid("report_id")
        community = target["community"]
        if community["server_name"] != self._api.server_name:
            raise UsirError(USIR_GOVERNANCE_NOT_LOCAL)
        space_id = community["space_id"]
        if (await self._rooms.classify(space_id)).kind is not RoomKind.SPACE:
            raise UsirError(USIR_COMMUNITY_NOT_FOUND)
        if (DISSOLVED, "") in await self._api.get_room_state(space_id, [(DISSOLVED, "")]):
            raise UsirError(USIR_COMMUNITY_DISSOLVED, "the community is dissolved")
        messages = report.real_messages()
        channels = set()
        for room_id in set(messages.values()):
            room = await self._rooms.classify(room_id)
            if room.kind in CHANNEL_KINDS and room.space_id == space_id:
                channels.add(room_id)
        return {event_id: room for event_id, room in messages.items() if room in channels}

    async def _delete(self, message: Deleted) -> None:
        await self._api.create_and_send_event_into_room(
            {
                "type": REDACTION,
                "room_id": message.room_id,
                "sender": self._service_user_id,
                "content": {"redacts": message.event_id},
            }
        )

    async def for_sender(self, call: Call) -> tuple[int, dict[str, Any]]:
        """``getMessageDeletion`` of client-governance.yaml."""
        room_id, event_id = call.params["room_id"], call.params["event_id"]
        if not valid_room_id(room_id):
            raise invalid("room_id")
        if not valid_event_id(event_id):
            raise invalid("event_id")
        message = (await self.deleted.get([event_id])).get(event_id)
        if message is None or message.room_id != room_id or message.sender != call.user_id:
            # One answer for all: it does not say whether an operator deleted it.
            raise SynapseError(404, "no message of yours that an operator deleted", Codes.NOT_FOUND)
        return 200, {"v": 1, "deletion": message.for_sender()}
