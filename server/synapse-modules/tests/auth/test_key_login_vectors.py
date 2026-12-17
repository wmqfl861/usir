# SPDX-License-Identifier: AGPL-3.0-only
"""Key-login signatures against contracts/testvectors/identity/key-login.json (C7).

Every case runs two ways: through ``keys.check_signature`` with the challenge the
server expects, and as the answer to a login challenge (``/auth/key/verify``). The
server issues the case's challenge and its clock reads the case's ``now_ms``. A valid
case passes; every other case is refused with USIR_AUTH_KEY_SIGNATURE_INVALID, whose
message ends with the case's reason code. The ``texts`` go in as the JSON text of the
request body. A second verification signs another object (test_key_reauth_vectors.py).
"""

from __future__ import annotations

import json
from typing import Any

import pytest

from tests.auth.harness import (
    Server,
    drawing,
    errcode,
    load_vectors,
    make_server,
    reason,
)
from usir_synapse.auth import keys, nonces
from usir_synapse.auth.ids import key_localpart
from usir_synapse.common import signing
from usir_synapse.common.errors import UsirError

VECTORS = load_vectors("identity/key-login.json")
CASES = VECTORS["cases"]
TEXTS = VECTORS["texts"]
LOGIN = next(case for case in CASES if case["id"] == "login")
INVALID = "USIR_AUTH_KEY_SIGNATURE_INVALID"


def by_id(case: dict[str, Any]) -> str:
    return str(case["id"])


def server_at(case: dict[str, Any]) -> Server:
    """A server with the case's name, its clock at the case's ``now_ms``."""
    server = make_server(server_name=case["server_name"])
    server.api.clock.now_ms = case["now_ms"]
    return server


def login_body(server: Server, case: dict[str, Any]) -> dict[str, Any]:
    """A registration with the case's signature, after the server issued its challenge.
    A text case has no signature object; the caller writes its text into the body."""
    with drawing(nonces, signing.b64url_decode(case["challenge"])):
        issued = server.post("/auth/key/challenge", {"v": 1})
    assert issued["challenge"] == case["challenge"]
    body = {"v": 1, "public_key": case["public_key"], "challenge": server.challenge("key")}
    if "signature" in case:
        body["signature"] = case["signature"]
    return body


def test_the_vectors_are_for_this_check() -> None:
    assert VECTORS["format"] == "usir-testvectors-v1"
    assert {case["signature"].get("ctx") for case in CASES} >= {keys.LOGIN_CTX}
    assert sum(case["result"] == "valid" for case in CASES) >= 2
    assert len({case["id"] for case in CASES}) == len(CASES)


@pytest.mark.parametrize("case", CASES, ids=by_id)
def test_check_signature(case: dict[str, Any]) -> None:
    public_key = signing.b64url_decode(case["public_key"])
    expected = signing.b64url_decode(case["challenge"])
    args = (case["signature"], public_key, case["server_name"], case["now_ms"])
    if case["result"] == "valid":
        assert keys.check_signature(*args) == keys.KeyLogin(public_key, expected)
    elif case["result"] == "wrong_challenge":
        # The caller uses the issued challenge up, so it finds another one wrong.
        assert keys.check_signature(*args).challenge != expected
    else:
        with pytest.raises(UsirError) as raised:
            keys.check_signature(*args)
        assert errcode(raised.value) == INVALID
        assert reason(raised.value) == case["result"]


@pytest.mark.parametrize("case", CASES, ids=by_id)
def test_as_a_login(case: dict[str, Any]) -> None:
    server = server_at(case)
    body = login_body(server, case)
    if case["result"] != "valid":
        error = server.fails("POST", "/auth/key/verify", body)
        assert (error.code, errcode(error), reason(error)) == (401, INVALID, case["result"])
        assert server.api.db.query("SELECT user_id FROM usir_auth_keys") == []
        return
    answer = server.post("/auth/key/verify", body)
    public_key = signing.b64url_decode(case["public_key"])
    assert answer["user_id"] == f"@{key_localpart(public_key)}:{case['server_name']}"
    assert answer["new_account"] is True
    server.matrix_login(answer)
    # Once only.
    error = server.fails("POST", "/auth/key/verify", body)
    assert (error.code, reason(error)) == (401, "wrong_challenge")


@pytest.mark.parametrize("case", TEXTS, ids=by_id)
def test_texts_as_a_login(case: dict[str, Any]) -> None:
    """The signature as JSON text inside the request body. The router parses bodies
    strictly (common.router): one with a duplicate key or that is no JSON at all is
    answered 400 M_NOT_JSON before any check; the rest reach the signature check."""
    server = server_at(case)
    body = login_body(server, case)
    text = json.dumps(body)[:-1] + ', "signature": ' + case["text"] + "}"
    status, answer = server.post_text("/auth/key/verify", text)
    if case["result"] == "valid":
        assert status == 200, answer
        assert answer["new_account"] is True
        return
    try:
        signing.parse_json(case["text"])
    except signing.SignatureError:
        assert (status, answer["errcode"]) == (400, "M_NOT_JSON")
    else:
        assert (status, answer["errcode"]) == (401, INVALID)
        assert answer["msg"] == f"signature: {case['result']}"
    assert server.api.db.query("SELECT user_id FROM usir_auth_keys") == []
