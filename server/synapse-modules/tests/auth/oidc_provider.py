# SPDX-License-Identifier: AGPL-3.0-only
"""Google and Apple stand-ins for the tests: RSA keys, a key set address, signed tokens.

``FakeProvider`` signs identity tokens the way the providers do (RS256, ``kid`` in the
header); ``JwksSender`` is the ``HttpSender`` of the module's key fetches and answers
with each provider's key set. RSA keys are slow to make, so a few are made once and
shared by all tests.
"""

from __future__ import annotations

import base64
import json
from dataclasses import dataclass, field
from functools import cache
from typing import Any

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding, rsa
from twisted.internet import defer

from usir_synapse.auth import oidc
from usir_synapse.common.service import HttpResponse

LIFETIME_S = 600


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def _int_b64url(value: int) -> str:
    return b64url(value.to_bytes((value.bit_length() + 7) // 8, "big"))


@cache
def rsa_key(index: int, bits: int = 2048) -> rsa.RSAPrivateKey:
    """Key ``index`` of the shared pool."""
    return rsa.generate_private_key(public_exponent=65537, key_size=bits)


def jwk_of(kid: str, key: rsa.RSAPrivateKey, **extra: Any) -> dict[str, Any]:
    numbers = key.public_key().public_numbers()
    return {
        "kty": "RSA",
        "use": "sig",
        "alg": "RS256",
        "kid": kid,
        "n": _int_b64url(numbers.n),
        "e": _int_b64url(numbers.e),
        **extra,
    }


def segment(value: Any) -> str:
    """A JSON value as a JWS segment; bytes are taken as the JSON text itself."""
    raw = value if isinstance(value, bytes) else json.dumps(value, separators=(",", ":")).encode()
    return b64url(raw)


@dataclass
class FakeProvider:
    name: str
    issuer: str
    client_ids: tuple[str, ...]
    jwks_uri: str
    #: kid -> private key; the first is the one tokens are signed with.
    keys: dict[str, rsa.RSAPrivateKey] = field(default_factory=dict)

    def __post_init__(self) -> None:
        if not self.keys:
            self.keys[f"{self.name}-1"] = rsa_key(0 if self.name == "google" else 1)

    @property
    def kid(self) -> str:
        return next(iter(self.keys))

    def config(self) -> dict[str, Any]:
        """The module's ``auth.<name>`` section; the provider's defaults are left out."""
        config: dict[str, Any] = {"client_ids": list(self.client_ids)}
        defaults = oidc.DEFAULTS[self.name]
        if self.issuer not in defaults.issuers:
            config["issuer"] = self.issuer
        if self.jwks_uri != defaults.jwks_uri:
            config["jwks_uri"] = self.jwks_uri
        return config

    def jwks(self) -> dict[str, Any]:
        return {"keys": [jwk_of(kid, key) for kid, key in self.keys.items()]}

    def rotate(self, index: int) -> str:
        """Sign from now on with pool key ``index`` under a new kid, kept first."""
        kid = f"{self.name}-{len(self.keys) + 1}"
        self.keys = {kid: rsa_key(index), **self.keys}
        return kid

    def claims(self, now_s: int, *, sub: str, nonce: str | None, **override: Any) -> dict[str, Any]:
        claims: dict[str, Any] = {
            "iss": self.issuer,
            "aud": self.client_ids[0],
            "sub": sub,
            "iat": now_s,
            "exp": now_s + LIFETIME_S,
        }
        if nonce is not None:
            claims["nonce"] = nonce
        claims.update(override)
        return {name: value for name, value in claims.items() if value is not None}

    def token(self, now_s: int, *, sub: str, nonce: str | None, **override: Any) -> str:
        return self.sign(self.claims(now_s, sub=sub, nonce=nonce, **override))

    def sign(
        self,
        claims: Any,
        *,
        header: Any = None,
        key: rsa.RSAPrivateKey | None = None,
    ) -> str:
        """``claims`` (or raw JSON bytes) signed with RS256; ``header`` replaces the usual."""
        if header is None:
            header = {"alg": "RS256", "kid": self.kid, "typ": "JWT"}
        signing_input = f"{segment(header)}.{segment(claims)}"
        signer = key or self.keys[self.kid]
        signature = signer.sign(signing_input.encode("ascii"), padding.PKCS1v15(), hashes.SHA256())
        return f"{signing_input}.{b64url(signature)}"


@dataclass
class JwksSender:
    """The module's HTTP client for key sets: answers from the providers it knows."""

    providers: dict[str, FakeProvider]
    #: The next ``fail`` fetches answer ``status`` (0: the connection fails).
    fail: int = 0
    status: int = 503
    #: Answer this body instead of the key set (bad JSON and the like).
    body: bytes | None = None
    #: Answers wait for this one.
    pending: defer.Deferred[None] | None = None
    fetches: list[str] = field(default_factory=list)

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        assert method == "GET" and body is None
        self.fetches.append(url)
        if self.pending is not None:
            await self.pending
        if self.fail:
            self.fail -= 1
            if self.status == 0:
                raise ConnectionRefusedError("the stand-in was told to fail")
            return HttpResponse(self.status, b"{}")
        if self.body is not None:
            return HttpResponse(200, self.body)
        provider = next(p for p in self.providers.values() if p.jwks_uri == url)
        return HttpResponse(200, json.dumps(provider.jwks()).encode())
