# SPDX-License-Identifier: AGPL-3.0-only
"""Handing reports over to other servers and the directory, and taking the reports
other servers hand over (R10-04, AC7; contracts/http/public-governance.yaml).

Outbound (``Handovers``). A report of this server's user goes to the recipients of the
submit answer (``reports.Reports._recipients``): the community's server or the other
account's server, and the directory for a listed community. ``plan`` makes a pickup
token (32 random bytes) for each; the database keeps its SHA-256 in
``usir_governance_handovers``, written with the report. The token itself, and the
Megolm message keys for the server holding the room, stay in memory only.
The task ``governance_handover`` announces the report (``receiveReport``: the other
server's ``/_usir/public/v1/reports/inbound`` through Synapse's federation client, or
the directory's ``/v1/reports`` at its configured URL), again with backoff for 7 days, as
a server at home may be switched off for some of them; a recipient that refuses it (400,
403) is not asked again. One that took the announcement and has not come for the report
some minutes later is told again, too: it drops an announcement when its fetch fails, and
forgets it when it is restarted before that. Several recipients are told at once, each of
them of one report after the other, so that a slow one holds up only its own; when it
gives no answer, its others wait for half a minute.

The recipient fetches the details back with the token (``fetchReport``, the token in the
body). A token works once and for 1 hour, and a later announcement brings another one. That
is not the end of it: the answer can get lost on the way, and the recipient may have no
room for it, and nobody here hears of either. So it is told once more after each pickup,
until it answers that it has the report (``known``); it does not come for it again then.
The copy never names the reporter; it carries the content when the evidence key sealed it,
and the message keys only for the server holding the room, while this server has them: they
go after that server's first pickup or an hour after the report, and a restart loses them,
so the recipient then keeps this server's results.

Inbound (``Inbound``). ``receiveReport`` answers at once and queues the fetch; the task
``governance_inbound_reports`` fetches from the named server through Synapse's
federation client, which finds it with the Matrix discovery rules, so a forged
announcement gets no details and is dropped. So is a report that does not concern
this server: a community created here, or a private chat with an account here. The
evidence is checked again against this server's copy (``evidence.check_evidence``,
without a reporter: the reporting server checked that), the message keys serve only
that check, and the report is kept with origin ``inbound``, once, with the files its
content names as far as they are here (``kept``).

Anyone can send an announcement, in the name of any server, and point it at one that is
slow on purpose. So what it uses up counts against its caller (``callers``): places in the
queue, announcements, and how much is kept of the reports. Several reports are fetched at
once, those of callers with the fewest under way first, and then taken apart one at a time.

Logs carry report IDs, the kinds of recipient and counts: never server names, tokens,
accounts or content.
"""

from __future__ import annotations

import hashlib
import json
import logging
import re
import secrets
from collections import Counter, OrderedDict
from collections.abc import Awaitable, Callable, Collection, Container, Mapping, Sequence
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, Protocol, TypeGuard

from synapse.api.errors import HttpResponseException
from synapse.module_api.errors import SynapseError
from twisted.internet.defer import DeferredLock

from usir_synapse.common import constants
from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_PICKUP_TOKEN_INVALID,
    USIR_GOVERNANCE_SERVER_BLOCKED,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.ratelimit import Limit, RateLimitedError
from usir_synapse.common.service import HttpSender
from usir_synapse.common.signing import b64url
from usir_synapse.governance import federation as fed
from usir_synapse.governance.admin import check_version, invalid
from usir_synapse.governance.callers import Budget, Caller, Callers
from usir_synapse.governance.communities import valid_room_id
from usir_synapse.governance.evidence import (
    CONTENT_MAX,
    DIRECT_SENDERS,
    EVENT_ID_RE,
    MAX_BODY,
    MAX_TS,
    UNVERIFIED,
    Checked,
    CitedEvent,
    DirectSubmission,
    EventReader,
    EventsSubmission,
    Sealed,
    Submission,
    check_evidence,
    compact,
)
from usir_synapse.governance.lanes import Lanes
from usir_synapse.governance.megolm import MegolmError, MessageKey
from usir_synapse.governance.reports import (
    HAND_OVER_MS,
    REPORT_ID_RE,
    CommunityTarget,
    Report,
    Reports,
    Target,
    Targets,
    is_comment,
    new_report_id,
    parse_target,
)
from usir_synapse.governance.seen import SeenRooms
from usir_synapse.governance.servers import valid_server_name
from usir_synapse.governance.texts import REASON_RE, is_text
from usir_synapse.governance.turns import turn

if TYPE_CHECKING:
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.router import Call
    from usir_synapse.common.tasks import Tasks

logger = logging.getLogger(__name__)

