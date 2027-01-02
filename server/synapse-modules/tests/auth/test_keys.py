# SPDX-License-Identifier: AGPL-3.0-only
"""Key identities: registration and login with a signed challenge."""

from __future__ import annotations

from typing import Any

import pytest

from tests.auth.harness import SERVER, Server, errcode, load_vectors, make_server, seed_of
from usir_synapse.auth.ids import key_localpart
from usir_synapse.auth.keys import CHALLENGE_PURPOSE
from usir_synapse.common import signing
from usir_synapse.common.testing import resolve

KEY_IDS = {c["id"]: c for c in load_vectors("account-id/key.json")["derive"]}
KEY1 = seed_of("key1")
KEY2 = seed_of("key2")
KEY1_ID = KEY_IDS["rfc8032-test1@hs1.usir.test"]["user_id"]
KEY2_ID = KEY_IDS["rfc8032-test2@hs1.usir.test"]["user_id"]
INVALID = "USIR_AUTH_KEY_SIGNATURE_INVALID"


def verify_fails(server: Server, body: dict[str, Any], **kwargs: Any) -> tuple[int, str]:
    error = server.fails("POST", "/auth/key/verify", body, **kwargs)
    return error.code, errcode(error)


def test_registration_gives_the_id_of_the_root_key(server: Server) -> None:
    result = server.key_login(KEY1)
    assert result["user_id"] == KEY1_ID
    assert result["new_account"] is True and result["takeover_required"] is False
    server.matrix_login(result)
    assert len(server.api.devices(KEY1_ID)) == 1
    rows = server.api.db.query("SELECT user_id, position, public_key FROM usir_auth_keys")
    assert rows == [(KEY1_ID, 0, signing.b64url(signing.public_key_of(KEY1)))]


def test_login_needs_no_proof_of_work(server: Server) -> None:
    server.matrix_login(server.key_login(KEY1))
    for user_id in (None, KEY1_ID):
        result = server.key_login(KEY1, register=False, user_id=user_id)
        assert result["user_id"] == KEY1_ID and result["new_account"] is False
    assert result["takeover_required"] is True


def test_an_answer_works_once(server: Server) -> None:
    body = server.key_body(KEY1)
    server.post("/auth/key/verify", body)
    body["challenge"] = server.challenge("key")
    assert verify_fails(server, body) == (401, INVALID)


def test_an_answer_for_another_server_fails(server: Server) -> None:
    body = server.key_body(KEY1)
    body["signature"] = server.key_signature(KEY1, server_name="hs2.usir.test")
    assert verify_fails(server, body) == (401, INVALID)
    # The same answer replayed on another server: its challenge and name are this one's.
    good = server.key_body(KEY1)
    other = make_server(server_name="hs2.usir.test")
    body = dict(good, challenge=other.challenge("key"))
    assert verify_fails(other, body) == (401, INVALID)
    server.post("/auth/key/verify", good)  # still good here: nothing was used up


def test_the_signature_time_must_be_close(server: Server) -> None:
    body = server.key_body(KEY1)
    body["signature"] = server.key_signature(KEY1, ts=server.api.clock.now_ms - 11 * 60_000)
    assert verify_fails(server, body) == (401, INVALID)


def test_challenges_expire(server: Server) -> None:
    body = server.key_body(KEY1)
    server.api.clock.advance(5 * 60_000)
    body["challenge"] = server.challenge("key")
    assert verify_fails(server, body) == (401, INVALID)


@pytest.mark.parametrize(
    "change",
    [
        lambda s: s.update(sig=("B" if s["sig"][0] != "B" else "C") + s["sig"][1:]),
        lambda s: s.update(challenge=signing.b64url(b"\x00" * 32)),
        lambda s: s.update(extra=1),
        lambda s: s.pop("ts"),
        lambda s: s.update(ctx="usir:key-rotation:v1"),
    ],
)
def test_tampered_signatures_fail(server: Server, change: Any) -> None:
    body = server.key_body(KEY1)
    change(body["signature"])
    assert verify_fails(server, body) == (401, INVALID)


def test_a_signature_by_another_key_fails(server: Server) -> None:
    body = server.key_body(KEY1)
    body["signature"] = server.key_signature(KEY2)
    assert verify_fails(server, body) == (401, INVALID)


