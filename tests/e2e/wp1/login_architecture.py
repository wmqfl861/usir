#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""End-to-end run of the login architecture against the development environment.

Verification 01 ("登录架构", docs/verification/01-login-architecture.md): the login
methods of phase 1, token login, the login check, single-device takeover, the second
verification, deactivation and the login passphrase, on hs1 of ``tools/dev/env.sh up``
(Synapse 1.167 on PostgreSQL behind the module). Each run uses fresh addresses and keys:

1. email: a code from Mailpit registers an account, ``m.login.token`` with the granted
   device ID logs it in; the account sets a login passphrase, without which the code of
   the second login is refused; that login starts a takeover, which the new device renews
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
   what the code confirms, the code alone is refused while the account has a login
   passphrase, the account is deactivated, the address registers a new account; by key
   (``usir:key-reauth:v1``; a login signature over the reauth ID and a signature for
   another purpose are refused first), after which the key identity can never register
   again;
6. the login passphrase is changed with a code sent to the address, not without one;
7. phone, with codes from the SMS stand-in: a second login with the code alone is under
   way when the first device sets a passphrase, which logs the second one out;
8. at the same moment: of three logins of one account one is left, whose device completes
   the takeover, and no login outlives the deactivation of its account;
9. with ``--database``: the operator's command removes the passphrase, and neither the
   addresses, the number, the codes nor the passphrases are in hs1's database dump or
   its log.

It speaks HTTP itself: this is about what the server answers, whatever the app does. The core
library's own logins are in ``core/usir-security/tests/devserver/``.

The email steps wait for the resend interval (one code a minute per address), so a
run takes about two minutes. Each run sends six codes by email and two by SMS from the
host's address, which hs1 allows ten times each, then ten an hour (``docker compose -p
usir-dev restart hs1`` resets the count).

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
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from pathlib import Path
from typing import Any

HS1 = "http://127.0.0.1:8008"
SERVER_NAME = "hs1.usir.test"
MAILPIT, FAKES = "http://127.0.0.1:8025", "http://127.0.0.1:8090"
AUTH = "/_usir/client/v1/auth"
WHOAMI = "/_matrix/client/v3/account/whoami"
COMPOSE = Path(__file__).resolve().parents[3] / "server/deploy/dev/compose.yaml"
#: North American numbers with 555-01 after one of these are set aside for fiction.
AREA_CODES = (202, 206, 212, 213, 303, 305, 312, 404, 415, 503, 512, 602, 617, 702, 713, 801)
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


def at_once(*calls: tuple[float, Callable[[], tuple[int, Any]]]) -> list[tuple[int, Any]]:
    """The answers of calls that each start so many seconds after the same moment."""
    moment = threading.Barrier(len(calls))

    def started(delay_s: float, call: Callable[[], tuple[int, Any]]) -> tuple[int, Any]:
        moment.wait()
        time.sleep(delay_s)
        return call()

    with ThreadPoolExecutor(len(calls)) as pool:
        return list(pool.map(started, *zip(*calls, strict=True)))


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


def sms(number: str) -> str:
    """The last SMS to the number; the module answers only once it is sent."""
    query = urllib.parse.quote(number)
    messages = call("GET", f"{FAKES}/_fake/sms?to={query}")["messages"]
    check(bool(messages), "no SMS arrived at the stand-in")
    return str(messages[-1]["text"])


def code_of(text: str) -> str:
    codes = set(re.findall(r"\b[0-9]{6}\b", text))
    check(len(codes) == 1, f"the message carries {len(codes)} different 6-digit codes, not one")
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


def code_login(address: str, passphrase: str | None = None) -> dict[str, Any]:
    """With a code to an email address or a phone number. ``passphrase`` is that of the
    account: the code alone and one with another passphrase are refused first, and the
    same code still logs in."""
    method, message = ("phone", sms) if address.startswith("+") else ("email", mail)
    RESEND.wait(address)
    started = call(
        "POST", f"{AUTH}/{method}/start", {"v": 1, "address": address, "challenge": solved(method)}
    )
    RESEND.sent(address, started)
    body = {"v": 1, "session_id": started["session_id"], "code": code_of(message(address))}
    return with_passphrase(f"{AUTH}/{method}/verify", body, passphrase)


