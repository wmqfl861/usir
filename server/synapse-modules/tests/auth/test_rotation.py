# SPDX-License-Identifier: AGPL-3.0-only
"""Key rotation (``POST /auth/key/rotate``) and the login-only switch of key logins.

The proofs of contracts/testvectors/identity/rotation-proof.json go through the endpoint
from a logged-in device of an account whose current key is the case's, the ``texts`` as the
JSON text of the request body; the 64-statement limit uses the chain of
identity/chain-limit.json. Keys come from the vectors' seeds the way identity.md derives
them (HKDF-SHA256, info ``usir:identity:v1``).
"""

from __future__ import annotations

import hashlib
import hmac
import logging
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode, load_vectors, make_server
from usir_synapse.auth import keys
from usir_synapse.auth.logouts import KEEP_MS
from usir_synapse.auth.rotation import SECOND_ROUND_MS
from usir_synapse.common import signing
from usir_synapse.common.errors import UsirError
from usir_synapse.common.testing import resolve

VECTORS = load_vectors("identity/rotation-proof.json")
CASES = VECTORS["cases"]
TEXTS = VECTORS["texts"]
CHAIN = {case["id"]: case for case in load_vectors("identity/chain-limit.json")["verify"]}
INVALID = "USIR_AUTH_KEY_ROTATION_INVALID"
CONFLICT = "USIR_AUTH_KEY_ROTATION_CONFLICT"
SUPERSEDED = "USIR_AUTH_KEY_SUPERSEDED"
SERVER = "hs1.usir.test"


def identity_seed(seed16: bytes) -> bytes:
    """The Ed25519 private key of a mnemonic seed: HKDF-SHA256 (RFC 5869) with an empty
    salt and info ``usir:identity:v1``, 32 bytes, so one block."""
    prk = hmac.new(bytes(32), seed16, hashlib.sha256).digest()
    return hmac.new(prk, b"usir:identity:v1\x01", hashlib.sha256).digest()


SEEDS = {key["id"]: identity_seed(bytes.fromhex(key["seed_hex"])) for key in VECTORS["keys"]}
BY_KEY = {key["public_key"]: SEEDS[key["id"]] for key in VECTORS["keys"]}
ROOT, SECOND, THIRD, MALLORY = (
    SEEDS[n] for n in ("alice root", "alice second", "alice third", "mallory")
)


def chain_seed(n: int) -> bytes:
    return identity_seed(hashlib.sha256(f"usir test vector: long chain {n}".encode()).digest()[:16])


def public(seed: bytes) -> str:
    return signing.b64url(signing.public_key_of(seed))


def statement(prev: bytes, new: bytes, ts: int = 1797552000000) -> dict[str, Any]:
    """A rotation statement from ``prev`` to ``new``, signed by ``prev``."""
    unsigned = {"v": 1, "ctx": keys.ROTATION_CTX, "prev_key": public(prev), "new_key": public(new)}
    return signing.sign({**unsigned, "ts": ts}, prev)


def proof(server: Server, rotation: dict[str, Any], new: bytes, **override: Any) -> dict[str, Any]:
    """The proof of possession of ``new`` for ``rotation``, now, for ``server``."""
    unsigned = {
        "v": 1,
        "ctx": keys.PROOF_CTX,
        "server_name": server.api.server_name,
        "rotation": rotation,
        "ts": server.api.clock.now_ms,
        **override,
    }
    return signing.sign(unsigned, new)


def rotate(server: Server, token: str, body_proof: Any) -> dict[str, Any]:
    return server.post("/auth/key/rotate", {"v": 1, "proof": body_proof}, token=token)


def refused(server: Server, token: str, body_proof: Any) -> tuple[int, str, str]:
    error = server.fails("POST", "/auth/key/rotate", {"v": 1, "proof": body_proof}, token=token)
    return error.code, errcode(error), str(getattr(error, "msg", ""))


def logged_in(server: Server, seed: bytes, *, register: bool = False) -> tuple[str, str, str]:
    """A key login on a new device: (user ID, device ID, access token)."""
    result = server.key_login(seed, register=register)
    return result["user_id"], result["device_id"], server.matrix_login(result)


