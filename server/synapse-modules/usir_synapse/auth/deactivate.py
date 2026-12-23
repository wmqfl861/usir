# SPDX-License-Identifier: AGPL-3.0-only
"""Deactivating an account at its owner's request: ``POST /auth/deactivate``.

The request carries a credential of the second verification with purpose
``deactivate`` (reauth.py) and needs no device, so the app and the website both call it.
In order:

1. The credential is looked up, not yet used: a refusal in the next step leaves it
   usable, so that the owner can transfer or dissolve a community and try again.
2. ``hooks.before_deactivate`` asks the other sub-packages; WP2 refuses while the
   account owns communities (409 ``USIR_AUTH_OWNS_COMMUNITIES``).
3. The credential is used up, the deactivation is marked, and Synapse deactivates the
   account through the admin API with ``erase``: devices, access tokens and pushers go,
   the account leaves every room, its profile (display name, avatar) is cleared, and
   users who were not in a room when one of its messages was sent see that message
   redacted. The account ID can never be registered again. If the call fails, the
   credential is given back. Synapse logs the devices out before it marks the account,
   and a login that comes in between would stay: ``on_user_deactivation_status_changed``
   logs everything out again, for a minute (logouts.py).
4. The module drops what it kept of the account: identities (an address can register a
   new account; not for a suspended account, below), keys (a key identity can never
   register again: its ID is taken), its login passphrase, a pending takeover, login
   grants, second verifications; ``hooks.account_deactivated`` tells the other
   sub-packages (the relay ends the account's sessions). The mark goes last. A mark left
   behind, by a crash or a failed call, is finished by the sweep once Synapse shows the
   account deactivated, and dropped after a day if it never does.

Synapse's own ``POST /_matrix/client/v3/account/deactivate`` would skip step 2:
``check_can_deactivate_user`` lets only the admin API through (403 M_FORBIDDEN), which
is how this module, and operators, deactivate. Accounts the operator deactivates keep
their identities, so a banned address cannot simply register again. So does an account
that Synapse shows suspended when its owner deactivates it: a ban starts with a
suspension (governance), and deactivating would otherwise free its addresses for a new
account. Synapse's deactivation leaves the suspension in place, so the flag is read
after it, and again by the sweep.
"""

from __future__ import annotations

import logging
from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from usir_synapse.auth import payload
from usir_synapse.auth.reauth import Reauths
from usir_synapse.common.error_codes import USIR_AUTH_REAUTH_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import Access, Call, Group

if TYPE_CHECKING:
    from usir_synapse.auth.service import AuthService

logger = logging.getLogger(__name__)

OWNER = "wp1"
LIMIT = Limit(per_second=0.2, burst=10)
#: A mark older than this is looked at by the sweep: the request that made it is over.
SWEEP_AFTER_MS = 5 * 60 * 1000
#: A mark whose account Synapse never deactivated is dropped after this.
GIVE_UP_MS = 24 * 60 * 60 * 1000


class Deactivations:
    """Marks of deactivations in progress (``usir_auth_deactivations``)."""

    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def mark(self, user_id: str) -> None:
        await self._db.run_db_interaction(
            "usir_auth_deactivation_mark", _mark_txn, user_id, self._clock_ms()
        )

    async def unmark(self, user_id: str) -> None:
        await self._db.run_db_interaction("usir_auth_deactivation_unmark", _unmark_txn, user_id)

    async def older_than(self, ts: int) -> list[tuple[str, int]]:
        return list(
            await self._db.run_db_interaction("usir_auth_deactivation_older", _older_txn, ts)
        )


