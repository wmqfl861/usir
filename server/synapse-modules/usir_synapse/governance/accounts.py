# SPDX-License-Identifier: AGPL-3.0-only
"""Suspending, restoring and deactivating this server's accounts (admin-governance.yaml).

A ban has two steps (R10-06): the account is suspended, and once the appeal period is
over (tunable ``governance.appeal_period_days``, fixed when the suspension begins and
never shorter than ``APPEAL_PERIOD_MIN_DAYS``) it can be deactivated, which cannot be
undone. Synapse holds the state, ``suspended`` and
``is_deactivated`` of its user info, changed through its admin API (``ctx.admin``). The
table ``usir_governance_accounts`` keeps what Synapse does not: when the suspension
began, when its appeal period ends, when the account was deactivated, the operator's
note, and what the operator tells the owner (``Told``). Where the two disagree, Synapse
wins, as soon as this API looks at the account:

- the row of an account that Synapse no longer shows suspended (lifted with Synapse's
  own admin API) goes;
- an account that Synapse shows suspended without a row (suspended with Synapse's own
  admin API) is taken over: its appeal period starts then. Until then it is not listed;
- a suspended row whose account Synapse shows deactivated (a deactivation interrupted
  after Synapse's call, or the owner deleting the account) becomes deactivated.

Only accounts of this server (``USIR_GOVERNANCE_NOT_LOCAL``), never the service
account; a deactivated account is only shown (404 for the actions). A suspension takes
effect at once: Synapse refuses what the account would send or change, the usage check
(``usage``) refuses the module's limited actions, and ``hooks.account_suspended`` tells
the other sub-packages. Deactivating runs ``hooks.before_deactivate`` first, as the
owner's own deletion does (auth), so an account that still owns communities is refused
with ``USIR_AUTH_OWNS_COMMUNITIES``; then Synapse deactivates it with ``erase``, as for
the owner's deletion. What auth keeps of the account (identities, keys) stays, so a
banned address cannot simply register again. Every change goes to the governance log.

The owner asks with ``GET /_usir/client/v1/account/standing`` (client-governance.yaml):
since when, until when they can appeal, and what they were told. The note is for the
operators alone.
"""

from __future__ import annotations

import base64
import binascii
import json
import logging
import re
from collections.abc import Callable
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, Any, Protocol

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import (
    USIR_GOVERNANCE_APPEAL_PERIOD,
    USIR_GOVERNANCE_NOT_LOCAL,
    USIR_GOVERNANCE_NOT_SUSPENDED,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import (
    OWNER,
    actor,
    check_version,
    invalid,
    note_in,
)
from usir_synapse.governance.texts import REASON_RE, can_store

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.hooks import Hooks
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.router import Router
    from usir_synapse.common.tunables import Tunables
    from usir_synapse.governance.actions import ActionLog
    from usir_synapse.governance.usage import Tier

logger = logging.getLogger(__name__)

APPEAL_PERIOD_DAYS = "governance.appeal_period_days"
#: Time for the owner to appeal, and for the operator to notice a suspension that somebody
#: else made: whoever holds a session of the back end can change the period.
APPEAL_PERIOD_MIN_DAYS = 7
DAY_MS = 24 * 60 * 60 * 1000
PAGE_SIZE = 50
ACTIVE = "active"
SUSPENDED = "suspended"
DEACTIVATED = "deactivated"
#: ``UserId`` of contracts/http/common.yaml, lower case only.
USER_ID_RE = re.compile(r"@[a-z0-9._=/+-]+:([a-z0-9.-]+|\[[0-9a-f:.]+\])(:[0-9]{1,5})?")
CURSOR_MAX = 400
#: ``SuspensionMessage`` of client-governance.yaml.
MESSAGE_MAX = 1000


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        APPEAL_PERIOD_DAYS,
        30,
        doc="账号被暂停后的申诉期，单位为天，过后才能停用；在暂停时定下，之后修改只影响新的暂停",
        minimum=APPEAL_PERIOD_MIN_DAYS,
        maximum=365,
    )


class AccountAdmin(Protocol):
    """What this needs of ``ctx.admin`` (common/service.py)."""

    async def set_suspended(self, user_id: str, suspended: bool) -> None: ...

    async def deactivate(self, user_id: str, *, erase: bool = False) -> None: ...


