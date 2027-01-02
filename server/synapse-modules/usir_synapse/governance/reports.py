# SPDX-License-Identifier: AGPL-3.0-only
"""Reports of a community or of harassment in a private chat (R10-04, R10-05).

``POST /_usir/client/v1/reports`` (client-governance.yaml, ``submitReport``) takes a
report from a user of this server. Before it answers, the module

- checks the target (``Targets``): a community this server knows is a space created
  on the named server; a community this server has none of is taken as named, and its
  server decides when the report reaches it. A private chat is a room of the reporter
  and the other account, outside every community; an invite to one counts. Otherwise
  400 ``USIR_GOVERNANCE_TARGET_INVALID``. Nobody gets out of a report by what they do
  to the room afterwards: whoever left, was put out or declined reports it as it was
  then (``seen``), a third account in it changes nothing, and a dissolved community can
  be reported as long as its space is here;
- checks that the cited rooms belong to the target, then every cited event against its
  own copy (``evidence``); events of rooms that are gone here are not found. A room is a
  community's only if whoever made the space made it, too: what is said elsewhere cannot
  be passed off as said there. The message keys the reporter hands over serve only that
  check;
- keeps the report in ``usir_governance_reports``: the check results in the clear, what
  they revealed sealed with the evidence key (``evidence.EvidenceKey``). Without a
  configured key only the results are kept;
- keeps what the community and the people in it look like, and looked like next to the
  messages, as far as this server knows (``people``): they can change that;
- keeps the files that the content names and the pictures, as far as they are here
  (``kept``).

Whoever got no answer sends the report again, as the app suggests. The same one, with the
same check results, is the first one as long as that is open, for ``AGAIN_MS``
(``Answered``).

The answer lists the recipients: this server always; the community's server or the
other account's server unless ``forward`` is false, and only when this server deals
with it (``ctx.policy``); the directory for a listed community, whatever ``forward``
says. ``handover`` hands the report over to them (public-governance.yaml) and takes
the reports other servers hand over to this one (origin ``inbound``).

``POST /_usir/client/v1/reports/recipients`` (``previewReportRecipients``) lists the
same recipients before the report is sent, for the app to show: it checks the target
the same way, keeps and hands over nothing, and counts no report. A server this one
knows nothing of yet is asked first (``allowed_now``, as for a join), so the report sent
next goes where the preview said.

Each account may report ``governance.reports_per_day`` times a day (429
``M_LIMIT_EXCEEDED``); suspended accounts cannot report (``ctx.usage``).

``GET /_usir/client/v1/reports`` (``listOwnReports``) tells whoever reported what the
operator of this server decided: whether something was done about it, and when.

The admin API (admin-governance.yaml) lists reports, shows one without the content of
its evidence, shows the content (``decrypt``, recorded in ``evidence_viewed_ts`` and in
the governance log), records an outcome and takes it back. Of a report resolved for
``governance.report_retention_days`` the content is deleted, the files and the names and
pictures with it, and who reported and in what words; what was reported, the check results
and the outcome stay.
A private chat has two members, so its number names the reporter to whoever reads the
database: of its reports only the reported account and the bare results stay
(``what_stays``). Logs carry report IDs and counts, never accounts, rooms, comments or
content.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import json
import logging
import re
import secrets
from collections.abc import Awaitable, Callable, Iterable, Mapping, Sequence
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, Any, Protocol, TypeGuard

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_REPORT_NOT_FOUND,
    USIR_GOVERNANCE_TARGET_INVALID,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.common.signing import b64url
from usir_synapse.governance.accounts import USER_ID_RE
from usir_synapse.governance.admin import (
    OWNER,
    actor,
    check_version,
    invalid,
    note_in,
)
from usir_synapse.governance.blocked_communities import (
    CHANNEL_MARKER,
    SPACE_CHILD,
    SPACE_PARENT,
    linked,
    names_space,
)
from usir_synapse.governance.communities import SPACE_TYPE, valid_room_id
from usir_synapse.governance.evidence import (
    Checked,
    DirectSubmission,
    EventReader,
    EventsSubmission,
    EvidenceKey,
    EvidenceSealError,
    Submission,
    check_evidence,
    evidence_invalid,
    parse_evidence,
)
from usir_synapse.governance.guard import CREATE, MEMBER, localpart_of, server_of
from usir_synapse.governance.seen import SeenRooms, State
from usir_synapse.governance.servers import valid_server_name
from usir_synapse.governance.texts import MINORS, REASON_RE, can_store
from usir_synapse.governance.turns import Turns

if TYPE_CHECKING:
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.router import Router
    from usir_synapse.common.tunables import Tunables
    from usir_synapse.governance.actions import ActionLog
    from usir_synapse.governance.megolm import MessageKey

logger = logging.getLogger(__name__)

DAY_MS = 24 * 60 * 60 * 1000
REPORTS_PER_DAY = "governance.reports_per_day"
REPORT_RETENTION_DAYS = "governance.report_retention_days"
#: What is kept of a resolved report for a while only is deleted by this task, hourly.
PURGE_TASK = "governance_report_content"
PURGE_INTERVAL_MS = 60 * 60 * 1000
#: Resolved reports forgotten in one transaction.
FORGET_BATCH = 200
#: So long a report is announced to a recipient that does not have it (``handover``), and
#: stays whole for it.
HAND_OVER_MS = 7 * DAY_MS

#: Within this time a report is not taken twice, as long as the first is open.
AGAIN_MS = 60 * 60 * 1000

REPORT_ID_PREFIX = "r_"
REPORT_ID_BYTES = 16
REPORT_ID_RE = re.compile(r"r_[A-Za-z0-9_-]{22}")
COMMENT_MAX = 1000
#: 20 direct messages of 4000 characters, escaped, and the rest.
BODY_MAX = 512 * 1024
#: The preview takes only the target and forward.
PREVIEW_BODY_MAX = 4 * 1024
PREVIEW_LIMIT = Limit(per_second=1.0, burst=30)
OWN_LIMIT = Limit(per_second=1.0, burst=30)
PAGE_SIZE = 50
CURSOR_MAX = 400
TS_DIGITS_MAX = 15
NO_ACTION, ACTION_TAKEN = "no_action", "action_taken"
OUTCOMES = (NO_ACTION, ACTION_TAKEN, "invalid")
STATES = ("open", "resolved")
ORIGINS = ("local", "inbound")

#: WP2's community state (contracts/events/community/), as the directory's listing reads it.
SETTINGS = "org.usir.community"
LISTING = "org.usir.community.listing"
DISSOLVED = "org.usir.community.dissolved"
LISTABLE_JOIN_MODES = frozenset({"open", "approval"})


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        REPORTS_PER_DAY,
        20,
        doc="每个账号每天能提交的举报数",
        minimum=1,
        maximum=1000,
    )
    tunables.define(
        REPORT_RETENTION_DAYS,
        90,
        doc="处理完的举报，证据的内容、举报人和说明保留多少天，之后删掉，只留核对和处理的结果",
        minimum=0,
        maximum=3650,
        lowering_deletes=True,
    )


def target_invalid(why: str) -> UsirError:
    return UsirError(USIR_GOVERNANCE_TARGET_INVALID, why)


def forward_of(body: Mapping[str, Any]) -> bool:
    """``forward`` of a report or a preview: true unless the reporter said no."""
    forward = body.get("forward", True)
    if not isinstance(forward, bool):
        raise invalid("forward")
    return forward


def is_comment(value: Any) -> TypeGuard[str]:
    return can_store(value, COMMENT_MAX)


def new_report_id() -> str:
    return REPORT_ID_PREFIX + b64url(secrets.token_bytes(REPORT_ID_BYTES))


def _dumps(value: Any) -> str:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


# ---- Targets -------------------------------------------------------------------------------


@dataclass(frozen=True)
class CommunityTarget:
    space_id: str
    server_name: str

    def body(self) -> dict[str, Any]:
        return {
            "kind": "community",
            "community": {"server_name": self.server_name, "space_id": self.space_id},
        }


@dataclass(frozen=True)
class DmTarget:
    room_id: str
    user_id: str

    def body(self) -> dict[str, Any]:
        return {"kind": "dm", "room_id": self.room_id, "user_id": self.user_id}


Target = CommunityTarget | DmTarget


#: A column of the stored reports, and what its JSON has where it names somebody.
Mention = tuple[str, str]


def mentions(subject: str) -> tuple[Mention, ...]:
    """Where a report names a community, by the ID of its space, or an account that it is
    about: one that was reported in a private chat, or that sent what was reported. Never
    one that reported something, as nobody can cite their own messages."""
    name = _dumps(subject)
    if valid_room_id(subject):
        return (("target", f'"space_id":{name}'),)
    if len(subject) <= 255 and USER_ID_RE.fullmatch(subject):
        return (("target", f'"user_id":{name}'), ("evidence", f'"sender":{name}'))
    raise invalid("about")


def parse_target(raw: Any) -> Target:
    """``ReportTarget`` of client-governance.yaml."""
    if not isinstance(raw, dict):
        raise invalid("target")
    kind = raw.get("kind")
    if kind == "community":
        community = raw.get("community")
        if not isinstance(community, dict):
            raise invalid("target")
        space_id, server_name = community.get("space_id"), community.get("server_name")
        if not isinstance(space_id, str) or not valid_room_id(space_id):
            raise invalid("target")
        if not valid_server_name(server_name):
            raise invalid("target")
        return CommunityTarget(space_id, server_name)
    if kind == "dm":
        room_id, user_id = raw.get("room_id"), raw.get("user_id")
        if not isinstance(room_id, str) or not valid_room_id(room_id):
            raise invalid("target")
        if not isinstance(user_id, str) or len(user_id) > 255 or not USER_ID_RE.fullmatch(user_id):
            raise invalid("target")
        return DmTarget(room_id, user_id)
    raise invalid("target")


class RoomClassifier(Protocol):
    async def classify(self, room_id: str, *, remote: bool = False) -> RoomClass: ...


def _content(
    state: Mapping[tuple[str, str], Any], event_type: str, state_key: str = ""
) -> Mapping[str, Any]:
    content = getattr(state.get((event_type, state_key)), "content", None)
    return content if isinstance(content, Mapping) else {}


def _creator(state: State) -> str | None:
    create = state.get((CREATE, ""))
    return None if create is None else str(getattr(create, "sender", ""))


def is_listed(state: Mapping[tuple[str, str], Any]) -> bool:
    """Whether the space's state says it is listed in the directory and may be, as
    ``directory.listing.is_listed`` reads it (the directory itself decides)."""
    if (DISSOLVED, "") in state:
        return False
    if _content(state, LISTING).get("listed") is not True:
        return False
    return _content(state, SETTINGS).get("join_mode") in LISTABLE_JOIN_MODES


class Targets:
    """What a report is about, and which rooms belong to it, from this server's copy: the
    rooms as the reporter knew them (``seen``)."""

    def __init__(
        self,
        seen: SeenRooms,
        rooms: RoomClassifier,
        server_name: str,
        service_user_id: str,
    ) -> None:
        self._seen = seen
        self._rooms = rooms
        self._server_name = server_name
        self._service = service_user_id

    async def created_here(self, space_id: str) -> bool:
        """Whether it is a community of this server. A dissolved one, which WP2 no longer
        classes, is one until its space is deleted some days later: what happened in a
        community is often reported once its owner is gone."""
        if (await self._rooms.classify(space_id)).kind is RoomKind.SPACE:
            return True
        state = await self._seen.state(self._service, space_id, [(DISSOLVED, "")])
        return (DISSOLVED, "") in state and _creator(state) == self._service

    async def community(self, target: CommunityTarget, reporter: str) -> bool | None:
        """Whether the community is listed; None when this server has none of it."""
        local = target.server_name == self._server_name
        if local is not await self.created_here(target.space_id):
            raise target_invalid("no such community on that server")
        state = await self._seen.state(
            reporter, target.space_id, [(SETTINGS, ""), (LISTING, ""), (DISSOLVED, "")]
        )
        creator = _creator(state)
        if creator is None:
            return None  # its server decides when the report reaches it
        space = _content(state, CREATE).get("type") == SPACE_TYPE
        if not space or server_of(creator) != target.server_name:
            raise target_invalid("no such community on that server")
        return is_listed(state)

    def _is_community_room(self, state: State) -> bool:
        """A space or channel of another server's community, which its service account
        made. Without that, whoever wrote to somebody could give the room of their chat
        a channel's marker and so keep it from being reported."""
        if localpart_of(_creator(state) or "") != localpart_of(self._service):
            return False
        return (CHANNEL_MARKER, "") in state or _content(state, CREATE).get("type") == SPACE_TYPE

    async def dm(self, target: DmTarget, reporter: str) -> None:
        """Both accounts are or were in the room, or the other one invited the reporter
        to it. It can hold more: only two belong into a private chat, and whoever let a
        third one in is not to get out of a report by that."""
        if target.user_id == reporter:
            raise target_invalid("the other account is the reporter")
        kind = await self._rooms.classify(target.room_id)
        if kind.kind not in (RoomKind.DM, RoomKind.NONE):
            raise target_invalid("not a private chat")
        state = await self._seen.state(
            reporter, target.room_id, [(MEMBER, None), (CHANNEL_MARKER, "")]
        )
        if self._is_community_room(state):
            raise target_invalid("not a private chat")
        if (MEMBER, reporter) in state and (MEMBER, target.user_id) in state:
            return
        if target.user_id not in await self._seen.inviters(reporter, target.room_id):
            raise target_invalid("not a private chat of the reporter and that account")

    async def check_rooms(
        self, entries: Iterable[Submission], target: Target, reporter: str | None
    ) -> frozenset[str]:
        """Evidence comes from the reported chat or from rooms of the reported community;
        direct messages only from a private chat. Returns the cited rooms this server has
        nothing of, or nothing that the reporter saw: deleted since, for example.
        ``reporter`` is None for a report another server handed over, about a community of
        this one."""
        rooms = sorted({e.room_id for e in entries if isinstance(e, EventsSubmission)})
        if isinstance(target, DmTarget):
            if any(room_id != target.room_id for room_id in rooms):
                raise evidence_invalid("a cited room is not the reported chat")
            return frozenset()
        if any(isinstance(e, DirectSubmission) for e in entries):
            raise evidence_invalid("direct messages are evidence of private chats only")
        unknown = set()
        for room_id in rooms:
            belongs = await self._in_community(room_id, target, reporter or self._service)
            if belongs is None:
                unknown.add(room_id)
            elif not belongs:
                raise evidence_invalid("a cited room is not part of the reported community")
        return frozenset(unknown)

    async def _in_community(
        self, room_id: str, target: CommunityTarget, seen_by: str
    ) -> bool | None:
        """Whether the room is the community's space, or one that the space's creator made
        and that names the space or is listed by it; None when this server has nothing of
        it. Anybody can write a channel's marker into a room of their own: by that alone,
        two could say in a chat what is to have somebody else's community closed. The app
        goes by the creator as well (field.org.usir.origin.schema.json)."""
        state = await self._seen.state(
            seen_by, room_id, [(CHANNEL_MARKER, ""), (SPACE_PARENT, target.space_id)]
        )
        creator = _creator(state)
        if creator is None:
            return None
        if room_id == target.space_id:
            return True
        space = await self._seen.state(seen_by, target.space_id, [(SPACE_CHILD, room_id)])
        owner = _creator(space)
        if owner is None:  # nothing of the space is here: its server will decide
            if server_of(creator) != target.server_name:
                return False
        elif creator != owner:
            return False
        named = ((key[0], key[1], getattr(event, "content", None)) for key, event in state.items())
        return names_space(named, {target.space_id}) or linked(
            _content(space, SPACE_CHILD, room_id)
        )