ANNOUNCE_ROUTE = "/reports/inbound"
PICKUP_ROUTE = "/reports/{report_id}/pickup"
ANNOUNCE_PATH = constants.HTTP_PUBLIC_V1 + ANNOUNCE_ROUTE
DIRECTORY_PATH = "/v1/reports"
TOKEN_BYTES = 32
TOKEN_RE = re.compile(r"[A-Za-z0-9_-]{43}")
#: public-governance.yaml: a token works once and for 1 hour.
TTL_MS = 60 * 60 * 1000
FIRST_RETRY_MS = 30_000
MAX_RETRY_MS = 10 * 60 * 1000
#: How long a recipient that took the announcement has to pick the report up, until it is
#: told again.
PICKUP_WAIT_MS = 10 * 60 * 1000
#: Both go for the first hour of a report. After that its recipient is told once an hour.
EAGER_MS = 60 * 60 * 1000
SLOW_MS = 60 * 60 * 1000
#: How long after its first, second … pickup a recipient is told once more, in case the
#: report did not arrive, or could not be kept: its disk may be full for a day. One that
#: came so often and still does not have it will not get it.
CHECKS_MS = (PICKUP_WAIT_MS, 60 * 60 * 1000, 6 * 60 * 60 * 1000, 24 * 60 * 60 * 1000)
TASK = "governance_handover"
TASK_INTERVAL_MS = 30_000
#: Recipients told at once.
ANNOUNCES = 8
INBOUND_TASK = "governance_inbound_reports"
#: Reports fetched at once.
INBOUND_FETCHES = 8
#: Announcements whose report waits for its fetch or is being fetched, in all and of one
#: caller; more are answered 429.
INBOUND_WAITING_MAX = 1000
INBOUND_WAITING_PER_CALLER = 10
INBOUND_RETRY_MS = 60_000
ANNOUNCE_TIMEOUT_MS = 10_000
FETCH_TIMEOUT_MS = 20_000
#: The most we read of a report handed over to us; the directory caps its copy the same.
FETCH_MAX_BYTES = 6 * 1024 * 1024
#: The most we read of the answer to an announcement, ``Announced`` of the contract.
ANNOUNCE_MAX_BYTES = fed.SMALL_ANSWER_BYTES
#: Reports whose tokens and message keys are in memory; past this the oldest go.
MAX_PENDING = 10_000
#: Recipients that hold the reported room: they get the message keys.
HOLDERS = frozenset({"community_server", "peer_server"})
REQUEST_MAX = 4096
MAX_RESULTS = 20
STATUSES = frozenset({"verified", "failed", "not_found", "unverified"})
FAILURE_RE = re.compile(r"[a-z][a-z0-9_]{0,31}")
#: The fields of an ``EvidenceResult`` kept as the reporting server gave them.
RESULT_KEYS = (
    "type",
    "status",
    "verified_by",
    "room_id",
    "event_id",
    "sender",
    "origin_server_ts",
    "failure",
    "from",
    "ts",
)
INBOUND_LIMIT = Limit(per_second=1.0, burst=30)
#: Announcements of a new report from one caller, and in the name of one server from all
#: of them together.
INBOUND_CALLER_LIMIT = Limit(per_second=100 / 3600, burst=100)
INBOUND_SERVER_LIMIT = Limit(per_second=2000 / 3600, burst=2000)
#: Of the reports kept from one caller.
INBOUND_BYTES = Budget(64 * 1024 * 1024, 24 * 60 * 60 * 1000)
#: Pickups from one address. More than a recipient ever asks for in the name of one server
#: (INBOUND_SERVER_LIMIT, and the directory's ``per_server_per_hour``): whoever announces
#: reports in this server's name makes the recipient ask here, with tokens that are wrong,
#: and must not use up what it needs for the real ones.
PICKUP_LIMIT = Limit(per_second=1.0, burst=3000)


def new_token() -> str:
    return b64url(secrets.token_bytes(TOKEN_BYTES))


def token_hash(token: str) -> str:
    return hashlib.sha256(token.encode("ascii")).hexdigest()


def pickup_path(report_id: str) -> str:
    return constants.HTTP_PUBLIC_V1 + f"/reports/{report_id}/pickup"


def token_invalid() -> UsirError:
    return UsirError(USIR_GOVERNANCE_PICKUP_TOKEN_INVALID)


def _ts(value: object) -> TypeGuard[int]:
    return isinstance(value, int) and not isinstance(value, bool) and 0 <= value <= MAX_TS


def _account(value: object) -> bool:
    """Who sent an event: any Matrix account, as servers without the module have others
    than ``UserId`` of the contract allows."""
    if not is_text(value, 255):
        return False
    localpart, _, server = value.partition(":")
    return localpart.startswith("@") and localpart != "@" and valid_server_name(server)


# ---- Talking to the others ----------------------------------------------------------------


class PeerError(Exception):
    """The other side did not take a request: ``code`` is the HTTP status of its answer,
    None when there was no answer."""

    def __init__(self, code: int | None) -> None:
        super().__init__(code)
        self.code = code

    @property
    def final(self) -> bool:
        """It refuses the report, and asking again will not change that. A 404 is none of
        these: a server that is being set up, or moved, answers so for a while."""
        return self.code in (400, 403)

    def __str__(self) -> str:
        return "no answer" if self.code is None else f"answer {self.code}"


class Federation(Protocol):
    async def post(
        self, destination: str, path: str, body: dict[str, Any], timeout_ms: int, max_bytes: int
    ) -> bytes: ...


class SynapseFederation:
    """Other homeservers the way Synapse reaches them: its discovery (.well-known, SRV),
    its certificate checks and its ``ip_range_blacklist``. The federation client is not
    part of the module API (see ``federation_version_fetcher``). Synapse logs the URL
    of each request it sends, so nothing secret goes into one."""

    def __init__(self, api: Any) -> None:
        self._api = api

    async def post(
        self, destination: str, path: str, body: dict[str, Any], timeout_ms: int, max_bytes: int
    ) -> bytes:
        """The body of the other server's answer, which says that it is JSON."""
        try:
            return await fed.post(
                self._api, destination, path, body, timeout_ms=timeout_ms, max_bytes=max_bytes
            )
        except HttpResponseException as e:
            raise PeerError(e.code) from None
        except Exception:
            # RequestSendFailed (an answer over max_bytes among them) and the like: no answer.
            raise PeerError(None) from None


