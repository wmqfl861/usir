# SPDX-License-Identifier: AGPL-3.0-only
"""Second-verification signatures against contracts/testvectors/identity/key-reauth.json.

Every case runs two ways: through ``keys.check_reauth_signature`` with the ``reauth_id``
and purpose the server expects, and as the answer to ``/auth/reauth/verify``. There the
account of the vector key registers with the login case of key-login.json (same key,
server and time), then the server issues the case's ``reauth_id`` for the case's purpose
and its clock reads the case's ``now_ms``. A valid case gives a credential; every other
case is refused with USIR_AUTH_KEY_SIGNATURE_INVALID and the case's reason code, and
leaves the verification open. The ``texts`` go in as the JSON text of the request body.
"""

from __future__ import annotations

import json
from typing import Any

import pytest

from tests.auth.harness import Server, drawing, errcode, load_vectors, reason
from tests.auth.test_key_login_vectors import LOGIN, login_body, server_at
from usir_synapse.auth import keys, reauth
from usir_synapse.common import signing
from usir_synapse.common.errors import UsirError

VECTORS = load_vectors("identity/key-reauth.json")
CASES = VECTORS["cases"]
TEXTS = VECTORS["texts"]
INVALID = "USIR_AUTH_KEY_SIGNATURE_INVALID"
SESSION = "uia-session-1"


def by_id(case: dict[str, Any]) -> str:
    return str(case["id"])


def registered(case: dict[str, Any]) -> tuple[Server, str]:
    """A server at the case's time with the account of the vector key: its user ID."""
    assert (case["public_key"], case["server_name"], case["now_ms"]) == (
        LOGIN["public_key"],
        LOGIN["server_name"],
        LOGIN["now_ms"],
    )
    server = server_at(case)
    answer = server.post("/auth/key/verify", login_body(server, LOGIN))
    assert answer["new_account"] is True
    return server, str(answer["user_id"])


def started(server: Server, case: dict[str, Any], user_id: str) -> str:
    """reauth/start for the case's purpose, the server drawing the case's reauth_id."""
    fields: dict[str, Any] = {"user_id": user_id}
    if case["purpose"] == "matrix_uia":
        fields["uia_session"] = SESSION
    with drawing(reauth, signing.b64url_decode(case["reauth_id"])):
        answer = server.reauth_start(case["purpose"], "key", **fields)
    assert answer["reauth_id"] == case["reauth_id"]
    return str(answer["reauth_id"])


def test_the_vectors_are_for_this_check() -> None:
    assert VECTORS["format"] == "usir-testvectors-v1"
    assert {case["signature"].get("ctx") for case in CASES} >= {keys.REAUTH_CTX, keys.LOGIN_CTX}
    signed = {purpose for purpose, methods in reauth.PURPOSES.items() if "key" in methods}
    assert {case["purpose"] for case in CASES} == signed
    assert sum(case["result"] == "valid" for case in CASES) >= 2
    assert len({case["id"] for case in CASES}) == len(CASES)


@pytest.mark.parametrize("case", CASES, ids=by_id)
def test_check_reauth_signature(case: dict[str, Any]) -> None:
    def check() -> None:
        keys.check_reauth_signature(
            case["signature"],
            signing.b64url_decode(case["public_key"]),
            case["server_name"],
            reauth_id=case["reauth_id"],
            purpose=case["purpose"],
            now_ms=case["now_ms"],
        )

    if case["result"] == "valid":
        check()
        return
    with pytest.raises(UsirError) as raised:
        check()
    assert errcode(raised.value) == INVALID
    assert reason(raised.value) == case["result"]


@pytest.mark.parametrize("case", CASES, ids=by_id)
def test_as_a_second_verification(case: dict[str, Any]) -> None:
    server, user_id = registered(case)
    reauth_id = started(server, case, user_id)
    body = {"v": 1, "reauth_id": reauth_id, "signature": case["signature"]}
    if case["result"] != "valid":
        error = server.fails("POST", "/auth/reauth/verify", body)
        assert (error.code, errcode(error), reason(error)) == (401, INVALID, case["result"])
        assert server.api.db.query("SELECT user_id FROM usir_auth_reauth_credentials") == []
        return
    answer = server.post("/auth/reauth/verify", body)
    assert answer["user_id"] == user_id
    rows = server.api.db.query("SELECT user_id, purpose FROM usir_auth_reauth_credentials")
    assert rows == [(user_id, case["purpose"])]
    # Once only.
    error = server.fails("POST", "/auth/reauth/verify", body)
    assert (error.code, reason(error)) == (401, "wrong_reauth_id")


def test_a_refusal_leaves_the_verification_open() -> None:
    by_name = {case["id"]: case for case in CASES}
    server, user_id = registered(by_name["deactivate"])
    reauth_id = started(server, by_name["deactivate"], user_id)
    for refused in ("other-purpose", "login-signature", "ts-too-new", "other-key"):
        body = {"v": 1, "reauth_id": reauth_id, "signature": by_name[refused]["signature"]}
        assert reason(server.fails("POST", "/auth/reauth/verify", body)) != "valid"
    body = {"v": 1, "reauth_id": reauth_id, "signature": by_name["deactivate"]["signature"]}
    assert server.post("/auth/reauth/verify", body)["user_id"] == user_id


def test_a_second_verification_signature_is_no_login() -> None:
    """The valid second verification, sent as the answer to a login challenge."""
    case = next(case for case in CASES if case["id"] == "deactivate")
    server, _ = registered(case)
    body = {**login_body(server, LOGIN), "signature": case["signature"]}
    del body["challenge"]  # the account exists: a login, no puzzle
    error = server.fails("POST", "/auth/key/verify", body)
    assert (error.code, errcode(error), reason(error)) == (401, INVALID, "wrong_ctx")


@pytest.mark.parametrize("case", TEXTS, ids=by_id)
def test_texts_as_a_second_verification(case: dict[str, Any]) -> None:
    """The signature as JSON text inside the request body: a duplicate key is answered
    400 M_NOT_JSON by the router (common.router) before any check."""
    server, user_id = registered(case)
    reauth_id = started(server, case, user_id)
    text = json.dumps({"v": 1, "reauth_id": reauth_id})[:-1] + ', "signature": ' + case["text"]
    status, answer = server.post_text("/auth/reauth/verify", text + "}")
    if case["result"] == "valid":
        assert status == 200, answer
        assert answer["user_id"] == user_id
        return
    try:
        signing.parse_json(case["text"])
    except signing.SignatureError:
        assert (status, answer["errcode"]) == (400, "M_NOT_JSON")
    else:
        assert (status, answer["errcode"]) == (401, INVALID)
        assert answer["msg"] == f"signature: {case['result']}"
    assert server.api.db.query("SELECT user_id FROM usir_auth_reauth_credentials") == []
