#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""End-to-end run of the login architecture against the development environment.

Verification 01 ("登录架构", docs/verification/01-login-architecture.md): the login
methods of phase 1, token login, the login check, single-device takeover, the second
verification and deactivation, on hs1 of ``tools/dev/env.sh up`` (Synapse 1.167.0 on
PostgreSQL behind the module). Each run uses fresh addresses and keys:

1. email: a code from Mailpit registers an account, ``m.login.token`` with the granted
   device ID logs it in; a second login starts a takeover, which the new device renews
   and completes, and the first device is logged out;
2. key identity: registration with a solved puzzle and a signed challenge, the account
   ID derived from the key, a login; an answer signed for another server is refused;
3. the login check: a used login token, another device ID, no device ID and a password
   login all get no device; ``GET /login`` offers no other method, and registration,
   guest access, shared-secret registration, JWT, CAS, single sign-on, application
   service login, login tokens from a session, the admin's "login as" and password
   reset are all closed;
4. second verification in Matrix UIA: removing a device lists only ``org.usir.reauth``;
   the credential gets no device from ``/login``; a fresh one removes the device;
   Synapse's own deactivation is refused even after a passed UIA stage;
5. deactivation: by email without the account ID (as the website does), the email says
   what the code confirms, the account is deactivated, the address registers a new
   account; by key (``usir:key-reauth:v1``; a login signature over the reauth ID and a
   signature for another purpose are refused first), after which the key identity can
   never register again;
6. with ``--database``: neither the addresses nor the codes are in hs1's database dump
   or its log.

It speaks HTTP itself until ``usir-cli`` (WP3) can log in; then the login steps move to
the command-line client, as tests/e2e/README.md describes.

The email steps wait for the resend interval (one code a minute per address), so a
run takes about two minutes. Each run sends five codes from the host's address, which
hs1 allows ten times, then ten an hour (``docker compose -p usir-dev restart hs1``
resets the count).

Usage, in the Python environment of the modules (the signatures come from
``usir_synapse.common.signing``, and importing ``usir_synapse`` loads Synapse)::

    pip install -r server/synapse-modules/requirements-dev.txt
    tools/dev/env.sh up
    PYTHONPATH=server/synapse-modules python3 tests/e2e/wp1/login_architecture.py --database
"""

from __future__ import annotations

import argparse
import json
import re
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from pathlib import Path
from typing import Any

HS1 = "http://127.0.0.1:8008"
SERVER_NAME = "hs1.usir.test"
MAILPIT, FAKES = "http://127.0.0.1:8025", "http://127.0.0.1:8090"
AUTH = "/_usir/client/v1/auth"
COMPOSE = Path(__file__).resolve().parents[3] / "server/deploy/dev/compose.yaml"
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


class E2EError(Exception):
    pass


def check(condition: bool, message: str) -> None:
    if not condition:
        raise E2EError(message)


def ok(message: str) -> None:
    print(f"ok   {message}", flush=True)


def http(method: str, path: str, body: Any = None, token: str | None = None) -> tuple[int, Any]:
    url = path if path.startswith("http") else HS1 + path
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, method=method)  # noqa: S310 - local only
    if data is not None:
        request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with _OPENER.open(request, timeout=30) as response:
            status, headers, raw = response.status, response.headers, response.read()
    except urllib.error.HTTPError as e:
        status, headers, raw = e.code, e.headers, e.read()
    if headers.get_content_type() != "application/json":
        return status, raw.decode(errors="replace")  # Mailpit answers a delete with "ok"
    return status, json.loads(raw) if raw else {}


def call(method: str, path: str, body: Any = None, token: str | None = None) -> Any:
    status, answer = http(method, path, body, token)
    check(status == 200, f"{method} {path}: expected 200, got {status}: {answer}")
    return answer


def refused(
    method: str, path: str, body: Any, status: int, errcode: str, token: str | None = None
) -> None:
    got, answer = http(method, path, body, token)
    check(
        (got, answer.get("errcode") if isinstance(answer, dict) else None) == (status, errcode),
        f"{method} {path}: expected {status} {errcode}, got {got}: {answer}",
    )


def poll(fetch: Callable[[], Any], timeout_s: float, what: str) -> Any:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        found = fetch()
        if found:
            return found
        time.sleep(0.5)
    raise E2EError(f"{what} did not arrive within {timeout_s:.0f}s")


# -- the pieces of a login ----------------------------------------------------------


def solved(method: str) -> dict[str, str]:
    """A ChallengeAnswer: a puzzle of the module, solved by the fakes' helper."""
    puzzle = call("POST", f"{AUTH}/challenge", {"v": 1, "method": method})
    solution = call("POST", f"{FAKES}/_fake/pow", puzzle["params"])
    return {"challenge_id": puzzle["challenge_id"], "solution": solution["solution"]}