class DirectoryAnnouncer:
    """``POST <directory>/v1/reports`` (directory.yaml, ``report``)."""

    def __init__(self, sender: HttpSender, url: str) -> None:
        self._sender = sender
        self._url = url.rstrip("/") + DIRECTORY_PATH

    async def announce(self, body: dict[str, Any]) -> bytes:
        try:
            answer = await self._sender.send(
                "POST",
                self._url,
                {"Content-Type": "application/json"},
                json.dumps(body).encode("utf-8"),
            )
        except Exception:
            raise PeerError(None) from None
        if answer.code not in (200, 202):
            raise PeerError(answer.code)
        return answer.body


def known(answer: bytes) -> bool:
    """Whether the recipient says that it has the report already, in its answer to the
    announcement. Without a word about it, as from an older version, it is not known."""
    try:
        body = fed.parse(answer)
    except ValueError:
        return False
    return isinstance(body, dict) and body.get("known") is True


# ---- The hand-overs in the database -------------------------------------------------------


@dataclass(frozen=True)
class Handover:
    """One row of ``usir_governance_handovers``."""

    report_id: str
    ordinal: int
    kind: str
    server_name: str
    created_ts: int
    expires_ts: int
    announced_ts: int | None
    attempts: int
    next_try_ts: int | None
    picked_up_ts: int | None
    pickups: int
    refused_ts: int | None

    def state(self, now_ms: int) -> str:
        """``handed_over[].state`` of admin-governance.yaml."""
        if self.picked_up_ts is not None:
            return "picked_up"
        if self.refused_ts is not None:
            return "refused"
        return "expired" if self.created_ts + HAND_OVER_MS <= now_ms else "pending"


_SELECT = (
    "SELECT report_id, ordinal, kind, server_name, created_ts, expires_ts, announced_ts,"
    " attempts, next_try_ts, picked_up_ts, pickups, refused_ts FROM usir_governance_handovers"
)


def _handover(values: tuple[Any, ...]) -> Handover:
    (
        report_id,
        ordinal,
        kind,
        server_name,
        created,
        expires,
        announced,
        attempts,
        next_try,
        picked,
        pickups,
        refused,
    ) = values
    return Handover(
        report_id=str(report_id),
        ordinal=int(ordinal),
        kind=str(kind),
        server_name=str(server_name),
        created_ts=int(created),
        expires_ts=int(expires),
        announced_ts=None if announced is None else int(announced),
        attempts=int(attempts),
        next_try_ts=None if next_try is None else int(next_try),
        picked_up_ts=None if picked is None else int(picked),
        pickups=int(pickups),
        refused_ts=None if refused is None else int(refused),
    )


class HandoverStore:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def of_report(self, report_id: str) -> list[Handover]:
        return await self._db.run_db_interaction(
            "usir_governance_handovers_of_report", _of_report_txn, report_id
        )

    async def next_due(self, now_ms: int, without: Collection[str]) -> Handover | None:
        """The announcement to make now, the one that is due the longest, and not to one
        of the servers ``without``."""
        return await self._db.run_db_interaction(
            "usir_governance_handovers_due", _next_due_txn, now_ms, tuple(without)
        )

    async def announced(self, report_id: str, kind: str, now_ms: int, again_ts: int) -> None:
        """The recipient took the announcement made at ``now_ms`` and will come for the
        report. It is told again at ``again_ts``; if it came before it answered, when
        ``pick_up`` said."""
        await self._update(
            "UPDATE usir_governance_handovers SET announced_ts = ?, next_try_ts ="
            " CASE WHEN picked_up_ts >= ? THEN next_try_ts ELSE ? END"
            " WHERE report_id = ? AND kind = ?",
            (now_ms, now_ms, again_ts, report_id, kind),
        )

    async def arrived(self, report_id: str, kind: str, now_ms: int) -> None:
        """The recipient says that it has the report: that is the end. When it came for it
        is not known here if the database was restored from a backup since."""
        await self._update(
            "UPDATE usir_governance_handovers SET announced_ts = ?, next_try_ts = NULL,"
            " token_hash = NULL, picked_up_ts = COALESCE(picked_up_ts, ?)"
            " WHERE report_id = ? AND kind = ?",
            (now_ms, now_ms, report_id, kind),
        )

    async def failed(
        self, report_id: str, kind: str, now_ms: int, attempts: int, next_try_ts: int | None
    ) -> None:
        """The announcement made at ``now_ms`` did not get through; ``next_try_ts`` None:
        it is refused. Where only its answer got lost and the recipient picked the report
        up, what ``pick_up`` said stays."""
        await self._update(
            "UPDATE usir_governance_handovers SET attempts = ?, next_try_ts = ?, refused_ts = ?"
            " WHERE report_id = ? AND kind = ? AND (picked_up_ts IS NULL OR picked_up_ts < ?)",
            (
                attempts,
                next_try_ts,
                now_ms if next_try_ts is None else None,
                report_id,
                kind,
                now_ms,
            ),
        )

    async def postpone(self, server_name: str, until_ts: int) -> None:
        """Nothing is announced to this recipient before ``until_ts``."""
        await self._update(
            "UPDATE usir_governance_handovers SET next_try_ts = ?"
            " WHERE server_name = ? AND next_try_ts < ?",
            (until_ts, server_name, until_ts),
        )

    async def retoken(self, report_id: str, kind: str, hashed: str, expires_ts: int) -> None:
        await self._update(
            "UPDATE usir_governance_handovers SET token_hash = ?, expires_ts = ?"
            " WHERE report_id = ? AND kind = ?",
            (hashed, expires_ts, report_id, kind),
        )

    async def pick_up(self, report_id: str, hashed: str, now_ms: int) -> str | None:
        """The kind of recipient whose valid token this is, now used; None otherwise."""
        return await self._db.run_db_interaction(
            "usir_governance_handover_pick_up", _pick_up_txn, report_id, hashed, now_ms
        )

    async def expire(self, now_ms: int) -> list[tuple[str, str]]:
        """Forgets the tokens whose hour is over, and whatever was to come of the reports
        that are older than ``HAND_OVER_MS``: (report ID, kind) of those nobody came for."""
        return await self._db.run_db_interaction(
            "usir_governance_handovers_expire", _expire_txn, now_ms
        )

    async def _update(self, sql: str, args: tuple[Any, ...]) -> None:
        await self._db.run_db_interaction(
            "usir_governance_handover_update", _execute_txn, sql, args
        )