def key_refusal(server: Server, seed: bytes) -> str:
    error = server.fails("POST", "/auth/key/verify", server.key_body(seed, register=False))
    return errcode(error)


def positions(server: Server, user_id: str) -> list[tuple[str, int]]:
    return server.api.db.query(
        "SELECT public_key, position FROM usir_auth_keys WHERE user_id = ? ORDER BY position",
        (user_id,),
    )


@pytest.fixture
def alice(server: Server) -> tuple[str, str, str]:
    """alice registered with her root key, on one device: (user ID, device, token)."""
    return logged_in(server, ROOT, register=True)


# -- the vectors --------------------------------------------------------------------


def by_id(case: dict[str, Any]) -> str:
    return str(case["id"])


def test_the_keys_derive_as_the_vectors_say() -> None:
    for key in VECTORS["keys"]:
        assert public(SEEDS[key["id"]]) == key["public_key"], key["id"]
    chain = CHAIN["chain-65"]["declaration"]["chain"]
    assert [link["new_key"] for link in chain] == [public(chain_seed(n)) for n in range(1, 66)]
    assert chain[0]["prev_key"] == public(ROOT)


@pytest.mark.parametrize("case", CASES, ids=by_id)
def test_the_rotation_proof_vectors(case: dict[str, Any]) -> None:
    server = make_server(server_name=case["server_name"])
    server.api.clock.now_ms = case["now_ms"]
    user_id, _, token = logged_in(server, ROOT, register=True)
    if case["current_key"] != public(ROOT):
        # The account has rotated to the case's current key before.
        server.api.db.conn.execute(
            "INSERT INTO usir_auth_keys (public_key, user_id, position, statement, created_ts)"
            " VALUES (?, ?, 1, NULL, 0)",
            (case["current_key"], user_id),
        )
    before = positions(server, user_id)
    if case["result"] != "valid":
        status, code, message = refused(server, token, case["proof"])
        if case["result"] == "wrong_prev_key":
            assert (status, code) == (409, CONFLICT)
        else:
            assert (status, code) == (400, INVALID)
        assert message == f"rotation: {case['result']}"
        assert positions(server, user_id) == before
        return
    assert rotate(server, token, case["proof"]) == {"v": 1}
    new_key = case["proof"]["rotation"]["new_key"]
    assert positions(server, user_id) == [*before, (new_key, len(before))]
    stored = server.api.db.query(
        "SELECT statement FROM usir_auth_keys WHERE public_key = ?", (new_key,)
    )
    assert stored == [(signing.canonical_json(case["proof"]["rotation"]).decode(),)]
    # The old key logs in no more; the new one logs in to the same account.
    assert key_refusal(server, BY_KEY[case["current_key"]]) == SUPERSEDED
    assert server.key_login(BY_KEY[new_key], register=False)["user_id"] == user_id


def test_check_rotation_proof_follows_the_vectors() -> None:
    for case in CASES:
        current = signing.b64url_decode(case["current_key"])

        def check(case: dict[str, Any] = case, current: bytes = current) -> keys.Rotation:
            return keys.check_rotation_proof(
                case["proof"], case["server_name"], current, case["now_ms"]
            )

        if case["result"] == "valid":
            assert check().new_key == signing.b64url_decode(case["proof"]["rotation"]["new_key"])
            continue
        with pytest.raises(UsirError) as raised:
            check()
        assert str(raised.value.msg) == f"rotation: {case['result']}", case["id"]