# ---- Stored reports ----------------------------------------------------------------------


@dataclass(frozen=True)
class Report:
    """One row of ``usir_governance_reports``."""

    report_id: str
    origin: str
    from_server: str
    created_ts: int
    received_ts: int
    target: dict[str, Any]
    reason: str
    evidence: list[dict[str, Any]]
    #: ``recipients`` of the submit answer, this server's own entry left out.
    recipients: list[dict[str, Any]]
    source_report_id: str | None = None
    #: None for a report another server handed over, and once it was deleted.
    reporter: str | None = None
    comment: str | None = None
    listed: bool | None = None
    #: What the checks revealed, sealed with the evidence key; None when nothing was
    #: revealed, no key is configured, or the content was deleted.
    content: str | None = None
    evidence_viewed_ts: int | None = None
    outcome: str | None = None
    note: str | None = None
    resolved_ts: int | None = None
    #: What ``people.People.then`` found, None when that was nothing or was deleted.
    looks: dict[str, Any] | None = None

    @property
    def state(self) -> str:
        return "open" if self.resolved_ts is None else "resolved"

    def _checked_here(self, result: Mapping[str, Any]) -> bool:
        """Whether this server checked the result itself; otherwise it is the word of the
        server that handed the report over."""
        return self.origin == "local" or result.get("verified_by") != self.from_server

    def found_here(self, result: Mapping[str, Any]) -> bool:
        """Whether it is of an event that this server has itself."""
        return {"event_id", "sender"} <= result.keys() and self._checked_here(result)

    def real_messages(self) -> dict[str, str]:
        """The events that this server itself found to be what the report says, by their IDs:
        the rooms they are in."""
        return {
            result["event_id"]: result["room_id"]
            for result in self.evidence
            if result.get("status") == "verified"
            and self._checked_here(result)
            and {"event_id", "room_id"} <= result.keys()
        }

    def pictures(self) -> list[str]:
        """The addresses of the pictures in ``looks``, each once."""
        kept = self.looks or {}
        looks = [look for person in kept.get("people", ()) for look in person["looks"]]
        looks.append(kept.get("community", {}))
        return list(dict.fromkeys(look["avatar"] for look in looks if "avatar" in look))

    def summary(self) -> dict[str, Any]:
        """``ReportSummary`` of admin-governance.yaml."""
        verified = [e for e in self.evidence if e.get("status") == "verified"]
        body: dict[str, Any] = {
            "report_id": self.report_id,
            "origin": self.origin,
            "from_server": self.from_server,
            "created_ts": self.created_ts,
            "received_ts": self.received_ts,
            "target": self.target,
            "reason": self.reason,
            "state": self.state,
            "evidence_count": len(self.evidence),
            "verified_count": len(verified),
            "verified_here_count": sum(1 for e in verified if self._checked_here(e)),
        }
        if self.listed is not None:
            body["listed"] = self.listed
        return body

    def body(self) -> dict[str, Any]:
        """``Report`` of admin-governance.yaml: the check results, never their content."""
        body = self.summary()
        body["evidence"] = [dict(e) for e in self.evidence]
        for key in ("source_report_id", "reporter", "comment", "evidence_viewed_ts"):
            value = getattr(self, key)
            if value is not None:
                body[key] = value
        if self.resolved_ts is not None:
            resolution: dict[str, Any] = {"outcome": self.outcome, "ts": self.resolved_ts}
            if self.note is not None:
                resolution["note"] = self.note
            body["resolution"] = resolution
        return body

    def for_reporter(self) -> dict[str, Any]:
        """``OwnReport`` of client-governance.yaml: never the note, nor that somebody took
        the report for false."""
        body: dict[str, Any] = {
            "report_id": self.report_id,
            "created_ts": self.created_ts,
            "target": self.target,
            "reason": self.reason,
            "recipients": self.all_recipients(),
        }
        if self.resolved_ts is not None:
            outcome = ACTION_TAKEN if self.outcome == ACTION_TAKEN else NO_ACTION
            body["resolution"] = {"outcome": outcome, "ts": self.resolved_ts}
        return body

    def all_recipients(self) -> list[dict[str, Any]]:
        """``ReportRecipients`` of client-governance.yaml."""
        return [{"kind": "this_server"}, *self.recipients]