@dataclass(frozen=True)
class Told:
    """What the owner of a suspended account reads in the app about why."""

    #: The rule that it broke: one of the reasons of a report (``ReportReason``), which the
    #: app has in the user's language.
    reason: str | None = None
    message: str | None = None

    def body(self) -> dict[str, str]:
        """``Told`` of admin-governance.yaml."""
        parts = {"reason": self.reason, "message": self.message}
        return {name: part for name, part in parts.items() if part is not None}


@dataclass(frozen=True)
class Sanction:
    """A row of ``usir_governance_accounts``."""

    user_id: str
    state: str
    #: When the account entered ``state``; the list is ordered by it.
    since_ts: int
    suspended_ts: int
    appeal_until_ts: int
    deactivated_ts: int | None = None
    note: str | None = None
    told: Told = Told()


class Sanctions:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def get(self, user_id: str) -> Sanction | None:
        return await self._db.run_db_interaction("usir_governance_account_get", _get_txn, user_id)

    async def put(self, row: Sanction) -> None:
        await self._db.run_db_interaction("usir_governance_account_put", _put_txn, row)

    async def add(self, row: Sanction) -> Sanction:
        """The account's row, which is ``row`` unless it has one by now."""
        return await self._db.run_db_interaction("usir_governance_account_add", _add_txn, row)

    async def delete(self, user_id: str) -> None:
        await self._db.run_db_interaction("usir_governance_account_delete", _delete_txn, user_id)

    async def page(self, state: str, after: tuple[int, str] | None, limit: int) -> list[Sanction]:
        """Rows in ``state``, newest first, after the cursor's position."""
        return await self._db.run_db_interaction(
            "usir_governance_account_page", _page_txn, state, after, limit
        )


_SELECT = (
    "SELECT user_id, state, since_ts, suspended_ts, appeal_until_ts, deactivated_ts, note,"
    " told_reason, told_message FROM usir_governance_accounts"
)


def _row(values: tuple[Any, ...]) -> Sanction:
    user_id, state, since_ts, suspended_ts, appeal_until_ts, deactivated_ts, note, *told = values
    return Sanction(
        str(user_id),
        str(state),
        int(since_ts),
        int(suspended_ts),
        int(appeal_until_ts),
        None if deactivated_ts is None else int(deactivated_ts),
        note,
        Told(*told),
    )


def _get_txn(txn: Any, user_id: str) -> Sanction | None:
    txn.execute(_SELECT + " WHERE user_id = ?", (user_id,))
    found = txn.fetchone()
    return None if found is None else _row(found)


def _put_txn(txn: Any, row: Sanction) -> None:
    txn.execute(
        "INSERT INTO usir_governance_accounts (user_id, state, since_ts, suspended_ts,"
        " appeal_until_ts, deactivated_ts, note, told_reason, told_message)"
        " VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"
        " ON CONFLICT (user_id) DO UPDATE SET state = excluded.state,"
        " since_ts = excluded.since_ts, suspended_ts = excluded.suspended_ts,"
        " appeal_until_ts = excluded.appeal_until_ts,"
        " deactivated_ts = excluded.deactivated_ts, note = excluded.note,"
        " told_reason = excluded.told_reason, told_message = excluded.told_message",
        (
            row.user_id,
            row.state,
            row.since_ts,
            row.suspended_ts,
            row.appeal_until_ts,
            row.deactivated_ts,
            row.note,
            row.told.reason,
            row.told.message,
        ),
    )


def _add_txn(txn: Any, row: Sanction) -> Sanction:
    found = _get_txn(txn, row.user_id)
    if found is not None:
        return found
    _put_txn(txn, row)
    return row


def _delete_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_governance_accounts WHERE user_id = ?", (user_id,))


def _page_txn(txn: Any, state: str, after: tuple[int, str] | None, limit: int) -> list[Sanction]:
    if after is None:
        txn.execute(
            _SELECT + " WHERE state = ? ORDER BY since_ts DESC, user_id DESC LIMIT ?",
            (state, limit),
        )
    else:
        since_ts, user_id = after
        txn.execute(
            _SELECT + " WHERE state = ? AND (since_ts < ? OR (since_ts = ? AND user_id < ?))"
            " ORDER BY since_ts DESC, user_id DESC LIMIT ?",
            (state, since_ts, since_ts, user_id, limit),
        )
    return [_row(values) for values in txn.fetchall()]