def mail(address: str) -> str:
    """The text of the one email to the address, deleted afterwards."""

    def arrived() -> list[dict[str, Any]]:
        query = urllib.parse.quote(f'to:"{address}"')
        return list(call("GET", f"{MAILPIT}/api/v1/search?query={query}")["messages"])

    messages = poll(arrived, 15, f"the email to {address}")
    check(len(messages) == 1, f"expected one email to {address}, got {len(messages)}")
    text = str(call("GET", f"{MAILPIT}/api/v1/message/{messages[0]['ID']}")["Text"])
    call("DELETE", f"{MAILPIT}/api/v1/messages", {"IDs": [messages[0]["ID"]]})
    return text


def code_of(text: str) -> str:
    codes = set(re.findall(r"\b[0-9]{6}\b", text))
    check(len(codes) == 1, f"the email carries {len(codes)} different 6-digit codes, not one")
    return codes.pop()


class Resend:
    """One code a minute per address: wait out the interval of the last code."""

    def __init__(self) -> None:
        self._ready: dict[str, float] = {}

    def sent(self, address: str, answer: dict[str, Any]) -> None:
        self._ready[address] = time.monotonic() + answer["resend_after_ms"] / 1000 + 1

    def wait(self, address: str) -> None:
        delay = self._ready.get(address, 0) - time.monotonic()
        if delay > 0:
            if delay >= 1:
                print(f"     waiting {delay:.0f}s: one code a minute per address", flush=True)
            time.sleep(delay)


RESEND = Resend()


def email_login(address: str) -> dict[str, Any]:
    RESEND.wait(address)
    started = call(
        "POST", f"{AUTH}/email/start", {"v": 1, "address": address, "challenge": solved("email")}
    )
    RESEND.sent(address, started)
    code = code_of(mail(address))
    return dict(
        call(
            "POST",
            f"{AUTH}/email/verify",
            {"v": 1, "session_id": started["session_id"], "code": code},
        )
    )


def token_login(result: dict[str, Any], **override: Any) -> tuple[int, Any]:
    body = {
        "type": "m.login.token",
        "token": result["login_token"],
        "device_id": result["device_id"],
    }
    body.update(override)
    return http(
        "POST", "/_matrix/client/v3/login", {k: v for k, v in body.items() if v is not None}
    )


def logged_in(result: dict[str, Any]) -> str:
    status, login = token_login(result)
    check(status == 200, f"m.login.token: expected 200, got {status}: {login}")
    check(
        (login["user_id"], login["device_id"]) == (result["user_id"], result["device_id"]),
        f"logged in as {login['user_id']} {login['device_id']}, not as granted",
    )
    return str(login["access_token"])


def signed(seed: bytes, challenge: str, server_name: str = SERVER_NAME) -> dict[str, Any]:
    from usir_synapse.common import signing

    unsigned = {
        "v": 1,
        "ctx": "usir:key-login:v1",
        "server_name": server_name,
        "challenge": challenge,
        "ts": int(time.time() * 1000),
    }
    return dict(signing.sign(unsigned, seed))


