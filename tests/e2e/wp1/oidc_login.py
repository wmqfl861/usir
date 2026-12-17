#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""End-to-end run of Google and Apple login against the development environment.

Google and Apple are the third and fourth of the five registration methods (R04-02,
R04-15). After ``tools/dev/env.sh up`` both servers check the ID tokens of the
stand-ins in ``fakes`` (``server/deploy/dev/fakes/fakes.py``) the way they would check
Google's and Apple's: the RS256 signature against the provider's JWKS, the issuer, one
of the configured client IDs, the expiry, and the C7 nonce made from the server's
nonce and the server's name (``server/deploy/dev/synapse/common.yaml``). Each run uses
new ``sub`` values. For each provider:

1. on hs1, as the system's sign-in does it: a server nonce, the stand-in's token for
   the system component's client ID (with an email claim, as Google and Apple send
   one). Without a solved puzzle the registration is refused and the server nonce
   stays usable; with one, a new account, ``m.login.token`` with the granted device,
   ``whoami``. The same request again is refused: the server nonce is used up;
2. on hs1 again, through the web flow as C7's ``contracts/formats/links.md`` has it:
   the stand-in's ``/authorize`` redirect (Google ``id_token``, Apple ``code id_token``
   in the fragment, whose token carries ``c_hash``) for the web flow's client ID. The
   same account, no puzzle, and a takeover, which the new device completes; the first
   device is logged out;
3. the second verification on hs1 (C3 ``reauth/start``, ``reauth/verify``): removing
   the device asks for ``org.usir.reauth``; a token whose nonce is the login nonce of
   the same bytes, or the second-verification nonce for hs2, is refused, and the
   verification stays open; the right token gives a credential once, which removes
   the device. A deactivation without the account ID, as the website starts it, with
   the web flow's token of a Google or Apple account that has no account here, is
   refused as another account and ends the verification;
4. on hs2 the same ``sub`` registers an account of its own;
5. refused, and no account made: a nonce computed for the other server, hs1's server
   nonce on hs2, a server nonce of the other provider, the other provider's token, a
   client ID that is not configured, an expired token, a broken signature;
6. with ``--database``: neither the ``sub`` values, nor the email addresses, nor the
   tokens are in the database dumps or logs of hs1 and hs2.

The script computes nonces as the app does and checks itself against the C7 vectors
(``contracts/testvectors/oidc-nonce/nonce.json`` and ``reauth.json``) first. It speaks
HTTP itself until ``usir-cli`` (WP3) can log in with Google and Apple.

Only the standard library: the nonce is a SHA-256, the fakes' helper solves the
puzzles. About 30 seconds, a minute when runs follow each other. Each run registers
four accounts from the host's address (``auth.registrations_per_hour`` is 1000 in the
dev environment) and sends no codes. hs1 answers about 30 Google and Apple requests a
run, more than the 20 the module allows an address at once (then one every 2 seconds),
and 10 second verifications, as many as it allows at once (then one every 5 seconds):
the script waits as long as a 429 says, and reports how often. Any limit mode works:
the module's own limits are the same in both.

Usage::

    tools/dev/env.sh up
    python3 tests/e2e/wp1/oidc_login.py --database
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from http.client import HTTPConnection
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[3]
COMPOSE = ROOT / "server/deploy/dev/compose.yaml"
VECTORS = ROOT / "contracts/testvectors/oidc-nonce/nonce.json"
REAUTH_VECTORS = ROOT / "contracts/testvectors/oidc-nonce/reauth.json"
FAKES_HOST, FAKES_PORT = "127.0.0.1", 8090
FAKES = f"http://{FAKES_HOST}:{FAKES_PORT}"
AUTH = "/_usir/client/v1/auth"
PROVIDERS = ("google", "apple")
NONCE_LABEL = b"usir:oidc-nonce:v1"
REAUTH_LABEL = b"usir:oidc-reauth:v1"
#: server/deploy/dev/synapse/common.yaml: the system's sign-in, then the web flow.
CLIENT_IDS = {
    "google": ("dev-android.apps.googleusercontent.com", "dev-web.apps.googleusercontent.com"),
    "apple": ("org.usir.dev", "org.usir.dev.web"),
}
#: What the web flow asks each provider for (C7's links.md, "第三方登录的回调").
WEB_FLOW = {
    "google": {"response_type": "id_token", "scope": "openid email"},
    "apple": {"response_type": "code id_token", "response_mode": "fragment"},
}
REDIRECT_URI = "https://usir.test/oidc"
NOT_CONFIGURED = "org.usir.elsewhere"
NONCE_MISMATCH = (401, "USIR_AUTH_OIDC_NONCE_MISMATCH")
TOKEN_INVALID = (401, "USIR_AUTH_OIDC_TOKEN_INVALID")
CHALLENGE_REQUIRED = (400, "USIR_AUTH_CHALLENGE_REQUIRED")
WRONG_ACCOUNT = (403, "USIR_AUTH_REAUTH_WRONG_ACCOUNT")
MAX_WAIT_S = 30
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