def encode_cursor(row: Sanction) -> str:
    raw = f"{row.since_ts}|{row.user_id}".encode()
    return base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def decode_cursor(cursor: str) -> tuple[int, str]:
    if len(cursor) > CURSOR_MAX:
        raise invalid("cursor")
    try:
        raw = base64.urlsafe_b64decode(cursor + "=" * (-len(cursor) % 4)).decode("utf-8")
    except (binascii.Error, ValueError):
        raise invalid("cursor") from None
    since_ts, _, user_id = raw.partition("|")
    if not since_ts.isdigit() or not since_ts.isascii() or USER_ID_RE.fullmatch(user_id) is None:
        raise invalid("cursor")
    return int(since_ts), user_id


def state_of(info: Any) -> str:
    if info.is_deactivated:
        return DEACTIVATED
    return SUSPENDED if info.suspended else ACTIVE


class Accounts:
    def __init__(
        self,
        api: ModuleApi,
        admin: AccountAdmin,
        hooks: Hooks,
        tunables: Tunables,
        tier_of: Callable[[str, Any], Tier],
        sanctions: Sanctions,
        log: ActionLog,
        clock_ms: Callable[[], int],
        service_user_id: str,
    ) -> None:
        self._api = api
        self._admin = admin
        self._hooks = hooks
        self._tunables = tunables
        self._tier_of = tier_of
        self._sanctions = sanctions
        self._log = log
        self._clock_ms = clock_ms
        self._service_user_id = service_user_id

    def check_local(self, user_id: str) -> None:
        if len(user_id) > 255 or USER_ID_RE.fullmatch(user_id) is None:
            raise invalid("user_id")
        if not self._api.is_mine(user_id):
            raise UsirError(USIR_GOVERNANCE_NOT_LOCAL)

    async def _look(self, user_id: str) -> tuple[Any, Sanction | None]:
        """Synapse's user info and the row, made to agree (see the module docstring)."""
        self.check_local(user_id)
        info = await self._api.get_userinfo_by_id(user_id)
        if info is None:
            raise SynapseError(404, "no such account", Codes.NOT_FOUND)
        return info, await self._reconcile(user_id, info, await self._sanctions.get(user_id))

    async def _reconcile(self, user_id: str, info: Any, row: Sanction | None) -> Sanction | None:
        state = state_of(info)
        if row is not None and row.state == state:
            return row
        now = self._clock_ms()
        if state == DEACTIVATED:
            if row is None:  # deleted by its owner, or deactivated outside this API
                return None
            row = replace(row, state=DEACTIVATED, since_ts=now, deactivated_ts=now)
        elif state == SUSPENDED:
            new = self._suspension(user_id, now, None, Told())
            if row is None:  # also between the two steps of suspend, when the app asks then
                logger.info("a suspension without a row: its appeal period starts now")
                return await self._sanctions.add(new)
            row = new
        else:
            if row is not None:
                await self._sanctions.delete(user_id)
            return None
        await self._sanctions.put(row)
        return row

    def _suspension(self, user_id: str, now: int, note: str | None, told: Told) -> Sanction:
        days = int(self._tunables.get(APPEAL_PERIOD_DAYS))
        return Sanction(user_id, SUSPENDED, now, now, now + days * DAY_MS, None, note, told)

    def _body(self, user_id: str, info: Any, row: Sanction | None) -> dict[str, Any]:
        """``Account`` of admin-governance.yaml."""
        state = state_of(info)
        body: dict[str, Any] = {"user_id": user_id, "state": state}
        if info.creation_ts:
            body["created_ts"] = int(info.creation_ts) * 1000
        if row is not None:
            if state == SUSPENDED:
                body["suspended_ts"] = row.suspended_ts
                body["appeal_until_ts"] = row.appeal_until_ts
            elif row.deactivated_ts is not None:
                body["deactivated_ts"] = row.deactivated_ts
            if row.note is not None:
                body["note"] = row.note
            if row.told != Told():
                body["told"] = row.told.body()
        tier = self._tier_of(user_id, info)
        body["tier"] = tier.name
        if tier.upgrade_ts is not None:
            body["tier_upgrade_ts"] = tier.upgrade_ts
        return body

    async def _fresh_body(self, user_id: str, row: Sanction | None) -> dict[str, Any]:
        """The body after a change, from Synapse's user info as it is now."""
        info = await self._api.get_userinfo_by_id(user_id)
        if info is None:
            raise SynapseError(404, "no such account", Codes.NOT_FOUND)
        return self._body(user_id, info, row)

    async def get(self, user_id: str) -> dict[str, Any]:
        info, row = await self._look(user_id)
        return self._body(user_id, info, row)

    async def page(self, state: str, cursor: str | None) -> dict[str, Any]:
        after = None if cursor is None else decode_cursor(cursor)
        rows = await self._sanctions.page(state, after, PAGE_SIZE + 1)
        more = len(rows) > PAGE_SIZE
        rows = rows[:PAGE_SIZE]
        items = []
        for row in rows:
            info = await self._api.get_userinfo_by_id(row.user_id)
            if info is None:  # Synapse never forgets accounts; a row of another database
                continue
            current = await self._reconcile(row.user_id, info, row)
            if current is not None and current.state == state:
                items.append(self._body(row.user_id, info, current))
        answer: dict[str, Any] = {"v": 1, "items": items}
        if more:
            answer["next_cursor"] = encode_cursor(rows[-1])
        return answer

    async def standing(self, user_id: str) -> dict[str, Any]:
        """``getAccountStanding`` of client-governance.yaml: what the owner may know."""
        info = await self._api.get_userinfo_by_id(user_id)
        if info is None or state_of(info) != SUSPENDED:
            return {}
        _info, row = await self._look(user_id)
        if row is None or row.state != SUSPENDED:  # lifted meanwhile
            return {}
        times = {"since_ts": row.suspended_ts, "appeal_until_ts": row.appeal_until_ts}
        return {"suspension": times | row.told.body()}

    async def suspend(self, who: str, user_id: str, note: str | None, told: Told) -> dict[str, Any]:
        self.check_local(user_id)
        if user_id == self._service_user_id:
            raise SynapseError(400, "the service account cannot be suspended", Codes.INVALID_PARAM)
        info, row = await self._look(user_id)
        if info.is_deactivated:
            raise SynapseError(404, "the account is deactivated", Codes.NOT_FOUND)
        if info.suspended and row is not None:
            changed = replace(row, note=note, told=told)
            await self._sanctions.put(changed)
            if note != row.note:
                await self._log.record(who, "account.note", user_id, note)
            if told != row.told:
                await self._log_told(who, changed)
            return self._body(user_id, info, changed)
        await self._admin.set_suspended(user_id, True)
        row = self._suspension(user_id, self._clock_ms(), note, told)
        await self._sanctions.put(row)
        await self._log.record(who, "account.suspend", user_id, note)
        if told != Told():
            await self._log_told(who, row)
        await self._hooks.account_suspended(user_id)
        return await self._fresh_body(user_id, row)

    async def _log_told(self, who: str, row: Sanction) -> None:
        told = json.dumps(row.told.body(), ensure_ascii=False)
        await self._log.record(who, "account.tell", row.user_id, told)

    async def unsuspend(self, who: str, user_id: str) -> dict[str, Any]:
        info, _row = await self._look(user_id)
        if info.is_deactivated:
            raise SynapseError(404, "the account is deactivated", Codes.NOT_FOUND)
        if not info.suspended:
            raise UsirError(USIR_GOVERNANCE_NOT_SUSPENDED)
        await self._admin.set_suspended(user_id, False)
        await self._sanctions.delete(user_id)
        await self._log.record(who, "account.unsuspend", user_id, None)
        return await self._fresh_body(user_id, None)

    async def deactivate(self, who: str, user_id: str, note: str | None) -> dict[str, Any]:
        info, row = await self._look(user_id)
        if info.is_deactivated:
            if row is not None:  # done already, by this API or after a suspension
                return self._body(user_id, info, row)
            raise SynapseError(404, "the account is deactivated", Codes.NOT_FOUND)
        if not info.suspended or row is None:
            raise UsirError(USIR_GOVERNANCE_NOT_SUSPENDED)
        now = self._clock_ms()
        if now < row.appeal_until_ts:
            raise UsirError(USIR_GOVERNANCE_APPEAL_PERIOD, appeal_until_ts=row.appeal_until_ts)
        await self._hooks.before_deactivate(user_id)
        await self._admin.deactivate(user_id, erase=True)
        row = replace(
            row,
            state=DEACTIVATED,
            since_ts=now,
            deactivated_ts=now,
            note=row.note if note is None else note,
        )
        await self._sanctions.put(row)
        await self._log.record(who, "account.deactivate", user_id, note)
        return await self._fresh_body(user_id, row)