def key_body(seed: bytes, *, register: bool, server_name: str = SERVER_NAME) -> dict[str, Any]:
    from usir_synapse.common import signing

    challenge = call("POST", f"{AUTH}/key/challenge", {"v": 1})["challenge"]
    body: dict[str, Any] = {
        "v": 1,
        "public_key": signing.b64url(signing.public_key_of(seed)),
        "signature": signed(seed, challenge, server_name),
    }
    if register:
        body["challenge"] = solved("key")
    return body


def reauth_signed(seed: bytes, reauth_id: str, purpose: str) -> dict[str, Any]:
    """A second-verification signature (``usir:key-reauth:v1``, C7 identity.md)."""
    from usir_synapse.common import signing

    unsigned = {
        "v": 1,
        "ctx": "usir:key-reauth:v1",
        "server_name": SERVER_NAME,
        "reauth_id": reauth_id,
        "purpose": purpose,
        "ts": int(time.time() * 1000),
    }
    return dict(signing.sign(unsigned, seed))


def key_reauth(
    seed: bytes, user_id: str, purpose: str, *, refusals: bool = False, **fields: Any
) -> str:
    """A credential by key. ``refusals``: first a login signature over the reauth ID and
    a signature for another purpose, both refused, the verification staying open."""
    body = {"v": 1, "purpose": purpose, "method": "key", "user_id": user_id, **fields}
    reauth_id = call("POST", f"{AUTH}/reauth/start", body)["reauth_id"]
    if refusals:
        other = "matrix_uia" if purpose == "deactivate" else "deactivate"
        for signature in (signed(seed, reauth_id), reauth_signed(seed, reauth_id, other)):
            body = {"v": 1, "reauth_id": reauth_id, "signature": signature}
            path = f"{AUTH}/reauth/verify"
            refused("POST", path, body, 401, "USIR_AUTH_KEY_SIGNATURE_INVALID")
    body = {"v": 1, "reauth_id": reauth_id, "signature": reauth_signed(seed, reauth_id, purpose)}
    answer = call("POST", f"{AUTH}/reauth/verify", body)
    check(answer["user_id"] == user_id, f"the credential is for {answer['user_id']}")
    return str(answer["credential"])


def uia_auth(user_id: str, session: str, credential: str) -> dict[str, Any]:
    return {
        "type": "org.usir.reauth",
        "session": session,
        "credential": credential,
        "identifier": {"type": "m.id.user", "user": user_id},
    }


# -- the steps ------------------------------------------------------------------------


def email_account(address: str) -> tuple[dict[str, Any], str]:
    result = email_login(address)
    check(result["new_account"] is True and result["takeover_required"] is False, f"{result}")
    return result, logged_in(result)


def takeover(address: str, first: dict[str, Any], old_token: str) -> None:
    second = email_login(address)
    check(second["user_id"] == first["user_id"], "the address logged in to another account")
    check(second["new_account"] is False and second["takeover_required"] is True, f"{second}")
    new_token = logged_in(second)
    status = call("GET", f"{AUTH}/takeover/status", token=old_token)
    check(
        (status["state"], status["new_device_id"]) == ("pending", second["device_id"]),
        f"the old device does not see the takeover: {status}",
    )
    call("POST", f"{AUTH}/takeover/progress", {"v": 1}, token=new_token)
    call("POST", f"{AUTH}/takeover/complete", {"v": 1}, token=new_token)
    refused(
        "GET", "/_matrix/client/v3/account/whoami", None, 401, "M_UNKNOWN_TOKEN", token=old_token
    )
    call("GET", "/_matrix/client/v3/account/whoami", token=new_token)
    ok("email: registered, second login took over, renewed, completed, first device logged out")