@pytest.mark.parametrize("case", TEXTS, ids=by_id)
def test_the_rotation_proof_texts(case: dict[str, Any]) -> None:
    """The proof as JSON text inside the request body, read as strictly as every body
    (common.router): one with a duplicate key, at any depth, or that is no JSON at all is
    answered 400 M_NOT_JSON before any check; the rest reach the check of the proof."""
    server = make_server(server_name=case["server_name"])
    server.api.clock.now_ms = case["now_ms"]
    user_id, _, token = logged_in(server, BY_KEY[case["current_key"]], register=True)
    before = positions(server, user_id)
    body = '{"v": 1, "proof": ' + case["text"] + "}"
    status, answer = server.post_text("/auth/key/rotate", body, token=token)
    if case["result"] == "valid":
        assert (status, answer) == (200, {"v": 1})
        assert len(positions(server, user_id)) == len(before) + 1
        return
    try:
        signing.parse_json(case["text"])
    except signing.SignatureError:
        assert (status, answer["errcode"]) == (400, "M_NOT_JSON")
    else:
        assert (status, answer["errcode"]) == (400, INVALID)
        assert answer["msg"] == f"rotation: {case['result']}"
    assert positions(server, user_id) == before


# -- the server's own bookkeeping ------------------------------------------------------


def test_a_chain_holds_64_statements(server: Server, alice: tuple[str, str, str]) -> None:
    user_id, _, token = alice
    chain = CHAIN["chain-65"]["declaration"]["chain"]
    for n, link in enumerate(chain[:64], start=1):
        server.api.clock.advance(10_000)  # within the limit of rotations per account
        assert rotate(server, token, proof(server, link, chain_seed(n))) == {"v": 1}
    assert positions(server, user_id)[-1] == (public(chain_seed(64)), 64)
    assert CHAIN["chain-64"]["declaration"]["current_key"] == public(chain_seed(64))
    status, code, _ = refused(server, token, proof(server, chain[64], chain_seed(65)))
    assert (status, code) == (403, "USIR_AUTH_KEY_CHAIN_FULL")
    assert len(positions(server, user_id)) == 65
    # The 64th key still logs in.
    assert server.key_login(chain_seed(64), register=False)["user_id"] == user_id


def test_a_key_this_server_recorded_never_comes_back(
    server: Server, alice: tuple[str, str, str]
) -> None:
    user_id, _, token = alice
    logged_in(server, MALLORY, register=True)
    # Another account's root key.
    status, code, message = refused(server, token, proof(server, statement(ROOT, MALLORY), MALLORY))
    assert (status, code, message) == (400, INVALID, "rotation: known_key")
    # Back to a key the account replaced.
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    status, code, message = refused(server, token, proof(server, statement(SECOND, ROOT), ROOT))
    assert (status, code, message) == (400, INVALID, "rotation: known_key")
    assert [p for _, p in positions(server, user_id)] == [0, 1]


def test_only_the_first_statement_from_a_key_counts(
    server: Server, alice: tuple[str, str, str]
) -> None:
    user_id, _, token = alice
    accepted = proof(server, statement(ROOT, SECOND), SECOND)
    rotate(server, token, accepted)
    # The same rotation again (a retry that got no answer), and another one from the root.
    assert refused(server, token, accepted)[:2] == (409, CONFLICT)
    other = proof(server, statement(ROOT, THIRD), THIRD)
    assert refused(server, token, other) == (409, CONFLICT, "rotation: wrong_prev_key")
    # The app then logs in with the new key to see that it went through.
    assert server.key_login(SECOND, register=False)["user_id"] == user_id


def test_a_rotation_accepted_meanwhile_wins(server: Server, alice: tuple[str, str, str]) -> None:
    """Two rotations from the root key: the one committed first takes the position."""
    user_id, device, _ = alice
    first = keys.Rotation(signing.public_key_of(ROOT), signing.public_key_of(SECOND), {})
    second = keys.Rotation(signing.public_key_of(ROOT), signing.public_key_of(THIRD), {})
    api = server.api
    assert resolve(api.run_db_interaction("t", keys.rotate_txn, user_id, first, 0)) == (None, 1)
    assert resolve(api.run_db_interaction("t", keys.rotate_txn, user_id, second, 0)) == (
        "wrong_prev_key",
        1,
    )
    assert device  # the fixture's device is untouched by the store alone


