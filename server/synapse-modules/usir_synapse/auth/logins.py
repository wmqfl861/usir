# SPDX-License-Identifier: AGPL-3.0-only
"""Login grants: the module decides who logs in, Synapse only carries it out.

After a login method verified someone, ``Logins.issue`` records a grant and asks
Synapse for a one-time login token. The grant names the account, the device ID the app
must log in with, and whether the login is a takeover. The app logs in with the
standard Matrix API::

    POST /_matrix/client/v3/login
    {"type": "m.login.token", "token": <login_token>, "device_id": <device_id>}

Every Matrix login, whatever its type, reaches Synapse's ``check_login_for_spam`` before
a device is created; ``check_login`` refuses all of them except a token this module
issued (``auth_provider_id`` "usir") together with an unused grant for that account and
device. The grant is used up in the same transaction that finds it, so a grant logs in
one device once, and that transaction also begins the takeover when the account has other
devices (takeover.py). Passwords, other login types, tokens from anywhere else, credentials
of the second verification (``org.usir.reauth``), and replays all end with HTTP 403
``USIR_AUTH_LOGIN_NOT_ALLOWED``. So does the service account, which never logs in
through the API. Once Synapse has created the device, ``AuthService.on_user_login`` looks
whether the login was ended meanwhile (logouts.py).

Grants of the development login (``usir_synapse_dev``) leave the device open, so that
existing tools can log in without a device ID, and never start a takeover.

A key identity's grant is recorded while the transaction holds the row of the key that
verified (``keys.hold_current_txn``), so a rotation either finds the grant and drops it or
comes first and the login is refused with ``USIR_AUTH_KEY_SUPERSEDED``. When a key grant
is used, the device is recorded with the key's position (``usir_auth_key_devices``): after
a rotation, the devices below the new position are logged out (rotation.py).
"""

from __future__ import annotations

import logging
import secrets
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any, Literal

from synapse.module_api import NOT_SPAM, ModuleApi
from synapse.module_api.errors import Codes

from usir_synapse.auth.ids import new_device_id
from usir_synapse.auth.keys import hold_current_txn, record_device_txn
from usir_synapse.auth.logouts import Logouts
from usir_synapse.auth.payload import is_text
from usir_synapse.auth.takeover import Takeovers, begin_txn
from usir_synapse.common.error_codes import USIR_AUTH_KEY_SUPERSEDED, USIR_AUTH_LOGIN_NOT_ALLOWED
from usir_synapse.common.errors import UsirError, callback_rejection
from usir_synapse.common.service import ServiceAccount, SynapseAdminClient

logger = logging.getLogger(__name__)

#: ``auth_provider_id`` of the login tokens this module issues. Synapse uses it as a
#: metrics label, so it never carries anything per login.
AUTH_PROVIDER_ID = "usir"
DEFAULT_TOKEN_LIFETIME_MS = 2 * 60 * 1000
#: How the account was verified. Stored with the grant; only ``dev`` changes the rules.
KINDS = ("email", "phone", "google", "apple", "key", "dev")


@dataclass(frozen=True)
class LoginResult:
    login_token: str
    user_id: str
    device_id: str
    new_account: bool
    takeover_required: bool
    expires_in_ms: int

    def body(self) -> dict[str, Any]:
        """The ``LoginResult`` of C3 (contracts/http/common.yaml)."""
        return {
            "v": 1,
            "login_token": self.login_token,
            "user_id": self.user_id,
            "device_id": self.device_id,
            "new_account": self.new_account,
            "takeover_required": self.takeover_required,
            "expires_in_ms": self.expires_in_ms,
        }


@dataclass(frozen=True)
class Grant:
    grant_id: str
    user_id: str
    device_id: str | None
    kind: str


@dataclass(frozen=True)
class LetIn:
    """A login that passed the check."""

    #: The new device of the takeover it put an end to, to be logged out.
    replaced: str | None = None