def key_identity(seed: bytes) -> tuple[str, str]:
    body = key_body(seed, register=True, server_name="hs2.usir.test")
    refused("POST", f"{AUTH}/key/verify", body, 401, "USIR_AUTH_KEY_SIGNATURE_INVALID")
    result = call("POST", f"{AUTH}/key/verify", key_body(seed, register=True))
    user_id = str(result["user_id"])
    check(result["new_account"] is True, f"{result}")
    check(user_id.startswith("@k") and user_id.endswith(":" + SERVER_NAME), user_id)
    token = logged_in(result)
    ok("key identity: registered with a puzzle and a signature, answer for hs2 refused, logged in")

    # The login check: nothing the module did not grant gets a device.
    status, body = token_login(result)
    check(status == 403 and "access_token" not in body, f"a used login token gave {status}")
    for override in ({"device_id": "NOTGRANTED"}, {"device_id": None}):
        granted = call("POST", f"{AUTH}/key/verify", key_body(seed, register=False))
        status, body = token_login(granted, **override)
        check(
            (status, body.get("errcode")) == (403, "USIR_AUTH_LOGIN_NOT_ALLOWED"),
            f"a login with {override} gave {status}: {body}",
        )
    status, body = http(
        "POST",
        "/_matrix/client/v3/login",
        {
            "type": "m.login.password",
            "identifier": {"type": "m.id.user", "user": user_id},
            "password": "not-a-password",
        },
    )
    check(status in (400, 403) and "access_token" not in body, f"password login gave {status}")
    ok("login check: used token, other device ID, no device ID and password get no device")
    return user_id, token


def other_routes(user_id: str, token: str) -> None:
    """Every other way Synapse 1.167 has to an account or an access token is closed."""
    offered = {flow["type"] for flow in call("GET", "/_matrix/client/v3/login")["flows"]}
    allowed = {"m.login.token", "org.usir.reauth", "m.login.application_service"}
    check(offered <= allowed, f"GET /login offers {sorted(offered - allowed)}")
    user = urllib.parse.quote(user_id)
    attempts: list[tuple[str, str, str, Any, str | None, int]] = [
        ("registration", "POST", "/_matrix/client/v3/register", {"username": "e2e"}, None, 403),
        ("guest access", "POST", "/_matrix/client/v3/register?kind=guest", {}, None, 403),
        (
            "shared-secret registration",
            "POST",
            "/_synapse/admin/v1/register",
            {"nonce": "x", "username": "e2e", "password": "x", "mac": "00"},
            None,
            400,
        ),
        (
            "JWT login",
            "POST",
            "/_matrix/client/v3/login",
            {"type": "org.matrix.login.jwt", "token": "x"},
            None,
            400,
        ),
        (
            "CAS login",
            "POST",
            "/_matrix/client/v3/login",
            {"type": "m.login.cas", "ticket": "x"},
            None,
            400,
        ),
        ("single sign-on", "GET", "/_matrix/client/v3/login/sso/redirect", None, None, 404),
        (
            "application service login",
            "POST",
            "/_matrix/client/v3/login",
            {
                "type": "m.login.application_service",
                "identifier": {"type": "m.id.user", "user": user_id},
            },
            token,
            401,
        ),
        (
            "login token from a session",
            "POST",
            "/_matrix/client/v1/login/get_token",
            {},
            token,
            404,
        ),
        ("admin login as", "POST", f"/_synapse/admin/v1/users/{user}/login", {}, token, 403),
        (
            "password reset",
            "POST",
            "/_matrix/client/v3/account/password/email/requestToken",
            {"client_secret": "e2e", "email": "e2e@usir.test", "send_attempt": 1},
            None,
            400,
        ),
    ]
    for what, method, path, body, bearer, expected in attempts:
        status, answer = http(method, path, body, bearer)
        check(
            status == expected and not (isinstance(answer, dict) and "access_token" in answer),
            f"{what}: expected {expected} and no access token, got {status}: {answer}",
        )
    ok(f"other routes: GET /login offers {sorted(offered)}; {len(attempts)} other ways refused")