def with_passphrase(path: str, body: dict[str, Any], passphrase: str | None) -> dict[str, Any]:
    if passphrase is not None:
        refused("POST", path, body, 401, "USIR_AUTH_LOGIN_GUARD_REQUIRED")
        other = {**body, "login_guard": f"not {passphrase}"}
        refused("POST", path, other, 401, "USIR_AUTH_LOGIN_GUARD_INVALID")
        body = {**body, "login_guard": passphrase}
    return dict(call("POST", path, body))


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


def new_account(address: str) -> tuple[dict[str, Any], str]:
    result = code_login(address)
    check(result["new_account"] is True and result["takeover_required"] is False, f"{result}")
    return result, logged_in(result)


def set_passphrase(token: str, passphrase: str) -> None:
    path = f"{AUTH}/login_guard"
    state = {"v": 1, "available": True, "enabled": False}
    check(call("GET", path, token=token) == state, "a new account has a login passphrase")
    call("PUT", path, {"v": 1, "passphrase": passphrase}, token=token)
    check(call("GET", path, token=token)["enabled"] is True, "the passphrase was not set")


def takeover(address: str, first: dict[str, Any], old_token: str, passphrase: str) -> str:
    """Returns the access token of the device that took over."""
    second = code_login(address, passphrase)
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
    refused("GET", WHOAMI, None, 401, "M_UNKNOWN_TOKEN", token=old_token)
    call("GET", WHOAMI, token=new_token)
    ok(
        "email: registered, set a passphrase, second login needed it, took over, renewed,"
        " completed, first device logged out"
    )
    return new_token


def ended_takeover(number: str, first_token: str, passphrase: str) -> None:
    """Someone else gets the codes and is logging in: a passphrase set on the first device
    keeps that login from going through, although the code was enough when it began."""
    second = code_login(number)
    check(second["new_account"] is False and second["takeover_required"] is True, f"{second}")
    other_token = logged_in(second)
    set_passphrase(first_token, passphrase)
    refused("GET", WHOAMI, None, 401, "M_UNKNOWN_TOKEN", token=other_token)
    status = call("GET", f"{AUTH}/takeover/status", token=first_token)
    check(status == {"v": 1, "state": "none"}, f"the takeover goes on: {status}")
    ok("phone: registered; setting a passphrase logged out a second device that was logging in")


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
    whoami = call("GET", WHOAMI, token=token)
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
    refused("GET", WHOAMI, None, 401, "M_UNKNOWN_TOKEN", token=token)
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


def start_reauth(address: str, purpose: str, **fields: Any) -> tuple[str, str]:
    """A second verification by email: its ID and the text of the email."""
    RESEND.wait(address)
    body = {
        "v": 1,
        "purpose": purpose,
        "method": "email",
        "address": address,
        "challenge": solved("email"),
        **fields,
    }
    started = call("POST", f"{AUTH}/reauth/start", body)
    RESEND.sent(address, started)
    return str(started["reauth_id"]), mail(address)


def deactivation_by_email(address: str, user_id: str, token: str, passphrase: str) -> str:
    """Returns the code of the second verification, for the database check."""
    reauth_id, text = start_reauth(address, "deactivate")
    check("注销账号" in text and "delete your account" in text, "the email does not say what for")
    code = code_of(text)
    body = {"v": 1, "session_id": reauth_id, "code": code}
    refused("POST", f"{AUTH}/email/verify", body, 400, "USIR_AUTH_CODE_EXPIRED")
    body = {"v": 1, "reauth_id": reauth_id, "code": code}
    answer = with_passphrase(f"{AUTH}/reauth/verify", body, passphrase)
    check(answer["user_id"] == user_id, f"found {answer['user_id']} by the address, not {user_id}")
    body = {"v": 1, "credential": answer["credential"]}
    check(call("POST", f"{AUTH}/deactivate", body) == {"v": 1}, "deactivate")
    refused("GET", WHOAMI, None, 401, "M_UNKNOWN_TOKEN", token=token)
    again = code_login(address)
    check(again["new_account"] is True and again["user_id"] != user_id, f"{again}")
    ok(
        "deactivation by email, without the account ID: needed the passphrase, deactivated,"
        " the address registers anew"
    )
    return code