def test_an_account_without_a_key_cannot_rotate(server: Server) -> None:
    resolve(server.api.register_user("bob"))
    result = resolve(server.auth.logins.issue("@bob:hs1.usir.test", kind="email", new_account=True))
    token = server.matrix_login(result.body())
    status, code, message = refused(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    assert (status, code, message) == (400, INVALID, "rotation: not_a_key_identity")


def test_the_body_and_the_token(server: Server, alice: tuple[str, str, str]) -> None:
    _, _, token = alice
    error = server.fails("POST", "/auth/key/rotate", {"v": 1, "proof": {}})
    assert (error.code, errcode(error)) == (401, "M_MISSING_TOKEN")
    assert refused(server, token, None)[:2] == (400, INVALID)
    error = server.fails("POST", "/auth/key/rotate", {"proof": {}}, token=token)
    assert (error.code, errcode(error)) == (400, "M_MISSING_PARAM")


def test_rotations_are_limited_per_account(server: Server, alice: tuple[str, str, str]) -> None:
    _, _, token = alice
    bad = proof(server, statement(ROOT, SECOND), SECOND, server_name="other.usir.test")
    for _ in range(10):
        assert refused(server, token, bad)[:2] == (400, INVALID)
    error = server.fails("POST", "/auth/key/rotate", {"v": 1, "proof": bad}, token=token)
    assert (error.code, errcode(error)) == (429, "M_LIMIT_EXCEEDED")


# -- what the old key had earned -----------------------------------------------------


def devices(server: Server, user_id: str) -> set[str]:
    return server.api.devices(user_id)


def test_the_other_devices_are_logged_out(server: Server, alice: tuple[str, str, str]) -> None:
    user_id, phone, token = alice
    # Someone holding the old seed logs in on another device and starts a takeover.
    _, other, _ = logged_in(server, ROOT)
    assert devices(server, user_id) == {phone, other}
    assert resolve(server.auth.takeovers.status(user_id))["state"] == "pending"
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    assert devices(server, user_id) == {phone}
    assert resolve(server.auth.takeovers.status(user_id)) == {"v": 1, "state": "none"}
    # The phone goes on with the new key, and is the only one.
    assert server.request("GET", "/auth/takeover/status", token=token)[0] == 200


def test_rotating_from_the_new_device_of_a_takeover(
    server: Server, alice: tuple[str, str, str]
) -> None:
    """The new phone rotates while the takeover is pending: the old phone goes, and the
    takeover is over, so its deadline logs nobody out."""
    user_id, old_phone, _ = alice
    _, new_phone, token = logged_in(server, ROOT)
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    assert devices(server, user_id) == {new_phone}
    server.api.clock.advance(60 * 60 * 1000)
    server.run_sweep()
    assert devices(server, user_id) == {new_phone}
    assert old_phone not in devices(server, user_id)


def test_login_tokens_of_the_old_key_stop_working(
    server: Server, alice: tuple[str, str, str]
) -> None:
    user_id, phone, token = alice
    pending = server.key_login(ROOT, register=False)  # verified, not yet used
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    with pytest.raises(SynapseError) as raised:
        server.matrix_login(pending)
    assert (raised.value.code, errcode(raised.value)) == (403, "USIR_AUTH_LOGIN_NOT_ALLOWED")
    assert devices(server, user_id) == {phone}


def test_a_login_verified_with_the_old_key_while_it_rotates(
    server: Server, alice: tuple[str, str, str]
) -> None:
    """The login read the old key as current, then the rotation was committed before
    the grant: the grant is refused, as the old key is."""
    user_id, _, token = alice
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    with pytest.raises(UsirError) as raised:
        resolve(server.auth.logins.issue(user_id, kind="key", new_account=False, key_position=0))
    assert errcode(raised.value) == SUPERSEDED
    assert server.api.db.query("SELECT 1 FROM usir_auth_login_grants") == []


def test_second_verifications_of_the_old_key_stop_working(
    server: Server, alice: tuple[str, str, str]
) -> None:
    user_id, _, token = alice
    credential = server.reauth_key(ROOT, user_id)["credential"]
    started = server.reauth_start("deactivate", "key", user_id=user_id)
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    error = server.fails("POST", "/auth/deactivate", {"v": 1, "credential": credential})
    assert errcode(error) == "USIR_AUTH_REAUTH_INVALID"
    # The verification started before is gone too, whichever key signs.
    for seed in (ROOT, SECOND):
        signature = server.reauth_signature(seed, started["reauth_id"])
        body = {"v": 1, "reauth_id": started["reauth_id"], "signature": signature}
        error = server.fails("POST", "/auth/reauth/verify", body)
        assert errcode(error) == "USIR_AUTH_KEY_SIGNATURE_INVALID"
    # One rotated meanwhile is refused; the new key verifies.
    with pytest.raises(UsirError) as raised:
        resolve(server.auth.reauth.store.issue(user_id, "deactivate", None, key_position=0))
    assert errcode(raised.value) == SUPERSEDED
    assert server.reauth_key(SECOND, user_id)["user_id"] == user_id


@pytest.mark.parametrize(("old", "new"), [(ROOT, SECOND), (SECOND, THIRD)], ids=["1st", "2nd"])
def test_a_device_created_after_the_first_round(
    server: Server, alice: tuple[str, str, str], old: bytes, new: bytes
) -> None:
    """A Matrix login used its grant just before the rotation, and Synapse created the
    device after the first round: the sweep's round logs it out. Every rotation has one."""
    user_id, phone, token = alice
    if old != ROOT:
        rotate(server, token, proof(server, statement(ROOT, old), old))
        server.api.clock.advance(SECOND_ROUND_MS)
        server.run_sweep()
    pending = server.key_login(old, register=False)
    used = resolve(server.auth.logins.check_login(user_id, pending["device_id"], None, [], "usir"))
    assert used == "NOT_SPAM"
    rotate(server, token, proof(server, statement(old, new), new))
    resolve(server.api.register_device(user_id, pending["device_id"]))
    assert devices(server, user_id) == {phone, pending["device_id"]}
    server.api.clock.advance(SECOND_ROUND_MS - 1)
    server.run_sweep()
    assert pending["device_id"] in devices(server, user_id)  # not yet
    server.api.clock.advance(1)
    server.run_sweep()
    assert devices(server, user_id) == {phone}
    assert resolve(server.auth.takeovers.status(user_id)) == {"v": 1, "state": "none"}
    # The sweeps are done with it; for a day it is known (test_late_devices.py).
    server.admin.calls.clear()
    for advance_ms, marks in ((KEEP_MS - SECOND_ROUND_MS - 1, 1), (1, 0)):
        server.api.clock.advance(advance_ms)
        server.run_sweep()
        assert server.admin.calls == []
        assert len(server.api.db.query("SELECT 1 FROM usir_auth_rotations")) == marks


def test_a_login_with_the_new_key_stays(server: Server, alice: tuple[str, str, str]) -> None:
    """A device that logs in with the new key between the two rounds, and the takeover it
    starts, are not the rotation's to undo."""
    user_id, phone, token = alice
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    _, tablet, _ = logged_in(server, SECOND)
    server.api.clock.advance(SECOND_ROUND_MS)
    server.run_sweep()
    assert devices(server, user_id) == {phone, tablet}
    takeover = resolve(server.auth.takeovers.status(user_id))
    assert (takeover["state"], takeover["new_device_id"]) == ("pending", tablet)


def test_the_sweep_logs_out_when_the_first_round_fails(
    server: Server, alice: tuple[str, str, str], monkeypatch: pytest.MonkeyPatch
) -> None:
    user_id, phone, token = alice
    _, other, _ = logged_in(server, ROOT)
    admin = server.module.ctx.admin

    async def unavailable(*args: Any, **kwargs: Any) -> None:
        raise ConnectionError("Synapse is restarting")

    with monkeypatch.context() as patch:
        patch.setattr(admin, "logout_devices", unavailable)
        assert rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND)) == {"v": 1}
        # The old key is refused already.
        assert key_refusal(server, ROOT) == SUPERSEDED
        server.api.clock.advance(KEEP_MS)
        server.run_sweep()
    assert devices(server, user_id) == {phone, other}
    # The device goes with the first sweep that can, however long it took.
    server.run_sweep()
    assert devices(server, user_id) == {phone}