_SELECT = (
    "SELECT report_id, origin, from_server, source_report_id, reporter, created_ts,"
    " received_ts, target, reason, comment, listed, evidence, recipients, content,"
    " evidence_viewed_ts, outcome, resolution_note, resolved_ts, looks"
    " FROM usir_governance_reports"
)


def _row(values: tuple[Any, ...]) -> Report:
    (
        report_id,
        origin,
        from_server,
        source_report_id,
        reporter,
        created_ts,
        received_ts,
        target,
        reason,
        comment,
        listed,
        evidence,
        recipients,
        content,
        viewed_ts,
        outcome,
        note,
        resolved_ts,
        looks,
    ) = values
    return Report(
        report_id=str(report_id),
        origin=str(origin),
        from_server=str(from_server),
        created_ts=int(created_ts),
        received_ts=int(received_ts),
        target=json.loads(target),
        reason=str(reason),
        evidence=json.loads(evidence),
        recipients=json.loads(recipients),
        source_report_id=source_report_id,
        reporter=reporter,
        comment=comment,
        listed=None if listed is None else bool(listed),
        content=content,
        evidence_viewed_ts=None if viewed_ts is None else int(viewed_ts),
        outcome=outcome,
        note=note,
        resolved_ts=None if resolved_ts is None else int(resolved_ts),
        looks=None if looks is None else json.loads(looks),
    )