def second_verification(seed: bytes, user_id: str, token: str) -> str:
    whoami = call("GET", "/_matrix/client/v3/account/whoami", token=token)
    path = f"/_matrix/client/v3/devices/{whoami['device_id']}"
    status, flows = http("DELETE", path, {}, token)
    check(status == 401, f"removing a device without auth gave {status}: {flows}")
    check(
        flows.get("flows") == [{"stages": ["org.usir.reauth"]}], f"UIA flows: {flows.get('flows')}"
    )
    session = flows["session"]
    credential = key_reauth(seed, user_id, "matrix_uia", uia_session=session)
    login = uia_auth(user_id, session, credential)
    refused("POST", "/_matrix/client/v3/login", login, 403, "USIR_AUTH_LOGIN_NOT_ALLOWED")
    status, body = http("DELETE", path, {"auth": login}, token)
    check(status == 401, f"a credential used on /login still worked: {status} {body}")
    credential = key_reauth(seed, user_id, "matrix_uia", uia_session=session)
    status, body = http("DELETE", path, {"auth": uia_auth(user_id, session, credential)}, token)
    check(status == 200, f"removing the device with the credential gave {status}: {body}")
    refused("GET", "/_matrix/client/v3/account/whoami", None, 401, "M_UNKNOWN_TOKEN", token=token)
    ok("second verification: only org.usir.reauth, no device from /login, removed a device")

    token = logged_in(call("POST", f"{AUTH}/key/verify", key_body(seed, register=False)))
    status, flows = http("POST", "/_matrix/client/v3/account/deactivate", {}, token)
    check(status == 401, f"Synapse's deactivation without auth gave {status}")
    credential = key_reauth(seed, user_id, "matrix_uia", uia_session=flows["session"])
    refused(
        "POST",
        "/_matrix/client/v3/account/deactivate",
        {"auth": uia_auth(user_id, flows["session"], credential)},
        403,
        "M_FORBIDDEN",
        token=token,
    )
    ok("Synapse's own deactivation is refused, even after a passed UIA stage")
    return token


def deactivation_by_email(address: str, user_id: str, token: str) -> str:
    """Returns the code of the second verification, for the database check."""
    RESEND.wait(address)
    body = {
        "v": 1,
        "purpose": "deactivate",
        "method": "email",
        "address": address,
        "challenge": solved("email"),
    }
    started = call("POST", f"{AUTH}/reauth/start", body)
    RESEND.sent(address, started)
    text = mail(address)
    check("注销账号" in text and "delete your account" in text, "the email does not say what for")
    code = code_of(text)
    body = {"v": 1, "session_id": started["reauth_id"], "code": code}
    refused("POST", f"{AUTH}/email/verify", body, 400, "USIR_AUTH_CODE_EXPIRED")
    body = {"v": 1, "reauth_id": started["reauth_id"], "code": code}
    answer = call("POST", f"{AUTH}/reauth/verify", body)
    check(answer["user_id"] == user_id, f"found {answer['user_id']} by the address, not {user_id}")
    body = {"v": 1, "credential": answer["credential"]}
    check(call("POST", f"{AUTH}/deactivate", body) == {"v": 1}, "deactivate")
    refused("GET", "/_matrix/client/v3/account/whoami", None, 401, "M_UNKNOWN_TOKEN", token=token)
    again = email_login(address)
    check(again["new_account"] is True and again["user_id"] != user_id, f"{again}")
    ok("deactivation by email, without the account ID: deactivated, the address registers anew")
    return code


