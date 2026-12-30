# SPDX-License-Identifier: AGPL-3.0-only
"""Google and Apple logins: identity tokens, the providers' keys and the nonce of C7.

The app gets an identity token (an OpenID Connect ID token, a JWT) from the system's
sign-in component or, where there is none, from the web flow (contracts/formats/links.md,
"第三方登录的回调"), and sends it to ``POST /_usir/client/v1/auth/oidc/<provider>``
with the server nonce it was made for (service.py). The token is accepted when

- it is a JWS in compact form, signed with RS256 by a key that the provider publishes at
  its JWKS address; ``kid`` picks the key. Only RS256 is accepted, and nothing in the
  token can say where keys are: ``jku``, ``x5u`` and ``jwk`` are not looked at;
- ``iss`` is the provider's, ``aud`` one of the configured client IDs (the system
  component and the web flow have different ones; both are configured), ``exp`` has
  not passed and ``iat`` and ``nbf`` are not in the future, ``LEEWAY_S`` either way;
- ``nonce`` is ``base64url(SHA-256("usir:oidc-nonce:v1" || server nonce || server name))``
  (contracts/formats/oidc-nonce.md) for a server nonce that this server issued for this
  provider less than ``SERVER_NONCE_TTL_MS`` ago and that is unused; it is then used up.
  A token made for another server, or one already used here, is refused.

The account is found by the keyed hash of ``sub`` (identities.py, kinds ``google`` and
``apple``): ``sub`` never changes and is never reused, and the email of an account can.
Nothing else of the token is kept or logged: not the token, the email or a name.

Keys are fetched from ``jwks_uri`` when first needed, again when the set is older than
``KEYS_MAX_AGE_MS``, and when a token names a key that is not in the set; fetches are at
least ``REFETCH_SPACING_MS`` apart, so tokens with made-up ``kid`` values cannot make the
server fetch. A fetch takes at most ``FETCH_TIMEOUT_MS``; logins that need its keys wait
for it. When it fails, the last set serves until it is ``KEYS_MAX_STALE_MS`` old; after
that, or before a first set could be fetched, logins with that provider get a 502
(``KeysUnavailableError``).

Every ``KEYS_CHECK_MS`` the server fetches them also when nobody logs in, so that its
operator is told that it cannot (common/deliveries.py) before those are who want to.
"""

from __future__ import annotations

import hashlib
import json
import logging
import re
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass
from typing import Any
from urllib.parse import urlsplit

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import padding, rsa

from usir_synapse.common.deliveries import CONNECT, MESSAGE, Outbox, SigningKeys
from usir_synapse.common.service import HttpResponse, HttpSender
from usir_synapse.common.shared import SharedCalls
from usir_synapse.common.signing import b64url, b64url_decode

logger = logging.getLogger(__name__)

PROVIDERS = ("google", "apple")
NONCE_LABEL = b"usir:oidc-nonce:v1"
#: A second verification (reauth.py) hashes its reauth_id with another label.
REAUTH_LABEL = b"usir:oidc-reauth:v1"
SERVER_NONCE_BYTES = 32
#: How long a server nonce can be used: the sign-in on the provider's page may take a
#: few minutes (password, second factor).
SERVER_NONCE_TTL_MS = 10 * 60 * 1000
#: Allowed clock difference to the provider, for ``exp``, ``iat`` and ``nbf``.
LEEWAY_S = 60
ALGORITHM = "RS256"
MAX_TOKEN_CHARS = 16 * 1024
#: OpenID Connect: ``sub`` is at most 255 ASCII characters.
MAX_SUBJECT = 255
MAX_CLIENT_IDS = 20
MAX_JWKS_BYTES = 64 * 1024
MIN_RSA_BITS = 2048
KEYS_MAX_AGE_MS = 60 * 60 * 1000
KEYS_MAX_STALE_MS = 24 * 60 * 60 * 1000
REFETCH_SPACING_MS = 60 * 1000
KEYS_CHECK_MS = 60 * 60 * 1000
#: Someone is waiting to log in.
FETCH_TIMEOUT_MS = 10 * 1000


@dataclass(frozen=True)
class _Defaults:
    issuers: tuple[str, ...]
    jwks_uri: str


#: Google: https://developers.google.com/identity/gsi/web/guides/verify-google-id-token
#: ("iss" is accounts.google.com or https://accounts.google.com). Apple:
#: https://developer.apple.com/documentation/signinwithapple/verifying-a-user and the
#: REST API's "Fetch Apple's public key to verify token signatures".
DEFAULTS = {
    "google": _Defaults(
        ("https://accounts.google.com", "accounts.google.com"),
        "https://www.googleapis.com/oauth2/v3/certs",
    ),
    "apple": _Defaults(("https://appleid.apple.com",), "https://appleid.apple.com/auth/keys"),
}

