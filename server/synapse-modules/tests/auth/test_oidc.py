# SPDX-License-Identifier: AGPL-3.0-only
"""Google and Apple logins: identity tokens, the providers' keys, the nonce of C7."""

from __future__ import annotations

import json
import logging
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError
from twisted.internet import defer

from tests.auth.harness import (
    APPLE_CLIENT_IDS,
    GOOGLE_CLIENT_IDS,
    IDENTITY_KEY,
    Server,
    errcode,
    load_vectors,
    make_server,
)
from tests.auth.oidc_provider import FakeProvider, JwksSender, b64url, jwk_of, rsa_key, segment
from usir_synapse.auth import oidc
from usir_synapse.auth.service import INVITE_REQUIRED, registration_tunable
from usir_synapse.common import signing
from usir_synapse.common.http import TimedHttpSender
from usir_synapse.common.service import HttpResponse
from usir_synapse.common.testing import resolve

NONCES = load_vectors("oidc-nonce/nonce.json")
REAUTH_NONCES = load_vectors("oidc-nonce/reauth.json")
TOKEN_INVALID = (401, "USIR_AUTH_OIDC_TOKEN_INVALID")
NONCE_MISMATCH = (401, "USIR_AUTH_OIDC_NONCE_MISMATCH")
ALICE = "108345762298516433777"
BOB = "001234.9f86d081884c7d659a2feaa0c55ad015.0911"


@pytest.fixture
def server() -> Server:
    return make_server(oidc=True)


def refused(server: Server, path: str, body: Any) -> tuple[int, str]:
    error = server.fails("POST", path, body)
    return error.code, errcode(error)


def registration(server: Server) -> dict[str, Any]:
    status, info = server.request("GET", "/server_info")
    assert status == 200
    return dict(info["registration"])


def database_text(server: Server) -> str:
    """Every row of every table, as text."""
    tables = server.api.db.query("SELECT name FROM sqlite_master WHERE type = 'table'")
    rows = [server.api.db.query(f'SELECT * FROM "{name}"') for (name,) in tables]  # noqa: S608
    return repr(rows)


def set_tunable(server: Server, key: str, value: Any) -> None:
    resolve(server.module.ctx.tunables.update({key: value}))


# -- the nonce of C7 -----------------------------------------------------------------------


@pytest.mark.parametrize("case", NONCES["cases"], ids=lambda c: c["id"])
def test_the_nonce_matches_the_vectors(case: dict[str, Any]) -> None:
    server_nonce = signing.b64url_decode(case["server_nonce"])
    preimage = oidc.NONCE_LABEL + server_nonce + case["server_name"].encode("utf-8")
    assert preimage.hex() == case["preimage_hex"]
    assert oidc.oidc_nonce(server_nonce, case["server_name"]) == case["nonce"]


@pytest.mark.parametrize("case", REAUTH_NONCES["cases"], ids=lambda c: c["id"])
def test_the_reauth_nonce_matches_the_vectors(case: dict[str, Any]) -> None:
    """The nonce of a second verification (reauth.py), never the login nonce."""
    reauth_id = signing.b64url_decode(case["reauth_id"])
    preimage = oidc.REAUTH_LABEL + reauth_id + case["server_name"].encode("utf-8")
    assert preimage.hex() == case["preimage_hex"]
    assert oidc.reauth_nonce(reauth_id, case["server_name"]) == case["nonce"]
    assert oidc.oidc_nonce(reauth_id, case["server_name"]) == case["login_nonce"] != case["nonce"]


@pytest.mark.parametrize(
    "case", [*NONCES["refused"], *REAUTH_NONCES["refused"]], ids=lambda c: c["id"]
)
def test_no_server_under_a_name_the_app_refuses(case: dict[str, Any]) -> None:
    """The app computes no nonce for these names, so nobody could log in there."""
    assert case["error"] == "invalid_server_name"
    with pytest.raises(ValueError, match="server_name must be"):
        make_server(server_name=case["server_name"])


# -- registration and login ----------------------------------------------------------------


