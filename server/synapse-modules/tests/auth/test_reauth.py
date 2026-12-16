# SPDX-License-Identifier: AGPL-3.0-only
"""The second verification: reauth/start, reauth/verify and the Matrix auth type."""

from __future__ import annotations

import logging
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode, make_server, seed_of
from usir_synapse.auth.codes import CODE_TTL_MS
from usir_synapse.auth.reauth import CREDENTIAL_TTL_MS, KEY_TTL_MS, UIA_FIELDS, UIA_TYPE
from usir_synapse.auth.service import RESEND_AFTER_MS
from usir_synapse.common import signing
from usir_synapse.common.testing import resolve

ALICE = "alice@example.org"
BOB = "bob@example.org"
SESSION = "uia-session-1"


@pytest.fixture
def server() -> Server:
    return make_server(email=True)


def refused(server: Server, path: str, body: Any) -> tuple[int, str]:
    error = server.fails("POST", path, body)
    return error.code, errcode(error)


def account(server: Server, email: str = ALICE) -> tuple[str, str]:
    """A new email account with one device: its ID and access token."""
    result = server.email_login(email)
    token = server.matrix_login(result)
    server.api.clock.advance(RESEND_AFTER_MS)  # the next code to this address may go
    return str(result["user_id"]), token


def key_account(server: Server, key_id: str = "key1") -> str:
    result = server.key_login(seed_of(key_id))
    server.matrix_login(result)
    return str(result["user_id"])


def start_email(server: Server, email: str, **fields: Any) -> dict[str, Any]:
    return server.reauth_start(fields.pop("purpose", "deactivate"), "email", email=email, **fields)


def verify_code(server: Server, reauth_id: str, code: str) -> dict[str, Any]:
    return server.post("/auth/reauth/verify", {"v": 1, "reauth_id": reauth_id, "code": code})


# -- email -----------------------------------------------------------------------------


def test_an_email_code_gives_a_credential_for_the_account(server: Server) -> None:
    user_id, _ = account(server)
    started = start_email(server, ALICE)
    assert set(started) == {"v", "reauth_id", "method", "expires_ts", "resend_after_ms"}
    assert started["method"] == "email"
    assert started["expires_ts"] == server.api.clock.now_ms + CODE_TTL_MS
    assert started["resend_after_ms"] == RESEND_AFTER_MS
    answer = verify_code(server, started["reauth_id"], server.mailer.code(ALICE))
    assert set(answer) == {"v", "credential", "expires_ts", "user_id"}
    assert answer["user_id"] == user_id
    assert answer["expires_ts"] == server.api.clock.now_ms + CREDENTIAL_TTL_MS
    assert len(signing.b64url_decode(answer["credential"])) == 32


def test_the_email_says_what_the_code_confirms(server: Server) -> None:
    user_id, _ = account(server)
    start_email(server, ALICE)
    mail = server.mailer.to(ALICE)[-1]
    assert "二次验证码" in mail.subject and "confirmation code" in mail.subject
    assert "注销账号" in mail.text and "delete your account" in mail.text
    assert "hs1.usir.test" in mail.text
    server.api.clock.advance(RESEND_AFTER_MS)
    start_email(server, ALICE, purpose="matrix_uia", user_id=user_id, uia_session=SESSION)
    mail = server.mailer.to(ALICE)[-1]
    assert "移除登录设备或重置加密身份" in mail.text
    assert "remove a signed-in device" in mail.text
    assert "注销" not in mail.text


def test_a_code_goes_to_any_address_and_the_answer_looks_the_same(server: Server) -> None:
    alice, _ = account(server)
    account(server, BOB)
    shapes = []
    # The account's own address, another account's address, an address without one.
    for email in (ALICE, BOB, "nobody@example.org"):
        started = server.reauth_start("deactivate", "email", email=email, user_id=alice)
        shapes.append(sorted(started))
        assert server.mailer.to(email)
    assert shapes[0] == shapes[1] == shapes[2]


def test_the_address_must_belong_to_the_named_account(server: Server) -> None:
    alice, _ = account(server)
    account(server, BOB)
    started = server.reauth_start("deactivate", "email", email=BOB, user_id=alice)
    body = {"v": 1, "reauth_id": started["reauth_id"], "code": server.mailer.code(BOB)}
    assert refused(server, "/auth/reauth/verify", body) == (403, "USIR_AUTH_REAUTH_WRONG_ACCOUNT")
    # That ends the verification.
    assert refused(server, "/auth/reauth/verify", body) == (400, "USIR_AUTH_CODE_EXPIRED")