@dataclass(frozen=True)
class OpenReports:
    """The reports nobody has resolved: how many, and when the first and the last of them
    came in, 0 if there are none. ``minors``: those of them about harm to a minor."""

    count: int = 0
    oldest_ts: int = 0
    newest_ts: int = 0
    minors: int = 0
    newest_minors_ts: int = 0


class ReportStore:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def insert(self, report: Report, handovers: Sequence[tuple[Any, ...]] = ()) -> None:
        """The report, and the rows of its hand-overs (``handover.Handovers.plan``) in the
        same transaction."""
        await self._db.run_db_interaction(
            "usir_governance_report_insert", _insert_txn, report, handovers
        )

    async def insert_inbound(self, report: Report) -> bool:
        """A report another server handed over; False when it is here already."""
        inserted = await self._db.run_db_interaction(
            "usir_governance_report_insert_inbound", _insert_inbound_txn, report
        )
        return bool(inserted)

    async def has_source(self, from_server: str, source_report_id: str) -> bool:
        """Whether this server has the report ``from_server`` handed over as that ID."""
        return await self._db.run_db_interaction(
            "usir_governance_report_has_source", _has_source_txn, from_server, source_report_id
        )

    async def get(self, report_id: str) -> Report | None:
        return await self._db.run_db_interaction("usir_governance_report_get", _get_txn, report_id)

    async def page(
        self,
        state: str | None,
        origin: str | None,
        reason: str | None,
        about: Sequence[Mention],
        after: tuple[int, str] | None,
        limit: int,
    ) -> list[Report]:
        """Newest first. ``about``: only reports with one of these, unless there is none."""
        return await self._db.run_db_interaction(
            "usir_governance_report_page", _page_txn, state, origin, reason, about, after, limit
        )

    async def page_of(
        self, reporter: str, after: tuple[int, str] | None, limit: int
    ) -> list[Report]:
        """Those that this account made, the newest first, as long as it is known that it did."""
        return await self._db.run_db_interaction(
            "usir_governance_report_page_of", _page_of_txn, reporter, after, limit
        )

    async def decided_for(self, reporter: str) -> int | None:
        """When an operator last decided about one of those; None before the first time."""
        return await self._db.run_db_interaction(
            "usir_governance_report_decided_for", _decided_for_txn, reporter
        )

    async def open_reports(self, now_ms: int) -> OpenReports:
        """Without those from after ``now_ms``: taken while the clock was wrong, one of them
        would be the newest however many came in since."""
        return await self._db.run_db_interaction("usir_governance_reports_open", _open_txn, now_ms)

    async def viewed(self, report_id: str, ts: int, *, along: DatabaseRunner | None = None) -> None:
        """``along``: what logs the change with it (``ActionLog.along``), as for ``resolve``."""
        await (along or self._db).run_db_interaction(
            "usir_governance_report_viewed",
            _execute_txn,
            "UPDATE usir_governance_reports SET evidence_viewed_ts = ? WHERE report_id = ?",
            (ts, report_id),
        )

    async def resolve(
        self,
        report_id: str,
        outcome: str | None,
        note: str | None,
        ts: int | None,
        *,
        along: DatabaseRunner | None = None,
    ) -> None:
        """Records the outcome, or with None takes it back."""
        await (along or self._db).run_db_interaction(
            "usir_governance_report_resolve",
            _execute_txn,
            "UPDATE usir_governance_reports SET outcome = ?, resolution_note = ?, resolved_ts = ?"
            " WHERE report_id = ?",
            (outcome, note, ts, report_id),
        )

    async def forget(self, resolved_before_ts: int, now_ms: int) -> int:
        """Deletes the content of the evidence, the names and pictures, who reported and the
        comment of the reports resolved before the time, and what else would name the
        reporter (``what_stays``); of how many. A report that a recipient may still pick up stays
        whole until the hour of its hand-over is over."""
        forgotten = 0
        while True:
            batch = await self._db.run_db_interaction(
                "usir_governance_report_forget", _forget_txn, resolved_before_ts, now_ms
            )
            forgotten += batch
            if batch < FORGET_BATCH:
                return forgotten