@dataclass(frozen=True)
class Server:
    name: str
    base: str
    db: str


HS1 = Server("hs1.usir.test", "http://127.0.0.1:8008", "hs1-db")
HS2 = Server("hs2.usir.test", "http://127.0.0.1:8009", "hs2-db")


class E2EError(Exception):
    pass


class Run:
    """What one run made up, to look for afterwards, and how often it was told to wait."""

    def __init__(self) -> None:
        self.stamp = secrets.token_hex(4)
        self.secrets: set[str] = set()
        self.waits = 0

    def sub(self, provider: str, what: str = "") -> str:
        value = f"e2e-wp1-{self.stamp}-{provider}{what}"
        self.secrets.add(value)
        return value

    def email(self, provider: str) -> str:
        value = f"e2e-wp1-{self.stamp}-{provider}@usir.test"
        self.secrets.add(value)
        return value

    def token(self, token: str) -> str:
        # The claims and the signature; the header is the same for every token.
        self.secrets.update(token.split(".")[1:])
        return token


RUN = Run()


def check(condition: bool, message: str) -> None:
    if not condition:
        raise E2EError(message)


def ok(message: str) -> None:
    print(f"ok   {message}", flush=True)


def http(method: str, url: str, body: Any = None, token: str | None = None) -> tuple[int, Any]:
    """Status and JSON answer; waits and asks again while the module answers 429."""
    data = None if body is None else json.dumps(body).encode()
    while True:
        request = urllib.request.Request(url, data=data, method=method)  # noqa: S310 - local only
        if data is not None:
            request.add_header("Content-Type", "application/json")
        if token:
            request.add_header("Authorization", f"Bearer {token}")
        try:
            with _OPENER.open(request, timeout=30) as response:
                status, raw = response.status, response.read()
        except urllib.error.HTTPError as e:
            status, raw = e.code, e.read()
        answer = json.loads(raw) if raw else {}
        if status != 429 or RUN.waits >= 50:
            return status, answer
        # Nothing is used up by a 429: the limit comes before the token and the nonces.
        RUN.waits += 1
        time.sleep(min(int(answer.get("retry_after_ms", 2000)), MAX_WAIT_S * 1000) / 1000 + 0.1)


def call(method: str, url: str, body: Any = None, token: str | None = None) -> Any:
    status, answer = http(method, url, body, token)
    path = urllib.parse.urlsplit(url).path
    check(status == 200, f"{method} {path}: expected 200, got {status}: {answer}")
    return answer


def expect(got: tuple[int, Any], wanted: tuple[int, str], what: str) -> None:
    status, answer = got
    errcode = answer.get("errcode") if isinstance(answer, dict) else None
    check((status, errcode) == wanted, f"{what}: expected {wanted}, got {status} {errcode}")


