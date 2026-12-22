# SPDX-License-Identifier: AGPL-3.0-only
"""Stand-ins for the external services of U社 in the development environment.

One process serves, on port 8090:

- SMS: ``POST /sms/v1/send`` takes ``{"to": "+8613800138000", "text": "..."}`` the
  way an SMS provider would. ``GET /_fake/sms?to=...`` lists what arrived,
  ``DELETE /_fake/sms`` clears it, ``PUT /_fake/sms/fail`` with
  ``{"status": 503, "count": 2}`` makes the next two sends fail.
- Third-party login: ``/oidc/google`` and ``/oidc/apple`` each have
  ``/.well-known/openid-configuration``, ``/jwks`` and ``/authorize`` (the web flow:
  redirects at once to ``redirect_uri#id_token=...&state=...``; with
  ``response_type=code id_token``, as Apple's web flow asks, the fragment also has a
  ``code`` and the ID token its ``c_hash``. The code cannot be redeemed: there is no
  token endpoint. Only ``response_mode=fragment``).
  ``POST /_fake/oidc/<provider>/id_token`` with ``{"sub", "aud", "nonce"}`` and an
  optional ``"email"`` returns ``{"id_token": ...}``, signed with RS256. The issuer
  is this service's own address, so the server's configuration must point at it.
  The signing keys are made at start-up and never stored.
- Push: ``POST /_matrix/push/v1/notify`` accepts notifications as Sygnal does and
  answers ``{"rejected": []}``. ``GET /_fake/push`` lists them, ``DELETE /_fake/push``
  clears them, ``PUT /_fake/push/reject`` with ``{"pushkeys": [...]}`` makes the
  gateway reject those push keys, as for an app that was uninstalled.

A helper, not a stand-in: ``POST /_fake/pow`` solves a proof-of-work challenge of
``POST /_usir/client/v1/auth/challenge``. The body is the challenge's ``params``;
the answer is ``{"solution": ..., "tries": n}``, the first 8-byte counter that works.
It follows the algorithm of the contract (schema ``Challenge`` in
``contracts/http/client-auth.yaml``), not the module's code, so that the smoke test
checks one against the other. The app solves its challenges itself.

Port 8091 is an echo upstream for checking the ingress proxy configuration: it
answers every request with its method, path and headers. The status is 200, except
on the path that the proxy asks before it passes a federation request on: there it
is what the request's ``X-Fakes-Check-Status`` says, so that a test sees what the
proxy asked and what it does with a refusal.

Everything is kept in memory and lost on restart. The log has one line per
request with the method, the path without the query string and the status, and
nothing else: no addresses, phone numbers, mail addresses or message text.

Run it with ``python fakes.py`` (Python 3.11+ and ``cryptography``, and PyNaCl for
the proof of work; the dev environment uses the Python of the Synapse image, which
has both). Tests can also import ``FakeServices`` and serve it in-process.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import re
import sys
import threading
import time
import urllib.parse
import uuid
from collections import deque
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding, rsa

PROVIDERS = ("google", "apple")
MAX_KEPT = 1000
MAX_BODY = 1 << 20
E164 = re.compile(r"^\+[1-9][0-9]{6,14}$")
ID_TOKEN_LIFETIME_S = 600
#: Proof of work, as in the contract: the password is this label and the solution.
POW_LABEL = b"usir:pow:v1"
POW_SALT_BYTES = 16
#: What the helper agrees to solve: the module's range of memory and passes
#: (auth.pow_memory_kib, auth.pow_iterations), and difficulties up to 2^16 tries,
#: so that one request cannot hold the fakes for long.
POW_MAX_DIFFICULTY = 16
POW_MAX_MEMORY_KIB = 256 * 1024
POW_MAX_ITERATIONS = 16


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def b64url_decode(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def _int_bytes(value: int) -> bytes:
    return value.to_bytes((value.bit_length() + 7) // 8, "big")


class SigningKey:
    """An RSA key of one fake identity provider."""

    def __init__(self) -> None:
        self._key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        numbers = self._key.public_key().public_numbers()
        self.jwk = {
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "n": b64url(_int_bytes(numbers.n)),
            "e": b64url(_int_bytes(numbers.e)),
        }
        thumbprint = json.dumps(
            {"e": self.jwk["e"], "kty": "RSA", "n": self.jwk["n"]},
            separators=(",", ":"),
            sort_keys=True,
        )
        self.jwk["kid"] = b64url(hashlib.sha256(thumbprint.encode()).digest())[:16]

    def sign_jwt(self, claims: dict[str, Any]) -> str:
        header = {"alg": "RS256", "typ": "JWT", "kid": self.jwk["kid"]}
        signing_input = ".".join(
            b64url(json.dumps(part, separators=(",", ":")).encode()) for part in (header, claims)
        )
        signature = self._key.sign(signing_input.encode(), padding.PKCS1v15(), hashes.SHA256())
        return f"{signing_input}.{b64url(signature)}"


class BadRequest(Exception):
    pass


class FakeServices:
    """The state and the request handling of all fakes. Thread-safe."""

    def __init__(self, base_url: str) -> None:
        self.base_url = base_url.rstrip("/")
        self._lock = threading.Lock()
        self._sms: deque[dict[str, Any]] = deque(maxlen=MAX_KEPT)
        self._sms_fail = {"status": 0, "count": 0}
        self._push: deque[dict[str, Any]] = deque(maxlen=MAX_KEPT)
        self._push_reject: set[str] = set()
        self._keys = {provider: SigningKey() for provider in PROVIDERS}

    # ---- SMS ----------------------------------------------------------------

    def sms_send(self, body: dict[str, Any]) -> tuple[int, dict[str, Any]]:
        to, text = body.get("to"), body.get("text")
        if not isinstance(to, str) or not E164.match(to):
            raise BadRequest("'to' must be a phone number in E.164 form, such as +8613800138000")
        if not isinstance(text, str) or not text or len(text) > 1000:
            raise BadRequest("'text' must be a non-empty string of at most 1000 characters")
        with self._lock:
            if self._sms_fail["count"] > 0:
                self._sms_fail["count"] -= 1
                return self._sms_fail["status"], {"error": "the fake was told to fail"}
            message = {"id": str(uuid.uuid4()), "to": to, "text": text, "received_ts": _now_ms()}
            self._sms.append(message)
        return 200, {"id": message["id"]}

    def sms_list(self, to: str | None) -> dict[str, Any]:
        with self._lock:
            return {"messages": [m for m in self._sms if to is None or m["to"] == to]}

    def sms_clear(self) -> dict[str, Any]:
        with self._lock:
            deleted = len(self._sms)
            self._sms.clear()
        return {"deleted": deleted}

    def sms_set_failure(self, body: dict[str, Any]) -> dict[str, Any]:
        status, count = body.get("status", 503), body.get("count", 1)
        if not isinstance(status, int) or not 400 <= status <= 599:
            raise BadRequest("'status' must be an HTTP error status")
        if not isinstance(count, int) or isinstance(count, bool) or count < 0:
            raise BadRequest("'count' must be a non-negative integer")
        with self._lock:
            self._sms_fail = {"status": status, "count": count}
        return dict(self._sms_fail)

    # ---- Third-party login ----------------------------------------------------

    def issuer(self, provider: str) -> str:
        return f"{self.base_url}/oidc/{provider}"

    def discovery(self, provider: str) -> dict[str, Any]:
        issuer = self.issuer(provider)
        return {
            "issuer": issuer,
            "authorization_endpoint": f"{issuer}/authorize",
            "jwks_uri": f"{issuer}/jwks",
            "response_types_supported": ["id_token", "code id_token"],
            "response_modes_supported": ["fragment"],
            "subject_types_supported": ["public"],
            "id_token_signing_alg_values_supported": ["RS256"],
            "claims_supported": ["iss", "sub", "aud", "iat", "exp", "nonce", "email"],
        }

    def jwks(self, provider: str) -> dict[str, Any]:
        return {"keys": [self._keys[provider].jwk]}

    def id_token(
        self, provider: str, body: dict[str, Any], extra: dict[str, Any] | None = None
    ) -> str:
        for name in ("sub", "aud", "nonce"):
            if not isinstance(body.get(name), str) or not body[name]:
                raise BadRequest(f"'{name}' must be a non-empty string")
        email = body.get("email")
        if email is not None and not isinstance(email, str):
            raise BadRequest("'email' must be a string")
        lifetime = body.get("expires_in_s", ID_TOKEN_LIFETIME_S)
        if not isinstance(lifetime, int) or isinstance(lifetime, bool):
            raise BadRequest("'expires_in_s' must be an integer (negative for an expired token)")
        now = int(time.time())
        claims: dict[str, Any] = {
            "iss": self.issuer(provider),
            "sub": body["sub"],
            "aud": body["aud"],
            "iat": now,
            "exp": now + lifetime,
            "nonce": body["nonce"],
        }
        if email is not None:
            claims["email"] = email
            # Google sends a boolean, Apple a string.
            claims["email_verified"] = True if provider == "google" else "true"
        claims.update(extra or {})
        return self._keys[provider].sign_jwt(claims)

    def authorize_redirect(self, provider: str, query: dict[str, str]) -> str:
        redirect_uri = query.get("redirect_uri", "")
        if not redirect_uri.startswith(("http://", "https://")) and ":/" not in redirect_uri:
            raise BadRequest("'redirect_uri' is missing or not a URI")
        response_type = set(query.get("response_type", "id_token").split())
        if response_type not in ({"id_token"}, {"code", "id_token"}):
            raise BadRequest("response_type must be 'id_token' or 'code id_token'")
        if query.get("response_mode", "fragment") != "fragment":
            raise BadRequest("only response_mode=fragment is supported")
        fragment: dict[str, str] = {}
        extra: dict[str, Any] = {}
        if "code" in response_type:
            # OpenID Connect Core 3.3.2.11: the left half of SHA-256 of the code.
            fragment["code"] = b64url(os.urandom(24))
            extra["c_hash"] = b64url(hashlib.sha256(fragment["code"].encode()).digest()[:16])
        fragment["id_token"] = self.id_token(
            provider,
            {
                "sub": query.get("login_hint") or "fake-user",
                "aud": query.get("client_id", ""),
                "nonce": query.get("nonce", ""),
            },
            extra,
        )
        if "state" in query:
            fragment["state"] = query["state"]
        return f"{redirect_uri}#{urllib.parse.urlencode(fragment)}"

    # ---- Push -----------------------------------------------------------------

    def push_notify(self, body: dict[str, Any]) -> dict[str, Any]:
        notification = body.get("notification")
        if not isinstance(notification, dict) or not isinstance(notification.get("devices"), list):
            raise BadRequest("expected {'notification': {..., 'devices': [...]}}")
        pushkeys = [d.get("pushkey") for d in notification["devices"] if isinstance(d, dict)]
        with self._lock:
            self._push.append({"received_ts": _now_ms(), "notification": notification})
            rejected = [key for key in pushkeys if key in self._push_reject]
        return {"rejected": rejected}

    def push_list(self, pushkey: str | None) -> dict[str, Any]:
        with self._lock:
            kept = list(self._push)
        if pushkey is not None:
            kept = [
                entry
                for entry in kept
                if any(d.get("pushkey") == pushkey for d in entry["notification"]["devices"])
            ]
        return {"notifications": kept}

    def push_clear(self) -> dict[str, Any]:
        with self._lock:
            deleted = len(self._push)
            self._push.clear()
        return {"deleted": deleted}

    def push_set_rejected(self, body: dict[str, Any]) -> dict[str, Any]:
        keys = body.get("pushkeys")
        if not isinstance(keys, list) or not all(isinstance(k, str) for k in keys):
            raise BadRequest("'pushkeys' must be a list of strings")
        with self._lock:
            self._push_reject = set(keys)
        return {"pushkeys": sorted(keys)}


# ---- Proof of work (a helper) ------------------------------------------------------


def _leading_zero_bits(data: bytes) -> int:
    bits = 0
    for byte in data:
        if byte:
            return bits + 8 - byte.bit_length()
        bits += 8
    return bits


def _pow_int(body: dict[str, Any], name: str, low: int, high: int) -> int:
    value = body.get(name)
    if not isinstance(value, int) or isinstance(value, bool) or not low <= value <= high:
        raise BadRequest(f"'{name}' must be an integer from {low} to {high}")
    return value


def pow_solve(body: dict[str, Any]) -> dict[str, Any]:
    """Solve the ``params`` of a challenge by counting up from 0 (8-byte big-endian)."""
    memory_kib = _pow_int(body, "memory_kib", 8, POW_MAX_MEMORY_KIB)
    iterations = _pow_int(body, "iterations", 1, POW_MAX_ITERATIONS)
    difficulty = _pow_int(body, "difficulty", 0, POW_MAX_DIFFICULTY)
    if body.get("parallelism", 1) != 1 or body.get("hash_bytes", 32) != 32:
        raise BadRequest("only 'parallelism' 1 and 'hash_bytes' 32 are defined")
    salt_text = body.get("salt")
    try:
        salt = b64url_decode(salt_text) if isinstance(salt_text, str) else b""
    except ValueError:
        salt = b""
    if len(salt) != POW_SALT_BYTES:
        raise BadRequest(f"'salt' must be {POW_SALT_BYTES} bytes in base64url")

    from nacl.pwhash import argon2id  # PyNaCl: only this helper needs it

    for tries in range(1, (1 << difficulty) * 64 + 1):
        solution = (tries - 1).to_bytes(8, "big")
        digest = argon2id.kdf(
            32, POW_LABEL + solution, salt, opslimit=iterations, memlimit=memory_kib * 1024
        )
        if _leading_zero_bits(digest) >= difficulty:
            return {"solution": b64url(solution), "tries": tries}
    raise BadRequest("no solution found")  # 64 times the expected work: practically never


def _now_ms() -> int:
    return int(time.time() * 1000)


class _Handler(BaseHTTPRequestHandler):
    server_version = "usir-fakes"
    sys_version = ""
    fakes: FakeServices

    # One line per request: method, path without the query string, status.
    def log_request(self, code: int | str = "-", size: int | str = "-") -> None:
        path = urllib.parse.urlsplit(self.path).path
        sys.stderr.write(f"{self.command} {path} {code}\n")

    def log_message(self, format: str, *args: Any) -> None:
        pass

    def _send_json(self, status: int, payload: dict[str, Any]) -> None:
        data = json.dumps(payload, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _json_body(self) -> dict[str, Any]:
        length = int(self.headers.get("Content-Length") or 0)
        if length > MAX_BODY:
            raise BadRequest("body too large")
        raw = self.rfile.read(length) if length else b""
        if not raw:
            return {}
        try:
            body = json.loads(raw)
        except ValueError as err:
            raise BadRequest("body is not JSON") from err
        if not isinstance(body, dict):
            raise BadRequest("body must be a JSON object")
        return body

    def _dispatch(self) -> None:
        url = urllib.parse.urlsplit(self.path)
        query = dict(urllib.parse.parse_qsl(url.query))
        try:
            self._route(self.command, url.path, query)
        except BadRequest as err:
            self._send_json(400, {"error": str(err)})

    def _route(self, method: str, path: str, query: dict[str, str]) -> None:
        fakes = self.fakes
        if (method, path) == ("GET", "/_fake/health"):
            return self._send_json(200, {"ok": True})
        if (method, path) == ("POST", "/sms/v1/send"):
            return self._send_json(*fakes.sms_send(self._json_body()))
        if path == "/_fake/sms":
            if method == "GET":
                return self._send_json(200, fakes.sms_list(query.get("to")))
            if method == "DELETE":
                return self._send_json(200, fakes.sms_clear())
        if (method, path) == ("PUT", "/_fake/sms/fail"):
            return self._send_json(200, fakes.sms_set_failure(self._json_body()))
        if (method, path) == ("POST", "/_matrix/push/v1/notify"):
            return self._send_json(200, fakes.push_notify(self._json_body()))
        if path == "/_fake/push":
            if method == "GET":
                return self._send_json(200, fakes.push_list(query.get("pushkey")))
            if method == "DELETE":
                return self._send_json(200, fakes.push_clear())
        if (method, path) == ("PUT", "/_fake/push/reject"):
            return self._send_json(200, fakes.push_set_rejected(self._json_body()))
        if (method, path) == ("POST", "/_fake/pow"):
            return self._send_json(200, pow_solve(self._json_body()))
        for provider in PROVIDERS:
            base = f"/oidc/{provider}"
            if method == "GET" and path == f"{base}/.well-known/openid-configuration":
                return self._send_json(200, fakes.discovery(provider))
            if method == "GET" and path == f"{base}/jwks":
                return self._send_json(200, fakes.jwks(provider))
            if method == "GET" and path == f"{base}/authorize":
                self.send_response(HTTPStatus.FOUND)
                self.send_header("Location", fakes.authorize_redirect(provider, query))
                self.send_header("Content-Length", "0")
                self.end_headers()
                return None
            if method == "POST" and path == f"/_fake/oidc/{provider}/id_token":
                token = fakes.id_token(provider, self._json_body())
                return self._send_json(200, {"id_token": token})
        return self._send_json(404, {"error": "no such fake endpoint"})

    do_GET = do_POST = do_PUT = do_DELETE = _dispatch


#: ``usir_synapse.governance.ingress.PATH``.
FEDERATION_CHECK = "/_usir/internal/v1/federation_check"


class _EchoHandler(BaseHTTPRequestHandler):
    server_version = "usir-fakes-echo"
    sys_version = ""

    def log_message(self, format: str, *args: Any) -> None:
        pass

    def _echo(self) -> None:
        length = int(self.headers.get("Content-Length") or 0)
        if length:
            self.rfile.read(min(length, MAX_BODY))
        payload = {
            "method": self.command,
            "path": self.path,
            "headers": {name.lower(): value for name, value in self.headers.items()},
        }
        data = json.dumps(payload).encode()
        asked = self.headers.get("X-Fakes-Check-Status") if self.path == FEDERATION_CHECK else None
        self.send_response(int(asked or 200))
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do_HEAD = _echo


def serve(fakes: FakeServices, host: str, port: int, echo_port: int | None) -> None:
    handler = type("Handler", (_Handler,), {"fakes": fakes})
    servers = [ThreadingHTTPServer((host, port), handler)]
    if echo_port is not None:
        servers.append(ThreadingHTTPServer((host, echo_port), _EchoHandler))
    for extra in servers[1:]:
        threading.Thread(target=extra.serve_forever, daemon=True).start()
    echo = f", echo on {echo_port}" if echo_port else ""
    sys.stderr.write(f"fakes listening on {port}{echo}\n")
    servers[0].serve_forever()


def main() -> None:
    base_url = os.environ.get("FAKES_BASE_URL", "http://fakes:8090")
    port = int(os.environ.get("FAKES_PORT", "8090"))
    echo = os.environ.get("FAKES_ECHO_PORT", "8091")
    serve(FakeServices(base_url), "0.0.0.0", port, int(echo) if echo else None)


if __name__ == "__main__":
    # Unbuffered stderr lines show up in `docker compose logs` at once.
    sys.stderr.reconfigure(line_buffering=True)  # type: ignore[attr-defined]
    main()