#: What stays of the evidence of a private chat's report: what the check found, and whose
#: check it was.
STAYS_OF_A_RESULT = ("type", "status", "verified_by", "failure", "from")


def what_stays(
    target: dict[str, Any], evidence: list[dict[str, Any]]
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """The target and the results of a report that is forgotten. The room of a private
    chat, its events and when they were sent lead to its members, one of whom reported."""
    if target["kind"] != "dm":
        return target, evidence
    return (
        {"kind": "dm", "user_id": target["user_id"]},
        [{key: item[key] for key in STAYS_OF_A_RESULT if key in item} for item in evidence],
    )


_INSERT = (
    "INSERT INTO usir_governance_reports (report_id, origin, from_server,"
    " source_report_id, reporter, created_ts, received_ts, target, reason, comment,"
    " listed, evidence, recipients, content, evidence_viewed_ts, outcome,"
    " resolution_note, resolved_ts, looks)"
    " VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
)
_INSERT_HANDOVER = (
    "INSERT INTO usir_governance_handovers (report_id, ordinal, kind, server_name,"
    " token_hash, created_ts, expires_ts, announced_ts, attempts, next_try_ts, picked_up_ts)"
    " VALUES (?, ?, ?, ?, ?, ?, ?, NULL, 0, ?, NULL)"
)


def _insert_txn(txn: Any, r: Report, handovers: Sequence[tuple[Any, ...]] = ()) -> None:
    txn.execute(_INSERT, _values(r))
    if handovers:
        txn.executemany(_INSERT_HANDOVER, handovers)


def _insert_inbound_txn(txn: Any, r: Report) -> int:
    # The unique index on (from_server, source_report_id) keeps one copy of a report.
    txn.execute(_INSERT + " ON CONFLICT DO NOTHING", _values(r))
    return int(txn.rowcount or 0)


def _has_source_txn(txn: Any, from_server: str, source_report_id: str) -> bool:
    txn.execute(
        "SELECT 1 FROM usir_governance_reports WHERE from_server = ? AND source_report_id = ?",
        (from_server, source_report_id),
    )
    return txn.fetchone() is not None


def _values(r: Report) -> tuple[Any, ...]:
    return (
        r.report_id,
        r.origin,
        r.from_server,
        r.source_report_id,
        r.reporter,
        r.created_ts,
        r.received_ts,
        _dumps(r.target),
        r.reason,
        r.comment,
        r.listed,
        _dumps(r.evidence),
        _dumps(r.recipients),
        r.content,
        r.evidence_viewed_ts,
        r.outcome,
        r.note,
        r.resolved_ts,
        None if r.looks is None else _dumps(r.looks),
    )


def _get_txn(txn: Any, report_id: str) -> Report | None:
    txn.execute(_SELECT + " WHERE report_id = ?", (report_id,))
    found = txn.fetchone()
    return None if found is None else _row(found)


def _page_txn(
    txn: Any,
    state: str | None,
    origin: str | None,
    reason: str | None,
    about: Sequence[Mention],
    after: tuple[int, str] | None,
    limit: int,
) -> list[Report]:
    where: list[str] = []
    args: list[Any] = []
    if state == "open":
        where.append("resolved_ts IS NULL")
    elif state == "resolved":
        where.append("resolved_ts IS NOT NULL")
    if origin is not None:
        where.append("origin = ?")
        args.append(origin)
    if reason is not None:
        where.append("reason = ?")
        args.append(reason)
    if about:
        # LIKE would read _ and % in an account ID as wildcards, and in SQLite capitals as
        # small letters.
        named = (f"replace({column}, ?, '') <> {column}" for column, _ in about)
        where.append(f"({' OR '.join(named)})")
        args.extend(text for _, text in about)
    return _newest_txn(txn, where, args, after, limit)


def _page_of_txn(
    txn: Any, reporter: str, after: tuple[int, str] | None, limit: int
) -> list[Report]:
    return _newest_txn(txn, ["reporter = ?"], [reporter], after, limit)


def _decided_for_txn(txn: Any, reporter: str) -> int | None:
    txn.execute(
        "SELECT MAX(resolved_ts) FROM usir_governance_reports WHERE reporter = ?", (reporter,)
    )
    (latest,) = txn.fetchone()
    return None if latest is None else int(latest)


def _newest_txn(
    txn: Any, where: list[str], args: list[Any], after: tuple[int, str] | None, limit: int
) -> list[Report]:
    if after is not None:
        where = [*where, "(received_ts < ? OR (received_ts = ? AND report_id < ?))"]
        args = [*args, after[0], after[0], after[1]]
    sql = _SELECT
    if where:
        sql += " WHERE " + " AND ".join(where)
    txn.execute(sql + " ORDER BY received_ts DESC, report_id DESC LIMIT ?", (*args, limit))
    return [_row(values) for values in txn.fetchall()]


def _open_txn(txn: Any, now_ms: int) -> OpenReports:
    txn.execute(
        "SELECT COUNT(*), MIN(received_ts), MAX(received_ts),"
        " COUNT(CASE WHEN reason = ? THEN 1 END),"
        " MAX(CASE WHEN reason = ? THEN received_ts END)"
        " FROM usir_governance_reports WHERE resolved_ts IS NULL AND received_ts <= ?",
        (MINORS, MINORS, now_ms),
    )
    return OpenReports(*(int(value or 0) for value in txn.fetchone()))


def _execute_txn(txn: Any, sql: str, args: tuple[Any, ...]) -> int:
    txn.execute(sql, args)
    return int(txn.rowcount or 0)


def _forget_txn(txn: Any, resolved_before_ts: int, now_ms: int) -> int:
    txn.execute(
        "SELECT report_id, target, evidence FROM usir_governance_reports AS r"
        " WHERE NOT forgotten AND resolved_ts IS NOT NULL AND resolved_ts < ?"
        " AND NOT EXISTS (SELECT 1 FROM usir_governance_handovers AS h"
        " WHERE h.report_id = r.report_id AND h.created_ts > ?"
        " AND (h.next_try_ts IS NOT NULL OR (h.token_hash IS NOT NULL AND h.expires_ts > ?)))"
        " LIMIT ?",
        (resolved_before_ts, now_ms - HAND_OVER_MS, now_ms, FORGET_BATCH),
    )
    rows = []
    for report_id, target, evidence in txn.fetchall():
        kept = what_stays(json.loads(target), json.loads(evidence))
        rows.append((_dumps(kept[0]), _dumps(kept[1]), report_id))
    if rows:
        txn.executemany(
            "UPDATE usir_governance_reports SET content = NULL, looks = NULL, reporter = NULL,"
            " comment = NULL, target = ?, evidence = ?, forgotten = TRUE WHERE report_id = ?",
            rows,
        )
    return len(rows)


def encode_cursor(report: Report) -> str:
    raw = f"{report.received_ts}|{report.report_id}".encode("ascii")
    return base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def decode_cursor(cursor: str) -> tuple[int, str]:
    if len(cursor) > CURSOR_MAX:
        raise invalid("cursor")
    try:
        raw = base64.urlsafe_b64decode(cursor + "=" * (-len(cursor) % 4)).decode("ascii")
    except (binascii.Error, ValueError):
        raise invalid("cursor") from None
    received_ts, _, report_id = raw.partition("|")
    if (
        not received_ts.isdigit()
        or not received_ts.isascii()
        # A longer number would be too large for the database, not only for a time.
        or len(received_ts) > TS_DIGITS_MAX
        or not REPORT_ID_RE.fullmatch(report_id)
    ):
        raise invalid("cursor")
    return int(received_ts), report_id


def after_of(call: Call) -> tuple[int, str] | None:
    """Where the page asked for begins; None for the first one."""
    cursor = call.query("cursor")
    return decode_cursor(cursor) if cursor is not None else None


def page_body(rows: list[Report], show: Callable[[Report], dict[str, Any]]) -> dict[str, Any]:
    """The answer with one page of ``rows``, which has one more if there is another page."""
    body: dict[str, Any] = {"v": 1, "items": [show(report) for report in rows[:PAGE_SIZE]]}
    if len(rows) > PAGE_SIZE:
        body["next_cursor"] = encode_cursor(rows[PAGE_SIZE - 1])
    return body


# ---- Taking reports ------------------------------------------------------------------------


class Limiter(Protocol):
    async def check(self, name: str, address: str, limit: Limit, cost: int = 1) -> None: ...


class UsageCheck(Protocol):
    async def check(self, user_id: str, action: str, **params: Any) -> None: ...


class ServerPolicy(Protocol):
    def server_allowed(self, server_name: str) -> bool: ...


class HandoverPlanner(Protocol):
    """``handover.Handovers``: the hand-overs of a new report."""

    def plan(self, report: Report, keys: Sequence[MessageKey | None]) -> list[tuple[Any, ...]]:
        """The rows to write with the report; ``keys`` has one entry per result."""

    def kick(self) -> None:
        """Announce what is due, soon."""


class FileKeeper(Protocol):
    """``kept.KeptFiles``: the files of a report's messages."""

    async def keep(self, report: Report, contents: Iterable[Mapping[str, Any]]) -> None: ...

    async def tidy(self) -> None: ...


def keys_of(entries: Iterable[Submission]) -> list[MessageKey | None]:
    """The message key behind each result of ``check_evidence``, in its order."""
    keys: list[MessageKey | None] = []
    for entry in entries:
        if isinstance(entry, EventsSubmission):
            keys.extend(cited.key for cited in entry.events)
        else:
            keys.extend(None for _ in entry.messages)
    return keys


class Answered:
    """The answers to the reports of the last ``AGAIN_MS``, by all there is in the report:
    sent twice, it would be on the desks of two operators twice.

    In memory only. After a restart the same report is a new one, and that is better: the
    message keys for the other server were lost with the first, and come along again."""

    def __init__(self) -> None:
        self._answers: dict[bytes, tuple[int, dict[str, Any]]] = {}

    @staticmethod
    def name(report: Report, checked: Iterable[Checked]) -> bytes:
        """The same for the same report, whenever it was sent."""
        said = [
            report.reporter,
            report.target,
            report.reason,
            report.comment,
            report.recipients,
            report.evidence,
            [None if c.sealed is None else c.sealed.body() for c in checked],
        ]
        return hashlib.sha256(json.dumps(said, sort_keys=True).encode("ascii")).digest()

    def get(self, name: bytes, now_ms: int) -> dict[str, Any] | None:
        self._answers = {
            name: (ts, answer)
            for name, (ts, answer) in self._answers.items()
            if abs(now_ms - ts) < AGAIN_MS
        }
        found = self._answers.get(name)
        return None if found is None else found[1]

    def put(self, name: bytes, now_ms: int, answer: dict[str, Any]) -> None:
        self._answers[name] = (now_ms, answer)


class Reports:
    """``submitReport``, and the reports for the admin API."""

    def __init__(
        self,
        server_name: str,
        store: ReportStore,
        targets: Targets,
        events: EventReader,
        key: EvidenceKey | None,
        *,
        limiter: Limiter,
        usage: UsageCheck,
        policy: ServerPolicy,
        tunables: Tunables,
        clock_ms: Callable[[], int],
        directory_host: str | None,
        handovers: HandoverPlanner | None = None,
        allowed_now: Callable[[str], Awaitable[bool]] | None = None,
        files: FileKeeper | None = None,
        looks: Callable[[Report], Awaitable[dict[str, Any] | None]] | None = None,
    ) -> None:
        self._server_name = server_name
        self.store = store
        self._targets = targets
        self._events = events
        self.key = key
        self._limiter = limiter
        self._usage = usage
        self._policy = policy
        self._tunables = tunables
        self._clock_ms = clock_ms
        self._directory_host = directory_host
        self.handovers = handovers
        #: ``servers.ServerPolicy.allowed_now``, for the preview; without it, memory only.
        self._allowed_now = allowed_now
        self._files = files
        self._looks = looks
        self._answered = Answered()
        #: Reports of one account are taken one after another.
        self._turns = Turns()

    def _limit(self) -> Limit:
        per_day = int(self._tunables.get(REPORTS_PER_DAY))
        return Limit(per_second=per_day / (DAY_MS / 1000), burst=per_day)

    async def submit(self, call: Call) -> tuple[int, dict[str, Any]]:
        reporter = call.user_id
        if reporter is None:  # the router checked the token: Access.USER
            raise SynapseError(401, "not logged in", Codes.MISSING_TOKEN)
        body = call.json(max_bytes=BODY_MAX)
        check_version(body)
        target = parse_target(body.get("target"))
        reason = body.get("reason")
        if not isinstance(reason, str) or REASON_RE.fullmatch(reason) is None:
            raise invalid("reason")
        comment = body.get("comment")
        if comment is not None and not is_comment(comment):
            raise invalid("comment")
        forward = forward_of(body)
        entries = parse_evidence(body.get("evidence"))
        await self._usage.check(reporter, "governance.report")
        await self._limiter.check("governance.report", reporter, self._limit())
        listed = await self._check_target(target, reporter)
        unknown = await self._targets.check_rooms(entries, target, reporter)
        checked = await check_evidence(
            entries,
            self._events,
            reporter=reporter,
            server_name=self._server_name,
            unknown_rooms=unknown,
        )
        report_id = new_report_id()
        now = self._clock_ms()
        _, other = self._other(target)
        deals = forward and other != self._server_name and self._policy.server_allowed(other)
        recipients = self._recipients(target, listed, deals)
        report = Report(
            report_id=report_id,
            origin="local",
            from_server=self._server_name,
            created_ts=now,
            received_ts=now,
            target=target.body(),
            reason=reason,
            evidence=[c.result for c in checked],
            recipients=recipients,
            reporter=reporter,
            comment=comment,
            listed=listed,
            content=self.seal(report_id, checked),
        )
        name = self._answered.name(report, checked)
        async with self._turns.of(reporter):
            answer = self._answered.get(name, now)
            if answer is not None:
                first = await self.store.get(answer["report_id"])
                if first is not None and first.state == "open":
                    logger.info("report %s was sent again", first.report_id)
                    return 200, answer
            answer = await self._take(report, checked, keys_of(entries))
            self._answered.put(name, now, answer)
        return 200, answer

    async def _take(
        self, report: Report, checked: list[Checked], keys: list[MessageKey | None]
    ) -> dict[str, Any]:
        """Keeps a new report and has it handed over; what it is answered."""
        report = await self.with_looks(report)
        rows: list[tuple[Any, ...]] = []
        if report.recipients and self.handovers is not None:
            # The message keys go on, in memory only, to the server holding the room.
            rows = self.handovers.plan(report, keys)
        await self.store.insert(report, rows)
        await self.keep_files(report, checked)
        if rows and self.handovers is not None:
            self.handovers.kick()
        verified = sum(1 for c in checked if c.status == "verified")
        logger.info(
            "report %s taken: %d evidence entries, %d verified, %d recipients elsewhere",
            report.report_id,
            len(checked),
            verified,
            len(report.recipients),
        )
        evidence = []
        for c in checked:
            item = {"status": c.status}
            if "event_id" in c.result:
                item["event_id"] = c.result["event_id"]
            evidence.append(item)
        return {
            "v": 1,
            "report_id": report.report_id,
            "recipients": report.all_recipients(),
            "evidence": evidence,
        }

    def seal(self, report_id: str, checked: list[Checked]) -> str | None:
        """What the checks revealed, sealed with the evidence key; None without one."""
        items = [c.sealed for c in checked]
        if self.key is None or all(item is None for item in items):
            return None
        return self.key.seal(report_id, items)

    async def with_looks(self, report: Report) -> Report:
        """A new report with what those in it look like; it is taken without, if that
        cannot be read."""
        if self._looks is None:
            return report
        try:
            return replace(report, looks=await self._looks(report))
        except Exception:
            logger.exception("could not tell what those in report %s look like", report.report_id)
            return report

    async def keep_files(self, report: Report, checked: Iterable[Checked]) -> None:
        """Keeps the files that a report's content names, and then the pictures of those in
        it, once the report is stored: it is taken, whatever becomes of them."""
        if self._files is None:
            return
        contents: list[Mapping[str, Any]] = []
        if report.content is not None:
            contents += [c.sealed.content for c in checked if c.sealed]
        contents += [{"avatar_url": picture} for picture in report.pictures()]
        try:
            await self._files.keep(report, contents)
        except Exception:
            logger.exception("could not keep the files of report %s", report.report_id)

    async def preview(self, call: Call) -> tuple[int, dict[str, Any]]:
        """``previewReportRecipients``: the recipients ``submit`` would list for this
        target and forward. Nothing is kept, handed over or counted as a report."""
        reporter = call.user_id
        if reporter is None:  # the router checked the token: Access.USER
            raise SynapseError(401, "not logged in", Codes.MISSING_TOKEN)
        body = call.json(max_bytes=PREVIEW_BODY_MAX)
        check_version(body)
        target = parse_target(body.get("target"))
        forward = forward_of(body)
        await self._usage.check(reporter, "governance.report")
        await self._limiter.check("governance.report_preview", reporter, PREVIEW_LIMIT)
        listed = await self._check_target(target, reporter)
        _, other = self._other(target)
        deals = forward and other != self._server_name
        if deals:
            if self._allowed_now is not None:
                deals = await self._allowed_now(other)
            else:
                deals = self._policy.server_allowed(other)
        recipients = self._recipients(target, listed, deals)
        return 200, {"v": 1, "recipients": [{"kind": "this_server"}, *recipients]}

    async def own(self, call: Call) -> tuple[int, dict[str, Any]]:
        """``listOwnReports``: also for a suspended account, which cannot report."""
        reporter = call.user_id
        if reporter is None:  # the router checked the token: Access.USER
            raise SynapseError(401, "not logged in", Codes.MISSING_TOKEN)
        await self._limiter.check("governance.own_reports", reporter, OWN_LIMIT)
        rows = await self.store.page_of(reporter, after_of(call), PAGE_SIZE + 1)
        return 200, page_body(rows, Report.for_reporter)

    async def _check_target(self, target: Target, reporter: str) -> bool | None:
        """``Targets``' checks; whether a community is listed (None for a private chat
        and for a community this server has none of)."""
        if isinstance(target, CommunityTarget):
            return await self._targets.community(target, reporter)
        await self._targets.dm(target, reporter)
        return None

    @staticmethod
    def _other(target: Target) -> tuple[str, str]:
        """The kind and name of the server a report of ``target`` may go to besides this
        one: the community's server or the other account's."""
        if isinstance(target, CommunityTarget):
            return "community_server", target.server_name
        return "peer_server", server_of(target.user_id)

    def _recipients(self, target: Target, listed: bool | None, deals: bool) -> list[dict[str, Any]]:
        """Where the report goes besides this server (``recipients`` of the answer).
        ``deals``: forward is true, and this server deals with the other server."""
        recipients: list[dict[str, Any]] = []
        if deals:
            kind, other = self._other(target)
            recipients.append({"kind": kind, "server_name": other})
        if listed and self._directory_host is not None:
            recipients.append({"kind": "directory", "server_name": self._directory_host})
        return recipients

    async def find(self, report_id: str) -> Report:
        if REPORT_ID_RE.fullmatch(report_id) is None:
            raise UsirError(USIR_GOVERNANCE_REPORT_NOT_FOUND)
        report = await self.store.get(report_id)
        if report is None:
            raise UsirError(USIR_GOVERNANCE_REPORT_NOT_FOUND)
        return report

    def content_of(self, report: Report) -> list[dict[str, Any] | None] | None:
        """The revealed content, one item per result; None when there is none to show."""
        if report.content is None or self.key is None:
            return None
        try:
            items = self.key.open(report.report_id, report.content)
        except EvidenceSealError:
            logger.warning("the evidence of report %s cannot be opened", report.report_id)
            return None
        if len(items) != len(report.evidence):
            logger.warning("the evidence of report %s does not match", report.report_id)
            return None
        return items

    async def purge(self) -> int:
        """Deletes the content of reports resolved for the retention period, the files kept
        with it, who reported, the comment and what else leads to the reporter."""
        days = int(self._tunables.get(REPORT_RETENTION_DAYS))
        now = self._clock_ms()
        reports = await self.store.forget(now - days * DAY_MS, now)
        if reports:
            logger.info("deleted the content and the reporter of %d resolved reports", reports)
        if self._files is not None:
            await self._files.tidy()
        return reports


# ---- The admin API ---------------------------------------------------------------------


class ReportsApi:
    """``POST`` and ``GET /_usir/client/v1/reports``, ``POST /reports/recipients``, and the
    reports of /_usir/admin/v1."""

    def __init__(
        self,
        reports: Reports,
        log: ActionLog,
        clock_ms: Callable[[], int],
        handed_over: Callable[[str], Awaitable[list[dict[str, Any]]]] | None = None,
        deleted_messages: Callable[[Report], Awaitable[list[dict[str, Any]]]] | None = None,
        looks: Callable[[Report], Awaitable[dict[str, Any]]] | None = None,
    ) -> None:
        self._reports = reports
        self._log = log
        self._clock_ms = clock_ms
        self._handed_over = handed_over
        self._deleted_messages = deleted_messages
        self._looks = looks

    async def _body(self, report: Report) -> dict[str, Any]:
        """``Report`` with ``handed_over`` for this server's own reports, with the messages
        of it that an operator deleted, and with what those in it look like and looked like
        when it came in (``people.People.of``)."""
        body = report.body()
        if report.origin == "local" and self._handed_over is not None:
            body["handed_over"] = await self._handed_over(report.report_id)
        if self._deleted_messages is not None:
            deleted = await self._deleted_messages(report)
            if deleted:
                body["deleted_messages"] = deleted
        if self._looks is not None:
            body |= await self._looks(report)
        return body

    def register(self, router: Router) -> None:
        for method, path, handler in (
            ("POST", "/reports", self._reports.submit),
            ("GET", "/reports", self._reports.own),
            ("POST", "/reports/recipients", self._reports.preview),
        ):
            router.add(Group.CLIENT, method, path, handler, access=Access.USER, owner=OWNER)
        for method, path, handler in (
            ("GET", "/reports", self.list),
            ("GET", "/reports/{report_id}", self.get),
            ("POST", "/reports/{report_id}/decrypt", self.decrypt),
            ("PUT", "/reports/{report_id}/resolution", self.resolve),
            ("DELETE", "/reports/{report_id}/resolution", self.reopen),
        ):
            router.add(Group.ADMIN, method, path, handler, access=Access.ADMIN, owner=OWNER)

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        state, origin = call.query("state"), call.query("origin")
        if state is not None and state not in STATES:
            raise invalid("state")
        if origin is not None and origin not in ORIGINS:
            raise invalid("origin")
        reason = call.query("reason")
        if reason is not None and REASON_RE.fullmatch(reason) is None:
            raise invalid("reason")
        subject = call.query("about")
        about = mentions(subject) if subject is not None else ()
        rows = await self._reports.store.page(
            state, origin, reason, about, after_of(call), PAGE_SIZE + 1
        )
        return 200, page_body(rows, Report.summary)

    async def get(self, call: Call) -> tuple[int, dict[str, Any]]:
        report = await self._reports.find(call.params["report_id"])
        return 200, {"v": 1, "report": await self._body(report)}

    async def decrypt(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        report = await self._reports.find(call.params["report_id"])
        items = self._reports.content_of(report)
        evidence = []
        for index, result in enumerate(report.evidence):
            item = dict(result)
            revealed = items[index] if items is not None else None
            if revealed is not None:
                if "event_type" in revealed:
                    item["event_type"] = revealed["event_type"]
                item["content"] = revealed.get("content", {})
            evidence.append(item)
        if items is not None:
            entry = ("report.view_evidence", report.report_id, None)
            log = self._log.along(who, lambda _: [entry])
            await self._reports.store.viewed(report.report_id, self._clock_ms(), along=log)
        return 200, {"v": 1, "evidence": evidence}

    async def resolve(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        report = await self._reports.find(call.params["report_id"])
        body = call.json()
        check_version(body)
        outcome = body.get("outcome")
        if outcome not in OUTCOMES:
            raise invalid("outcome")
        note = note_in(body)
        now = self._clock_ms()
        log = self._log.along(who, lambda _: [("report.resolve", report.report_id, note)])
        await self._reports.store.resolve(report.report_id, outcome, note, now, along=log)
        resolved = replace(report, outcome=outcome, note=note, resolved_ts=now)
        return 200, {"v": 1, "report": await self._body(resolved)}

    async def reopen(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        report = await self._reports.find(call.params["report_id"])
        if report.resolved_ts is not None:
            entry = ("report.reopen", report.report_id, None)
            log = self._log.along(who, lambda _: [entry])
            await self._reports.store.resolve(report.report_id, None, None, None, along=log)
            report = replace(report, outcome=None, note=None, resolved_ts=None)
        return 200, {"v": 1, "report": await self._body(report)}