def test_deactivation_drops_what_rotation_kept(server: Server, alice: tuple[str, str, str]) -> None:
    user_id, _, token = alice
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    credential = server.reauth_key(SECOND, user_id)["credential"]
    server.post("/auth/deactivate", {"v": 1, "credential": credential})
    assert server.api.db.query("SELECT 1 FROM usir_auth_keys") == []
    assert server.api.db.query("SELECT 1 FROM usir_auth_key_devices") == []
    assert server.api.db.query("SELECT 1 FROM usir_auth_rotations") == []


def test_the_logs_name_no_account_key_or_device(
    server: Server, alice: tuple[str, str, str], caplog: pytest.LogCaptureFixture
) -> None:
    user_id, phone, token = alice
    _, other, _ = logged_in(server, ROOT)
    with caplog.at_level(logging.INFO, logger="usir_synapse.auth"):
        rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
        server.api.clock.advance(SECOND_ROUND_MS)
        server.run_sweep()
    text = "\n".join(record.getMessage() for record in caplog.records)
    assert "rotated its key" in text
    for secret in (user_id, phone, other, public(ROOT), public(SECOND), user_id[1:].split(":")[0]):
        assert secret not in text


# -- login only -------------------------------------------------------------------------


def test_login_only_never_registers(server: Server) -> None:
    body = server.key_body(ROOT, register=False, login_only=True)
    error = server.fails("POST", "/auth/key/verify", body)
    assert (error.code, errcode(error)) == (404, "USIR_AUTH_KEY_NOT_REGISTERED")
    assert [user for user in server.api.users if user.startswith("@k")] == []
    assert server.api.db.query("SELECT 1 FROM usir_auth_keys") == []
    # The challenge is used up.
    error = server.fails("POST", "/auth/key/verify", body)
    assert (errcode(error), str(error.msg)) == (
        "USIR_AUTH_KEY_SIGNATURE_INVALID",
        "signature: wrong_challenge",
    )
    # Even with a solved puzzle.
    body = server.key_body(ROOT, register=True, login_only=True)
    assert errcode(server.fails("POST", "/auth/key/verify", body)) == "USIR_AUTH_KEY_NOT_REGISTERED"