def test_an_address_without_an_account(server: Server) -> None:
    started = start_email(server, "nobody@example.org")
    body = {
        "v": 1,
        "reauth_id": started["reauth_id"],
        "code": server.mailer.code("nobody@example.org"),
    }
    assert refused(server, "/auth/reauth/verify", body) == (403, "USIR_AUTH_REAUTH_WRONG_ACCOUNT")
    assert list(server.api.users) == ["@usir-service:hs1.usir.test"]  # nothing registered


def test_wrong_codes_and_expiry(server: Server) -> None:
    account(server)
    started = start_email(server, ALICE)
    code = server.mailer.code(ALICE)
    wrong = f"{(int(code) + 1) % 10**6:06d}"
    error = server.fails(
        "POST", "/auth/reauth/verify", {"v": 1, "reauth_id": started["reauth_id"], "code": wrong}
    )
    assert (error.code, errcode(error)) == (400, "USIR_AUTH_CODE_INVALID")
    assert error.error_dict(None)["attempts_left"] == 4
    server.api.clock.advance(CODE_TTL_MS)
    body = {"v": 1, "reauth_id": started["reauth_id"], "code": code}
    assert refused(server, "/auth/reauth/verify", body) == (400, "USIR_AUTH_CODE_EXPIRED")


def test_a_code_works_once(server: Server) -> None:
    account(server)
    started = start_email(server, ALICE)
    body = {"v": 1, "reauth_id": started["reauth_id"], "code": server.mailer.code(ALICE)}
    server.post("/auth/reauth/verify", body)
    assert refused(server, "/auth/reauth/verify", body) == (400, "USIR_AUTH_CODE_EXPIRED")