def _of_report_txn(txn: Any, report_id: str) -> list[Handover]:
    txn.execute(_SELECT + " WHERE report_id = ? ORDER BY ordinal", (report_id,))
    return [_handover(values) for values in txn.fetchall()]


def _next_due_txn(txn: Any, now_ms: int, without: tuple[str, ...]) -> Handover | None:
    others = f" AND server_name NOT IN ({', '.join('?' * len(without))})" if without else ""
    txn.execute(
        _SELECT
        + " WHERE next_try_ts IS NOT NULL AND next_try_ts <= ?"
        + others
        # The one that waits the longest.
        + " ORDER BY next_try_ts LIMIT 1",
        (now_ms, *without),
    )
    values = txn.fetchone()
    return None if values is None else _handover(values)


def _pick_up_txn(txn: Any, report_id: str, hashed: str, now_ms: int) -> str | None:
    txn.execute(
        "SELECT kind, pickups FROM usir_governance_handovers"
        " WHERE report_id = ? AND token_hash = ? AND expires_ts > ?",
        (report_id, hashed, now_ms),
    )
    found = txn.fetchone()
    if found is None:
        return None
    kind, pickups = str(found[0]), int(found[1])
    again = now_ms + CHECKS_MS[pickups] if pickups < len(CHECKS_MS) else None
    # Two pickups with the same token: the second finds it used.
    txn.execute(
        "UPDATE usir_governance_handovers SET picked_up_ts = ?, pickups = ?, token_hash = NULL,"
        " attempts = 0, next_try_ts = ? WHERE report_id = ? AND kind = ? AND token_hash = ?",
        (now_ms, pickups + 1, again, report_id, kind, hashed),
    )
    return kind if txn.rowcount == 1 else None


def _expire_txn(txn: Any, now_ms: int) -> list[tuple[str, str]]:
    over_ts = now_ms - HAND_OVER_MS
    txn.execute(
        "SELECT report_id, kind FROM usir_governance_handovers"
        " WHERE next_try_ts IS NOT NULL AND created_ts <= ? AND picked_up_ts IS NULL",
        (over_ts,),
    )
    rows = [(str(r), str(k)) for r, k in txn.fetchall()]
    txn.execute(
        "UPDATE usir_governance_handovers SET next_try_ts = NULL"
        " WHERE next_try_ts IS NOT NULL AND created_ts <= ?",
        (over_ts,),
    )
    txn.execute(
        "UPDATE usir_governance_handovers SET token_hash = NULL"
        " WHERE token_hash IS NOT NULL AND (expires_ts <= ? OR created_ts <= ?)",
        (now_ms, over_ts),
    )
    return rows


def _execute_txn(txn: Any, sql: str, args: tuple[Any, ...]) -> None:
    txn.execute(sql, args)


# ---- Outbound ---------------------------------------------------------------------------


class Limiter(Protocol):
    async def check(self, name: str, address: str, limit: Limit, cost: int = 1) -> None: ...


@dataclass
class _Pending:
    """What the database never holds of a report's hand-overs."""

    #: The end of the last of the tokens.
    expires_ms: int = 0
    #: Pickup tokens by kind of recipient, until it picked the report up.
    tokens: dict[str, str] = field(default_factory=dict)
    #: The message key behind each result, for the copy of the server holding the room,
    #: and when they go, whether it came or not.
    keys: list[MessageKey | None] = field(default_factory=list)
    keys_until_ms: int = 0