def test_login_only_logs_in_as_a_login_does(server: Server, alice: tuple[str, str, str]) -> None:
    user_id, _, token = alice
    answer = server.post("/auth/key/verify", server.key_body(ROOT, register=False, login_only=True))
    assert (answer["user_id"], answer["new_account"]) == (user_id, False)
    rotate(server, token, proof(server, statement(ROOT, SECOND), SECOND))
    # The rotated key is found without the account ID, as recovery sends it.
    answer = server.post(
        "/auth/key/verify", server.key_body(SECOND, register=False, login_only=True)
    )
    assert answer["user_id"] == user_id
    body = server.key_body(ROOT, register=False, login_only=True)
    assert errcode(server.fails("POST", "/auth/key/verify", body)) == SUPERSEDED


def test_login_only_and_a_deactivated_account(server: Server, alice: tuple[str, str, str]) -> None:
    user_id, _, _ = alice
    credential = server.reauth_key(ROOT, user_id)["credential"]
    server.post("/auth/deactivate", {"v": 1, "credential": credential})
    body = server.key_body(ROOT, register=False, login_only=True)
    error = server.fails("POST", "/auth/key/verify", body)
    assert (error.code, errcode(error)) == (403, "M_USER_DEACTIVATED")


@pytest.mark.parametrize("value", ["yes", 1, 0, [], {}])
def test_login_only_is_a_boolean(server: Server, value: Any) -> None:
    body = server.key_body(ROOT, register=False, login_only=value)
    error = server.fails("POST", "/auth/key/verify", body)
    assert (error.code, errcode(error)) == (400, "M_INVALID_PARAM")


def test_without_login_only_nothing_changes(server: Server) -> None:
    body = server.key_body(ROOT, register=False, login_only=False)
    assert errcode(server.fails("POST", "/auth/key/verify", body)) == "USIR_AUTH_CHALLENGE_REQUIRED"
    answer = server.post("/auth/key/verify", server.key_body(ROOT, register=True, login_only=None))
    assert answer["new_account"] is True