def test_codes_of_login_and_of_the_second_verification_do_not_mix(server: Server) -> None:
    account(server)
    started = start_email(server, ALICE)
    code = server.mailer.code(ALICE)
    # A second-verification code does not log in...
    body = {"v": 1, "session_id": started["reauth_id"], "code": code}
    assert refused(server, "/auth/email/verify", body) == (400, "USIR_AUTH_CODE_EXPIRED")
    # ...and a login code does not verify again.
    server.api.clock.advance(RESEND_AFTER_MS)
    login = server.email_start(ALICE)
    body = {"v": 1, "reauth_id": login["session_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/reauth/verify", body) == (400, "USIR_AUTH_CODE_EXPIRED")
    # Both still work where they belong.
    verify_code(server, started["reauth_id"], code)


def test_starting_needs_a_puzzle_and_shares_the_sending_limits(server: Server) -> None:
    user_id, _ = account(server)
    body = {"v": 1, "purpose": "deactivate", "method": "email", "address": ALICE}
    assert refused(server, "/auth/reauth/start", body) == (400, "USIR_AUTH_CHALLENGE_REQUIRED")
    server.email_start(ALICE)  # a login code: the next one to this address waits a minute
    body["challenge"] = server.challenge("email")
    assert refused(server, "/auth/reauth/start", body) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    server.api.clock.advance(RESEND_AFTER_MS)
    assert start_email(server, ALICE, user_id=user_id)["method"] == "email"


def test_a_failed_delivery(server: Server) -> None:
    account(server)
    server.mailer.fail = 1
    body = {
        "v": 1,
        "purpose": "deactivate",
        "method": "email",
        "address": ALICE,
        "challenge": server.challenge("email"),
    }
    assert refused(server, "/auth/reauth/start", body) == (502, "USIR_AUTH_DELIVERY_FAILED")


def test_a_deactivated_account_cannot_verify_again(server: Server) -> None:
    user_id, _ = account(server)
    resolve(server.module.ctx.admin.deactivate(user_id))  # by the operator
    started = start_email(server, ALICE)
    body = {"v": 1, "reauth_id": started["reauth_id"], "code": server.mailer.code(ALICE)}
    assert refused(server, "/auth/reauth/verify", body) == (403, "M_USER_DEACTIVATED")


# -- key identities ----------------------------------------------------------------------


def test_a_key_signature_gives_a_credential(server: Server) -> None:
    user_id = key_account(server)
    started = server.reauth_start("deactivate", "key", user_id=user_id)
    assert set(started) == {"v", "reauth_id", "method", "expires_ts"}
    assert started["expires_ts"] == server.api.clock.now_ms + KEY_TTL_MS
    assert len(signing.b64url_decode(started["reauth_id"])) == 32
    body = {
        "v": 1,
        "reauth_id": started["reauth_id"],
        "signature": server.reauth_signature(seed_of("key1"), started["reauth_id"]),
    }
    answer = server.post("/auth/reauth/verify", body)
    assert answer["user_id"] == user_id
    # Once only.
    assert refused(server, "/auth/reauth/verify", body) == (401, "USIR_AUTH_KEY_SIGNATURE_INVALID")


def test_key_signatures_that_do_not_verify(server: Server) -> None:
    user_id = key_account(server)
    key_account(server, "key2")
    started = server.reauth_start("deactivate", "key", user_id=user_id)
    reauth_id = started["reauth_id"]
    login_challenge = server.post("/auth/key/challenge", {"v": 1})["challenge"]
    for signature in (
        server.reauth_signature(seed_of("key2"), reauth_id),  # another account's key
        server.reauth_signature(seed_of("key1"), login_challenge),  # a login challenge
        server.reauth_signature(seed_of("key1"), reauth_id, server_name="hs2.usir.test"),
        server.reauth_signature(seed_of("key1"), reauth_id, ts=server.api.clock.now_ms - 3_600_000),
        {"v": 1},
    ):
        body = {"v": 1, "reauth_id": reauth_id, "signature": signature}
        assert refused(server, "/auth/reauth/verify", body) == (
            401,
            "USIR_AUTH_KEY_SIGNATURE_INVALID",
        )
    # None of them used the verification up.
    body = {
        "v": 1,
        "reauth_id": reauth_id,
        "signature": server.reauth_signature(seed_of("key1"), reauth_id),
    }
    assert server.post("/auth/reauth/verify", body)["user_id"] == user_id


def test_a_reauth_signature_is_no_login_answer(server: Server) -> None:
    user_id = key_account(server)
    started = server.reauth_start("deactivate", "key", user_id=user_id)
    seed = seed_of("key1")
    body = {
        "v": 1,
        "public_key": signing.b64url(signing.public_key_of(seed)),
        "signature": server.reauth_signature(seed, started["reauth_id"]),
    }
    assert refused(server, "/auth/key/verify", body) == (401, "USIR_AUTH_KEY_SIGNATURE_INVALID")


def test_key_verifications_expire(server: Server) -> None:
    user_id = key_account(server)
    started = server.reauth_start("deactivate", "key", user_id=user_id)
    server.api.clock.advance(KEY_TTL_MS)
    body = {
        "v": 1,
        "reauth_id": started["reauth_id"],
        "signature": server.reauth_signature(seed_of("key1"), started["reauth_id"]),
    }
    assert refused(server, "/auth/reauth/verify", body) == (401, "USIR_AUTH_KEY_SIGNATURE_INVALID")


def test_an_account_that_is_no_key_identity(server: Server) -> None:
    user_id, _ = account(server)
    started = server.reauth_start("deactivate", "key", user_id=user_id)
    body = {
        "v": 1,
        "reauth_id": started["reauth_id"],
        "signature": server.reauth_signature(seed_of("key1"), started["reauth_id"]),
    }
    assert refused(server, "/auth/reauth/verify", body) == (401, "USIR_AUTH_KEY_SIGNATURE_INVALID")


# -- the request bodies --------------------------------------------------------------------


@pytest.mark.parametrize(
    ("fields", "expected"),
    [
        (
            {"purpose": "matrix_uia", "method": "key", "user_id": "@k:hs1.usir.test"},
            "M_MISSING_PARAM",
        ),
        ({"purpose": "matrix_uia", "method": "key", "uia_session": SESSION}, "M_MISSING_PARAM"),
        (
            {
                "purpose": "deactivate",
                "method": "key",
                "user_id": "@k:hs1.usir.test",
                "uia_session": SESSION,
            },
            "M_INVALID_PARAM",
        ),
        ({"purpose": "deactivate", "method": "key"}, "M_MISSING_PARAM"),
        (
            {"purpose": "deactivate", "method": "key", "user_id": "@k:hs2.usir.test"},
            "M_INVALID_PARAM",
        ),
        ({"purpose": "deactivate", "method": "key", "user_id": "k"}, "M_INVALID_PARAM"),
        ({"purpose": "login", "method": "key", "user_id": "@k:hs1.usir.test"}, "M_INVALID_PARAM"),
        ({"purpose": "deactivate", "method": "password"}, "M_INVALID_PARAM"),
        ({"purpose": "deactivate", "method": "email"}, "M_MISSING_PARAM"),
        (
            {"purpose": "deactivate", "method": "email", "address": "not an address"},
            "M_INVALID_PARAM",
        ),
        (
            {"purpose": "deactivate", "method": "phone", "address": "+64210000000"},
            "USIR_AUTH_METHOD_DISABLED",
        ),
        ({"purpose": "deactivate", "method": "google"}, "USIR_AUTH_METHOD_DISABLED"),
    ],
)
def test_bad_start_bodies(server: Server, fields: dict[str, Any], expected: str) -> None:
    error = server.fails("POST", "/auth/reauth/start", {"v": 1, **fields})
    assert errcode(error) == expected


def test_email_is_off_without_its_settings() -> None:
    server = make_server()
    body = {"v": 1, "purpose": "deactivate", "method": "email", "address": ALICE}
    assert refused(server, "/auth/reauth/start", body) == (403, "USIR_AUTH_METHOD_DISABLED")


@pytest.mark.parametrize(
    "body",
    [
        {"v": 1},
        {"v": 1, "reauth_id": ""},
        {"v": 1, "reauth_id": "x" * 65},
        {"reauth_id": "abc"},
    ],
)
def test_bad_verify_bodies(server: Server, body: dict[str, Any]) -> None:
    assert server.fails("POST", "/auth/reauth/verify", body).code == 400


def test_a_verification_of_the_other_method(server: Server) -> None:
    user_id = key_account(server)
    started = server.reauth_start("deactivate", "key", user_id=user_id)
    body = {"v": 1, "reauth_id": started["reauth_id"], "code": "123456"}
    error = server.fails("POST", "/auth/reauth/verify", body)
    assert (error.code, errcode(error)) == (401, "USIR_AUTH_KEY_SIGNATURE_INVALID")


# -- Matrix user-interactive auth -------------------------------------------------------------


def test_the_auth_type_is_registered(server: Server) -> None:
    fields, _ = server.api.auth_checkers[UIA_TYPE]
    assert (
        (UIA_TYPE, fields)
        == ("org.usir.reauth", UIA_FIELDS)
        == ("org.usir.reauth", ("credential", "session"))
    )


def uia_credential(server: Server, user_id: str, session: str = SESSION) -> str:
    answer = server.reauth_key(seed_of("key1"), user_id, "matrix_uia", uia_session=session)
    return str(answer["credential"])


def test_a_credential_passes_one_uia_stage_of_its_session(server: Server) -> None:
    user_id = key_account(server)
    credential = uia_credential(server, user_id)
    assert server.uia(user_id, credential, SESSION) == user_id
    with pytest.raises(SynapseError) as raised:
        server.uia(user_id, credential, SESSION)  # used up
    assert raised.value.code == 401


def test_a_credential_is_bound_to_its_session_account_and_purpose(server: Server) -> None:
    user_id = key_account(server)
    other = key_account(server, "key2")
    credential = uia_credential(server, user_id)
    attempts = [
        lambda: server.uia(user_id, credential, "another-session"),
        lambda: server.uia(other, credential, SESSION),
        lambda: server.uia(
            user_id, credential, SESSION, identifier={"type": "m.id.user", "user": other}
        ),
    ]
    for attempt in attempts:
        with pytest.raises(SynapseError):
            attempt()
    # A credential for deactivation is no UIA credential.
    deactivate = server.reauth_key(seed_of("key1"), user_id)["credential"]
    with pytest.raises(SynapseError) as raised:
        server.uia(user_id, deactivate, SESSION)
    assert raised.value.code == 401
    # The refusals above did not use it up.
    assert server.uia(user_id, credential, SESSION) == user_id


def test_the_localpart_names_the_account_too(server: Server) -> None:
    user_id = key_account(server)
    credential = uia_credential(server, user_id)
    localpart = user_id[1:].split(":")[0]
    identifier = {"type": "m.id.user", "user": localpart}
    assert server.uia(user_id, credential, SESSION, identifier=identifier) == user_id


def test_uia_needs_the_session_and_the_credential(server: Server) -> None:
    user_id = key_account(server)
    credential = uia_credential(server, user_id)
    for auth in (
        {
            "type": UIA_TYPE,
            "credential": credential,
            "identifier": {"type": "m.id.user", "user": user_id},
        },
        {
            "type": UIA_TYPE,
            "session": SESSION,
            "identifier": {"type": "m.id.user", "user": user_id},
        },
    ):
        with pytest.raises(SynapseError) as raised:
            resolve(server.api.user_interactive_auth(user_id, auth))
        assert raised.value.code == 400
    for auth in (
        {
            "type": UIA_TYPE,
            "session": SESSION,
            "credential": 1,
            "identifier": {"type": "m.id.user", "user": user_id},
        },
        {
            "type": UIA_TYPE,
            "session": ["x"],
            "credential": credential,
            "identifier": {"type": "m.id.user", "user": user_id},
        },
    ):
        with pytest.raises(SynapseError) as raised:
            resolve(server.api.user_interactive_auth(user_id, auth))
        assert raised.value.code == 401


def test_credentials_expire(server: Server) -> None:
    user_id = key_account(server)
    credential = uia_credential(server, user_id)
    server.api.clock.advance(CREDENTIAL_TTL_MS)
    with pytest.raises(SynapseError):
        server.uia(user_id, credential, SESSION)


def test_a_credential_never_logs_in(server: Server) -> None:
    user_id = key_account(server)
    devices = server.api.devices(user_id)
    credential = uia_credential(server, user_id)
    submission = {
        "type": UIA_TYPE,
        "session": SESSION,
        "credential": credential,
        "identifier": {"type": "m.id.user", "user": user_id},
    }
    with pytest.raises(SynapseError) as raised:
        resolve(server.api.module_type_login(submission, device_id="STOLEN"))
    assert (raised.value.code, errcode(raised.value)) == (403, "USIR_AUTH_LOGIN_NOT_ALLOWED")
    assert server.api.devices(user_id) == devices


def test_an_email_account_passes_uia_too(server: Server) -> None:
    user_id, _ = account(server)
    answer = server.reauth_email(ALICE, "matrix_uia", user_id=user_id, uia_session=SESSION)
    assert server.uia(user_id, answer["credential"], SESSION) == user_id


# -- what is kept -------------------------------------------------------------------------


def test_only_hashes_are_stored(server: Server) -> None:
    user_id, _ = account(server)
    started = start_email(server, ALICE, purpose="matrix_uia", user_id=user_id, uia_session=SESSION)
    code = server.mailer.code(ALICE)
    credential = verify_code(server, started["reauth_id"], code)["credential"]
    server.api.clock.advance(RESEND_AFTER_MS)
    pending = start_email(server, ALICE, purpose="matrix_uia", user_id=user_id, uia_session=SESSION)
    dump = "\n".join(server.api.db.conn.iterdump())
    for secret in (started["reauth_id"], pending["reauth_id"], code, credential, SESSION, ALICE):
        assert secret not in dump


def test_the_sweep_removes_what_expired(server: Server) -> None:
    user_id = key_account(server)
    server.reauth_start("deactivate", "key", user_id=user_id)
    uia_credential(server, user_id)
    db = server.api.db
    assert db.query("SELECT COUNT(*) FROM usir_auth_reauth") == [(1,)]
    assert db.query("SELECT COUNT(*) FROM usir_auth_reauth_credentials") == [(1,)]
    server.api.clock.advance(CREDENTIAL_TTL_MS)
    server.run_sweep()
    assert db.query("SELECT COUNT(*) FROM usir_auth_reauth") == [(0,)]
    assert db.query("SELECT COUNT(*) FROM usir_auth_reauth_credentials") == [(0,)]


def test_logs_carry_no_code_or_credential(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG)
    user_id, _ = account(server)
    started = start_email(server, ALICE, purpose="matrix_uia", user_id=user_id, uia_session=SESSION)
    code = server.mailer.code(ALICE)
    credential = verify_code(server, started["reauth_id"], code)["credential"]
    server.uia(user_id, credential, SESSION)
    for secret in (ALICE, code, credential, started["reauth_id"], SESSION, user_id):
        assert secret not in caplog.text