class Handovers:
    """This server's reports to their recipients: ``plan``, the announcing task and
    ``fetchReport``."""

    def __init__(
        self,
        server_name: str,
        store: HandoverStore,
        reports: Reports,
        federation: Federation,
        directory: DirectoryAnnouncer | None,
        *,
        allowed: Callable[[str], bool],
        limiter: Limiter,
        tasks: Tasks,
        clock_ms: Callable[[], int],
    ) -> None:
        self._server_name = server_name
        self.store = store
        self._reports = reports
        self.federation = federation
        self.directory = directory
        self._allowed = allowed
        self._limiter = limiter
        self._clock_ms = clock_ms
        self._pending: OrderedDict[str, _Pending] = OrderedDict()
        self._lanes = Lanes(tasks, TASK, ANNOUNCES, self._announce_due)
        self._choosing = DeferredLock()
        #: The recipients being told now.
        self._busy: set[str] = set()

    # -- a new report --------------------------------------------------------------------

    def plan(self, report: Report, keys: Sequence[MessageKey | None]) -> list[tuple[Any, ...]]:
        """The rows of ``usir_governance_handovers`` for the report's recipients, due at
        once; the tokens and message keys go into memory."""
        now = report.created_ts
        pending = _Pending(expires_ms=now + TTL_MS)
        rows: list[tuple[Any, ...]] = []
        for ordinal, recipient in enumerate(report.recipients):
            token = new_token()
            pending.tokens[recipient["kind"]] = token
            rows.append(
                (
                    report.report_id,
                    ordinal,
                    recipient["kind"],
                    recipient["server_name"],
                    token_hash(token),
                    now,
                    now + TTL_MS,
                    now,
                )
            )
        holder = any(r["kind"] in HOLDERS for r in report.recipients)
        if holder and any(key is not None for key in keys):
            pending.keys = list(keys)
            pending.keys_until_ms = now + TTL_MS
        self._remember(report.report_id, pending)
        return rows

    def kick(self) -> None:
        self._lanes.kick()

    def _remember(self, report_id: str, pending: _Pending) -> _Pending:
        self._pending[report_id] = pending
        self._pending.move_to_end(report_id)
        while len(self._pending) > MAX_PENDING:
            self._pending.popitem(last=False)
        return pending

    def holds_keys(self, report_id: str) -> bool:
        return any(key is not None for key in self._keys(report_id))

    def _keys(self, report_id: str) -> Sequence[MessageKey | None]:
        pending = self._pending.get(report_id)
        if pending is None or pending.keys_until_ms <= self._clock_ms():
            return ()
        return pending.keys

    # -- announcing ----------------------------------------------------------------------

    async def run(self) -> None:
        """The periodic task: what ends by itself, and the announcements due again."""
        now = self._clock_ms()
        for report_id, pending in list(self._pending.items()):
            if pending.keys_until_ms <= now:
                pending.keys = []
            if pending.expires_ms <= now:
                del self._pending[report_id]
        for report_id, kind in await self.store.expire(now):
            logger.info("report %s: the %s did not come for it", report_id, kind)
        self.kick()

    async def _announce_due(self) -> None:
        while (handover := await self._next_due()) is not None:
            self.kick()  # there may be more, for others
            try:
                await self._announce(handover)
            finally:
                self._busy.discard(handover.server_name)

    async def _next_due(self) -> Handover | None:
        """An announcement to make now, its recipient marked as busy."""
        async with turn(self._choosing):
            handover = await self.store.next_due(self._clock_ms(), self._busy)
            if handover is not None:
                self._busy.add(handover.server_name)
            return handover

    async def _announce(self, h: Handover) -> None:
        now = self._clock_ms()
        send = self._sender(h)
        if send is None:
            await self.store.failed(h.report_id, h.kind, now, h.attempts, None)
            logger.info(
                "report %s: not handed over to the %s, which is out of reach", h.report_id, h.kind
            )
            return
        body = {
            "v": 1,
            "report_id": h.report_id,
            "from_server": self._server_name,
            "pickup_token": await self._token(h, now),
        }
        eager = now < h.created_ts + EAGER_MS
        try:
            answer = await send(body)
        except PeerError as e:
            attempts = h.attempts + 1
            pause = min(FIRST_RETRY_MS << min(attempts - 1, 20), MAX_RETRY_MS) if eager else SLOW_MS
            await self.store.failed(
                h.report_id, h.kind, now, attempts, None if e.final else now + pause
            )
            if not e.final:
                # It may be switched off, or have too much to do: no time for its others
                # now. One of them goes first the next time.
                await self.store.postpone(h.server_name, now + FIRST_RETRY_MS - 1)
            logger.info(
                "report %s: the %s did not take the announcement (%s)%s",
                h.report_id,
                h.kind,
                e,
                ", not asking again" if e.final else "",
            )
            return
        if known(answer):
            await self.store.arrived(h.report_id, h.kind, now)
            logger.info("report %s: the %s has it", h.report_id, h.kind)
            return
        again = now + (PICKUP_WAIT_MS if eager else SLOW_MS)
        await self.store.announced(h.report_id, h.kind, now, again)
        logger.info("report %s announced to the %s", h.report_id, h.kind)

    async def _token(self, h: Handover, now: int) -> str:
        """The token to announce: that of the last time, as the recipient may come with it
        just now, while it is good for as long as a recipient may take. Otherwise, and after
        a pickup or a restart, a new one: the recipient goes by the last announcement."""
        pending = self._pending.get(h.report_id) or self._remember(h.report_id, _Pending())
        token = pending.tokens.get(h.kind)
        if token is None or h.expires_ts < now + PICKUP_WAIT_MS:
            token = new_token()
            await self.store.retoken(h.report_id, h.kind, token_hash(token), now + TTL_MS)
            pending.tokens[h.kind] = token
            pending.expires_ms = now + TTL_MS
        return token

    def _sender(self, h: Handover) -> Callable[[dict[str, Any]], Awaitable[bytes]] | None:
        """How to announce to the recipient; None when it is out of reach now: this
        server left the directory, or blocked the server or stopped dealing with it."""
        if h.kind == "directory":
            return None if self.directory is None else self.directory.announce
        if not self._allowed(h.server_name):
            return None
        federation, server = self.federation, h.server_name

        async def send(body: dict[str, Any]) -> bytes:
            return await federation.post(
                server, ANNOUNCE_PATH, body, ANNOUNCE_TIMEOUT_MS, ANNOUNCE_MAX_BYTES
            )

        return send

    # -- fetchReport ---------------------------------------------------------------------

    async def pickup(self, call: Call) -> tuple[int, dict[str, Any]]:
        await self._limiter.check("governance.report_pickup", call.client_address, PICKUP_LIMIT)
        body = call.json(max_bytes=REQUEST_MAX)
        check_version(body)
        token = body.get("pickup_token")
        if not isinstance(token, str) or TOKEN_RE.fullmatch(token) is None:
            raise invalid("pickup_token")
        report_id = call.params["report_id"]
        if REPORT_ID_RE.fullmatch(report_id) is None:
            raise token_invalid()
        kind = await self.store.pick_up(report_id, token_hash(token), self._clock_ms())
        report = None if kind is None else await self._reports.store.get(report_id)
        if kind is None or report is None:
            raise token_invalid()
        copy = self.copy(report, kind)
        pending = self._pending.get(report_id)
        if pending is not None:
            pending.tokens.pop(kind, None)
            if kind in HOLDERS:
                pending.keys = []  # the server holding the room has them now
        logger.info("report %s picked up by the %s", report_id, kind)
        return 200, {"v": 1, "report": copy}

    def copy(self, report: Report, kind: str) -> dict[str, Any]:
        """``HandedOverReport`` for a kind of recipient: never the reporter."""
        contents = self._reports.content_of(report)
        keys = self._keys(report.report_id) if kind in HOLDERS else ()
        evidence = []
        for index, result in enumerate(report.evidence):
            item = dict(result)
            revealed = contents[index] if contents is not None else None
            if revealed is not None:
                item.update(revealed)
            key = keys[index] if index < len(keys) else None
            if key is not None and item.get("type") == "megolm":
                item["message_key"] = key.to_b64url()
            evidence.append(item)
        copy: dict[str, Any] = {
            "report_id": report.report_id,
            "from_server": report.from_server,
            "created_ts": report.created_ts,
            "target": report.target,
            "reason": report.reason,
            "evidence": evidence,
        }
        if report.comment is not None:
            copy["comment"] = report.comment
        if report.listed is not None:
            copy["listed"] = report.listed
        return copy

    # -- the admin API -------------------------------------------------------------------

    async def handed_over(self, report_id: str) -> list[dict[str, Any]]:
        """``handed_over`` of the report's details."""
        now = self._clock_ms()
        return [
            {"kind": h.kind, "server_name": h.server_name, "state": h.state(now)}
            for h in await self.store.of_report(report_id)
        ]