@pytest.mark.parametrize("provider", ["google", "apple"])
def test_register_then_log_in(server: Server, provider: str) -> None:
    first = server.oidc_login(provider, sub=ALICE)
    user_id = first["user_id"]
    assert user_id.startswith("@u") and user_id.endswith(":hs1.usir.test")
    assert first["new_account"] is True and first["takeover_required"] is False
    server.matrix_login(first)
    # A login needs no puzzle; the account has a device, so the new one takes over.
    second = server.oidc_login(provider, register=False, sub=ALICE)
    assert second["user_id"] == user_id
    assert second["new_account"] is False and second["takeover_required"] is True
    # Only the keyed hash of the account ID is kept.
    rows = server.api.db.query("SELECT kind, digest, user_id FROM usir_auth_identities")
    assert rows == [(provider, server.auth.identity_key().digest(provider, ALICE), user_id)]
    assert ALICE not in database_text(server)


def test_each_provider_and_account_has_its_own_account(server: Server) -> None:
    ids = {
        (provider, sub): server.oidc_login(provider, sub=sub)["user_id"]
        for provider in ("google", "apple")
        for sub in (ALICE, BOB)
    }
    assert len(set(ids.values())) == 4


def test_tokens_of_the_system_component_and_the_web_flow(server: Server) -> None:
    for provider, client_ids in (("google", GOOGLE_CLIENT_IDS), ("apple", APPLE_CLIENT_IDS)):
        first = server.oidc_login(provider, aud=client_ids[0])
        second = server.oidc_login(provider, register=False, aud=client_ids[1])
        assert second["user_id"] == first["user_id"]


def test_googles_other_issuer(server: Server) -> None:
    server.oidc_login("google", iss="accounts.google.com")
    body = server.oidc_body("apple", iss="appleid.apple.com")
    assert refused(server, "/auth/oidc/apple", body) == TOKEN_INVALID


def test_a_registration_needs_a_puzzle(server: Server) -> None:
    body = server.oidc_body("google", register=False)
    assert refused(server, "/auth/oidc/google", body) == (400, "USIR_AUTH_CHALLENGE_REQUIRED")
    body["challenge"] = server.challenge("key")  # a puzzle for another method
    assert refused(server, "/auth/oidc/google", body) == (400, "USIR_AUTH_CHALLENGE_INVALID")
    # Neither used the server nonce up.
    body["challenge"] = server.challenge("google")
    assert server.post("/auth/oidc/google", body)["new_account"] is True


def test_a_token_works_once(server: Server) -> None:
    body = server.oidc_body("google")
    server.post("/auth/oidc/google", body)
    body["challenge"] = server.challenge("google")
    assert refused(server, "/auth/oidc/google", body) == NONCE_MISMATCH


def test_a_token_made_for_another_server(server: Server) -> None:
    server_nonce = server.oidc_nonce("google")
    body = {
        "v": 1,
        "id_token": server.id_token("google", server_nonce, server_name="hs2.usir.test"),
        "server_nonce": signing.b64url(server_nonce),
        "challenge": server.challenge("google"),
    }
    assert refused(server, "/auth/oidc/google", body) == NONCE_MISMATCH
    # The same token on the server it was made for: that one never issued the nonce.
    other = make_server(server_name="hs2.usir.test", oidc=True)
    body["challenge"] = other.challenge("google")
    assert refused(other, "/auth/oidc/google", body) == NONCE_MISMATCH
    # The server nonce is still good here, for a token made for this server.
    body["id_token"] = server.id_token("google", server_nonce)
    body["challenge"] = server.challenge("google")
    assert server.post("/auth/oidc/google", body)["new_account"] is True


def test_nonces_that_do_not_match(server: Server) -> None:
    google_nonce = server.oidc_nonce("google")
    apple_nonce = server.oidc_nonce("apple")
    unknown = bytes(32)
    cases = [
        # a token without a nonce, or with one made for another server nonce
        (google_nonce, server.providers["google"].token(server.now_s(), sub=ALICE, nonce=None)),
        (google_nonce, server.id_token("google", apple_nonce)),
        # the server nonce of the other provider
        (apple_nonce, server.id_token("google", apple_nonce)),
        # a server nonce this server never issued
        (unknown, server.id_token("google", unknown)),
    ]
    for server_nonce, token in cases:
        body = {
            "v": 1,
            "id_token": token,
            "server_nonce": signing.b64url(server_nonce),
            "challenge": server.challenge("google"),
        }
        assert refused(server, "/auth/oidc/google", body) == NONCE_MISMATCH


