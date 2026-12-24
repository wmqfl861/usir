# SPDX-License-Identifier: AGPL-3.0-only
"""The login passphrase: setting it, what asks for it, and guessing it."""

from __future__ import annotations

import logging
from typing import Any
from urllib.parse import quote

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode, make_server, seed_of
from usir_synapse.auth import login_guard
from usir_synapse.auth.codes import MAX_ATTEMPTS
from usir_synapse.auth.login_guard import (
    ATTEMPT_LIMIT,
    CHANGE_LIMIT,
    FIRST_WAIT_MS,
    FORGET_AFTER_MS,
    FREE_ATTEMPTS,
    HASH_PREFIX,
    MAX_WAIT_MS,
    hash_secret,
    matches,
    wait_after,
    weakness,
)
from usir_synapse.auth.service import CODE_VERIFY_LIMIT, RESEND_AFTER_MS
from usir_synapse.common.testing import resolve

ALICE = "alice@example.org"
NUMBER = "+8613800138000"
PASSPHRASE = "correct horse"
OTHER = "battery staple"
MINUTE = 60_000
SECOND = 1000
#: Long enough for another code check from the same address.
PACE_MS = int(SECOND / CODE_VERIFY_LIMIT.per_second)

REQUIRED = (401, "USIR_AUTH_LOGIN_GUARD_REQUIRED", {})
REAUTH_INVALID = (401, "USIR_AUTH_REAUTH_INVALID", {})


def invalid(retry_in_ms: int) -> tuple[int, str, dict[str, Any]]:
    return 401, "USIR_AUTH_LOGIN_GUARD_INVALID", {"retry_in_ms": retry_in_ms}


@pytest.fixture
def server() -> Server:
    return make_server(email=True)


class Account:
    """An email account with one device, and the ways to its passphrase."""

    def __init__(self, server: Server, email: str = ALICE) -> None:
        self.server, self.email = server, email
        result = server.email_login(email)
        self.user_id = str(result["user_id"])
        self.token = server.matrix_login(result)
        self.next_code()

    def next_code(self) -> None:
        """Wait until another code may go to the address."""
        self.server.api.clock.advance(RESEND_AFTER_MS)

    def state(self) -> dict[str, Any]:
        status, body = self.server.request("GET", "/auth/login_guard", token=self.token)
        assert status == 200 and body.pop("v") == 1
        return body

    def set(self, passphrase: Any, **fields: Any) -> None:
        body = {"v": 1, "passphrase": passphrase, **fields}
        answer = self.server.request("PUT", "/auth/login_guard", body, token=self.token)
        assert answer == (200, {"v": 1})

    def refused(self, method: str, **fields: Any) -> tuple[int, str, dict[str, Any]]:
        body = {"v": 1, **fields}
        return refusal(self.server, method, "/auth/login_guard", body, token=self.token)

    def credential(self, purpose: str = "login_guard", **fields: Any) -> str:
        self.next_code()
        fields.setdefault("user_id", self.user_id)
        return str(self.server.reauth_email(self.email, purpose, **fields)["credential"])

    def code(self) -> dict[str, Any]:
        """The body of a login with the right code, as often as it is sent."""
        self.next_code()
        started = self.server.email_start(self.email)
        code = self.server.mailer.code(self.email)
        return {"v": 1, "session_id": started["session_id"], "code": code}


def refusal(
    server: Server, method: str, path: str, body: Any, **kwargs: Any
) -> tuple[int, str, dict[str, Any]]:
    error = server.fails(method, path, body, **kwargs)
    fields = {k: v for k, v in error.error_dict(None).items() if k not in ("errcode", "error")}
    return error.code, errcode(error), fields


def login(server: Server, body: dict[str, Any], passphrase: Any = None) -> dict[str, Any]:
    """A login that goes through."""
    if passphrase is not None:
        body = {**body, "login_guard": passphrase}
    server.api.clock.advance(PACE_MS)
    return server.post("/auth/email/verify", body)


def attempts(server: Server) -> list[tuple[Any, ...]]:
    return server.api.db.query("SELECT wrong_attempts, retry_ts FROM usir_auth_login_guards")