# ---- Inbound ----------------------------------------------------------------------------


class CopyInvalid(Exception):
    """What another server handed over is no ``HandedOverReport``; the message is a
    fixed description, never a value of it."""


@dataclass(frozen=True)
class HandedOver:
    """A ``HandedOverReport`` as read: results without their message keys, which are
    in ``keys``, one per result."""

    created_ts: int
    target: Target
    reason: str
    comment: str | None
    listed: bool | None
    evidence: list[dict[str, Any]]
    keys: list[MessageKey | None]

    def cited(self) -> list[Submission]:
        """The evidence as a reporter submits it, one entry per result."""
        return [
            DirectSubmission(())
            if item["type"] == "direct"
            else EventsSubmission(
                item["type"], item["room_id"], (CitedEvent(item["event_id"], key),)
            )
            for item, key in zip(self.evidence, self.keys, strict=True)
        ]


def parse_copy(answer: Any, *, report_id: str, from_server: str) -> HandedOver:
    """fetchReport's answer, checked field by field."""
    report = answer.get("report") if isinstance(answer, dict) and answer.get("v") == 1 else None
    if not isinstance(report, dict):
        raise CopyInvalid("not a report")
    if report.get("report_id") != report_id or report.get("from_server") != from_server:
        raise CopyInvalid("another report")
    created_ts = report.get("created_ts")
    if not _ts(created_ts):
        raise CopyInvalid("created_ts")
    try:
        target = parse_target(report.get("target"))
    except SynapseError:
        raise CopyInvalid("target") from None
    reason = report.get("reason")
    if not isinstance(reason, str) or REASON_RE.fullmatch(reason) is None:
        raise CopyInvalid("reason")
    comment = report.get("comment")
    if comment is not None and not is_comment(comment):
        raise CopyInvalid("comment")
    listed = report.get("listed")
    if listed is not None and not isinstance(listed, bool):
        raise CopyInvalid("listed")
    raw = report.get("evidence")
    if not isinstance(raw, list) or len(raw) > MAX_RESULTS:
        raise CopyInvalid("evidence")
    evidence: list[dict[str, Any]] = []
    keys: list[MessageKey | None] = []
    for item in raw:
        result, key = _parse_result(item)
        evidence.append(result)
        keys.append(key)
    return HandedOver(created_ts, target, reason, comment, listed, evidence, keys)