def test_another_accounts_key_fails(server: Server) -> None:
    server.key_login(KEY1)
    server.key_login(KEY2)
    body = server.key_body(KEY2, register=False, user_id=KEY1_ID)
    assert verify_fails(server, body) == (401, INVALID)
    body = server.key_body(KEY2, register=False, user_id="@kaaaa:hs2.usir.test")
    assert verify_fails(server, body) == (401, INVALID)


def test_a_key_opens_no_account_that_has_none() -> None:
    """An account that logs in by email has no key recorded, as if its registration had been
    interrupted. Only the key that its ID comes from would make up for that."""
    server = make_server(email=True)
    alice = server.email_login("alice@example.org")
    server.matrix_login(alice)
    body = server.key_body(KEY1, register=False, user_id=alice["user_id"])
    assert verify_fails(server, body) == (401, INVALID)
    with pytest.raises(ValueError, match="does not belong"):
        resolve(server.auth.keys.add_root(alice["user_id"], signing.public_key_of(KEY1)))
    assert server.api.db.query("SELECT 1 FROM usir_auth_keys") == []
    assert server.api.devices(alice["user_id"]) == {alice["device_id"]}


def test_a_rotated_key_is_superseded(server: Server) -> None:
    server.key_login(KEY1)
    # What a rotation (a later step) records: KEY2 becomes KEY1_ID's current key.
    server.api.db.query(
        "INSERT INTO usir_auth_keys (public_key, user_id, position, statement, created_ts)"
        " VALUES (?, ?, 1, '{}', 0)",
        (signing.b64url(signing.public_key_of(KEY2)), KEY1_ID),
    )
    for user_id in (None, KEY1_ID):
        body = server.key_body(KEY1, register=False, user_id=user_id)
        assert verify_fails(server, body) == (401, "USIR_AUTH_KEY_SUPERSEDED")
    result = server.key_login(KEY2, register=False, user_id=KEY1_ID)
    assert result["user_id"] == KEY1_ID
    # Without the account ID the current key finds its account: no puzzle, no new account.
    result = server.key_login(KEY2, register=False)
    assert (result["user_id"], result["new_account"]) == (KEY1_ID, False)
    assert server.api.get_qualified_user_id(key_localpart(signing.public_key_of(KEY2))) not in (
        server.api.users
    )


def test_a_key_another_account_rotated_to_registers_nothing(server: Server) -> None:
    """Also when the request names the account ID that this key would have as a root key."""
    server.key_login(KEY1)
    server.api.db.query(
        "INSERT INTO usir_auth_keys (public_key, user_id, position, statement, created_ts)"
        " VALUES (?, ?, 1, '{}', 0)",
        (signing.b64url(signing.public_key_of(KEY2)), KEY1_ID),
    )
    accounts = set(server.api.users)
    body = server.key_body(KEY2, user_id=KEY2_ID)
    assert verify_fails(server, body) == (401, INVALID)
    assert set(server.api.users) == accounts