def test_server_nonces_expire(server: Server) -> None:
    answer = server.post("/auth/oidc/nonce", {"v": 1, "provider": "apple"})
    assert answer["expires_ts"] == server.api.clock.now_ms + oidc.SERVER_NONCE_TTL_MS
    server_nonce = signing.b64url_decode(answer["server_nonce"])
    assert len(server_nonce) == 32
    server.api.clock.advance(oidc.SERVER_NONCE_TTL_MS)
    body = {
        "v": 1,
        "id_token": server.id_token("apple", server_nonce),
        "server_nonce": answer["server_nonce"],
        "challenge": server.challenge("apple"),
    }
    assert refused(server, "/auth/oidc/apple", body) == NONCE_MISMATCH


def test_registration_rules(server: Server) -> None:
    existing = server.oidc_login("google", sub=ALICE)
    set_tunable(server, registration_tunable("google"), False)
    assert server.oidc_login("google", register=False, sub=ALICE)["user_id"] == existing["user_id"]
    body = server.oidc_body("google", sub=BOB)
    assert refused(server, "/auth/oidc/google", body) == (403, "USIR_AUTH_METHOD_DISABLED")
    set_tunable(server, registration_tunable("google"), True)
    set_tunable(server, INVITE_REQUIRED, True)
    assert refused(server, "/auth/oidc/google", body) == (403, "USIR_AUTH_INVITE_CODE_REQUIRED")
    body["invite_code"] = "NOPE-NOPE-NOPE"
    assert refused(server, "/auth/oidc/google", body) == (403, "USIR_AUTH_INVITE_CODE_INVALID")
    # Every refusal left the server nonce and the puzzle unused.
    invite = resolve(server.auth.invites.create(max_uses=1))
    body["invite_code"] = invite.code
    assert server.post("/auth/oidc/google", body)["new_account"] is True
    taken = resolve(server.auth.invites.get(invite.code))
    assert taken is not None and taken.uses == 1


@pytest.mark.parametrize("claimed", [False, True], ids=["fresh", "interrupted before"])
def test_two_registrations_of_one_account_at_the_same_moment(server: Server, claimed: bool) -> None:
    """Two taps on the button. The second request arrives while Synapse creates the account
    for the first one, and gets the same account."""
    set_tunable(server, INVITE_REQUIRED, True)
    if claimed:
        digest = server.auth.identity_key().digest("google", ALICE)
        user_id = server.api.get_qualified_user_id("uaaaaaaaaaaaaaaaa")
        resolve(server.auth.identities.claim("google", digest, user_id))
    invites = [resolve(server.auth.invites.create(max_uses=1)).code for _ in range(2)]
    bodies = [{**server.oidc_body("google", sub=ALICE), "invite_code": code} for code in invites]
    creating: defer.Deferred[None] = defer.Deferred()
    creates = server.api.register_user

    async def register_user(localpart: str, **kwargs: Any) -> str:
        await creating
        return await creates(localpart, **kwargs)

    server.api.register_user = register_user  # type: ignore[assignment, method-assign]
    waiting = [server.under_way("POST", "/auth/oidc/google", body) for body in bodies]
    assert not any(d.called for d in waiting)
    creating.callback(None)
    first, second = (resolve(d)[1] for d in waiting)
    assert first["user_id"] == second["user_id"] and first["user_id"] in server.api.users
    assert (first["new_account"], second["new_account"]) == (True, False)
    # Only the first one's invite code is spent.
    assert [resolve(server.auth.invites.get(code)).uses for code in invites] == [1, 0]