def _parse_result(item: Any) -> tuple[dict[str, Any], MessageKey | None]:
    if not isinstance(item, dict):
        raise CopyInvalid("evidence")
    kind, status = item.get("type"), item.get("status")
    if kind not in ("megolm", "room", "direct") or status not in STATUSES:
        raise CopyInvalid("evidence")
    result: dict[str, Any] = {"type": kind, "status": status}
    content = item.get("content")
    if kind == "direct":
        sender, ts = item.get("from"), item.get("ts")
        if status != UNVERIFIED or sender not in DIRECT_SENDERS or not _ts(ts):
            raise CopyInvalid("evidence")
        result.update({"from": sender, "ts": ts})
        if content is not None:
            body = content.get("body") if isinstance(content, dict) else None
            if not is_text(body, MAX_BODY):
                raise CopyInvalid("evidence")
            result["content"] = {"body": body}
        return result, None
    room_id, event_id = item.get("room_id"), item.get("event_id")
    if status == UNVERIFIED or not isinstance(room_id, str) or not valid_room_id(room_id):
        raise CopyInvalid("evidence")
    if not isinstance(event_id, str) or len(event_id) > 255 or not EVENT_ID_RE.fullmatch(event_id):
        raise CopyInvalid("evidence")
    result.update({"room_id": room_id, "event_id": event_id})
    sender, ts, failure = item.get("sender"), item.get("origin_server_ts"), item.get("failure")
    if sender is not None:
        if not _account(sender):
            raise CopyInvalid("evidence")
        result["sender"] = sender
    if ts is not None:
        if not _ts(ts):
            raise CopyInvalid("evidence")
        result["origin_server_ts"] = ts
    if failure is not None:
        if not isinstance(failure, str) or FAILURE_RE.fullmatch(failure) is None:
            raise CopyInvalid("evidence")
        result["failure"] = failure
    event_type = item.get("event_type")
    if event_type is not None:
        if not event_type or not is_text(event_type, 255):
            raise CopyInvalid("evidence")
        result["event_type"] = event_type
    if content is not None:
        if not isinstance(content, dict):
            raise CopyInvalid("evidence")
        try:
            size = len(compact(content))
        except (ValueError, RecursionError):
            raise CopyInvalid("evidence") from None
        if size <= CONTENT_MAX:  # a longer one is left out, not the report
            result["content"] = content
    key = None
    if "message_key" in item:
        if kind != "megolm":
            raise CopyInvalid("evidence")
        try:
            key = MessageKey.from_b64url(item["message_key"])
        except MegolmError:
            raise CopyInvalid("message_key") from None
    return result, key


def kept(item: Mapping[str, Any], from_server: str) -> Checked:
    """A result this server cannot check itself, as the reporting server gave it."""
    result = {key: item[key] for key in RESULT_KEYS if key in item}
    if result["type"] != "direct":
        result["verified_by"] = from_server
    content = item.get("content")
    sealed = None
    if isinstance(content, dict) and result["status"] in ("verified", UNVERIFIED):
        event_type = item.get("event_type")
        sealed = Sealed(event_type if isinstance(event_type, str) else None, content)
    return Checked(result, sealed)


class ServerPolicy(Protocol):
    def refuses(self, server_name: str) -> bool: ...


@dataclass
class _Waiting:
    """An announcement whose report waits for its fetch."""

    #: The latest one announced for it.
    token: str
    caller: Caller