_PRINTABLE_RE = re.compile(r"[\x21-\x7e]+")
_SEGMENT_RE = re.compile(r"[A-Za-z0-9_-]+")
_PROVIDER_OPTIONS = frozenset({"client_ids", "issuer", "jwks_uri"})
_MAX_OPTION = 2048


def nonce_purpose(provider: str) -> str:
    """The purpose of the provider's server nonces in the nonce store (nonces.py)."""
    return f"oidc-{provider}"


def oidc_nonce(server_nonce: bytes, server_name: str) -> str:
    """The nonce the app gives the provider for this server nonce and server (C7)."""
    digest = hashlib.sha256(NONCE_LABEL + server_nonce + server_name.encode("utf-8")).digest()
    return b64url(digest)


def reauth_nonce(reauth_id: bytes, server_name: str) -> str:
    """The nonce of a second verification with this reauth_id (C7, oidc-nonce.md): never
    the same as a login nonce, so a token of one does not pass for the other."""
    digest = hashlib.sha256(REAUTH_LABEL + reauth_id + server_name.encode("utf-8")).digest()
    return b64url(digest)


# ---------------------------------------------------------------------------
# Configuration


@dataclass(frozen=True)
class ProviderConfig:
    name: str
    #: The accepted audiences: the app's client IDs for the system component and for
    #: the web flow (Apple: the bundle ID and the Services ID).
    client_ids: tuple[str, ...]
    issuers: tuple[str, ...]
    jwks_uri: str


def parse_provider(name: str, raw: Any) -> ProviderConfig:
    """``auth.google`` or ``auth.apple``: ``client_ids``, optionally ``issuer``, ``jwks_uri``."""
    where = f"auth.{name}"
    if not isinstance(raw, Mapping):
        raise ValueError(f"{where} must be a mapping")
    unknown = sorted(set(raw) - _PROVIDER_OPTIONS)
    if unknown:
        raise ValueError(f"{where}: unknown options {unknown}")
    ids = raw.get("client_ids")
    if (
        not isinstance(ids, list)
        or not 1 <= len(ids) <= MAX_CLIENT_IDS
        or not all(isinstance(i, str) and _printable(i, MAX_SUBJECT) for i in ids)
    ):
        raise ValueError(
            f"{where}.client_ids must list 1 to {MAX_CLIENT_IDS} client IDs (the app's"
            " identifiers for the system component and the web flow)"
        )
    if len(set(ids)) != len(ids):
        raise ValueError(f"{where}.client_ids lists a client ID twice")
    defaults = DEFAULTS[name]
    issuer = raw.get("issuer")
    if issuer is not None and not (isinstance(issuer, str) and _printable(issuer, _MAX_OPTION)):
        raise ValueError(f"{where}.issuer must be the issuer's identifier, a URL")
    jwks_uri = raw.get("jwks_uri", defaults.jwks_uri)
    if not (
        isinstance(jwks_uri, str)
        and _printable(jwks_uri, _MAX_OPTION)
        and jwks_uri.startswith(("https://", "http://"))
    ):
        raise ValueError(f"{where}.jwks_uri must be an https:// URL")
    return ProviderConfig(
        name=name,
        client_ids=tuple(ids),
        issuers=defaults.issuers if issuer is None else (issuer,),
        jwks_uri=jwks_uri,
    )


def _printable(text: str, max_length: int) -> bool:
    return len(text) <= max_length and _PRINTABLE_RE.fullmatch(text) is not None


# ---------------------------------------------------------------------------
# Tokens


class TokenError(Exception):
    """The identity token is refused. ``reason`` is for tests and the logs; the client
    gets ``USIR_AUTH_OIDC_TOKEN_INVALID`` for every reason."""

    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


class KeysUnavailableError(Exception):
    """No usable key set of the provider; the login answers 502."""


@dataclass(frozen=True)
class Jws:
    header: dict[str, Any]
    claims: dict[str, Any]
    signing_input: bytes
    signature: bytes

    @property
    def kid(self) -> str:
        return str(self.header["kid"])


@dataclass(frozen=True)
class IdToken:
    """What a login takes from a checked token."""

    subject: str
    #: None when the token has no ``nonce``; the caller refuses that as a mismatch.
    nonce: str | None
    audience: str