def test_a_deactivated_account(server: Server) -> None:
    result = server.oidc_login("apple", sub=ALICE)
    server.api.users[result["user_id"]].deactivated = True
    body = server.oidc_body("apple", register=False, sub=ALICE)
    error = server.fails("POST", "/auth/oidc/apple", body)
    assert (error.code, errcode(error)) == (403, "M_USER_DEACTIVATED")


def test_not_configured() -> None:
    server = make_server()
    for provider in ("google", "apple"):
        assert refused(server, "/auth/oidc/nonce", {"v": 1, "provider": provider}) == (
            403,
            "USIR_AUTH_METHOD_DISABLED",
        )
        body = {"v": 1, "id_token": "a.b.c", "server_nonce": signing.b64url(bytes(32))}
        assert refused(server, f"/auth/oidc/{provider}", body) == (403, "USIR_AUTH_METHOD_DISABLED")
    info = registration(server)
    assert "google" not in info["login_methods"] and "apple" not in info["login_methods"]


def test_server_info_lists_them(server: Server) -> None:
    info = registration(server)
    assert info["methods"] == ["google", "apple", "key"]
    assert info["login_methods"] == ["google", "apple", "key"]
    assert set(info["challenge"]) == {"google", "apple", "key"}


def test_bad_bodies(server: Server) -> None:
    good = server.oidc_body("google")
    for name, value in (
        ("id_token", None),
        ("id_token", 7),
        ("id_token", "x" * (oidc.MAX_TOKEN_CHARS + 1)),
        ("server_nonce", None),
        ("server_nonce", signing.b64url(bytes(16))),
        ("server_nonce", good["server_nonce"] + "="),
    ):
        body = {k: v for k, v in good.items() if k != name}
        if value is not None:
            body[name] = value
        error = server.fails("POST", "/auth/oidc/google", body)
        assert error.code == 400, (name, value)
    assert refused(server, "/auth/oidc/nonce", {"v": 1, "provider": "facebook"}) == (
        400,
        "M_INVALID_PARAM",
    )


def test_nothing_of_the_token_is_logged(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG)
    body = server.oidc_body("google", sub=ALICE, email="alice@example.org")
    server.post("/auth/oidc/google", body)
    signed, dot, signature = body["id_token"].rpartition(".")
    changed = ("B" if signature[0] == "A" else "A") + signature[1:]
    bad = dict(body, id_token=signed + dot + changed)
    assert refused(server, "/auth/oidc/google", bad) == TOKEN_INVALID
    for secret in (ALICE, "alice@example.org", body["id_token"], body["server_nonce"]):
        assert secret not in caplog.text


# -- what is wrong with a token ---------------------------------------------------------------


def _claims(server: Server, provider: str, server_nonce: bytes, **override: Any) -> dict[str, Any]:
    nonce = oidc.oidc_nonce(server_nonce, server.api.server_name)
    return server.providers[provider].claims(server.now_s(), sub=ALICE, nonce=nonce, **override)


def _header(server: Server, **override: Any) -> dict[str, Any]:
    header = {"alg": "RS256", "kid": server.providers["google"].kid, "typ": "JWT"}
    header.update(override)
    return {k: v for k, v in header.items() if v is not None}


