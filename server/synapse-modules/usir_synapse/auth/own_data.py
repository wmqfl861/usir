# SPDX-License-Identifier: AGPL-3.0-only
"""What ``auth`` keeps about an account, for whoever it belongs to (``hooks.own_data``).

Of an email address or a phone number that is no more than a hash, which would say nothing to
them (identities.py), so they hear with what they can log in and since when. The passphrase is
stored nowhere, only that there is one and how often somebody got it wrong. What is there for
minutes at most, such as a login that is under way, is not in it.
"""

from __future__ import annotations

from typing import Any

from usir_synapse.common.migrations import DatabaseRunner


class OwnLogins:
    def __init__(self, db: DatabaseRunner) -> None:
        self._db = db

    async def __call__(self, user_id: str) -> dict[str, Any]:
        """``logins``, ``identity_keys`` and ``login_passphrase`` of ``OwnData``."""
        return dict(await self._db.run_db_interaction("usir_auth_own_data", _own_txn, user_id))


def _own_txn(txn: Any, user_id: str) -> dict[str, Any]:
    txn.execute(
        "SELECT kind, created_ts FROM usir_auth_identities WHERE user_id = ?"
        " ORDER BY created_ts, kind",
        (user_id,),
    )
    logins = [{"kind": str(kind), "since_ts": int(ts)} for kind, ts in txn.fetchall()]
    txn.execute(
        "SELECT public_key, created_ts FROM usir_auth_keys WHERE user_id = ? ORDER BY position",
        (user_id,),
    )
    keys = [{"public_key": str(key), "since_ts": int(ts)} for key, ts in txn.fetchall()]
    own: dict[str, Any] = {"logins": logins, "identity_keys": keys}
    txn.execute(
        "SELECT set_ts, wrong_attempts, last_wrong_ts FROM usir_auth_login_guards"
        " WHERE user_id = ?",
        (user_id,),
    )
    row = txn.fetchone()
    if row is not None:
        set_ts, wrong, last_wrong_ts = row
        own["login_passphrase"] = {"since_ts": int(set_ts), "wrong_attempts": int(wrong)}
        if last_wrong_ts is not None:
            own["login_passphrase"]["last_wrong_ts"] = int(last_wrong_ts)
    return own
