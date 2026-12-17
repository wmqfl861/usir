# SPDX-License-Identifier: AGPL-3.0-only
"""Key-login signatures against contracts/testvectors/identity/key-login.json (C7).

Every case runs three ways: through ``keys.check_signature`` with the challenge the
server expects, as the answer to a login challenge (``/auth/key/verify``), and as the
answer to a second verification (``/auth/reauth/verify``), whose challenge is the
reauth_id. The server issues the case's challenge and its clock reads the case's
``now_ms``. A valid case passes each way; every other case is refused with
USIR_AUTH_KEY_SIGNATURE_INVALID: the reason codes of the vectors are for comparison only.
"""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
from types import ModuleType, SimpleNamespace
from typing import Any

import pytest

from tests.auth.harness import Server, errcode, load_vectors, make_server
from usir_synapse.auth import keys, nonces, reauth
from usir_synapse.auth.ids import key_localpart
from usir_synapse.common import signing
from usir_synapse.common.errors import UsirError

VECTORS = load_vectors("identity/key-login.json")
CASES = VECTORS["cases"]
LOGIN = next(case for case in CASES if case["id"] == "login")
INVALID = "USIR_AUTH_KEY_SIGNATURE_INVALID"


def by_id(case: dict[str, Any]) -> str:
    return str(case["id"])


@contextmanager
def drawing(module: ModuleType, value: bytes) -> Iterator[None]:
    """``module`` draws ``value`` as its random bytes: the challenge of a case."""

    def token_bytes(n: int) -> bytes:
        assert n == len(value)
        return value

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(module, "secrets", SimpleNamespace(token_bytes=token_bytes))
        yield


def server_at(case: dict[str, Any]) -> Server:
    """A server with the case's name, its clock at the case's ``now_ms``."""
    server = make_server(server_name=case["server_name"])
    server.api.clock.now_ms = case["now_ms"]
    return server


def login_body(server: Server, case: dict[str, Any]) -> dict[str, Any]:
    """A registration with the case's signature, after the server issued its challenge."""
    with drawing(nonces, signing.b64url_decode(case["challenge"])):
        issued = server.post("/auth/key/challenge", {"v": 1})
    assert issued["challenge"] == case["challenge"]
    return {
        "v": 1,
        "public_key": case["public_key"],
        "signature": case["signature"],
        "challenge": server.challenge("key"),
    }


def refused(server: Server, path: str, body: dict[str, Any]) -> tuple[int, str]:
    error = server.fails("POST", path, body)
    return error.code, errcode(error)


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
        # The callers compare the challenge: a login uses the issued one up, a second
        # verification compares it with the reauth_id.
        assert keys.check_signature(*args).challenge != expected
    else:
        with pytest.raises(UsirError) as raised:
            keys.check_signature(*args)
        assert errcode(raised.value) == INVALID


@pytest.mark.parametrize("case", CASES, ids=by_id)
def test_as_a_login(case: dict[str, Any]) -> None:
    server = server_at(case)
    body = login_body(server, case)
    if case["result"] != "valid":
        assert refused(server, "/auth/key/verify", body) == (401, INVALID)
        assert server.api.db.query("SELECT user_id FROM usir_auth_keys") == []
        return
    answer = server.post("/auth/key/verify", body)
    public_key = signing.b64url_decode(case["public_key"])
    assert answer["user_id"] == f"@{key_localpart(public_key)}:{case['server_name']}"
    assert answer["new_account"] is True
    server.matrix_login(answer)
    # Once only.
    assert refused(server, "/auth/key/verify", body) == (401, INVALID)


@pytest.mark.parametrize("case", CASES, ids=by_id)
def test_as_a_second_verification(case: dict[str, Any]) -> None:
    server = server_at(case)
    registered = server.post("/auth/key/verify", login_body(server, LOGIN))
    server.matrix_login(registered)
    user_id = registered["user_id"]
    with drawing(reauth, signing.b64url_decode(case["challenge"])):
        started = server.reauth_start("deactivate", "key", user_id=user_id)
    assert started["reauth_id"] == case["challenge"]
    body = {"v": 1, "reauth_id": started["reauth_id"], "signature": case["signature"]}
    if case["result"] != "valid":
        assert refused(server, "/auth/reauth/verify", body) == (401, INVALID)
        return
    assert server.post("/auth/reauth/verify", body)["user_id"] == user_id
    assert refused(server, "/auth/reauth/verify", body) == (401, INVALID)