BAD_TOKENS: dict[str, Any] = {
    "alg none": lambda s, c: _unsigned(_header(s, alg="none"), c),
    "alg HS256": lambda s, c: s.providers["google"].sign(c, header=_header(s, alg="HS256")),
    "alg RS512": lambda s, c: s.providers["google"].sign(c, header=_header(s, alg="RS512")),
    "no kid": lambda s, c: s.providers["google"].sign(c, header=_header(s, kid=None)),
    "unknown kid": lambda s, c: s.providers["google"].sign(c, header=_header(s, kid="nope")),
    "the other provider's kid": lambda s, c: s.providers["google"].sign(
        c, header=_header(s, kid=s.providers["apple"].kid), key=rsa_key(1)
    ),
    "another type": lambda s, c: s.providers["google"].sign(c, header=_header(s, typ="at+jwt")),
    "a critical header": lambda s, c: s.providers["google"].sign(
        c, header=_header(s, crit=["exp"])
    ),
    "a key in the header": lambda s, c: s.providers["google"].sign(
        c, header=_header(s, kid="mine", jwk=jwk_of("mine", rsa_key(2))), key=rsa_key(2)
    ),
    "signed by another key": lambda s, c: s.providers["google"].sign(c, key=rsa_key(2)),
    "changed after signing": lambda s, c: _swap_claims(
        s.providers["google"].sign(c), dict(c, sub=BOB)
    ),
    "another issuer": lambda s, c: s.providers["google"].sign(dict(c, iss="https://evil.example")),
    "another audience": lambda s, c: s.providers["google"].sign(dict(c, aud="someone-else")),
    "an extra audience": lambda s, c: s.providers["google"].sign(
        dict(c, aud=[GOOGLE_CLIENT_IDS[0], "someone-else"])
    ),
    "no audience": lambda s, c: s.providers["google"].sign(dict(c, aud=[])),
    "expired": lambda s, c: s.providers["google"].sign(
        dict(c, iat=s.now_s() - 700, exp=s.now_s() - oidc.LEEWAY_S)
    ),
    "issued in the future": lambda s, c: s.providers["google"].sign(
        dict(c, iat=s.now_s() + oidc.LEEWAY_S + 1)
    ),
    "not valid yet": lambda s, c: s.providers["google"].sign(
        dict(c, nbf=s.now_s() + oidc.LEEWAY_S + 1)
    ),
    "exp as a string": lambda s, c: s.providers["google"].sign(dict(c, exp=str(c["exp"]))),
    "exp with a fraction": lambda s, c: s.providers["google"].sign(dict(c, exp=c["exp"] + 0.5)),
    "no iat": lambda s, c: s.providers["google"].sign({k: v for k, v in c.items() if k != "iat"}),
    "no sub": lambda s, c: s.providers["google"].sign({k: v for k, v in c.items() if k != "sub"}),
    "a long sub": lambda s, c: s.providers["google"].sign(dict(c, sub="1" * 256)),
    "a sub with a space": lambda s, c: s.providers["google"].sign(dict(c, sub="10834 5762")),
    "a nonce that is not a string": lambda s, c: s.providers["google"].sign(dict(c, nonce=7)),
    "a repeated claim": lambda s, c: s.providers["google"].sign(
        json.dumps(c)[:-1].encode() + b',"sub":"' + BOB.encode() + b'"}'
    ),
    "NaN": lambda s, c: s.providers["google"].sign(json.dumps(dict(c, x=float("nan"))).encode()),
    "claims that are no object": lambda s, c: s.providers["google"].sign([c]),
    "padding": lambda s, c: s.providers["google"].sign(c) + "==",
    "four parts": lambda s, c: s.providers["google"].sign(c) + ".e30",
    "a space": lambda s, c: " " + s.providers["google"].sign(c),
}


def _unsigned(header: dict[str, Any], claims: dict[str, Any]) -> str:
    return f"{segment(header)}.{segment(claims)}.{b64url(b'x' * 256)}"


def _swap_claims(token: str, claims: dict[str, Any]) -> str:
    header, _, signature = token.split(".")
    return f"{header}.{segment(claims)}.{signature}"


@pytest.mark.parametrize("defect", sorted(BAD_TOKENS))
def test_tokens_that_are_refused(server: Server, defect: str) -> None:
    server_nonce = server.oidc_nonce("google")
    token = BAD_TOKENS[defect](server, _claims(server, "google", server_nonce))
    body = {
        "v": 1,
        "id_token": token,
        "server_nonce": signing.b64url(server_nonce),
        "challenge": server.challenge("google"),
    }
    assert refused(server, "/auth/oidc/google", body) == TOKEN_INVALID
    assert server.api.db.query("SELECT kind FROM usir_auth_identities") == []
    # The server nonce was not used up.
    body["id_token"] = server.id_token("google", server_nonce)
    assert server.post("/auth/oidc/google", body)["new_account"] is True