def parse_jws(token: str) -> Jws:
    """Split and decode a compact JWS; checks the header, not the signature."""
    parts = token.split(".")
    if (
        len(token) > MAX_TOKEN_CHARS
        or len(parts) != 3
        or not all(_SEGMENT_RE.fullmatch(part) for part in parts)
    ):
        raise TokenError("malformed")
    try:
        header = _json_object(b64url_decode(parts[0]))
        claims = _json_object(b64url_decode(parts[1]))
        signature = b64url_decode(parts[2])
    except ValueError:
        raise TokenError("malformed") from None
    if header.get("alg") != ALGORITHM:
        raise TokenError("algorithm")
    if "crit" in header:
        raise TokenError("critical_header")
    typ = header.get("typ")
    if typ is not None and (not isinstance(typ, str) or typ.upper() != "JWT"):
        raise TokenError("type")
    kid = header.get("kid")
    if not isinstance(kid, str) or not _printable(kid, MAX_SUBJECT):
        raise TokenError("key_id")
    return Jws(header, claims, f"{parts[0]}.{parts[1]}".encode("ascii"), signature)


def check_signature(jws: Jws, key: rsa.RSAPublicKey) -> None:
    try:
        key.verify(jws.signature, jws.signing_input, padding.PKCS1v15(), hashes.SHA256())
    except InvalidSignature:
        raise TokenError("signature") from None


def check_claims(claims: Mapping[str, Any], provider: ProviderConfig, now_s: float) -> IdToken:
    iss = claims.get("iss")
    if not isinstance(iss, str) or iss not in provider.issuers:
        raise TokenError("issuer")
    aud = claims.get("aud")
    audiences = [aud] if isinstance(aud, str) else aud
    if (
        not isinstance(audiences, list)
        or not audiences
        or not all(isinstance(a, str) and a in provider.client_ids for a in audiences)
    ):
        raise TokenError("audience")
    exp = _time_claim(claims, "exp")
    if exp is None or exp + LEEWAY_S <= now_s:
        raise TokenError("expired")
    iat = _time_claim(claims, "iat")
    if iat is None or iat > now_s + LEEWAY_S:
        raise TokenError("issued_at")
    if "nbf" in claims:
        nbf = _time_claim(claims, "nbf")
        if nbf is None or nbf > now_s + LEEWAY_S:
            raise TokenError("not_before")
    sub = claims.get("sub")
    if not isinstance(sub, str) or not _printable(sub, MAX_SUBJECT):
        raise TokenError("subject")
    nonce = claims.get("nonce")
    if nonce is not None and not isinstance(nonce, str):
        raise TokenError("nonce")
    return IdToken(subject=sub, nonce=nonce, audience=audiences[0])


def _time_claim(claims: Mapping[str, Any], name: str) -> int | None:
    value = claims.get(name)
    if not isinstance(value, int) or isinstance(value, bool):
        return None
    return value


