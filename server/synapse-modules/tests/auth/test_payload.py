# SPDX-License-Identifier: AGPL-3.0-only
"""Text that JSON's ``\\u`` escapes can write and nothing behind the endpoints can take.

PostgreSQL refuses U+0000 even in a comparison, and UTF-8 cannot carry half of a surrogate
pair, so a field that lets one through ends as a 500. The database of these tests is SQLite,
which takes U+0000: they look at the answer, not at whether something broke.
"""

from __future__ import annotations

from typing import Any
from urllib.parse import quote

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, make_server
from usir_synapse.auth import payload
from usir_synapse.common.signing import b64url

EMAIL = "alice@example.org"
USER = "@alice:hs1.usir.test"
KEY = b64url(bytes(32))
ODD = ("\x00", "@alice\x00:hs1.usir.test", "\ud800", "@alice\udfff:hs1.usir.test")

#: The text fields of the endpoints that need nothing before them, in a body that is right
#: otherwise. Signatures, puzzles and invite codes have rules of their own
#: (``signing.verify``, ``Pow.verify``, ``invites.normalize``).
FIELDS: dict[str, tuple[dict[str, Any], tuple[str, ...]]] = {
    "/auth/challenge": ({}, ("method",)),
    "/auth/email/start": ({"address": EMAIL}, ("address", "invite_code")),
    "/auth/email/verify": (
        {"session_id": "x", "code": "123456"},
        ("session_id", "code", "login_guard"),
    ),
    "/auth/phone/start": ({"address": "+8613800138000"}, ("address", "invite_code")),
    "/auth/phone/verify": (
        {"session_id": "x", "code": "123456"},
        ("session_id", "code", "login_guard"),
    ),
    "/auth/key/challenge": ({}, ("user_id",)),
    "/auth/key/verify": ({"public_key": KEY}, ("public_key", "user_id")),
    "/auth/oidc/nonce": ({}, ("provider",)),
    "/auth/oidc/google": ({"id_token": "a.b.c", "server_nonce": KEY}, ("id_token", "server_nonce")),
    "/auth/oidc/apple": ({"id_token": "a.b.c", "server_nonce": KEY}, ("id_token", "server_nonce")),
    "/auth/reauth/start": (
        {"purpose": "matrix_uia", "method": "email", "user_id": USER, "uia_session": "x"},
        ("purpose", "method", "user_id", "uia_session", "address"),
    ),
    "/auth/reauth/verify": ({"reauth_id": "x"}, ("reauth_id",)),
    "/auth/deactivate": ({}, ("credential",)),
}


@pytest.fixture
def server() -> Server:
    return make_server(email=True, sms=True, oidc=True, admin=True)


def alice(server: Server) -> dict[str, Any]:
    """An account with an email address; the next code can be sent to it at once."""
    login = server.email_login(EMAIL, challenge=server.challenge("email"))
    server.api.clock.advance(60_000)
    return login


def check(
    server: Server, method: str, path: str, body: dict[str, Any], field: str, **kwargs: Any
) -> None:
    for odd in ODD:
        e = server.fails(method, path, {"v": 1, **body, field: odd}, **kwargs)
        assert (e.code, e.errcode, e.msg) == (400, "M_INVALID_PARAM", f"{field} is invalid")


@pytest.mark.parametrize("path", FIELDS)
def test_fields_that_are_no_text(server: Server, path: str) -> None:
    body, fields = FIELDS[path]
    for field in fields:
        check(server, "POST", path, body, field)


def test_fields_of_a_second_verification(server: Server) -> None:
    user_id = alice(server)["user_id"]
    started = server.reauth_start("deactivate", "email", email=EMAIL)
    body = {"reauth_id": started["reauth_id"], "code": server.mailer.code(EMAIL)}
    path = "/auth/reauth/verify"
    check(server, "POST", path, body, "code", address="203.0.113.1")
    check(server, "POST", path, body, "login_guard", address="203.0.113.2")
    assert server.post(path, {"v": 1, **body})["user_id"] == user_id  # no attempt was lost
    google = server.reauth_start("deactivate", "google", user_id=user_id)
    check(server, "POST", path, {"reauth_id": google["reauth_id"]}, "id_token")


def test_fields_of_a_login_passphrase(server: Server) -> None:
    login = alice(server)
    token = server.matrix_login(login)
    body = {"passphrase": "correct horse battery"}
    for field in ("passphrase", "credential"):
        check(server, "PUT", "/auth/login_guard", body, field, token=token)
    check(server, "DELETE", "/auth/login_guard", {}, "credential", token=token)
    assert server.request("PUT", "/auth/login_guard", {"v": 1, **body}, token=token)[0] == 200

    cookie = server.admin_login()
    path = f"/accounts/{quote(login['user_id'], safe='')}/login_guard"
    for odd in ODD:
        status, answer, _ = server.admin_request(
            "DELETE", path, {"v": 1, "note": odd}, cookie=cookie
        )
        assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def test_an_admin_link_that_is_no_text(server: Server) -> None:
    for odd in ODD:
        status, answer, _ = server.admin_request("POST", "/session", {"v": 1, "link_token": odd})
        assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def test_a_matrix_stage_that_is_no_text(server: Server) -> None:
    user_id = alice(server)["user_id"]
    answer = server.reauth_email(EMAIL, "matrix_uia", user_id=user_id, uia_session="s")
    credential = answer["credential"]
    for odd in ODD:
        for user, given, session in (
            (odd, credential, "s"),
            (user_id, odd, "s"),
            (user_id, credential, odd),
        ):
            identifier = {"type": "m.id.user", "user": user}
            with pytest.raises(SynapseError) as raised:
                server.uia(user_id, given, session, identifier=identifier)
            assert raised.value.code == 401
    assert server.uia(user_id, credential, "s") == user_id


def test_other_text_passes() -> None:
    for text in ("x", "中文", "\U0001f600", "\u00a0", "a\tb", "\uffff"):
        assert payload.is_text(text)
        assert payload.string({"field": text}, "field") == text
