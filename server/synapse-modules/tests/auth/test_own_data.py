# SPDX-License-Identifier: AGPL-3.0-only
"""What an account hears of its logins, for the copy of what this server keeps about it."""

from __future__ import annotations

from typing import Any

from tests.auth.harness import Server, make_server, seed_of
from usir_synapse.auth.own_data import OwnLogins
from usir_synapse.auth.service import RESEND_AFTER_MS
from usir_synapse.common.testing import resolve

ALICE, NUMBER = "alice@example.org", "+8613800138000"
PASSPHRASE = "一句很长的登录口令"


def own_data(server: Server, user_id: str) -> dict[str, Any]:
    return dict(resolve(OwnLogins(server.api)(user_id)))


def test_with_what_an_account_logs_in() -> None:
    server = make_server(email=True, sms=True)
    result = server.email_login(ALICE)
    user_id, since = str(result["user_id"]), server.api.clock.now_ms
    logins = [{"kind": "email", "since_ts": since}]
    assert own_data(server, user_id) == {"logins": logins, "identity_keys": []}

    token = server.matrix_login(result)
    server.api.clock.advance(RESEND_AFTER_MS)
    body = {"v": 1, "passphrase": PASSPHRASE}
    assert server.request("PUT", "/auth/login_guard", body, token=token)[0] == 200
    passphrase = {"since_ts": server.api.clock.now_ms, "wrong_attempts": 0}
    assert own_data(server, user_id)["login_passphrase"] == passphrase
    server.api.db.query(
        "UPDATE usir_auth_login_guards SET wrong_attempts = 2, last_wrong_ts = ?", (since,)
    )
    wrong = passphrase | {"wrong_attempts": 2, "last_wrong_ts": since}
    assert own_data(server, user_id)["login_passphrase"] == wrong
    # Neither the passphrase nor the address is kept, nor what they are checked with said.
    ((stored, digest),) = server.api.db.query(
        "SELECT g.passphrase_hash, i.digest FROM usir_auth_login_guards AS g"
        " JOIN usir_auth_identities AS i ON i.user_id = g.user_id"
    )
    text = str(own_data(server, user_id))
    assert not [secret for secret in (stored, digest, ALICE, PASSPHRASE) if secret in text]


def test_the_keys_of_a_key_identity() -> None:
    server = make_server()
    user_id = str(server.key_login(seed_of("key1"))["user_id"])
    ((key,),) = server.api.db.query("SELECT public_key FROM usir_auth_keys")
    keys = [{"public_key": key, "since_ts": server.api.clock.now_ms}]
    assert own_data(server, user_id) == {"logins": [], "identity_keys": keys}