def test_tokens_within_the_leeway(server: Server) -> None:
    now = server.now_s()
    server.oidc_login("google", iat=now - 700, exp=now - oidc.LEEWAY_S + 1)
    server.oidc_login("google", register=False, iat=now + oidc.LEEWAY_S, nbf=now + oidc.LEEWAY_S)
    server.oidc_login("google", register=False, aud=list(GOOGLE_CLIENT_IDS))


# -- the providers' keys ---------------------------------------------------------------------


def test_keys_are_fetched_once_and_again_after_an_hour(server: Server) -> None:
    for _ in range(3):
        server.oidc_login("google", sub=ALICE, register=False) if server.jwks.fetches else (
            server.oidc_login("google", sub=ALICE)
        )
    assert server.jwks.fetches == ["https://www.googleapis.com/oauth2/v3/certs"]
    server.api.clock.advance(oidc.KEYS_MAX_AGE_MS)
    server.oidc_login("google", sub=ALICE, register=False)
    assert len(server.jwks.fetches) == 2
    server.oidc_login("apple", sub=ALICE)
    assert server.jwks.fetches[-1] == "https://appleid.apple.com/auth/keys"


def test_a_new_key_is_fetched_when_a_token_names_it(server: Server) -> None:
    server.oidc_login("google", sub=ALICE)
    assert len(server.jwks.fetches) == 1
    google = server.providers["google"]
    google.rotate(2)
    # Within a minute of the last fetch the new key is not looked for.
    body = server.oidc_body("google", register=False, sub=ALICE)
    assert refused(server, "/auth/oidc/google", body) == TOKEN_INVALID
    assert len(server.jwks.fetches) == 1
    server.api.clock.advance(oidc.REFETCH_SPACING_MS)
    server.oidc_login("google", register=False, sub=ALICE)
    assert len(server.jwks.fetches) == 2
    # Made-up key IDs make one fetch a minute at most.
    server.api.clock.advance(oidc.REFETCH_SPACING_MS)
    for _ in range(5):
        server_nonce = server.oidc_nonce("google")
        claims = _claims(server, "google", server_nonce)
        token = google.sign(claims, header={"alg": "RS256", "kid": "made-up"})
        body = {"v": 1, "id_token": token, "server_nonce": signing.b64url(server_nonce)}
        assert refused(server, "/auth/oidc/google", body) == TOKEN_INVALID
    assert len(server.jwks.fetches) == 3


def test_no_keys_answers_502_and_tries_again_after_a_minute(server: Server) -> None:
    server.jwks.fail, server.jwks.status = 2, 0
    body = server.oidc_body("google")
    error = server.fails("POST", "/auth/oidc/google", body)
    assert (error.code, errcode(error)) == (502, "M_UNKNOWN")
    # No new fetch within a minute; the server nonce and the puzzle were not used up.
    assert server.fails("POST", "/auth/oidc/google", body).code == 502
    assert len(server.jwks.fetches) == 1
    server.api.clock.advance(oidc.REFETCH_SPACING_MS)
    assert server.fails("POST", "/auth/oidc/google", body).code == 502  # the second failure
    server.api.clock.advance(oidc.REFETCH_SPACING_MS)
    body = server.oidc_body("google")
    assert server.post("/auth/oidc/google", body)["new_account"] is True
    assert len(server.jwks.fetches) == 3


def test_the_last_keys_serve_for_a_day_when_fetches_fail(server: Server) -> None:
    server.oidc_login("google", sub=ALICE)
    server.jwks.fail, server.jwks.status = 1000, 500
    server.api.clock.advance(oidc.KEYS_MAX_AGE_MS)
    server.oidc_login("google", sub=ALICE, register=False)
    server.api.clock.advance(oidc.KEYS_MAX_STALE_MS - oidc.KEYS_MAX_AGE_MS - 1)
    server.oidc_login("google", sub=ALICE, register=False)
    server.api.clock.advance(1)
    body = server.oidc_body("google", register=False, sub=ALICE)
    assert server.fails("POST", "/auth/oidc/google", body).code == 502
    server.jwks.fail = 0
    server.api.clock.advance(oidc.REFETCH_SPACING_MS)
    server.oidc_login("google", sub=ALICE, register=False)