class Inbound:
    """``receiveReport`` and the fetches it queues."""

    def __init__(
        self,
        server_name: str,
        reports: Reports,
        federation: Federation,
        servers: ServerPolicy,
        targets: Targets,
        seen: SeenRooms,
        events: EventReader,
        *,
        is_mine: Callable[[str], bool],
        limiter: Limiter,
        callers: Callers,
        tasks: Tasks,
        clock_ms: Callable[[], int],
    ) -> None:
        self._server_name = server_name
        self._reports = reports
        self.federation = federation
        self._servers = servers
        self._targets = targets
        self._seen = seen
        self._events = events
        self._is_mine = is_mine
        self._limiter = limiter
        self._callers = callers
        self._clock_ms = clock_ms
        #: By (from_server, report ID), oldest first.
        self._waiting: dict[tuple[str, str], _Waiting] = {}
        #: The caller of each report being fetched now.
        self._fetching: list[Caller] = []
        self._keeping = DeferredLock()
        self._lanes = Lanes(tasks, INBOUND_TASK, INBOUND_FETCHES, self._fetch_waiting)

    async def receive(self, call: Call) -> tuple[int, dict[str, Any]]:
        await self._limiter.check("governance.report_inbound", call.client_address, INBOUND_LIMIT)
        body = call.json(max_bytes=REQUEST_MAX)
        check_version(body)
        report_id = body.get("report_id")
        if not isinstance(report_id, str) or REPORT_ID_RE.fullmatch(report_id) is None:
            raise invalid("report_id")
        from_server = body.get("from_server")
        if not valid_server_name(from_server) or from_server == self._server_name:
            raise invalid("from_server")
        token = body.get("pickup_token")
        if not isinstance(token, str) or TOKEN_RE.fullmatch(token) is None:
            raise invalid("pickup_token")
        if self._servers.refuses(from_server):
            raise UsirError(USIR_GOVERNANCE_SERVER_BLOCKED)
        key = (from_server, report_id)
        if key in self._waiting:
            # A newer announcement of a waiting one brings the token that works now.
            self._waiting[key].token = token
        elif await self._reports.store.has_source(from_server, report_id):
            return 200, {"v": 1, "known": True}
        else:
            caller = self._callers.of(call.client_address)
            await self._check_share(caller, from_server)
            self._waiting[key] = _Waiting(token, caller)
            self._lanes.kick()
        return 200, {"v": 1, "known": False}

    async def _check_share(self, caller: Caller, from_server: str) -> None:
        """429 when there is no place left for one more, or the caller had its share. Only
        what gets a place counts: a server that has to ask again loses nothing by it."""
        held = [*self._fetching, *(waiting.caller for waiting in self._waiting.values())]
        if len(held) >= INBOUND_WAITING_MAX or any(
            sum(key in (other.host, other.site) for other in held)
            >= INBOUND_WAITING_PER_CALLER * shares
            for key, shares in caller.shares
        ):
            raise RateLimitedError(INBOUND_RETRY_MS, "Too many reports waiting to be fetched")
        await self._callers.check_left("governance.report_inbound_bytes", caller, INBOUND_BYTES)
        await self._callers.take("governance.report_inbound", caller, INBOUND_CALLER_LIMIT)
        await self._limiter.check(
            "governance.report_inbound_server", from_server, INBOUND_SERVER_LIMIT
        )

    async def _fetch_waiting(self) -> None:
        while (found := self._next()) is not None:
            (from_server, report_id), waiting = found
            self._fetching.append(waiting.caller)
            try:
                await self.take(from_server, report_id, waiting.token, waiting.caller)
            except Exception:
                logger.exception("taking a handed-over report failed")
            finally:
                self._fetching.remove(waiting.caller)

    def _next(self) -> tuple[tuple[str, str], _Waiting] | None:
        """The oldest one of those whose callers have the fewest fetches under way: slow
        answers of one caller's servers keep the others waiting for one of them at most."""
        if not self._waiting:
            return None
        under_way = Counter(caller.site or caller.host for caller in self._fetching)

        def busy(key: tuple[str, str]) -> int:
            caller = self._waiting[key].caller
            return under_way[caller.site or caller.host]

        key = min(self._waiting, key=busy)
        return key, self._waiting.pop(key)

    async def take(
        self, from_server: str, report_id: str, token: str, caller: Caller
    ) -> Report | None:
        """Fetches, checks and keeps one announced report; None when it is dropped."""
        # Not asked whether it runs the module: handing the report over shows that.
        if self._servers.refuses(from_server):
            logger.info("a report announcement was dropped: its server is out of reach")
            return None
        try:
            answer = await self.federation.post(
                from_server,
                pickup_path(report_id),
                {"v": 1, "pickup_token": token},
                FETCH_TIMEOUT_MS,
                FETCH_MAX_BYTES,
            )
        except PeerError as e:
            logger.info(
                "a report announcement was dropped: its server did not hand it over (%s)", e
            )
            return None
        # One at a time: a report made for it takes many times its size once it is parsed.
        async with turn(self._keeping):
            report = await self._keep(answer, from_server, report_id)
        if report is not None:
            await self._callers.spend(
                "governance.report_inbound_bytes", caller, len(answer), INBOUND_BYTES
            )
        return report

    async def _keep(self, answer: bytes, from_server: str, report_id: str) -> Report | None:
        """Checks and keeps a report as its server handed it over."""
        try:
            copy = parse_copy(fed.parse(answer), report_id=report_id, from_server=from_server)
        except CopyInvalid as e:
            logger.info("a handed-over report was dropped: its details are not valid (%s)", e)
            return None
        except ValueError:
            logger.info("a handed-over report was dropped: its details are not valid (not JSON)")
            return None
        if not await self._concerns_this_server(copy.target):
            logger.info("a handed-over report was dropped: it does not concern this server")
            return None
        cited = copy.cited()
        try:
            gone = await self._targets.check_rooms(cited, copy.target, None)
        except UsirError:
            logger.info(
                "a handed-over report was dropped: its evidence is not from what it reports"
            )
            return None
        checked = await self._check(copy, cited, gone, from_server)
        new_id = new_report_id()
        report = await self._reports.with_looks(
            Report(
                report_id=new_id,
                origin="inbound",
                from_server=from_server,
                created_ts=copy.created_ts,
                received_ts=self._clock_ms(),
                target=copy.target.body(),
                reason=copy.reason,
                evidence=[c.result for c in checked],
                recipients=[],
                source_report_id=report_id,
                comment=copy.comment,
                listed=copy.listed,
                content=self._reports.seal(new_id, checked),
            )
        )
        if not await self._reports.store.insert_inbound(report):
            return None
        await self._reports.keep_files(report, checked)
        here = sum(
            1
            for c in checked
            if c.status == "verified" and c.result.get("verified_by") == self._server_name
        )
        logger.info(
            "report %s handed over by another server: %d evidence entries, %d verified here",
            new_id,
            len(checked),
            here,
        )
        return report

    async def _concerns_this_server(self, target: Target) -> bool:
        """A community created here, or a private chat an account here is or was in."""
        if isinstance(target, CommunityTarget):
            return target.server_name == self._server_name and await self._targets.created_here(
                target.space_id
            )
        return self._is_mine(target.user_id) and await self._seen.was_in(
            target.user_id, target.room_id
        )

    async def _check(
        self, copy: HandedOver, cited: list[Submission], gone: Container[str], from_server: str
    ) -> list[Checked]:
        """This server's own check where it can: room evidence, and megolm evidence with
        a message key, from the rooms it still has. The rest as the reporting server gave
        it: this one deletes the channels of a dissolved community sooner than the others."""

        def own(entry: Submission) -> bool:
            if isinstance(entry, DirectSubmission) or entry.room_id in gone:
                return False
            return entry.kind == "room" or entry.events[0].key is not None

        checked = iter(
            await check_evidence(
                filter(own, cited), self._events, reporter=None, server_name=self._server_name
            )
        )
        return [
            next(checked) if own(entry) else kept(item, from_server)
            for item, entry in zip(copy.evidence, cited, strict=True)
        ]
