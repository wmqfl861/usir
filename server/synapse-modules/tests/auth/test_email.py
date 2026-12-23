# SPDX-License-Identifier: AGPL-3.0-only
"""Registering and logging in with an email code, through the routes."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import ADDRESS, IDENTITY_KEY, Server, errcode, make_server
from usir_synapse.auth.codes import CODE_TTL_MS, MAX_ATTEMPTS
from usir_synapse.auth.identities import IdentityKey
from usir_synapse.auth.ids import REGULAR_LOCALPART_RE
from usir_synapse.auth.service import RESEND_AFTER_MS
from usir_synapse.common.testing import resolve

ALICE = "alice@example.org"
BOB = "bob@example.org"


@pytest.fixture
def server() -> Server:
    return make_server(email=True)


def refused(server: Server, path: str, body: Any, **kwargs: Any) -> tuple[int, str, dict[str, Any]]:
    error = server.fails("POST", path, body, **kwargs)
    fields = {k: v for k, v in error.error_dict(None).items() if k not in ("errcode", "error")}
    return error.code, errcode(error), fields


def start_body(server: Server, email: str, **extra: Any) -> dict[str, Any]:
    return {"v": 1, "address": email, "challenge": server.challenge("email"), **extra}


def wrong(code: str) -> str:
    return f"{(int(code) + 1) % 10**6:06d}"


# -- the happy paths ---------------------------------------------------------------


def test_a_new_address_registers_then_logs_in(server: Server) -> None:
    started = server.email_start(ALICE)
    assert set(started) == {"v", "session_id", "expires_ts", "resend_after_ms"}
    assert started["expires_ts"] == server.api.clock.now_ms + CODE_TTL_MS
    assert started["resend_after_ms"] == RESEND_AFTER_MS
    (mail,) = server.mailer.sent
    assert mail.to == ALICE
    result = server.email_verify(started["session_id"], server.mailer.code(ALICE))
    assert result["new_account"] is True
    assert result["takeover_required"] is False
    localpart = result["user_id"][1:].split(":")[0]
    assert REGULAR_LOCALPART_RE.fullmatch(localpart)
    token = server.matrix_login(result)
    assert server.api.access_tokens[token][0] == result["user_id"]

    server.api.clock.advance(RESEND_AFTER_MS)
    again = server.email_login(ALICE)
    assert again["user_id"] == result["user_id"]
    assert again["new_account"] is False
    assert again["takeover_required"] is True  # the first device is still logged in


def test_addresses_are_compared_in_their_normal_form(server: Server) -> None:
    first = server.email_login("Alice@Example.ORG")
    assert server.mailer.sent[0].to == ALICE
    server.api.clock.advance(RESEND_AFTER_MS)
    assert server.email_login(f"  {ALICE} ")["user_id"] == first["user_id"]


def test_different_addresses_get_different_accounts(server: Server) -> None:
    assert server.email_login(ALICE)["user_id"] != server.email_login(BOB)["user_id"]


def test_a_right_code_works_once(server: Server) -> None:
    started = server.email_start(ALICE)
    code = server.mailer.code(ALICE)
    server.email_verify(started["session_id"], code)
    body = {"v": 1, "session_id": started["session_id"], "code": code}
    assert refused(server, "/auth/email/verify", body) == (400, "USIR_AUTH_CODE_EXPIRED", {})


def test_wrong_codes(server: Server) -> None:
    started = server.email_start(ALICE)
    code = server.mailer.code(ALICE)
    body = {"v": 1, "session_id": started["session_id"], "code": wrong(code)}
    for left in range(MAX_ATTEMPTS - 1, -1, -1):
        assert refused(server, "/auth/email/verify", body) == (
            400,
            "USIR_AUTH_CODE_INVALID",
            {"attempts_left": left},
        )
    body["code"] = code
    assert refused(server, "/auth/email/verify", body)[1] == "USIR_AUTH_CODE_EXPIRED"


def test_codes_expire(server: Server) -> None:
    started = server.email_start(ALICE)
    server.api.clock.advance(CODE_TTL_MS)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/email/verify", body)[1] == "USIR_AUTH_CODE_EXPIRED"


def test_an_earlier_code_stays_valid_after_a_resend(server: Server) -> None:
    first = server.email_start(ALICE)
    first_code = server.mailer.code(ALICE)
    server.api.clock.advance(RESEND_AFTER_MS)
    server.email_start(ALICE)
    assert server.email_verify(first["session_id"], first_code)["new_account"] is True


# -- nothing tells whether an address has an account -------------------------------


def test_starting_looks_the_same_with_and_without_an_account(server: Server) -> None:
    server.email_login(ALICE)
    known = server.email_start(BOB.replace("bob", "carol"))
    server.api.clock.advance(RESEND_AFTER_MS)
    unknown = server.email_start(ALICE)
    assert set(known) == set(unknown)
    assert known["resend_after_ms"] == unknown["resend_after_ms"]


@pytest.mark.parametrize(
    ("tunables", "expected"),
    [
        (
            {"auth.registration_email": False},
            (403, "USIR_AUTH_METHOD_DISABLED", {"method": "email"}),
        ),
        ({"auth.invite_code_required": True}, (403, "USIR_AUTH_INVITE_CODE_REQUIRED", {})),
    ],
)
def test_registration_rules_apply_once_the_address_is_proven(
    tunables: dict[str, Any], expected: tuple[int, str, dict[str, Any]]
) -> None:
    server = make_server(email=True)
    existing = server.email_login(ALICE)
    resolve(server.module.ctx.tunables.update(tunables))
    # Starting is accepted for an address without an account too ...
    started = server.email_start(BOB)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(BOB)}
    # ... and only the verified holder learns that it cannot register.
    assert refused(server, "/auth/email/verify", body) == expected
    # Existing accounts log in as before.
    server.api.clock.advance(RESEND_AFTER_MS)
    assert server.email_login(ALICE)["user_id"] == existing["user_id"]


def test_server_info_lists_email_when_configured(server: Server) -> None:
    status, info = server.request("GET", "/server_info")
    assert status == 200
    registration = info["registration"]
    assert registration["login_methods"] == ["email", "key"]
    assert registration["methods"] == ["email", "key"]
    assert set(registration["challenge"]) == {"email", "key"}
    resolve(server.module.ctx.tunables.update({"auth.registration_email": False}))
    registration = server.request("GET", "/server_info")[1]["registration"]
    assert registration["methods"] == ["key"]
    assert registration["login_methods"] == ["email", "key"]


def test_without_email_settings_the_method_is_off() -> None:
    server = make_server()
    body = {"v": 1, "address": ALICE, "challenge": {"challenge_id": "x", "solution": "AA"}}
    assert refused(server, "/auth/email/start", body) == (
        403,
        "USIR_AUTH_METHOD_DISABLED",
        {"method": "email"},
    )
    puzzle = server.fails("POST", "/auth/challenge", {"v": 1, "method": "email"})
    assert errcode(puzzle) == "USIR_AUTH_METHOD_DISABLED"
    registration = server.request("GET", "/server_info")[1]["registration"]
    assert "email" not in registration["login_methods"]


# -- invite codes -------------------------------------------------------------------------


def test_an_invite_code_is_checked_at_the_start_and_used_at_registration() -> None:
    server = make_server(email=True, tunables={"auth.invite_code_required": True})
    invite = resolve(server.auth.invites.create(max_uses=1, expires_ts=None))
    bad = start_body(server, ALICE, invite_code="ZZZZ-ZZZZ-ZZZZ")
    assert refused(server, "/auth/email/start", bad)[1] == "USIR_AUTH_INVITE_CODE_INVALID"
    result = server.email_login(ALICE, invite_code=invite.code)
    assert result["new_account"] is True
    assert resolve(server.auth.invites.get(invite.code)).uses == 1
    # Logging in to the account needs no invite code.
    server.api.clock.advance(RESEND_AFTER_MS)
    assert server.email_login(ALICE)["new_account"] is False


def test_an_invite_code_used_up_meanwhile() -> None:
    server = make_server(email=True, tunables={"auth.invite_code_required": True})
    invite = resolve(server.auth.invites.create(max_uses=1, expires_ts=None))
    started = server.email_start(ALICE, invite_code=invite.code)
    server.email_login(BOB, invite_code=invite.code)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/email/verify", body)[1] == "USIR_AUTH_INVITE_CODE_INVALID"


# -- proof of work and limits ------------------------------------------------------------------


def test_every_code_request_needs_a_solved_puzzle(server: Server) -> None:
    body: dict[str, Any] = {"v": 1, "address": ALICE}
    assert refused(server, "/auth/email/start", body)[1] == "USIR_AUTH_CHALLENGE_REQUIRED"
    body["challenge"] = {"challenge_id": "nope", "solution": "AA"}
    assert refused(server, "/auth/email/start", body)[1] == "USIR_AUTH_CHALLENGE_INVALID"
    answer = server.challenge("key")
    body["challenge"] = answer
    assert refused(server, "/auth/email/start", body)[1] == "USIR_AUTH_CHALLENGE_INVALID"
    assert server.mailer.sent == []


def test_resending_waits_a_minute(server: Server) -> None:
    server.email_start(ALICE)
    code, name, fields = refused(server, "/auth/email/start", start_body(server, ALICE))
    assert (code, name) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    assert 0 < fields["retry_in_ms"] <= RESEND_AFTER_MS
    server.api.clock.advance(fields["retry_in_ms"])
    server.email_start(ALICE)
    assert len(server.mailer.to(ALICE)) == 2


def test_ten_codes_a_day_per_address(server: Server) -> None:
    for i in range(10):
        server.email_start(ALICE, address=f"198.51.100.{i}")
        server.api.clock.advance(RESEND_AFTER_MS)
    error = refused(server, "/auth/email/start", start_body(server, ALICE))
    assert error[1] == "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED"
    assert error[2]["retry_in_ms"] > RESEND_AFTER_MS


def test_ten_codes_an_hour_per_client_address(server: Server) -> None:
    for i in range(10):
        server.email_start(f"user{i}@example.org")
    error = refused(server, "/auth/email/start", start_body(server, "user10@example.org"))
    assert error[1] == "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED"
    # Another client address is not affected.
    server.email_start("user10@example.org", address="198.51.100.20")


def test_registrations_per_address_are_limited_and_keep_the_code() -> None:
    server = make_server(email=True, tunables={"auth.registrations_per_hour": 1})
    server.email_login(ALICE)
    started = server.email_start(BOB)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(BOB)}
    status, name, _ = refused(server, "/auth/email/verify", body)
    assert (status, name) == (429, "M_LIMIT_EXCEEDED")
    # From another network the same, still valid, code registers.
    result = server.post("/auth/email/verify", body, address="198.51.100.30")
    assert result["new_account"] is True


def test_a_failed_delivery_leaves_no_session(server: Server) -> None:
    server.mailer.fail = 1
    status, name, _ = refused(server, "/auth/email/start", start_body(server, ALICE))
    assert (status, name) == (502, "USIR_AUTH_DELIVERY_FAILED")
    assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_code_sessions") == [(0,)]


# -- bodies --------------------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        ({"v": 1}, "M_MISSING_PARAM"),
        ({"v": 1, "address": "not-an-address"}, "M_INVALID_PARAM"),
        ({"v": 1, "address": 5}, "M_INVALID_PARAM"),
        ({"v": 1, "address": "a" * 321}, "M_INVALID_PARAM"),
        ({"v": 2, "address": ALICE}, "M_INVALID_PARAM"),
    ],
)
def test_bad_start_bodies(server: Server, body: dict[str, Any], expected: str) -> None:
    error = server.fails("POST", "/auth/email/start", body)
    assert errcode(error) == expected
    assert "not-an-address" not in str(error.msg)


@pytest.mark.parametrize(
    "body",
    [
        {"v": 1, "session_id": "x"},
        {"v": 1, "code": "123456"},
        {"v": 1, "session_id": "x", "code": "12345"},
        {"v": 1, "session_id": "x", "code": "1234567"},
        {"v": 1, "session_id": "x", "code": "12345a"},
        {"v": 1, "session_id": "x", "code": 123456},
    ],
)
def test_bad_verify_bodies(server: Server, body: dict[str, Any]) -> None:
    assert errcode(server.fails("POST", "/auth/email/verify", body)) in (
        "M_MISSING_PARAM",
        "M_INVALID_PARAM",
    )


# -- accounts ------------------------------------------------------------------------------------


def test_a_deactivated_account_cannot_log_in_or_register_again(server: Server) -> None:
    result = server.email_login(ALICE)
    server.api.users[result["user_id"]].deactivated = True
    server.api.clock.advance(RESEND_AFTER_MS)
    started = server.email_start(ALICE)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/email/verify", body)[:2] == (403, "M_USER_DEACTIVATED")


def test_an_interrupted_registration_is_finished(server: Server) -> None:
    server.api.register_user_error = SynapseError(500, "database went away")
    started = server.email_start(ALICE)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/email/verify", body)[0] == 500
    # The code is used up, but the claim was released: a new code registers.
    digest = IdentityKey.parse(IDENTITY_KEY).digest("email", ALICE)
    assert resolve(server.auth.identities.owner("email", digest)) is None
    assert refused(server, "/auth/email/verify", body)[1] == "USIR_AUTH_CODE_EXPIRED"
    server.api.register_user_error = None
    server.api.clock.advance(RESEND_AFTER_MS)
    assert server.email_login(ALICE)["new_account"] is True


def test_a_claimed_identity_without_its_account_registers_that_account(server: Server) -> None:
    digest = IdentityKey.parse(IDENTITY_KEY).digest("email", ALICE)
    user_id = server.api.get_qualified_user_id("uaaaaaaaaaaaaaaaa")
    resolve(server.auth.identities.claim("email", digest, user_id))
    result = server.email_login(ALICE)
    assert (result["user_id"], result["new_account"]) == (user_id, True)
    assert user_id in server.api.users


def test_a_concurrent_registration_of_the_same_address_logs_in(server: Server) -> None:
    digest = IdentityKey.parse(IDENTITY_KEY).digest("email", ALICE)
    winner = server.api.get_qualified_user_id("ubbbbbbbbbbbbbbbb")
    real_owner = server.auth.identities.owner

    async def owner_then_lose_the_race(kind: str, value: str) -> str | None:
        found = await real_owner(kind, value)
        if found is None:  # someone else claims and registers in between
            await server.auth.identities.claim(kind, value, winner)
            await server.api.register_user("ubbbbbbbbbbbbbbbb")
        return found

    server.auth.identities.owner = owner_then_lose_the_race  # type: ignore[method-assign]
    result = server.email_login(ALICE)
    assert (result["user_id"], result["new_account"]) == (winner, False)
    assert resolve(real_owner("email", digest)) == winner
    assert [u for u in server.api.users if REGULAR_LOCALPART_RE.fullmatch(u[1:].split(":")[0])] == [
        winner
    ]


def test_a_registration_that_is_finished_and_fails_keeps_the_claim(server: Server) -> None:
    """The account may be there by now: letting go of the address would lock its owner out."""
    digest = IdentityKey.parse(IDENTITY_KEY).digest("email", ALICE)
    user_id = server.api.get_qualified_user_id("uaaaaaaaaaaaaaaaa")
    resolve(server.auth.identities.claim("email", digest, user_id))
    server.api.register_user_error = SynapseError(500, "database went away")
    started = server.email_start(ALICE)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/email/verify", body)[0] == 500
    assert resolve(server.auth.identities.owner("email", digest)) == user_id


def test_logs_carry_no_address_or_code(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    import logging

    with caplog.at_level(logging.DEBUG):
        result = server.email_login(ALICE)
        server.matrix_login(result)
    assert ALICE not in caplog.text
    assert "example.org" not in caplog.text
    assert server.mailer.code(ALICE) not in caplog.text


def test_the_client_address_is_not_kept(server: Server) -> None:
    server.email_login(ALICE)
    dump = "\n".join(server.api.db.conn.iterdump())
    assert ADDRESS not in dump


def test_a_fresh_account_id_that_is_taken_is_never_logged_in_to(server: Server) -> None:
    server.api.register_user_error = SynapseError(400, "User ID already taken.", "M_USER_IN_USE")
    started = server.email_start(ALICE)
    body = {"v": 1, "session_id": started["session_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/email/verify", body)[:2] == (400, "M_USER_IN_USE")
    digest = IdentityKey.parse(IDENTITY_KEY).digest("email", ALICE)
    assert resolve(server.auth.identities.owner("email", digest)) is None
    assert server.api.login_tokens == []