def told_in(body: dict[str, Any]) -> Told:
    """The optional ``told`` of a request body (``Told`` in admin-governance.yaml)."""
    told = body.get("told")
    if told is None:
        return Told()
    if not isinstance(told, dict):
        raise invalid("told")
    reason, message = told.get("reason"), told.get("message")
    if reason is not None and not (isinstance(reason, str) and REASON_RE.fullmatch(reason)):
        raise invalid("told.reason")
    if message is not None and not (can_store(message, MESSAGE_MAX) and message.strip()):
        raise invalid("told.message")
    return Told(reason, message)


class AccountsAdmin:
    """The routes: ``GET /accounts``, ``GET /accounts/{user_id}``, ``PUT`` and ``DELETE
    /accounts/{user_id}/suspension``, ``POST /accounts/{user_id}/deactivation``, and for the
    owner of an account ``GET /_usir/client/v1/account/standing``."""

    def __init__(self, accounts: Accounts) -> None:
        self._accounts = accounts

    def register(self, router: Router) -> None:
        for method, path, handler in (
            ("GET", "/accounts", self.list),
            ("GET", "/accounts/{user_id}", self.get),
            ("PUT", "/accounts/{user_id}/suspension", self.suspend),
            ("DELETE", "/accounts/{user_id}/suspension", self.unsuspend),
            ("POST", "/accounts/{user_id}/deactivation", self.deactivate),
        ):
            router.add(Group.ADMIN, method, path, handler, access=Access.ADMIN, owner=OWNER)
        router.add(
            Group.CLIENT,
            "GET",
            "/account/standing",
            self.standing,
            access=Access.USER,
            owner=OWNER,
        )

    async def standing(self, call: Call) -> tuple[int, dict[str, Any]]:
        if call.user_id is None:  # the router checked the token: Access.USER
            raise SynapseError(401, "not logged in", Codes.MISSING_TOKEN)
        return 200, {"v": 1, **await self._accounts.standing(call.user_id)}

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        state = call.query("state")
        if state is None:
            raise SynapseError(400, "state is missing", Codes.MISSING_PARAM)
        if state not in (SUSPENDED, DEACTIVATED):
            raise invalid("state")
        return 200, await self._accounts.page(state, call.query("cursor"))

    async def get(self, call: Call) -> tuple[int, dict[str, Any]]:
        account = await self._accounts.get(call.params["user_id"])
        return 200, {"v": 1, "account": account}

    async def suspend(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        user_id = call.params["user_id"]
        self._accounts.check_local(user_id)
        body = call.json(allow_empty=True)
        if body:
            check_version(body)
        account = await self._accounts.suspend(who, user_id, note_in(body), told_in(body))
        return 200, {"v": 1, "account": account}

    async def unsuspend(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        account = await self._accounts.unsuspend(who, call.params["user_id"])
        return 200, {"v": 1, "account": account}

    async def deactivate(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        user_id = call.params["user_id"]
        self._accounts.check_local(user_id)
        body = call.json()
        check_version(body)
        confirm = body.get("confirm_user_id")
        if confirm is None:
            raise SynapseError(400, "confirm_user_id is missing", Codes.MISSING_PARAM)
        if confirm != user_id:
            raise invalid("confirm_user_id")
        account = await self._accounts.deactivate(who, user_id, note_in(body))
        return 200, {"v": 1, "account": account}