# -- the app's side ------------------------------------------------------------------


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def b64url_decode(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def oidc_nonce(server_nonce: str, server_name: str) -> str:
    """C7: base64url(SHA-256("usir:oidc-nonce:v1" ‖ server nonce ‖ server name))."""
    preimage = NONCE_LABEL + b64url_decode(server_nonce) + server_name.encode("utf-8")
    return b64url(hashlib.sha256(preimage).digest())


def reauth_nonce(reauth_id: str, server_name: str) -> str:
    """C7: base64url(SHA-256("usir:oidc-reauth:v1" ‖ reauth_id ‖ server name))."""
    preimage = REAUTH_LABEL + b64url_decode(reauth_id) + server_name.encode("utf-8")
    return b64url(hashlib.sha256(preimage).digest())


def check_vectors() -> None:
    cases = json.loads(VECTORS.read_text(encoding="utf-8"))["cases"]
    for case in cases:
        got = oidc_nonce(case["server_nonce"], case["server_name"])
        check(got == case["nonce"], f"this script's nonce differs from C7's case {case['id']}")
    reauth = json.loads(REAUTH_VECTORS.read_text(encoding="utf-8"))["cases"]
    for case in reauth:
        got = reauth_nonce(case["reauth_id"], case["server_name"])
        login = oidc_nonce(case["reauth_id"], case["server_name"])
        check(
            (got, login) == (case["nonce"], case["login_nonce"]),
            f"this script's second-verification nonce differs from C7's case {case['id']}",
        )
    ok(
        f"the script computes nonces as the {len(cases)} login and {len(reauth)} "
        "second-verification cases of the C7 vectors do"
    )


def server_nonce(server: Server, provider: str) -> str:
    answer = call("POST", f"{server.base}{AUTH}/oidc/nonce", {"v": 1, "provider": provider})
    check(answer["expires_ts"] > time.time() * 1000, f"{server.name}: the server nonce expired")
    return str(answer["server_nonce"])


def fake_token(provider: str, sub: str, aud: str, nonce: str, **claims: Any) -> str:
    """The stand-in's ID token, as the system's sign-in hands it to the app."""
    body = {"sub": sub, "aud": aud, "nonce": nonce, **claims}
    return RUN.token(call("POST", f"{FAKES}/_fake/oidc/{provider}/id_token", body)["id_token"])


def web_flow_token(provider: str, sub: str, nonce: str) -> str:
    """The ID token of the stand-in's web flow: ``/authorize`` redirects with it at once."""
    state = secrets.token_urlsafe(32)
    query = {
        "client_id": CLIENT_IDS[provider][1],
        "redirect_uri": REDIRECT_URI,
        **WEB_FLOW[provider],
        "nonce": nonce,
        "state": state,
        "login_hint": sub,  # how the stand-in is told which sub to sign
    }
    conn = HTTPConnection(FAKES_HOST, FAKES_PORT, timeout=10)
    try:
        conn.request("GET", f"/oidc/{provider}/authorize?{urllib.parse.urlencode(query)}")
        response = conn.getresponse()
        response.read()
    finally:
        conn.close()
    check(response.status == 302, f"{provider}: /authorize answered {response.status}")
    location = urllib.parse.urlsplit(response.headers["Location"])
    check(location._replace(fragment="").geturl() == REDIRECT_URI, f"{provider}: redirect URI")
    fragment = dict(urllib.parse.parse_qsl(location.fragment))
    check(fragment.get("state") == state, f"{provider}: the state came back changed")
    token = RUN.token(fragment["id_token"])
    if "code" in WEB_FLOW[provider]["response_type"].split():
        claims = json.loads(b64url_decode(token.split(".")[1]))
        digest = hashlib.sha256(fragment.get("code", "").encode("ascii")).digest()
        check(claims.get("c_hash") == b64url(digest[:16]), f"{provider}: no c_hash of the code")
    return token


def broken(token: str) -> str:
    """The token with one bit of its signature flipped (not in the padding bits)."""
    header, claims, signature = token.split(".")
    raw = bytearray(b64url_decode(signature))
    raw[len(raw) // 2] ^= 0x01
    return f"{header}.{claims}.{b64url(bytes(raw))}"


def solved(server: Server, provider: str) -> dict[str, str]:
    """A ChallengeAnswer: a puzzle of the module, solved by the fakes' helper."""
    puzzle = call("POST", f"{server.base}{AUTH}/challenge", {"v": 1, "method": provider})
    solution = call("POST", f"{FAKES}/_fake/pow", puzzle["params"])
    return {"challenge_id": puzzle["challenge_id"], "solution": solution["solution"]}


def log_in(
    server: Server, provider: str, token: str, nonce: str, challenge: dict[str, str] | None = None
) -> tuple[int, Any]:
    body: dict[str, Any] = {"v": 1, "id_token": token, "server_nonce": nonce}
    if challenge is not None:
        body["challenge"] = challenge
    return http("POST", f"{server.base}{AUTH}/oidc/{provider}", body)


def flags(result: dict[str, Any]) -> tuple[Any, Any]:
    return result.get("new_account"), result.get("takeover_required")


def session(server: Server, result: dict[str, Any]) -> str:
    """``m.login.token`` with the granted device, then ``whoami``: the access token."""
    body = {
        "type": "m.login.token",
        "token": result["login_token"],
        "device_id": result["device_id"],
    }
    login = call("POST", f"{server.base}/_matrix/client/v3/login", body)
    check(
        (login["user_id"], login["device_id"]) == (result["user_id"], result["device_id"]),
        f"{server.name}: logged in as another account or device than granted",
    )
    whoami = call(
        "GET", f"{server.base}/_matrix/client/v3/account/whoami", token=login["access_token"]
    )
    check(whoami.get("user_id") == result["user_id"], f"{server.name}: whoami is another account")
    return str(login["access_token"])


# -- the steps -----------------------------------------------------------------------


def server_info(server: Server) -> None:
    info = call("GET", f"{server.base}/_usir/client/v1/server_info")
    check(info.get("server_name") == server.name, f"{server.base} is not {server.name}")
    registration = info["registration"]
    for listed in ("methods", "login_methods"):
        missing = [p for p in PROVIDERS if p not in registration[listed]]
        check(
            not missing,
            f"{server.name} does not offer {missing} in {listed}: start the dev environment "
            "from a main that has WP0's #237 (tools/dev/env.sh up)",
        )


def register(server: Server, provider: str, sub: str) -> dict[str, Any]:
    """Step 1 (and 3): a new account the way the system's sign-in does it."""
    nonce = server_nonce(server, provider)
    token = fake_token(
        provider,
        sub,
        CLIENT_IDS[provider][0],
        oidc_nonce(nonce, server.name),
        email=RUN.email(provider),
    )
    expect(log_in(server, provider, token, nonce), CHALLENGE_REQUIRED, "without a puzzle")
    status, result = log_in(server, provider, token, nonce, solved(server, provider))
    check(status == 200, f"{server.name} {provider}: expected 200, got {status}: {result}")
    check(flags(result) == (True, False), f"{server.name} {provider}: not a new account")
    user_id = str(result["user_id"])
    check(user_id.endswith(f":{server.name}") and sub not in user_id, f"account ID {user_id}")
    expect(log_in(server, provider, token, nonce), NONCE_MISMATCH, "the server nonce again")
    return {**result, "access_token": session(server, result)}


def web_login(server: Server, provider: str, sub: str, first: dict[str, Any]) -> str:
    """Step 2: the web flow logs in to the same account, and the new device takes over:
    its access token."""
    nonce = server_nonce(server, provider)
    token = web_flow_token(provider, sub, oidc_nonce(nonce, server.name))
    status, second = log_in(server, provider, token, nonce)
    check(status == 200, f"{server.name} {provider} web flow: expected 200, got {status}: {second}")
    check(second["user_id"] == first["user_id"], f"{provider}: the web flow found another account")
    check(flags(second) == (False, True), f"{provider}: the second login is not a takeover")
    new_token = session(server, second)
    old_token = first["access_token"]
    status = call("GET", f"{server.base}{AUTH}/takeover/status", token=old_token)
    check(
        (status.get("state"), status.get("new_device_id")) == ("pending", second["device_id"]),
        f"{provider}: the first device does not see the takeover",
    )
    call("POST", f"{server.base}{AUTH}/takeover/progress", {"v": 1}, token=new_token)
    call("POST", f"{server.base}{AUTH}/takeover/complete", {"v": 1}, token=new_token)
    expect(
        http("GET", f"{server.base}/_matrix/client/v3/account/whoami", token=old_token),
        (401, "M_UNKNOWN_TOKEN"),
        f"{provider}: the first device after the takeover",
    )
    call("GET", f"{server.base}/_matrix/client/v3/account/whoami", token=new_token)
    return new_token


def verify(server: Server, reauth_id: str, token: str) -> tuple[int, Any]:
    body = {"v": 1, "reauth_id": reauth_id, "id_token": token}
    return http("POST", f"{server.base}{AUTH}/reauth/verify", body)


def second_verification(
    server: Server, provider: str, sub: str, user_id: str, access_token: str
) -> None:
    """Step 3: Google or Apple confirms removing the device, as Matrix UIA asks."""
    whoami = call("GET", f"{server.base}/_matrix/client/v3/account/whoami", token=access_token)
    path = f"{server.base}/_matrix/client/v3/devices/{whoami['device_id']}"
    status, flows = http("DELETE", path, {}, access_token)
    check(status == 401, f"{provider}: removing the device without auth gave {status}")
    check(flows.get("flows") == [{"stages": ["org.usir.reauth"]}], f"UIA flows: {flows}")
    uia_session = flows["session"]
    body = {
        "v": 1,
        "purpose": "matrix_uia",
        "method": provider,
        "user_id": user_id,
        "uia_session": uia_session,
    }
    reauth_id = call("POST", f"{server.base}{AUTH}/reauth/start", body)["reauth_id"]
    aud = CLIENT_IDS[provider][0]
    for nonce, what in (
        (oidc_nonce(reauth_id, server.name), "the login nonce of the reauth ID"),
        (reauth_nonce(reauth_id, HS2.name), "the second-verification nonce for hs2"),
    ):
        expect(
            verify(server, reauth_id, fake_token(provider, sub, aud, nonce)), NONCE_MISMATCH, what
        )
    token = fake_token(provider, sub, aud, reauth_nonce(reauth_id, server.name))
    status, answer = verify(server, reauth_id, token)
    check(status == 200, f"{provider}: reauth/verify gave {status}: {answer}")
    check(answer["user_id"] == user_id, f"{provider}: the credential is for another account")
    expect(verify(server, reauth_id, token), NONCE_MISMATCH, "the same token again")
    auth = {
        "type": "org.usir.reauth",
        "session": uia_session,
        "credential": answer["credential"],
        "identifier": {"type": "m.id.user", "user": user_id},
    }
    status, _ = http("DELETE", path, {"auth": auth}, access_token)
    check(status == 200, f"{provider}: removing the device with the credential gave {status}")
    expect(
        http("GET", f"{server.base}/_matrix/client/v3/account/whoami", token=access_token),
        (401, "M_UNKNOWN_TOKEN"),
        f"{provider}: the removed device",
    )
    # The website: deactivation without the account ID, a stranger's web-flow token.
    body = {"v": 1, "purpose": "deactivate", "method": provider}
    reauth_id = call("POST", f"{server.base}{AUTH}/reauth/start", body)["reauth_id"]
    stranger = RUN.sub(provider, "-stranger")
    nonce = reauth_nonce(reauth_id, server.name)
    expect(
        verify(server, reauth_id, web_flow_token(provider, stranger, nonce)),
        WRONG_ACCOUNT,
        "a Google or Apple account without an account here",
    )
    expect(
        verify(server, reauth_id, web_flow_token(provider, sub, nonce)),
        NONCE_MISMATCH,
        "the account's token after the verification ended",
    )


def refusals(provider: str) -> None:
    """Step 4: each refused with a solved puzzle, so that only the one fault is wrong."""
    other = next(p for p in PROVIDERS if p != provider)
    sub = RUN.sub(provider, "-refused")
    aud = CLIENT_IDS[provider][0]
    nonce = server_nonce(HS1, provider)
    puzzle = solved(HS1, provider)

    token = fake_token(provider, sub, aud, oidc_nonce(nonce, HS2.name))
    expect(log_in(HS1, provider, token, nonce, puzzle), NONCE_MISMATCH, "a nonce for hs2 on hs1")
    expect(
        log_in(HS2, provider, token, nonce, solved(HS2, provider)),
        NONCE_MISMATCH,
        "hs1's server nonce on hs2",
    )
    others = server_nonce(HS1, other)
    token = fake_token(provider, sub, aud, oidc_nonce(others, HS1.name))
    expect(log_in(HS1, provider, token, others, puzzle), NONCE_MISMATCH, f"a {other} server nonce")

    right = oidc_nonce(nonce, HS1.name)
    faults = {
        f"a {other} token": fake_token(other, sub, CLIENT_IDS[other][0], right),
        "a client ID that is not configured": fake_token(provider, sub, NOT_CONFIGURED, right),
        "an expired token": fake_token(provider, sub, aud, right, expires_in_s=-3600),
        "a broken signature": broken(fake_token(provider, sub, aud, right)),
    }
    for what, token in faults.items():
        expect(log_in(HS1, provider, token, nonce, puzzle), TOKEN_INVALID, what)
    # The refusals made no account and used up neither the server nonce nor the puzzle:
    # the right token, without the puzzle, is a registration that needs one.
    token = fake_token(provider, sub, aud, right)
    expect(log_in(HS1, provider, token, nonce), CHALLENGE_REQUIRED, "after the refusals")


def nothing_personal_kept() -> None:
    compose = ["docker", "compose", "-f", str(COMPOSE)]
    found: list[str] = []
    for server in (HS1, HS2):
        dump = subprocess.run(  # noqa: S603
            [*compose, "exec", "-T", server.db, "pg_dump", "-U", "synapse", "synapse"],
            check=True,
            capture_output=True,
        ).stdout
        logs = subprocess.run(  # noqa: S603
            [*compose, "logs", "--no-color", server.name.split(".")[0]],
            check=True,
            capture_output=True,
        ).stdout
        check(len(dump) > 0 and len(logs) > 0, f"{server.name}: empty database dump or log")
        for place, data in (("database", dump), ("log", logs)):
            hits = sum(1 for value in RUN.secrets if value.encode("ascii") in data)
            if hits:
                found.append(f"{hits} in {server.name}'s {place}")
    # Counts only: the values themselves stay out of the output.
    check(not found, f"sub values, email addresses or tokens of this run: {', '.join(found)}")
    ok(
        f"hs1's and hs2's databases and logs hold none of the {len(RUN.secrets)} sub values, "
        "email addresses and token parts of this run"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--database", action="store_true", help="also check the databases and logs (needs docker)"
    )
    args = parser.parse_args()
    try:
        check_vectors()
        for server in (HS1, HS2):
            server_info(server)
        ok("hs1 and hs2 offer Google and Apple for registration and login")
        for provider in PROVIDERS:
            sub = RUN.sub(provider)
            first = register(HS1, provider, sub)
            ok(f"{provider}: no puzzle refused, then a new account on hs1, nonce used up")
            access_token = web_login(HS1, provider, sub, first)
            ok(f"{provider}: the web flow logs in to the same account and takes over")
            second_verification(HS1, provider, sub, str(first["user_id"]), access_token)
            ok(
                f"{provider}: second verification refused a login nonce and one for hs2, "
                "then removed the device once; another account ends a deactivation"
            )
            elsewhere = register(HS2, provider, sub)
            check(elsewhere["user_id"] != first["user_id"], "hs2 found hs1's account")
            ok(f"{provider}: the same sub is an account of its own on hs2")
            refusals(provider)
            ok(
                f"{provider}: refused a nonce for hs2, hs1's server nonce on hs2, a server "
                "nonce of the other provider, its token, another client ID, an expired token "
                "and a broken signature, and made no account"
            )
        if args.database:
            nothing_personal_kept()
    except (E2EError, OSError, KeyError, ValueError, subprocess.CalledProcessError) as e:
        print(f"FAIL {e}", file=sys.stderr)
        return 1
    waited = f", waited {RUN.waits} times for the module's limit" if RUN.waits else ""
    print(f"Google and Apple end-to-end run passed{waited}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