def test_logins_during_the_first_fetch_wait_for_it(server: Server) -> None:
    """The server has just started, and several people log in."""
    set_tunable(server, "auth.registrations_per_hour", 100)
    server.jwks.pending = defer.Deferred()
    subjects = [f"10834576229851643{i}" for i in range(3)]
    bodies = [server.oidc_body("google", sub=sub) for sub in subjects]
    waiting = [server.under_way("POST", "/auth/oidc/google", body) for body in bodies]
    assert not any(d.called for d in waiting)
    server.jwks.pending.callback(None)
    answers = [resolve(d) for d in waiting]
    assert [(status, answer["new_account"]) for status, answer in answers] == [(200, True)] * 3
    assert len(server.jwks.fetches) == 1


def test_logins_while_the_provider_changes_its_keys(server: Server) -> None:
    """Those with the new key wait for the fetch, those with the old one do not."""
    server.oidc_login("google", sub=ALICE)
    old = server.oidc_body("google", register=False, sub=ALICE)
    server.providers["google"].rotate(2)
    new = [server.oidc_body("google", register=False, sub=ALICE) for _ in range(2)]
    server.api.clock.advance(oidc.REFETCH_SPACING_MS)
    server.jwks.pending = defer.Deferred()
    waiting = [server.under_way("POST", "/auth/oidc/google", body) for body in new]
    assert not any(d.called for d in waiting)
    assert server.post("/auth/oidc/google", old)["new_account"] is False
    server.jwks.pending.callback(None)
    assert [resolve(d)[0] for d in waiting] == [200, 200]
    assert len(server.jwks.fetches) == 2


def test_logins_while_the_keys_are_renewed(server: Server) -> None:
    """After an hour one login fetches them again; the others go on with those at hand."""
    server.oidc_login("google", sub=ALICE)
    server.api.clock.advance(oidc.KEYS_MAX_AGE_MS)
    renewing, other = (server.oidc_body("google", register=False, sub=ALICE) for _ in range(2))
    server.jwks.pending = defer.Deferred()
    waiting = server.under_way("POST", "/auth/oidc/google", renewing)
    assert server.post("/auth/oidc/google", other)["new_account"] is False
    assert not waiting.called
    server.jwks.pending.callback(None)
    assert resolve(waiting)[0] == 200 and len(server.jwks.fetches) == 2


def test_a_failed_fetch_answers_everybody_who_waited(server: Server) -> None:
    bodies = [server.oidc_body("google", sub=sub) for sub in (ALICE, BOB)]
    server.jwks.pending, server.jwks.fail = defer.Deferred(), 1
    waiting = [server.under_way("POST", "/auth/oidc/google", body) for body in bodies]
    # The minute until the next try counts from the end of this one.
    server.api.clock.advance(oidc.FETCH_TIMEOUT_MS)
    server.jwks.pending.callback(None)
    for d in waiting:
        with pytest.raises(SynapseError) as raised:
            resolve(d)
        assert raised.value.code == 502
    server.api.clock.advance(oidc.REFETCH_SPACING_MS - 1)
    assert server.fails("POST", "/auth/oidc/google", bodies[0]).code == 502
    assert len(server.jwks.fetches) == 1
    server.api.clock.advance(1)
    assert server.post("/auth/oidc/google", bodies[0])["new_account"] is True


def test_a_fetch_has_limits() -> None:
    """Logins wait for it: a provider that does not answer must not hold them for long."""
    sender = make_server(_config()).auth.oidc.sender
    assert isinstance(sender, TimedHttpSender)
    assert (sender.timeout_ms, sender.max_bytes) == (10_000, oidc.MAX_JWKS_BYTES)


@pytest.mark.parametrize(
    "body",
    [
        b"not json",
        b"[]",
        b'{"keys": {}}',
        b'{"keys": []}',
        b"{" + b" " * oidc.MAX_JWKS_BYTES + b"}",
    ],
    ids=["not json", "an array", "keys not a list", "no keys", "too large"],
)
def test_key_sets_that_cannot_be_used(server: Server, body: bytes) -> None:
    server.jwks.body = body
    assert server.fails("POST", "/auth/oidc/google", server.oidc_body("google")).code == 502


