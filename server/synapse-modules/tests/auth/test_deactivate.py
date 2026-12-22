# SPDX-License-Identifier: AGPL-3.0-only
"""Deactivation with a credential of the second verification, and Synapse's own route."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode, make_server, seed_of
from usir_synapse.auth.deactivate import GIVE_UP_MS, SWEEP_AFTER_MS
from usir_synapse.auth.service import RESEND_AFTER_MS, AuthService
from usir_synapse.common.error_codes import USIR_AUTH_OWNS_COMMUNITIES
from usir_synapse.common.errors import UsirError
from usir_synapse.common.service import AdminApiError
from usir_synapse.common.testing import resolve

ALICE = "alice@example.org"


@pytest.fixture
def server() -> Server:
    return make_server(email=True)


def refused(server: Server, body: Any) -> tuple[int, str, dict[str, Any]]:
    error = server.fails("POST", "/auth/deactivate", body)
    fields = {k: v for k, v in error.error_dict(None).items() if k not in ("errcode", "error")}
    return error.code, errcode(error), fields


def email_account(server: Server) -> str:
    result = server.email_login(ALICE)
    server.matrix_login(result)
    server.api.clock.advance(RESEND_AFTER_MS)
    return str(result["user_id"])


def key_account(server: Server) -> str:
    result = server.key_login(seed_of("key1"))
    server.matrix_login(result)
    return str(result["user_id"])


def deactivate(server: Server, credential: str) -> dict[str, Any]:
    return server.post("/auth/deactivate", {"v": 1, "credential": credential})


def test_an_email_account_is_deactivated_and_its_address_is_free(server: Server) -> None:
    user_id = email_account(server)
    credential = server.reauth_email(ALICE)["credential"]
    assert deactivate(server, credential) == {"v": 1}
    user = server.api.users[user_id]
    assert user.deactivated and user.erased and not user.devices
    (call,) = [c for c in server.admin.calls if c.path.startswith("/v1/deactivate/")]
    assert (call.method, call.body) == ("POST", {"erase": True})
    # The address can register a new account; the old ID stays deactivated.
    server.api.clock.advance(RESEND_AFTER_MS)
    again = server.email_login(ALICE)
    assert again["new_account"] is True and again["user_id"] != user_id


def test_a_key_identity_can_never_register_again(server: Server) -> None:
    user_id = key_account(server)
    deactivate(server, server.reauth_key(seed_of("key1"), user_id)["credential"])
    assert server.api.users[user_id].deactivated
    error = server.fails("POST", "/auth/key/verify", server.key_body(seed_of("key1")))
    assert (error.code, errcode(error)) == (403, "M_USER_DEACTIVATED")
    body = server.key_body(seed_of("key1"), register=False, user_id=user_id)
    error = server.fails("POST", "/auth/key/verify", body)
    assert (error.code, errcode(error)) == (403, "M_USER_DEACTIVATED")


def test_what_the_module_kept_goes(server: Server) -> None:
    user_id = key_account(server)
    # A pending takeover, an unused grant and another pending verification.
    server.matrix_login(server.key_login(seed_of("key1"), register=False))
    server.key_login(seed_of("key1"), register=False)
    server.reauth_start("matrix_uia", "key", user_id=user_id, uia_session="s")
    credential = server.reauth_key(seed_of("key1"), user_id)["credential"]
    deactivate(server, credential)
    db = server.api.db
    for table in (
        "usir_auth_keys",
        "usir_auth_takeovers",
        "usir_auth_login_grants",
        "usir_auth_reauth",
        "usir_auth_reauth_credentials",
        "usir_auth_deactivations",
    ):
        assert db.query(f"SELECT COUNT(*) FROM {table}") == [(0,)], table  # noqa: S608


def listen_for_deactivations(server: Server) -> list[str]:
    heard: list[str] = []

    async def deactivated(user_id: str) -> None:
        heard.append(user_id)

    server.module.ctx.hooks.account_deactivated.register("test", deactivated)
    return heard


def test_the_other_sub_packages_hear_of_it(server: Server) -> None:
    heard = listen_for_deactivations(server)
    user_id = key_account(server)
    deactivate(server, server.reauth_key(seed_of("key1"), user_id)["credential"])
    assert heard == [user_id]


def test_an_owner_of_communities_is_refused_and_keeps_the_credential(server: Server) -> None:
    user_id = key_account(server)
    owned = {user_id: 2}

    async def owns_communities(account: str) -> None:
        if owned.get(account):
            raise UsirError(USIR_AUTH_OWNS_COMMUNITIES, count=owned[account])

    server.module.ctx.hooks.before_deactivate.register("test", owns_communities)
    credential = server.reauth_key(seed_of("key1"), user_id)["credential"]
    assert refused(server, {"v": 1, "credential": credential}) == (
        409,
        "USIR_AUTH_OWNS_COMMUNITIES",
        {"count": 2},
    )
    assert not server.api.users[user_id].deactivated
    owned[user_id] = 0  # transferred or dissolved
    assert deactivate(server, credential) == {"v": 1}
    assert server.api.users[user_id].deactivated


def test_credentials_that_do_not_deactivate(server: Server) -> None:
    user_id = key_account(server)
    uia = server.reauth_key(seed_of("key1"), user_id, "matrix_uia", uia_session="s")
    credential = server.reauth_key(seed_of("key1"), user_id)["credential"]
    changed = ("B" if credential[0] == "A" else "A") + credential[1:]
    for wrong in (uia["credential"], changed, "x"):
        assert refused(server, {"v": 1, "credential": wrong})[:2] == (
            401,
            "USIR_AUTH_REAUTH_INVALID",
        )
    deactivate(server, credential)
    assert refused(server, {"v": 1, "credential": credential})[:2] == (
        401,
        "USIR_AUTH_REAUTH_INVALID",
    )


def test_a_credential_expires(server: Server) -> None:
    user_id = key_account(server)
    credential = server.reauth_key(seed_of("key1"), user_id)["credential"]
    server.api.clock.advance(10 * 60 * 1000)
    assert refused(server, {"v": 1, "credential": credential})[:2] == (
        401,
        "USIR_AUTH_REAUTH_INVALID",
    )
    assert not server.api.users[user_id].deactivated


@pytest.mark.parametrize("body", [{"v": 1}, {"v": 1, "credential": ""}, {"credential": "x"}])
def test_bad_bodies(server: Server, body: dict[str, Any]) -> None:
    assert server.fails("POST", "/auth/deactivate", body).code == 400


def test_synapse_deactivates_only_through_the_admin_api(server: Server) -> None:
    user_id = key_account(server)
    with pytest.raises(SynapseError) as raised:
        resolve(server.api.deactivate_account(user_id))  # POST /account/deactivate
    assert (raised.value.code, errcode(raised.value)) == (403, "M_FORBIDDEN")
    assert not server.api.users[user_id].deactivated
    resolve(server.api.deactivate_account(user_id, by_admin=True))
    assert server.api.users[user_id].deactivated


def test_the_operator_s_deactivation_keeps_the_address_taken(server: Server) -> None:
    user_id = email_account(server)
    resolve(server.module.ctx.admin.deactivate(user_id))
    started = server.email_start(ALICE)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    error = server.fails("POST", "/auth/email/verify", body)
    assert (error.code, errcode(error)) == (403, "M_USER_DEACTIVATED")


def test_a_suspended_account_keeps_its_address_taken(server: Server) -> None:
    # A ban starts with a suspension; deactivating must not free the address for a new
    # account that would be outside the suspension.
    user_id = email_account(server)
    resolve(server.module.ctx.admin.set_suspended(user_id, True))
    credential = server.reauth_email(ALICE)["credential"]
    assert deactivate(server, credential) == {"v": 1}
    user = server.api.users[user_id]
    assert user.deactivated and user.erased and user.suspended
    db = server.api.db
    assert db.query("SELECT COUNT(*) FROM usir_auth_identities") == [(1,)]
    for table in (
        "usir_auth_login_grants",
        "usir_auth_reauth_credentials",
        "usir_auth_deactivations",
    ):
        assert db.query(f"SELECT COUNT(*) FROM {table}") == [(0,)], table  # noqa: S608
    server.api.clock.advance(RESEND_AFTER_MS)
    started = server.email_start(ALICE)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    error = server.fails("POST", "/auth/email/verify", body)
    assert (error.code, errcode(error)) == (403, "M_USER_DEACTIVATED")


def test_a_suspension_during_the_deactivation_counts(server: Server) -> None:
    # The flag is read after Synapse's deactivation, which leaves it in place.
    user_id = email_account(server)

    async def suspend_meanwhile(account: str) -> None:
        await server.module.ctx.admin.set_suspended(account, True)

    server.module.ctx.hooks.before_deactivate.register("test", suspend_meanwhile)
    deactivate(server, server.reauth_email(ALICE)["credential"])
    assert server.api.users[user_id].deactivated
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_identities") == [(1,)]


def test_a_lifted_suspension_frees_the_address(server: Server) -> None:
    user_id = email_account(server)
    admin = server.module.ctx.admin
    resolve(admin.set_suspended(user_id, True))
    resolve(admin.set_suspended(user_id, False))
    deactivate(server, server.reauth_email(ALICE)["credential"])
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_identities") == [(0,)]
    server.api.clock.advance(RESEND_AFTER_MS)
    assert server.email_login(ALICE)["new_account"] is True


def test_a_failed_synapse_call_gives_the_credential_back(server: Server) -> None:
    user_id = key_account(server)
    credential = server.reauth_key(seed_of("key1"), user_id)["credential"]
    server.admin.respond("POST", r"/v1/deactivate/.*", 500, {"errcode": "M_UNKNOWN"})
    with pytest.raises(AdminApiError):
        deactivate(server, credential)
    assert not server.api.users[user_id].deactivated
    server.admin.responses.clear()
    assert deactivate(server, credential) == {"v": 1}
    assert server.api.users[user_id].deactivated
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_deactivations") == [(0,)]


def test_the_sweep_finishes_an_interrupted_deactivation(server: Server) -> None:
    auth = server.auth
    assert isinstance(auth, AuthService)
    heard = listen_for_deactivations(server)
    user_id = email_account(server)
    # The call reached Synapse, then the process stopped before the module's own part.
    resolve(auth.deactivation.marks.mark(user_id))
    resolve(server.module.ctx.admin.deactivate(user_id, erase=True))
    server.run_sweep()
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_identities") == [(1,)]  # too early
    server.api.clock.advance(SWEEP_AFTER_MS)
    server.run_sweep()
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_identities") == [(0,)]
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_deactivations") == [(0,)]
    assert heard == [user_id]


def test_the_sweep_keeps_the_address_of_a_suspended_account(server: Server) -> None:
    auth = server.auth
    assert isinstance(auth, AuthService)
    user_id = email_account(server)
    admin = server.module.ctx.admin
    resolve(admin.set_suspended(user_id, True))
    resolve(auth.deactivation.marks.mark(user_id))
    resolve(admin.deactivate(user_id, erase=True))
    server.api.clock.advance(SWEEP_AFTER_MS)
    server.run_sweep()
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_deactivations") == [(0,)]
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_identities") == [(1,)]


def test_the_sweep_drops_a_mark_synapse_never_followed(server: Server) -> None:
    auth = server.auth
    user_id = email_account(server)
    resolve(auth.deactivation.marks.mark(user_id))
    server.api.clock.advance(SWEEP_AFTER_MS)
    server.run_sweep()
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_deactivations") == [(1,)]
    server.api.clock.advance(GIVE_UP_MS)
    server.run_sweep()
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_deactivations") == [(0,)]
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_identities") == [(1,)]
    assert not server.api.users[user_id].deactivated