def changed_passphrase(address: str, user_id: str, token: str, passphrase: str) -> str:
    """Returns the code, for the database check."""
    path, body = f"{AUTH}/login_guard", {"v": 1, "passphrase": passphrase}
    refused("PUT", path, body, 401, "USIR_AUTH_REAUTH_INVALID", token=token)
    reauth_id, text = start_reauth(address, "login_guard", user_id=user_id)
    check("更改或关闭登录保护口令" in text, "the email does not say what for")
    code = code_of(text)
    answer = call("POST", f"{AUTH}/reauth/verify", {"v": 1, "reauth_id": reauth_id, "code": code})
    body["credential"] = answer["credential"]
    call("PUT", path, body, token=token)
    refused("PUT", path, body, 401, "USIR_AUTH_REAUTH_INVALID", token=token)
    ok("login passphrase: changed with a code sent to the address, not without one")
    return code


def operator_removes_passphrase(user_id: str, token: str) -> None:
    env = Path(__file__).resolve().parents[3] / "tools/dev/env.sh"
    subprocess.run(  # noqa: S603
        [str(env), "admin", "hs1", "login-guard", "remove", user_id],
        check=True,
        capture_output=True,
    )
    state = call("GET", f"{AUTH}/login_guard", token=token)
    check(state["enabled"] is False, "the operator's command left the passphrase in place")
    ok("login passphrase: removed by the operator")


def deactivation_by_key(seed: bytes, user_id: str, token: str) -> None:
    credential = key_reauth(seed, user_id, "deactivate", refusals=True)
    body = {"v": 1, "credential": credential}
    check(call("POST", f"{AUTH}/deactivate", body) == {"v": 1}, "deactivate")
    refused("GET", WHOAMI, None, 401, "M_UNKNOWN_TOKEN", token=token)
    refused("POST", f"{AUTH}/deactivate", body, 401, "USIR_AUTH_REAUTH_INVALID")
    refused("POST", f"{AUTH}/key/verify", key_body(seed, register=True), 403, "M_USER_DEACTIVATED")
    ok(
        "deactivation by key: a login signature and one for another purpose refused,"
        " deactivated without a device, the key identity cannot register again"
    )


def new_key_account() -> tuple[bytes, str, str, list[dict[str, Any]]]:
    """A key identity with one device: its seed, account ID and access token, and three
    more logins that are verified and have not reached Matrix's ``/login`` yet."""
    seed = secrets.token_bytes(32)
    result = call("POST", f"{AUTH}/key/verify", key_body(seed, register=True))
    token = logged_in(result)
    verified = [
        call("POST", f"{AUTH}/key/verify", key_body(seed, register=False)) for _ in range(3)
    ]
    return seed, str(result["user_id"]), token, verified


def logins_at_once() -> tuple[str, str, list[str]]:
    """Three logins of one account. The access tokens of its first device, of the one that
    the first is told of, and of the other two, which are to go."""
    _, _, first, verified = new_key_account()
    answers = at_once(*((0, partial(token_login, login)) for login in verified))
    statuses = [status for status, _ in answers]
    check(statuses == [200] * 3, f"logins at the same moment gave {statuses}")
    takeover = call("GET", f"{AUTH}/takeover/status", token=first)
    tokens = {str(answer["device_id"]): str(answer["access_token"]) for _, answer in answers}
    check(takeover.get("new_device_id") in tokens, f"the first device sees {takeover}")
    return first, tokens.pop(takeover["new_device_id"]), list(tokens.values())