def tries(server: Server, body: dict[str, Any], passphrase: str) -> tuple[int, str, dict[str, Any]]:
    """One refused login with ``passphrase``."""
    server.api.clock.advance(PACE_MS)
    return refusal(server, "POST", "/auth/email/verify", {**body, "login_guard": passphrase})


# -- logging in ----------------------------------------------------------------------------


def test_without_a_passphrase_nothing_changes(server: Server) -> None:
    alice = Account(server)
    assert alice.state() == {"available": True, "enabled": False}
    # One that is sent anyway is ignored.
    body = {**alice.code(), "login_guard": "whatever it is"}
    assert server.post("/auth/email/verify", body)["user_id"] == alice.user_id
    assert attempts(server) == []


def test_a_login_needs_the_passphrase(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    now = server.api.clock.now_ms
    assert alice.state() == {
        "available": True,
        "enabled": True,
        "set_ts": now,
        "wrong_attempts": 0,
    }
    body = alice.code()
    # One code is enough for all of these: the app asks for the passphrase in between.
    assert refusal(server, "POST", "/auth/email/verify", body) == REQUIRED
    assert tries(server, body, OTHER) == invalid(0)
    result = server.post("/auth/email/verify", {**body, "login_guard": PASSPHRASE})
    assert result["user_id"] == alice.user_id and result["new_account"] is False
    server.matrix_login(result)
    # Used up now, like any code.
    assert tries(server, body, PASSPHRASE) == (400, "USIR_AUTH_CODE_EXPIRED", {})


def test_a_phone_account_as_well() -> None:
    server = make_server(sms=True)
    result = server.phone_login(NUMBER)
    token = server.matrix_login(result)
    body = {"v": 1, "passphrase": PASSPHRASE}
    assert server.request("PUT", "/auth/login_guard", body, token=token) == (200, {"v": 1})
    server.api.clock.advance(RESEND_AFTER_MS)
    session = server.phone_start(NUMBER)["session_id"]
    login = {"v": 1, "session_id": session, "code": server.sms.code(NUMBER)}
    assert refusal(server, "POST", "/auth/phone/verify", login) == REQUIRED
    again = server.phone_verify(session, server.sms.code(NUMBER), login_guard=PASSPHRASE)
    assert again["user_id"] == result["user_id"]


def test_the_code_comes_first(server: Server) -> None:
    """Whoever does not hold the address learns nothing, and does not count."""
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()
    wrong = {**body, "code": f"{(int(body['code']) + 1) % 10**6:06d}"}
    for given in ({}, {"login_guard": PASSPHRASE}, {"login_guard": OTHER}):
        status, code, _ = refusal(server, "POST", "/auth/email/verify", {**wrong, **given})
        assert (status, code) == (400, "USIR_AUTH_CODE_INVALID")
    assert attempts(server) == [(0, 0)]


def test_asking_for_the_passphrase_does_not_use_up_the_code(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()
    for _ in range(2 * MAX_ATTEMPTS):
        server.api.clock.advance(PACE_MS)
        assert refusal(server, "POST", "/auth/email/verify", body) == REQUIRED
    assert server.post("/auth/email/verify", {**body, "login_guard": PASSPHRASE})


def test_a_registration_ignores_a_passphrase(server: Server) -> None:
    started = server.email_start("new@example.org")
    code = server.mailer.code("new@example.org")
    result = server.email_verify(started["session_id"], code, login_guard=PASSPHRASE)
    assert result["new_account"] is True
    assert attempts(server) == []


@pytest.mark.parametrize(
    ("chosen", "typed"),
    [
        ("correct horse", "  correct horse \n"),  # a keyboard's space
        ("ｃｏｒｒｅｃｔ　ｈｏｒｓｅ", "correct horse"),  # full-width letters and space
        ("caf\u00e9 au lait", "cafe\u0301 au lait"),  # é in one or two code points
        ("冬天的蓝色茶杯在窗台上", "冬天的蓝色茶杯在窗台上"),
    ],
)
def test_forms_of_the_same_passphrase(server: Server, chosen: str, typed: str) -> None:
    alice = Account(server)
    alice.set(chosen)
    assert login(server, alice.code(), typed)["user_id"] == alice.user_id


def test_upper_and_lower_case_differ(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    assert tries(server, alice.code(), PASSPHRASE.upper()) == invalid(0)


@pytest.mark.parametrize("given", ["", 12345678, ["x"], "x" * 257, "a\x00bcdefgh", "\ud83d" * 8])
def test_what_is_no_passphrase_is_a_bad_request(server: Server, given: Any) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = {**alice.code(), "login_guard": given}
    error = server.fails("POST", "/auth/email/verify", body)
    assert (error.code, errcode(error)) == (400, "M_INVALID_PARAM")
    assert error.msg == "login_guard is invalid"
    assert attempts(server) == [(0, 0)]


# -- guessing --------------------------------------------------------------------------------


def test_the_waits() -> None:
    assert [wait_after(n) for n in range(FREE_ATTEMPTS + 1)] == [0] * (FREE_ATTEMPTS + 1)
    minutes = [wait_after(n) // MINUTE for n in range(FREE_ATTEMPTS + 1, FREE_ATTEMPTS + 13)]
    assert minutes == [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 24 * 60]
    assert wait_after(10**9) == MAX_WAIT_MS


def test_wrong_passphrases_make_the_account_wait(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()
    for _ in range(FREE_ATTEMPTS):
        assert tries(server, body, OTHER) == invalid(0)
    assert tries(server, body, OTHER) == invalid(FIRST_WAIT_MS)
    # Nothing is looked at now, not even the right one; and it does not count.
    assert tries(server, body, PASSPHRASE) == invalid(FIRST_WAIT_MS - PACE_MS)
    assert tries(server, body, OTHER) == invalid(FIRST_WAIT_MS - 2 * PACE_MS)
    assert [wrong for wrong, _ in attempts(server)] == [FREE_ATTEMPTS + 1]
    server.api.clock.advance(FIRST_WAIT_MS - 3 * PACE_MS)
    assert tries(server, body, OTHER) == invalid(2 * FIRST_WAIT_MS)
    server.api.clock.advance(2 * FIRST_WAIT_MS)
    assert login(server, body, PASSPHRASE)["user_id"] == alice.user_id
    # A right one starts the count again.
    assert attempts(server) == [(0, 0)]
    body = alice.code()
    for _ in range(FREE_ATTEMPTS):
        assert tries(server, body, OTHER) == invalid(0)


def test_the_owner_sees_wrong_tries_and_a_new_passphrase_clears_them(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()
    for _ in range(FREE_ATTEMPTS + 1):
        tries(server, body, OTHER)
    state = alice.state()
    assert state["wrong_attempts"] == FREE_ATTEMPTS + 1
    assert state["last_wrong_ts"] == server.api.clock.now_ms
    alice.set(OTHER, credential=alice.credential())
    assert alice.state()["wrong_attempts"] == 0 and "last_wrong_ts" not in alice.state()
    assert login(server, alice.code(), OTHER)["user_id"] == alice.user_id


def test_wrong_tries_are_forgotten_after_a_month(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()
    for _ in range(FREE_ATTEMPTS):
        tries(server, body, OTHER)
    server.api.clock.advance(FORGET_AFTER_MS)
    assert alice.state()["wrong_attempts"] == 0
    assert tries(server, alice.code(), OTHER) == invalid(0)  # not the fifth in a row
    assert alice.state()["wrong_attempts"] == 1


def test_a_try_counts_before_the_passphrase_is_looked_at(
    server: Server, monkeypatch: pytest.MonkeyPatch
) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()
    seen: list[Any] = []

    def look(stored: str, secret: bytes) -> bool:
        seen.append(attempts(server)[0][0])
        return matches(stored, secret)

    monkeypatch.setattr(login_guard, "matches", look)
    tries(server, body, OTHER)
    login(server, body, PASSPHRASE)
    assert seen == [1, 2]
    assert attempts(server) == [(0, 0)]


def test_tries_from_one_address_are_limited() -> None:
    many = {"auth.registrations_per_hour": 100, "auth.code_sends_per_address_per_hour": 100}
    server = make_server(email=True, tunables=many)
    accounts = [Account(server, f"user{n}@example.org") for n in range(7)]
    for account in accounts:
        account.set(PASSPHRASE)
    done = 0
    for account in accounts:
        body = account.code()
        for _ in range(FREE_ATTEMPTS + 1):
            answer = tries(server, body, OTHER)
            if answer[1] == "M_LIMIT_EXCEEDED":
                break
            done += 1
    # The clock moved on meanwhile: a few more than the burst.
    assert ATTEMPT_LIMIT.burst <= done <= ATTEMPT_LIMIT.burst + 5
    assert answer[0] == 429 and answer[2]["retry_after_ms"] > 0
    # The address waits, not the account: from elsewhere it goes on.
    last = {**accounts[-1].code(), "login_guard": PASSPHRASE}
    assert server.post("/auth/email/verify", last, address="198.51.100.9")


def test_a_passphrase_changed_during_a_login_refuses_it(
    server: Server, monkeypatch: pytest.MonkeyPatch
) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()

    def change(stored: str, secret: bytes) -> bool:
        with server.api.db.conn:
            server.api.db.conn.execute(
                "UPDATE usir_auth_login_guards SET passphrase_hash = 'other'"
            )
        return matches(stored, secret)

    monkeypatch.setattr(login_guard, "matches", change)
    assert tries(server, body, PASSPHRASE) == invalid(0)


# -- setting, changing and removing ------------------------------------------------------------


def test_changing_it_needs_a_credential(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    assert alice.refused("PUT", passphrase=OTHER) == REAUTH_INVALID
    assert alice.refused("PUT", passphrase=OTHER, credential="unknown") == REAUTH_INVALID
    # One for something else does not do, and is still good for that.
    device = alice.credential("matrix_uia", uia_session="s")
    assert alice.refused("PUT", passphrase=OTHER, credential=device) == REAUTH_INVALID
    assert server.uia(alice.user_id, device, "s") == alice.user_id
    credential = alice.credential()
    alice.set(OTHER, credential=credential)
    assert alice.refused("PUT", passphrase=PASSPHRASE, credential=credential) == REAUTH_INVALID
    body = alice.code()
    assert tries(server, body, PASSPHRASE) == invalid(0)
    assert login(server, body, OTHER)["user_id"] == alice.user_id


def test_a_refused_change_leaves_the_credential(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    credential = alice.credential()
    assert alice.refused("PUT", passphrase="short", credential=credential)[1] == "M_WEAK_PASSWORD"
    alice.set(OTHER, credential=credential)


def test_a_credential_is_for_its_account(server: Server) -> None:
    alice, bob = Account(server), Account(server, "bob@example.org")
    alice.set(PASSPHRASE)
    bob.set(PASSPHRASE)
    credential = bob.credential()
    assert alice.refused("PUT", passphrase=OTHER, credential=credential) == REAUTH_INVALID
    assert alice.refused("DELETE", credential=credential) == REAUTH_INVALID
    bob.set(OTHER, credential=credential)


def test_removing_it_needs_a_credential(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    assert alice.refused("DELETE")[:2] == (400, "M_MISSING_PARAM")
    assert alice.refused("DELETE", credential="unknown") == REAUTH_INVALID
    assert alice.state()["enabled"] is True
    body = {"v": 1, "credential": alice.credential()}
    for _ in range(2):  # a repeat is safe
        answer = server.request("DELETE", "/auth/login_guard", body, token=alice.token)
        assert answer == (200, {"v": 1})
    assert alice.state() == {"available": True, "enabled": False}
    assert login(server, alice.code())["user_id"] == alice.user_id


def test_setting_it_voids_what_a_code_alone_allowed(server: Server) -> None:
    """Someone else with the number may be at it already."""
    alice = Account(server)
    deletion = alice.credential("deactivate")
    waiting = server.post("/auth/email/verify", alice.code())  # verified, not yet logged in
    alice.set(PASSPHRASE)
    with pytest.raises(SynapseError) as raised:
        server.matrix_login(waiting)
    assert errcode(raised.value) == "USIR_AUTH_LOGIN_NOT_ALLOWED"
    deactivate = {"v": 1, "credential": deletion}
    assert refusal(server, "POST", "/auth/deactivate", deactivate) == REAUTH_INVALID
    # The device that set it stays logged in.
    assert alice.state()["enabled"] is True


def takeover(server: Server, account: Account) -> str:
    return str(resolve(server.auth.takeovers.status(account.user_id))["state"])


def test_setting_it_ends_a_takeover(server: Server) -> None:
    """The phone shows that another device is logging in, and it is not its owner's."""
    alice = Account(server)
    phone = set(server.api.devices(alice.user_id))
    other = server.matrix_login(login(server, alice.code()))
    assert takeover(server, alice) == "pending"
    alice.set(PASSPHRASE)
    assert takeover(server, alice) == "none"
    assert other not in server.api.access_tokens
    assert set(server.api.devices(alice.user_id)) == phone
    server.run_sweep()
    assert server.api.db.query("SELECT 1 FROM usir_auth_takeovers") == []
    assert set(server.api.devices(alice.user_id)) == phone


def test_changing_it_ends_a_takeover(server: Server) -> None:
    """Whoever is logging in knew the passphrase; a refused change does nothing to them."""
    alice = Account(server)
    alice.set(PASSPHRASE)
    other = server.matrix_login(login(server, alice.code(), PASSPHRASE))
    assert alice.refused("PUT", passphrase=OTHER) == REAUTH_INVALID
    assert takeover(server, alice) == "pending" and other in server.api.access_tokens
    alice.set(OTHER, credential=alice.credential())
    assert takeover(server, alice) == "none" and other not in server.api.access_tokens
    assert alice.state()["enabled"] is True


def test_setting_it_ends_a_device_nobody_sees(server: Server) -> None:
    """Two logins at the same moment, on an account without devices, are no takeover."""
    alice = Account(server)
    phone = set(server.api.devices(alice.user_id))

    def another_device() -> str:
        return str(resolve(server.api.register_device(alice.user_id, "OTHER"))[1])

    other = another_device()
    assert takeover(server, alice) == "none"
    alice.set(PASSPHRASE)
    assert other not in server.api.access_tokens
    assert set(server.api.devices(alice.user_id)) == phone
    # Changing it does as well, unless the change is refused.
    other = another_device()
    assert alice.refused("PUT", passphrase=OTHER) == REAUTH_INVALID
    assert other in server.api.access_tokens
    alice.set(OTHER, credential=alice.credential())
    assert other not in server.api.access_tokens
    assert set(server.api.devices(alice.user_id)) == phone


def test_an_operator_who_sets_it_logs_nobody_out(server: Server) -> None:
    """Synapse lets a server admin act as a user, with a token that has no device."""
    alice = Account(server)
    other = server.matrix_login(login(server, alice.code()))
    phone, alice.token = alice.token, "of the operator"
    server.api.access_tokens[alice.token] = (alice.user_id, None)
    alice.set(PASSPHRASE)
    # A takeover ends all the same.
    assert phone in server.api.access_tokens and other not in server.api.access_tokens


def test_the_new_device_of_a_takeover_can_set_it(server: Server) -> None:
    """The old phone stays until then: the new one gets its keys and history from it."""
    alice = Account(server)
    result = login(server, alice.code())
    token = server.matrix_login(result)
    body = {"v": 1, "passphrase": PASSPHRASE}
    assert server.request("PUT", "/auth/login_guard", body, token=token) == (200, {"v": 1})
    assert takeover(server, alice) == "pending" and alice.state()["enabled"] is True
    assert server.post("/auth/takeover/complete", {"v": 1}, token=token) == {"v": 1}
    assert server.api.devices(alice.user_id) == {result["device_id"]}


def test_the_sweep_logs_out_what_was_not_there_yet(
    server: Server, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The logout fails, or Synapse creates the device only after it."""
    alice = Account(server)
    phone = set(server.api.devices(alice.user_id))
    result = login(server, alice.code())
    device = result["device_id"]
    used = resolve(server.auth.logins.check_login(alice.user_id, device, None, [], "usir"))
    assert used == "NOT_SPAM" and takeover(server, alice) == "pending"

    async def unavailable(*args: Any, **kwargs: Any) -> None:
        raise ConnectionError("Synapse is restarting")

    with monkeypatch.context() as patch:
        patch.setattr(server.module.ctx.admin, "logout_devices", unavailable)
        alice.set(PASSPHRASE)
    token = resolve(server.api.register_device(alice.user_id, device))[1]
    for path in ("/auth/takeover/progress", "/auth/takeover/complete"):
        answer = refusal(server, "POST", path, {"v": 1}, token=token)
        assert answer == (404, "USIR_AUTH_TAKEOVER_NOT_FOUND", {})
    assert set(server.api.devices(alice.user_id)) == phone | {device}
    server.run_sweep()
    assert set(server.api.devices(alice.user_id)) == phone


def test_only_email_and_phone_accounts_have_one() -> None:
    server = make_server(email=True, oidc=True)
    results = (server.key_login(seed_of("key1")), server.oidc_login("google"))
    for result in results:
        token = server.matrix_login(result)
        status, state = server.request("GET", "/auth/login_guard", token=token)
        assert (status, state) == (200, {"v": 1, "available": False, "enabled": False})
        body = {"v": 1, "passphrase": PASSPHRASE}
        answer = refusal(server, "PUT", "/auth/login_guard", body, token=token)
        assert answer == (403, "M_FORBIDDEN", {})


def test_a_server_that_no_longer_sends_codes(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    alice.server = make_server(restart_of=server)  # no email settings, no identity key
    alice.server.api.access_tokens = server.api.access_tokens
    assert alice.state()["available"] is False and alice.state()["enabled"] is True
    assert alice.refused("PUT", passphrase=OTHER)[:2] == (403, "M_FORBIDDEN")


def test_the_endpoints_need_a_login(server: Server) -> None:
    for method, body in (
        ("GET", None),
        ("PUT", {"v": 1, "passphrase": PASSPHRASE}),
        ("DELETE", {"v": 1, "credential": "x"}),
    ):
        assert refusal(server, method, "/auth/login_guard", body)[:2] == (401, "M_MISSING_TOKEN")


def test_changes_are_limited_per_account(server: Server) -> None:
    alice, bob = Account(server), Account(server, "bob@example.org")
    for _ in range(CHANGE_LIMIT.burst):
        alice.refused("PUT", passphrase="short")
    status, code, fields = alice.refused("PUT", passphrase=PASSPHRASE)
    assert (status, code) == (429, "M_LIMIT_EXCEEDED")
    assert fields["retry_after_ms"] == 10 * SECOND
    bob.set(PASSPHRASE)


# -- which passphrases ----------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("passphrase", "reason"),
    [
        ("1234567", "too short"),
        ("   short   ", "too short"),
        ("冬天的蓝色茶杯", "too short"),
        ("aAaAaAaA", "too few different characters"),
        ("11112222", "too few different characters"),
        ("12345678", "too common"),
        ("0987654321", "too common"),
        ("QWERTYUIOP", "too common"),
        ("1qaz2wsx", "too common"),
        ("!@#$%^&*", "too common"),
        ("P@ssw0rd!!", "too common"),
        ("Woaini1314", "too common"),
        ("１２３４５６７８９", "too common"),
        ("alice@example.org", "the account's own address or number"),
        ("Alice@Example.ORG", "the account's own address or number"),
    ],
)
def test_weak_ones_are_refused(server: Server, passphrase: str, reason: str) -> None:
    alice = Account(server)
    body = {"v": 1, "passphrase": passphrase}
    error = server.fails("PUT", "/auth/login_guard", body, token=alice.token)
    assert (error.code, errcode(error)) == (400, "M_WEAK_PASSWORD")
    assert error.msg == f"passphrase: {reason}"
    assert alice.state()["enabled"] is False


@pytest.mark.parametrize(
    ("number", "typed"),
    [
        (NUMBER, "13800138000"),
        (NUMBER, "+86 138 0013 8000"),
        (NUMBER, "008613800138000"),
        (NUMBER, "8613800138000"),
        (NUMBER, "138-0013-8000"),
        ("+886912345678", "0912345678"),
        ("+14155550123", "(415) 555-0123"),
    ],
)
def test_the_own_number_is_recognized_however_written(number: str, typed: str) -> None:
    def is_own(kind: str, value: str) -> bool:
        return (kind, value) == ("phone", number)

    assert weakness(typed, is_own) == "the account's own address or number"
    assert weakness(typed, lambda kind, value: False) is None


@pytest.mark.parametrize("passphrase", [None, "", 12345678, "x" * 257, "tab\tinside", "\udc00" * 8])
def test_what_is_no_passphrase_cannot_be_set(server: Server, passphrase: Any) -> None:
    alice = Account(server)
    status, code, _ = alice.refused("PUT", passphrase=passphrase)
    missing = passphrase is None
    assert (status, code) == (400, "M_MISSING_PARAM" if missing else "M_INVALID_PARAM")


def test_the_longest_passphrase(server: Server) -> None:
    alice = Account(server)
    longest = "\ufdfa" * 256  # one character that NFKC writes with 18
    alice.set(longest)
    assert login(server, alice.code(), longest)["user_id"] == alice.user_id


# -- what is stored -------------------------------------------------------------------------------


def stored(server: Server) -> list[str]:
    rows = server.api.db.query("SELECT passphrase_hash FROM usir_auth_login_guards ORDER BY set_ts")
    return [str(row[0]) for row in rows]


def test_only_a_slow_salted_hash_is_stored(server: Server) -> None:
    alice, bob = Account(server), Account(server, "bob@example.org")
    alice.set(PASSPHRASE)
    bob.set(PASSPHRASE)
    hashes = stored(server)
    assert len(set(hashes)) == 2 and all(h.startswith(HASH_PREFIX) for h in hashes)
    # Without the identity key there is nothing to compare a guess with.
    assert not matches(hashes[0], PASSPHRASE.encode())
    assert matches(hashes[0], server.auth.identity_key().passphrase_mac(PASSPHRASE))
    assert PASSPHRASE not in "\n".join(server.api.db.conn.iterdump())


def test_a_login_renews_a_hash_made_with_other_parameters(
    server: Server, monkeypatch: pytest.MonkeyPatch
) -> None:
    alice = Account(server)
    with monkeypatch.context() as patch:
        patch.setattr(login_guard, "MEMORY_KIB", 8192)
        alice.set(PASSPHRASE)
    (old,) = stored(server)
    assert "m=8192," in old
    assert tries(server, alice.code(), OTHER) == invalid(0)
    assert stored(server) == [old]
    assert login(server, alice.code(), PASSPHRASE)["user_id"] == alice.user_id
    (new,) = stored(server)
    assert new.startswith(HASH_PREFIX)
    assert login(server, alice.code(), PASSPHRASE)["user_id"] == alice.user_id
    assert stored(server) == [new]


def test_a_broken_hash_lets_nobody_in() -> None:
    for text in ("", "nonsense", HASH_PREFIX):
        assert not matches(text, b"secret")
    assert matches(hash_secret(b"secret"), b"secret")


def test_the_logs_name_nobody(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    alice = Account(server)
    caplog.clear()
    with caplog.at_level(logging.DEBUG, logger="usir_synapse"):
        alice.set(PASSPHRASE)
        tries(server, alice.code(), OTHER)
        login(server, alice.code(), PASSPHRASE)
        alice.set(OTHER, credential=alice.credential())
        body = {"v": 1, "credential": alice.credential()}
        server.request("DELETE", "/auth/login_guard", body, token=alice.token)
    text = caplog.text
    assert "wrong login passphrase" in text and "set a login passphrase" in text
    for private in (alice.user_id, ALICE, PASSPHRASE, OTHER):
        assert private not in text


# -- the second verification -----------------------------------------------------------------------


def test_deleting_the_account_by_code_needs_the_passphrase(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    alice.next_code()
    started = server.reauth_start("deactivate", "email", email=ALICE)
    body = {"v": 1, "reauth_id": started["reauth_id"], "code": server.mailer.code(ALICE)}
    path = "/auth/reauth/verify"
    assert refusal(server, "POST", path, body) == REQUIRED
    assert refusal(server, "POST", path, {**body, "login_guard": OTHER}) == invalid(0)
    answer = server.post(path, {**body, "login_guard": PASSPHRASE})
    server.post("/auth/deactivate", {"v": 1, "credential": answer["credential"]})
    assert server.api.users[alice.user_id].deactivated
    # It goes with the account; the address is free for a new one.
    assert attempts(server) == []
    alice.next_code()
    assert server.email_login(ALICE)["new_account"] is True


def test_logins_and_deletions_share_the_count(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    body = alice.code()
    for _ in range(FREE_ATTEMPTS):
        tries(server, body, OTHER)
    alice.next_code()
    started = server.reauth_start("deactivate", "email", email=ALICE)
    verify = {
        "v": 1,
        "reauth_id": started["reauth_id"],
        "code": server.mailer.code(ALICE),
        "login_guard": OTHER,
    }
    assert refusal(server, "POST", "/auth/reauth/verify", verify) == invalid(FIRST_WAIT_MS)


def test_what_needs_a_device_does_not_ask_for_it(server: Server) -> None:
    alice = Account(server)
    alice.set(PASSPHRASE)
    assert alice.credential("login_guard")
    assert alice.credential("matrix_uia", uia_session="s")


def test_starting_a_verification_for_it() -> None:
    server = make_server(email=True, oidc=True)
    alice = Account(server)
    start = {"v": 1, "purpose": "login_guard", "method": "email", "address": ALICE}
    named = {**start, "user_id": alice.user_id}
    for body, code in (
        (start, "M_MISSING_PARAM"),  # user_id
        ({**named, "method": "key"}, "M_INVALID_PARAM"),
        ({**named, "method": "google"}, "M_INVALID_PARAM"),
        ({**named, "uia_session": "s"}, "M_INVALID_PARAM"),
    ):
        assert refusal(server, "POST", "/auth/reauth/start", body)[:2] == (400, code)
    server.post("/auth/reauth/start", {**named, "challenge": server.challenge("email")})
    text = server.mailer.to(ALICE)[-1].text
    assert "更改或关闭登录保护口令" in text and "change or turn off your login passphrase" in text


# -- the operator --------------------------------------------------------------------------------


def test_the_operator_removes_a_forgotten_one() -> None:
    server = make_server(email=True, admin=True)
    alice, bob = Account(server), Account(server, "bob@example.org")
    alice.set(PASSPHRASE)
    bob.set(PASSPHRASE)
    cookie = server.admin_login("ak")
    path = f"/accounts/{quote(alice.user_id, safe='')}/login_guard"
    body = {"v": 1, "note": "当面核实"}
    status, answer, _ = server.admin_request("DELETE", path, body, cookie=cookie)
    assert (status, answer) == (200, {"v": 1})
    assert alice.state() == {"available": True, "enabled": False}
    assert bob.state()["enabled"] is True
    assert login(server, alice.code())["user_id"] == alice.user_id
    log = (
        "SELECT actor, action, target, note FROM usir_governance_actions"
        " WHERE action <> 'session.start'"
    )
    entry = ("ak", "account.remove_login_guard", alice.user_id, "当面核实")
    assert server.api.db.query(log) == [entry]
    # Nothing left to remove, and an account that is not here: nothing happens.
    for gone in (path, "/accounts/%40nobody%3Ahs1.usir.test/login_guard"):
        status, answer, _ = server.admin_request("DELETE", gone, cookie=cookie)
        assert (status, answer["errcode"]) == (404, "M_NOT_FOUND")
        assert "nobody" not in answer["error"]
    assert len(server.api.db.query(log)) == 1


def test_what_the_operator_sends_is_checked() -> None:
    server = make_server(email=True, admin=True)
    alice = Account(server)
    alice.set(PASSPHRASE)
    path = f"/accounts/{quote(alice.user_id, safe='')}/login_guard"
    status, answer, _ = server.admin_request("DELETE", path)
    assert (status, answer["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    cookie = server.admin_login()
    for body in ({"note": "x"}, {"v": 2}, {"v": 1, "note": 5}, {"v": 1, "note": "x" * 1001}):
        status, answer, _ = server.admin_request("DELETE", path, body, cookie=cookie)
        assert status == 400, body
    assert alice.state()["enabled"] is True
    assert server.admin_request("DELETE", path, cookie=cookie)[0] == 200  # no body, no note