def test_two_registrations_with_one_key_at_the_same_moment(
    server: Server, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The app sends its request again because the answer takes long."""
    body = server.key_body(KEY1)
    faster: list[dict[str, Any]] = []
    looks_up = server.auth.keys.account

    async def account(user_id: str) -> Any:
        found = await looks_up(user_id)
        monkeypatch.undo()
        faster.append(server.key_login(KEY1))
        return found

    monkeypatch.setattr(server.auth.keys, "account", account)
    result = server.post("/auth/key/verify", body)
    assert (faster[0]["user_id"], faster[0]["new_account"]) == (KEY1_ID, True)
    assert (result["user_id"], result["new_account"]) == (KEY1_ID, False)
    assert len(server.api.db.query("SELECT 1 FROM usir_auth_keys")) == 1


def test_the_root_key_is_recorded_once(server: Server) -> None:
    root = signing.public_key_of(KEY1)
    resolve(server.auth.keys.add_root(KEY1_ID, root))
    recorded = server.api.db.query("SELECT * FROM usir_auth_keys")
    server.api.clock.advance(1)
    resolve(server.auth.keys.add_root(KEY1_ID, root))
    assert server.api.db.query("SELECT * FROM usir_auth_keys") == recorded
    assert len(recorded) == 1


def test_registration_needs_proof_of_work_first(server: Server) -> None:
    resolve(server.module.ctx.tunables.update({"auth.registrations_per_hour": 1}))
    body = server.key_body(KEY1, register=False)
    assert verify_fails(server, body) == (400, "USIR_AUTH_CHALLENGE_REQUIRED")
    # The key challenge was not used up: the same signature goes again with the puzzle. Nor
    # did the first request count as a registration.
    body["challenge"] = server.challenge("key")
    assert server.post("/auth/key/verify", body)["new_account"] is True


def test_a_wrong_puzzle_fails_the_registration(server: Server) -> None:
    body = server.key_body(KEY1)
    solved = body["challenge"]
    body["challenge"] = {"challenge_id": "nope", "solution": "AA"}
    assert verify_fails(server, body) == (400, "USIR_AUTH_CHALLENGE_INVALID")
    assert resolve(server.api.check_user_exists(KEY1_ID)) is None
    # Neither was the signature used up nor the other puzzle.
    body["challenge"] = solved
    assert server.post("/auth/key/verify", body)["new_account"] is True


def test_a_used_signature_spends_no_puzzle(server: Server) -> None:
    body = server.key_body(KEY1)
    challenge = signing.b64url_decode(body["signature"]["challenge"])
    assert resolve(server.auth.nonces.consume(CHALLENGE_PURPOSE, challenge))
    assert verify_fails(server, body) == (401, INVALID)
    again = {**server.key_body(KEY1, register=False), "challenge": body["challenge"]}
    assert server.post("/auth/key/verify", again)["new_account"] is True


def test_raising_the_difficulty_applies_to_the_next_registration(server: Server) -> None:
    body = server.key_body(KEY1)  # solved at difficulty 2
    resolve(server.module.ctx.tunables.update({"auth.pow_difficulty_key": 3}))
    assert verify_fails(server, body) == (400, "USIR_AUTH_CHALLENGE_INVALID")
    assert server.post("/auth/key/verify", server.key_body(KEY1))["new_account"] is True


def test_closed_registration(server: Server) -> None:
    server.key_login(KEY1)
    resolve(server.module.ctx.tunables.update({"auth.registration_key": False}))
    error = server.fails("POST", "/auth/key/verify", server.key_body(KEY2))
    assert (error.code, errcode(error)) == (403, "USIR_AUTH_METHOD_DISABLED")
    assert error.error_dict(None)["method"] == "key"
    # Existing key identities still log in.
    assert server.key_login(KEY1, register=False)["user_id"] == KEY1_ID


def test_invite_codes(server: Server) -> None:
    resolve(server.module.ctx.tunables.update({"auth.invite_code_required": True}))
    assert verify_fails(server, server.key_body(KEY1)) == (403, "USIR_AUTH_INVITE_CODE_REQUIRED")
    for bad in ("nonsense", "AAAA-BBBB-CCCC", ""):
        body = server.key_body(KEY1, invite_code=bad)
        assert verify_fails(server, body) == (403, "USIR_AUTH_INVITE_CODE_INVALID")
    invite = server.invite(max_uses=1)
    typed = invite.body()["code"].lower().replace("-", " ")
    assert server.key_login(KEY1, invite_code=typed)["new_account"] is True
    assert resolve(server.auth.invites.get(invite.code)).uses == 1  # type: ignore[union-attr]
    body = server.key_body(KEY2, invite_code=invite.code)
    assert verify_fails(server, body) == (403, "USIR_AUTH_INVITE_CODE_INVALID")  # used up
    # Logins need no invite code.
    assert server.key_login(KEY1, register=False)["new_account"] is False


def test_revoked_and_expired_invite_codes(server: Server) -> None:
    resolve(server.module.ctx.tunables.update({"auth.invite_code_required": True}))
    revoked = server.invite()
    resolve(server.auth.invites.revoke(revoked.code))
    expiring = server.invite(expires_ts=server.api.clock.now_ms + 1000)
    server.api.clock.advance(1000)
    for code in (revoked.code, expiring.code):
        body = server.key_body(KEY1, invite_code=code)
        assert verify_fails(server, body) == (403, "USIR_AUTH_INVITE_CODE_INVALID")


def test_an_invite_code_is_taken_only_by_a_successful_registration(server: Server) -> None:
    invite = server.invite(max_uses=1)
    body = server.key_body(KEY1, invite_code=invite.code)
    body["challenge"] = {"challenge_id": "nope", "solution": "AA"}
    assert verify_fails(server, body) == (400, "USIR_AUTH_CHALLENGE_INVALID")
    assert resolve(server.auth.invites.get(invite.code)).uses == 0  # type: ignore[union-attr]


def test_registrations_per_address_are_limited(server: Server) -> None:
    resolve(server.module.ctx.tunables.update({"auth.registrations_per_hour": 2}))
    seeds = [bytes([n]) * 32 for n in range(1, 6)]
    for seed in seeds[:2]:
        server.key_login(seed, address="2001:db8:1:2::1")
    # The same /64 counts as one address; another /64 does not.
    body = server.key_body(seeds[2], address="2001:db8:1:2::99")
    error = server.fails("POST", "/auth/key/verify", body, address="2001:db8:1:2::99")
    unregistered = f"@{key_localpart(signing.public_key_of(seeds[2]))}:{SERVER}"
    assert resolve(server.api.check_user_exists(unregistered)) is None
    assert (error.code, errcode(error)) == (429, "M_LIMIT_EXCEEDED")
    server.key_login(seeds[3], address="2001:db8:1:3::1")
    # The refused request used nothing up.
    again = server.post("/auth/key/verify", body, address="2001:db8:1:3::1")
    assert again["user_id"] == unregistered and again["new_account"] is True
    # Logins do not count.
    for _ in range(3):
        server.key_login(seeds[0], register=False, address="2001:db8:1:2::1")


def test_a_deactivated_key_identity_never_registers_again(server: Server) -> None:
    server.key_login(KEY1)
    server.api.users[KEY1_ID].deactivated = True
    server.api.db.query("DELETE FROM usir_auth_keys")  # what deactivation removes
    error = server.fails("POST", "/auth/key/verify", server.key_body(KEY1))
    assert (error.code, errcode(error)) == (403, "M_USER_DEACTIVATED")


def test_an_interrupted_registration_is_completed_by_the_next_login(server: Server) -> None:
    # The account was created, but the module stopped before recording the key.
    resolve(server.api.register_user(KEY1_ID[1:].split(":")[0]))
    result = server.key_login(KEY1, register=False)
    assert (result["user_id"], result["new_account"]) == (KEY1_ID, False)
    assert len(server.api.db.query("SELECT 1 FROM usir_auth_keys")) == 1


@pytest.mark.parametrize(
    ("body", "code"),
    [
        ({"v": 1, "signature": {}}, "M_MISSING_PARAM"),
        ({"v": 1, "public_key": "AAAA", "signature": {}}, "M_INVALID_PARAM"),
        ({"v": 2, "public_key": "AAAA", "signature": {}}, "M_INVALID_PARAM"),
        ({"public_key": "AAAA", "signature": {}}, "M_MISSING_PARAM"),
        (
            {"v": 1, "public_key": signing.b64url(b"\x01" * 32), "signature": "x"},
            INVALID,
        ),
        (
            {"v": 1, "public_key": signing.b64url(b"\x01" * 32), "signature": {}, "user_id": 5},
            "M_INVALID_PARAM",
        ),
    ],
)
def test_malformed_requests(server: Server, body: dict[str, Any], code: str) -> None:
    assert verify_fails(server, body)[1] == code


def test_key_challenges_are_limited_per_address(server: Server) -> None:
    for _ in range(20):
        server.post("/auth/key/challenge", {"v": 1}, address="198.51.100.9")
    error = server.fails("POST", "/auth/key/challenge", {"v": 1}, address="198.51.100.9")
    assert (error.code, errcode(error)) == (429, "M_LIMIT_EXCEEDED")
    server.post("/auth/key/challenge", {"v": 1}, address="198.51.100.10")


def test_the_server_name_in_use(server: Server) -> None:
    assert server.api.server_name == SERVER