def deactivation_by_key(seed: bytes, user_id: str, token: str) -> None:
    credential = key_reauth(seed, user_id, "deactivate", refusals=True)
    body = {"v": 1, "credential": credential}
    check(call("POST", f"{AUTH}/deactivate", body) == {"v": 1}, "deactivate")
    refused("GET", "/_matrix/client/v3/account/whoami", None, 401, "M_UNKNOWN_TOKEN", token=token)
    refused("POST", f"{AUTH}/deactivate", body, 401, "USIR_AUTH_REAUTH_INVALID")
    refused("POST", f"{AUTH}/key/verify", key_body(seed, register=True), 403, "M_USER_DEACTIVATED")
    ok(
        "deactivation by key: a login signature and one for another purpose refused,"
        " deactivated without a device, the key identity cannot register again"
    )


def nothing_personal_kept(addresses: list[str], codes: list[str]) -> None:
    compose = ["docker", "compose", "-f", str(COMPOSE)]
    dump = subprocess.run(  # noqa: S603
        [*compose, "exec", "-T", "hs1-db", "pg_dump", "-U", "synapse", "synapse"],
        check=True,
        capture_output=True,
    ).stdout
    logs = subprocess.run(  # noqa: S603
        [*compose, "logs", "--no-color", "hs1"], check=True, capture_output=True
    ).stdout
    for found in (dump, logs):
        where = "database" if found is dump else "log"
        for address in addresses:
            check(address.encode() not in found, f"a test address is in hs1's {where}")
        for code in codes:
            check(not code_in(code, found), f"a test code is in hs1's {where}")
    ok("hs1's database and log hold none of the addresses and codes of this run")


ALNUM = frozenset(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz")


def code_in(code: str, data: bytes) -> bool:
    """Whether a code of digits is in ``data`` as a number of its own.

    As ``code_absent`` in server/synapse-modules/tests/integration/test_synapse.py: the
    word of letters and digits around it decides. Inside a longer number, as the
    decimals of one (``0.000611``) or inside a hexadecimal one of eight digits or more
    (an address, a hash in the dump, a random name) it is no leak; in any other word,
    ``code000611`` say, it is.
    """
    want = code.encode()
    for word in re.finditer(rb"[0-9A-Za-z]+", data):
        found = word.group()
        if want not in found:
            continue
        if re.fullmatch(rb"[0-9]+", found) and len(found) > len(want):
            continue
        if found == want and decimals_at(data, word.start()):
            continue
        if re.fullmatch(rb"(?:0?[xX])?[0-9A-Fa-f]{8,}", found):
            continue
        return True
    return False


def decimals_at(data: bytes, start: int) -> bool:
    """Whether the word at ``start`` follows a whole number and its point: ``12.``."""
    point = start - 1
    if point < 0 or data[point] != ord("."):
        return False
    first = point
    while first > 0 and data[first - 1] in b"0123456789":
        first -= 1
    return first < point and (first == 0 or data[first - 1] not in ALNUM)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--database", action="store_true", help="also check hs1's database and log (needs docker)"
    )
    args = parser.parse_args()
    run = secrets.token_hex(4)
    # One address for the takeover, one for deactivation: their minutes between codes overlap.
    taken_over, deactivated = f"e2e-wp1-{run}-a@usir.test", f"e2e-wp1-{run}-b@usir.test"
    seed = secrets.token_bytes(32)
    try:
        first, first_token = email_account(taken_over)
        leaving, leaving_token = email_account(deactivated)
        key_user, key_token = key_identity(seed)
        other_routes(key_user, key_token)
        key_token = second_verification(seed, key_user, key_token)
        takeover(taken_over, first, first_token)
        code = deactivation_by_email(deactivated, leaving["user_id"], leaving_token)
        deactivation_by_key(seed, key_user, key_token)
        if args.database:
            nothing_personal_kept([taken_over, deactivated, f"e2e-wp1-{run}"], [code])
    except (E2EError, OSError, KeyError, subprocess.CalledProcessError) as e:
        print(f"FAIL {e}", file=sys.stderr)
        return 1
    print("login architecture end-to-end run passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