def logins_during_a_deactivation() -> list[str]:
    """Synapse logs the devices out first and marks the account deactivated about a tenth
    of a second later; logins that come in between. All access tokens of the account."""
    seed, user_id, token, verified = new_key_account()
    body = {"v": 1, "credential": key_reauth(seed, user_id, "deactivate")}
    delays = (0.03, 0.06, 0.09)
    (status, answer), *logins = at_once(
        (0, partial(http, "POST", f"{AUTH}/deactivate", body)),
        *(
            (delay, partial(token_login, login))
            for delay, login in zip(delays, verified, strict=True)
        ),
    )
    check((status, answer) == (200, {"v": 1}), f"deactivate gave {status}: {answer}")
    statuses = [status for status, _ in logins]
    check(set(statuses) <= {200, 403, 404}, f"logins during the deactivation gave {statuses}")
    return [token, *(str(answer["access_token"]) for status, answer in logins if status == 200)]


def no_device_is_left_over() -> None:
    first, pending, others = logins_at_once()
    others += logins_during_a_deactivation()
    # What Synapse creates after its logout goes with the module's next sweep, twice a minute.
    poll(
        lambda: all(http("GET", WHOAMI, None, token)[0] == 401 for token in others),
        40,
        "the end of the logins that lost",
    )
    call("GET", WHOAMI, token=first)
    call("POST", f"{AUTH}/takeover/complete", {"v": 1}, token=pending)
    refused("GET", WHOAMI, None, 401, "M_UNKNOWN_TOKEN", token=first)
    call("GET", WHOAMI, token=pending)
    ok(
        "at the same moment: one of three logins is left and takes over,"
        " no login outlives the deactivation of its account"
    )


def nothing_personal_kept(texts: list[str], codes: list[str]) -> None:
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
        for text in texts:
            check(
                text.encode() not in found,
                f"an address, a number or a passphrase is in hs1's {where}",
            )
        for code in codes:
            check(not code_in(code, found), f"a test code is in hs1's {where}")
    ok("hs1's database and log hold none of this run's addresses, number, codes, passphrases")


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
        "--database",
        action="store_true",
        help="also run the operator's command and check hs1's database and log (needs docker)",
    )
    args = parser.parse_args()
    run = secrets.token_hex(4)
    # One address for the takeover, one for deactivation and a number for the takeover that
    # is ended: their minutes between codes overlap.
    taken_over, deactivated = f"e2e-wp1-{run}-a@usir.test", f"e2e-wp1-{run}-b@usir.test"
    number = f"+1{secrets.choice(AREA_CODES)}55501{secrets.randbelow(100):02}"
    seed = secrets.token_bytes(32)
    passphrase, changed = f"passphrase of {run}", f"changed phrase {run}"
    try:
        first, first_token = new_account(taken_over)
        set_passphrase(first_token, passphrase)
        leaving, leaving_token = new_account(deactivated)
        set_passphrase(leaving_token, passphrase)
        _, phone_token = new_account(number)
        key_user, key_token = key_identity(seed)
        other_routes(key_user, key_token)
        key_token = second_verification(seed, key_user, key_token)
        token = takeover(taken_over, first, first_token, passphrase)
        ended_takeover(number, phone_token, passphrase)
        codes = [deactivation_by_email(deactivated, leaving["user_id"], leaving_token, passphrase)]
        deactivation_by_key(seed, key_user, key_token)
        no_device_is_left_over()
        codes.append(changed_passphrase(taken_over, first["user_id"], token, changed))
        if args.database:
            operator_removes_passphrase(first["user_id"], token)
            nothing_personal_kept([f"e2e-wp1-{run}", number[1:], passphrase, changed], codes)
    except (E2EError, OSError, KeyError, subprocess.CalledProcessError) as e:
        print(f"FAIL {e}", file=sys.stderr)
        return 1
    print("login architecture end-to-end run passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