def _json_object(data: bytes) -> dict[str, Any]:
    """A JSON object with no repeated names and no NaN or infinities, else ValueError."""

    def unique(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
        result: dict[str, Any] = {}
        for name, value in pairs:
            if name in result:
                raise ValueError("repeated name")
            result[name] = value
        return result

    def no_constant(name: str) -> Any:
        raise ValueError(f"{name} is not JSON")

    value = json.loads(data.decode("utf-8"), object_pairs_hook=unique, parse_constant=no_constant)
    if not isinstance(value, dict):
        raise ValueError("not an object")
    return value


# ---------------------------------------------------------------------------
# Keys


def parse_jwks(body: bytes) -> dict[str, rsa.RSAPublicKey]:
    """The RS256 signing keys of a JWK set by ``kid``; other keys are left out."""
    if len(body) > MAX_JWKS_BYTES:
        raise ValueError("the key set is too large")
    entries = _json_object(body).get("keys")
    if not isinstance(entries, list):
        raise ValueError("the key set has no keys")
    keys: dict[str, rsa.RSAPublicKey] = {}
    for jwk in entries:
        if not isinstance(jwk, dict) or jwk.get("kty") != "RSA":
            continue
        if jwk.get("alg", ALGORITHM) != ALGORITHM or jwk.get("use", "sig") != "sig":
            continue
        kid = jwk.get("kid")
        if not isinstance(kid, str) or not _printable(kid, MAX_SUBJECT) or kid in keys:
            continue
        try:
            n = int.from_bytes(b64url_decode(jwk["n"]), "big")
            e = int.from_bytes(b64url_decode(jwk["e"]), "big")
            if n.bit_length() < MIN_RSA_BITS or e < 3 or e % 2 == 0:
                continue
            keys[kid] = rsa.RSAPublicNumbers(e, n).public_key()
        except (KeyError, TypeError, ValueError):
            continue
    if not keys:
        raise ValueError("the key set has no usable RS256 key")
    return keys


Fetch = Callable[[str], Awaitable[HttpResponse]]


class ProviderKeys:
    """The key set of one provider, fetched when needed (see the module docstring)."""

    def __init__(self, name: str, uri: str, fetch: Fetch, clock_ms: Callable[[], int]) -> None:
        self._name = name
        self._uri = uri
        self._fetch = fetch
        self._clock_ms = clock_ms
        self._keys: dict[str, rsa.RSAPublicKey] | None = None
        self._fetched_ms = 0
        self._attempt_ms: int | None = None
        self._tries = Outbox(clock_ms)
        self._fetches: SharedCalls[str, None] = SharedCalls()

    async def key(self, kid: str) -> rsa.RSAPublicKey | None:
        """The key named ``kid``; None if the provider has no such key.

        One fetch at a time. Logins that come during it and cannot do with the set at
        hand wait for the new one: the first login after a start, or after the provider
        changed its keys, need not be alone."""
        if self._due(kid) and not (self._fetches.running(self._uri) and self._serves(kid)):
            await self._fetches.run(self._uri, self._refresh)
        if self._keys is None or self._stale():
            raise KeysUnavailableError(self._name)
        return self._keys.get(kid)

    async def renew(self) -> None:
        """Fetch the set, unless that was only just done."""
        now = self._clock_ms()
        fetched_ms = self._fetched_ms if self._keys is not None else None
        if fetched_ms is not None and now - fetched_ms < KEYS_CHECK_MS // 2:
            return
        if self._attempt_ms is not None and now - self._attempt_ms < REFETCH_SPACING_MS:
            return
        await self._fetches.run(self._uri, self._refresh)

    @property
    def state(self) -> SigningKeys:
        """How fetching them goes."""
        host, failure = urlsplit(self._uri).hostname or "", self._tries.now.failure
        if self._keys is None or self._stale():
            return SigningKeys(host, failure=failure)
        until_ts = self._fetched_ms + KEYS_MAX_STALE_MS
        return SigningKeys(host, self._fetched_ms, until_ts, failure)

    def _due(self, kid: str) -> bool:
        """Whether to fetch the set for a token that names ``kid``."""
        now = self._clock_ms()
        if self._attempt_ms is not None and now - self._attempt_ms < REFETCH_SPACING_MS:
            return False
        return (
            self._keys is None or kid not in self._keys or now - self._fetched_ms >= KEYS_MAX_AGE_MS
        )

    def _serves(self, kid: str) -> bool:
        return self._keys is not None and kid in self._keys and not self._stale()

    def _stale(self) -> bool:
        return self._clock_ms() - self._fetched_ms >= KEYS_MAX_STALE_MS

    async def _refresh(self) -> None:
        now, status = self._clock_ms(), None
        try:
            response = await self._fetch(self._uri)
            status = f"HTTP {response.code}"
            if response.code != 200:
                raise ValueError(status)
            keys = parse_jwks(response.body)
        except Exception as e:  # the network, the provider, its JSON: keep the last set
            logger.warning("could not fetch the %s signing keys: %s", self._name, e)
            if status is None:
                self._tries.failed(CONNECT, type(e).__name__)
            else:
                self._tries.failed(MESSAGE, status)
            return
        finally:
            # Not before the end: until then a fetch is due, and logins wait for this one.
            self._attempt_ms = self._clock_ms()
        self._tries.taken()
        self._keys, self._fetched_ms = keys, now
        logger.info("fetched %d %s signing keys", len(keys), self._name)


class OidcVerifier:
    """Checks identity tokens of the configured providers."""

    def __init__(
        self,
        providers: Mapping[str, ProviderConfig],
        sender: HttpSender | None,
        clock_ms: Callable[[], int],
    ) -> None:
        self.providers = dict(providers)
        #: Fetches the key sets; tests replace it.
        self.sender = sender
        self._clock_ms = clock_ms
        self._keys = {
            name: ProviderKeys(name, provider.jwks_uri, self._fetch, clock_ms)
            for name, provider in self.providers.items()
        }

    async def _fetch(self, uri: str) -> HttpResponse:
        if self.sender is None:
            raise RuntimeError("no HTTP client")
        return await self.sender.send("GET", uri, {"Accept": "application/json"}, None)

    def keys(self) -> dict[str, SigningKeys]:
        """How fetching them goes, by provider."""
        return {name: keys.state for name, keys in self._keys.items()}

    async def renew_keys(self) -> None:
        for keys in self._keys.values():
            await keys.renew()

    async def check(self, name: str, token: str) -> IdToken:
        """A checked token of provider ``name``; ``TokenError`` or ``KeysUnavailableError``."""
        jws = parse_jws(token)
        key = await self._keys[name].key(jws.kid)
        if key is None:
            raise TokenError("unknown_key")
        check_signature(jws, key)
        return check_claims(jws.claims, self.providers[name], self._clock_ms() / 1000)