class Logins:
    """Issues login grants and checks every Matrix login against them.

    ``usir_synapse_dev`` finds it through ``registry.LOGIN_ISSUER``.
    """

    def __init__(
        self,
        api: ModuleApi,
        service: ServiceAccount,
        admin: SynapseAdminClient,
        takeovers: Takeovers,
        logouts: Logouts,
        clock_ms: Callable[[], int],
        token_lifetime_ms: int = DEFAULT_TOKEN_LIFETIME_MS,
    ) -> None:
        self._api = api
        self._service = service
        self._admin = admin
        self._takeovers = takeovers
        self._logouts = logouts
        self._clock_ms = clock_ms
        self.token_lifetime_ms = token_lifetime_ms

    def register_callbacks(self) -> None:
        self._api.register_spam_checker_callbacks(check_login_for_spam=self.check_login)

    async def issue(
        self,
        user_id: str,
        *,
        kind: str,
        new_account: bool,
        lifetime_ms: int | None = None,
        key_position: int | None = None,
    ) -> LoginResult:
        """Record a grant and get the login token for it. ``kind`` "dev" leaves the device open.

        ``key_position``: the position of the key that verified a key identity; the grant
        is refused with ``USIR_AUTH_KEY_SUPERSEDED`` if that key is no longer current.
        """
        if kind not in KINDS:
            raise ValueError(f"unknown login kind {kind!r}")
        if (kind == "key") != (key_position is not None):
            raise ValueError("a key login names the position of its key, others do not")
        lifetime_ms = lifetime_ms or self.token_lifetime_ms
        device_id = new_device_id()
        takeover = False
        if not new_account and kind != "dev":
            takeover = bool(await self._admin.list_devices(user_id))
        grant = Grant(secrets.token_hex(16), user_id, None if kind == "dev" else device_id, kind)
        issued = await self._api.run_db_interaction(
            "usir_auth_grant_issue",
            _issue_txn,
            grant,
            self._clock_ms() + lifetime_ms,
            key_position,
        )
        if not issued:
            raise UsirError(USIR_AUTH_KEY_SUPERSEDED, "the key was rotated meanwhile")
        token = await self._api.create_login_token(
            user_id, duration_in_ms=lifetime_ms, auth_provider_id=AUTH_PROVIDER_ID
        )
        return LoginResult(token, user_id, device_id, new_account, takeover, lifetime_ms)

    async def check_login(
        self,
        user_id: str,
        device_id: str | None,
        initial_display_name: str | None,
        request_info: Any,
        auth_provider_id: str | None = None,
    ) -> Literal["NOT_SPAM"] | tuple[Codes, dict[str, Any]]:
        """Synapse's ``check_login_for_spam``: only logins this module granted get a device.

        ``request_info`` holds the client's user agent and address: never read here.
        """
        if auth_provider_id != AUTH_PROVIDER_ID or self._service.is_service(user_id):
            logger.info("refused a login that the module did not grant")
            return callback_rejection(USIR_AUTH_LOGIN_NOT_ALLOWED)
        if device_id is not None and not (isinstance(device_id, str) and is_text(device_id)):
            # Synapse hands on whatever JSON the client wrote; the database would not take it.
            logger.info("refused a login whose device ID is none")
            return callback_rejection(USIR_AUTH_LOGIN_NOT_ALLOWED)
        others = False
        if device_id is not None:
            others = bool(await self._admin.list_devices(user_id))
        now = self._clock_ms()
        let_in = await self._api.run_db_interaction(
            "usir_auth_login_let_in",
            _let_in_txn,
            user_id,
            device_id,
            now,
            self._takeovers.deadline(now) if others else None,
        )
        if let_in is None:
            logger.info("refused a login token without an unused grant")
            return callback_rejection(USIR_AUTH_LOGIN_NOT_ALLOWED)
        if let_in.replaced is not None:
            logger.info("a takeover was replaced by a newer login")
            await self._logouts.log_out(user_id, [let_in.replaced])
        return NOT_SPAM

    async def forget(self, user_id: str) -> None:
        """Drop the unused grants of an account (deactivation)."""
        await self._api.run_db_interaction("usir_auth_grant_forget", forget_grants_txn, user_id)

    async def sweep(self) -> int:
        return int(
            await self._api.run_db_interaction(
                "usir_auth_grant_sweep", _sweep_txn, self._clock_ms()
            )
        )


def _issue_txn(txn: Any, grant: Grant, expires_ts: int, key_position: int | None) -> bool:
    if key_position is not None and not hold_current_txn(txn, grant.user_id, key_position):
        return False
    txn.execute(
        "INSERT INTO usir_auth_login_grants (grant_id, user_id, device_id, kind, expires_ts)"
        " VALUES (?, ?, ?, ?, ?)",
        (grant.grant_id, grant.user_id, grant.device_id, grant.kind, expires_ts),
    )
    return True


def _let_in_txn(
    txn: Any, user_id: str, device_id: str | None, now: int, deadline_ts: int | None
) -> LetIn | None:
    """Use the login's grant up and begin its takeover (``takeover.begin_txn``), or
    ``None`` without a grant. In one transaction: a login passphrase that is being set
    finds the grant or the takeover, and ends either (login_guard.py)."""
    grant = _consume_txn(txn, user_id, device_id, now)
    if grant is None:
        return None
    if grant.kind == "dev" or device_id is None:
        return LetIn()
    return LetIn(begin_txn(txn, user_id, device_id, now, deadline_ts))


def _consume_txn(txn: Any, user_id: str, device_id: str | None, now: int) -> Grant | None:
    if device_id is None:
        txn.execute(
            "SELECT grant_id, user_id, device_id, kind FROM usir_auth_login_grants"
            " WHERE user_id = ? AND device_id IS NULL AND expires_ts > ?"
            " ORDER BY expires_ts LIMIT 1",
            (user_id, now),
        )
    else:
        # A grant for exactly this device first; an open (development) grant otherwise.
        txn.execute(
            "SELECT grant_id, user_id, device_id, kind FROM usir_auth_login_grants"
            " WHERE user_id = ? AND (device_id = ? OR device_id IS NULL) AND expires_ts > ?"
            " ORDER BY CASE WHEN device_id IS NULL THEN 1 ELSE 0 END, expires_ts LIMIT 1",
            (user_id, device_id, now),
        )
    row = txn.fetchone()
    if row is None:
        return None
    txn.execute("DELETE FROM usir_auth_login_grants WHERE grant_id = ?", (row[0],))
    if int(txn.rowcount) != 1:
        return None
    grant = Grant(str(row[0]), str(row[1]), None if row[2] is None else str(row[2]), str(row[3]))
    if grant.kind == "key" and grant.device_id is not None:
        # A rotation drops the account's grants in the transaction that adds the new key,
        # so a grant still here was issued for the current key.
        record_device_txn(txn, grant.user_id, grant.device_id)
    return grant


def forget_grants_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_auth_login_grants WHERE user_id = ?", (user_id,))


def _sweep_txn(txn: Any, now: int) -> int:
    txn.execute("DELETE FROM usir_auth_login_grants WHERE expires_ts <= ?", (now,))
    return int(txn.rowcount)