def test_parse_jwks_keeps_only_rs256_signing_keys() -> None:
    good = jwk_of("good", rsa_key(0))
    entries = [
        {"kty": "EC", "crv": "P-256", "kid": "ec", "x": "AA", "y": "AA"},
        jwk_of("small", rsa_key(3, 1024)),
        jwk_of("rs512", rsa_key(0), alg="RS512"),
        jwk_of("enc", rsa_key(0), use="enc"),
        dict(jwk_of("no-e", rsa_key(0)), e=None),
        dict(jwk_of("bad-n", rsa_key(0)), n="!!"),
        {k: v for k, v in jwk_of("no-alg", rsa_key(1)).items() if k not in ("alg", "use")},
        good,
        jwk_of("good", rsa_key(1)),  # the same kid again: the first one stays
        "not an object",
    ]
    keys = oidc.parse_jwks(json.dumps({"keys": entries}).encode())
    assert sorted(keys) == ["good", "no-alg"]
    assert keys["good"].public_numbers() == rsa_key(0).public_key().public_numbers()
    with pytest.raises(ValueError):
        oidc.parse_jwks(json.dumps({"keys": entries[:6]}).encode())


# -- configuration -----------------------------------------------------------------------------


def _config(**google: Any) -> dict[str, Any]:
    section = {"client_ids": ["a.apps.googleusercontent.com"], **google}
    return {"auth": {"identity_key": IDENTITY_KEY, "google": section}}


@pytest.mark.parametrize(
    ("google", "message"),
    [
        ({"client_ids": []}, "client_ids"),
        ({"client_ids": "a.apps.googleusercontent.com"}, "client_ids"),
        ({"client_ids": ["a b"]}, "client_ids"),
        ({"client_ids": ["a", "a"]}, "twice"),
        ({"issuer": 7}, "issuer"),
        ({"jwks_uri": "ftp://example.org/keys"}, "jwks_uri"),
        ({"secret": "x"}, "unknown"),
    ],
)
def test_bad_provider_options(google: dict[str, Any], message: str) -> None:
    with pytest.raises(ValueError, match=message):
        make_server(_config(**google))


def test_providers_need_the_identity_key() -> None:
    with pytest.raises(ValueError, match="identity_key"):
        make_server({"auth": {"apple": {"client_ids": ["org.usir.app"]}}})


def test_http_key_sets_only_on_development_servers() -> None:
    config = _config(jwks_uri="http://fakes:8090/oidc/google/jwks")
    make_server(config)
    with pytest.raises(ValueError, match="https"):
        make_server(config, server_name="example.org")


def test_the_defaults_are_googles_and_apples() -> None:
    google = oidc.parse_provider("google", {"client_ids": ["a"]})
    assert google.issuers == ("https://accounts.google.com", "accounts.google.com")
    assert google.jwks_uri == "https://www.googleapis.com/oauth2/v3/certs"
    apple = oidc.parse_provider("apple", {"client_ids": ["org.usir.app"]})
    assert apple.issuers == ("https://appleid.apple.com",)
    assert apple.jwks_uri == "https://appleid.apple.com/auth/keys"
    custom = oidc.parse_provider("google", {"client_ids": ["a"], "issuer": "http://fakes"})
    assert custom.issuers == ("http://fakes",)


def test_a_fetch_that_raises_is_a_failure() -> None:
    async def fetch(uri: str) -> HttpResponse:
        raise SynapseError(500, "boom")

    now = [0]
    keys = oidc.ProviderKeys("google", "https://keys.example", fetch, lambda: now[0])
    with pytest.raises(oidc.KeysUnavailableError):
        resolve(keys.key("k"))


def test_jwks_sender_serves_each_provider() -> None:
    providers = {
        "google": FakeProvider("google", "https://g.example", ("a",), "https://g.example/k")
    }
    sender = JwksSender(providers)
    response = resolve(sender.send("GET", "https://g.example/k", {}, None))
    assert json.loads(response.body) == providers["google"].jwks()