class Deactivation:
    def __init__(self, service: AuthService, reauths: Reauths) -> None:
        self.service = service
        self.ctx = service.ctx
        self.reauths = reauths
        self.marks = Deactivations(self.ctx.api, self.ctx.clock_ms)

    def setup(self) -> None:
        self.ctx.router.add(
            Group.CLIENT,
            "POST",
            "/auth/deactivate",
            self.deactivate,
            access=Access.NONE,
            owner=OWNER,
        )
        self.ctx.api.register_third_party_rules_callbacks(
            check_can_deactivate_user=self.check_can_deactivate_user,
            on_user_deactivation_status_changed=self.on_user_deactivation_status_changed,
        )

    async def check_can_deactivate_user(self, user_id: str, by_admin: bool) -> bool:
        """Synapse's ``check_can_deactivate_user``: only through the admin API."""
        if not by_admin:
            logger.info("refused a deactivation through the Matrix API")
        return by_admin

    async def on_user_deactivation_status_changed(
        self, user_id: str, deactivated: bool, by_admin: bool
    ) -> None:
        """Synapse's callback, for the owner's deactivation and the operator's alike. From
        here on Synapse refuses the account's logins."""
        if deactivated:
            await self.service.logouts.log_out_everything(user_id)
        else:
            await self.service.logouts.forget(user_id)

    async def deactivate(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        credential = payload.string(body, "credential", required=True, max_length=64)
        await self.ctx.limiter.check("auth.deactivate", call.client_address, LIMIT)
        held = await self.reauths.held(credential, "deactivate")  # type: ignore[arg-type]
        if held is None:
            raise UsirError(USIR_AUTH_REAUTH_INVALID)
        user_id = held.user_id
        await self.ctx.hooks.before_deactivate(user_id)
        if not await self.reauths.use(credential, "deactivate", user_id, None):  # type: ignore[arg-type]
            raise UsirError(USIR_AUTH_REAUTH_INVALID)
        await self.marks.mark(user_id)
        try:
            await self.ctx.admin.deactivate(user_id, erase=True)
        except BaseException:
            # The mark stays: Synapse may have finished after all, and then the sweep
            # finishes too. The credential works again until it expires.
            await self.reauths.restore(held)
            raise
        suspended = await self.suspended(user_id)
        await self.finish(user_id, keep_identities=suspended)
        if suspended:
            logger.info("deactivated a suspended account at its owner's request")
        else:
            logger.info("deactivated an account at its owner's request")
        return 200, {"v": 1}

    async def suspended(self, user_id: str) -> bool:
        """Whether Synapse shows the account suspended; deactivation leaves the flag."""
        info = await self.ctx.api.get_userinfo_by_id(user_id)
        return info is not None and bool(info.suspended)

    async def finish(self, user_id: str, *, keep_identities: bool) -> None:
        """Drop what the module kept of a deactivated account; the mark last.

        ``keep_identities`` for a suspended account: its addresses stay taken.
        """
        service = self.service
        if not keep_identities:
            await service.identities.forget_user(user_id)
        await service.keys.forget(user_id)
        await service.login_guard.guards.drop(user_id)
        await service.takeovers.forget(user_id)
        await service.logins.forget(user_id)
        await self.reauths.forget_user(user_id)
        await self.ctx.hooks.account_deactivated(user_id)
        await self.marks.unmark(user_id)

    async def sweep(self) -> None:
        """Finish deactivations a crash interrupted; drop marks Synapse never followed."""
        for user_id, requested_ts in await self.marks.older_than(
            self.ctx.clock_ms() - SWEEP_AFTER_MS
        ):
            try:
                await self._follow_up(user_id, requested_ts)
            except Exception:
                logger.exception(
                    "could not finish an interrupted deactivation; the next sweep tries again"
                )

    async def _follow_up(self, user_id: str, requested_ts: int) -> None:
        info = await self.ctx.api.get_userinfo_by_id(user_id)
        if info is not None and info.is_deactivated:
            # Synapse may have been stopped before it called back.
            await self.service.logouts.log_out_everything(user_id)
            await self.finish(user_id, keep_identities=bool(info.suspended))
            logger.info("finished an interrupted deactivation")
        elif requested_ts <= self.ctx.clock_ms() - GIVE_UP_MS:
            await self.marks.unmark(user_id)


def _mark_txn(txn: Any, user_id: str, now: int) -> None:
    txn.execute(
        "INSERT INTO usir_auth_deactivations (user_id, requested_ts) VALUES (?, ?)"
        " ON CONFLICT (user_id) DO UPDATE SET requested_ts = excluded.requested_ts",
        (user_id, now),
    )


def _unmark_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_auth_deactivations WHERE user_id = ?", (user_id,))


def _older_txn(txn: Any, ts: int) -> list[tuple[str, int]]:
    txn.execute(
        "SELECT user_id, requested_ts FROM usir_auth_deactivations WHERE requested_ts <= ?"
        " ORDER BY requested_ts LIMIT 100",
        (ts,),
    )
    return [(str(user_id), int(requested_ts)) for user_id, requested_ts in txn.fetchall()]
