# SPDX-License-Identifier: AGPL-3.0-only
"""Identity assertions for the directory's admin API.

The official server's governance backend calls the directory's ``/admin/v1``
(contracts/http/directory.yaml) from the browser, with a short-lived assertion that this
module signs: ``POST /_usir/admin/v1/directory_assertion`` (admin-governance.yaml),
behind the admin session. Only a server with the option ``directory_assertion_key_path``
(or ``directory_assertion_key``) has the route; elsewhere it is 404 ``M_UNRECOGNIZED``.

- The assertion names no account. Its ``session_id`` is derived from the backend
  session, the same for every assertion of one session and different between sessions.
  The first assertion of a session in this process goes into the governance log
  (``directory.session``, its target the ``session_id``) with the operator, so that the
  directory's log of operator actions can be traced to a person here.
- An assertion lives five minutes, never past the backend session; the backend asks for
  a new one before ``expires_ts``.
- ``issuer`` is this server's name, ``audience`` the host name of the directory's URL
  (the ``directory`` section), which the directory compares with its configuration.
- The answer also says where the backend's browser reaches the directory
  (``directory_url``): the option ``directory_console_url``, by default the URL of the
  ``directory`` section. The backend's pages may call its origin (console.py), and the
  directory's ``[admin] origins`` must name the backend's.

The key is an Ed25519 seed used for nothing else: 32 bytes in base64, standard or
URL-safe. Its key ID is derived from the public key, so the directory's configuration
needs only the pair that ``python -m usir_synapse.governance.assertions <key file>``
prints, the line for its ``[admin.keys]``. To change the key, add the new pair there,
switch this option, then remove the old pair.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import re
import sys
from collections import OrderedDict
from collections.abc import Callable, Mapping
from pathlib import Path
from typing import TYPE_CHECKING, Any
from urllib.parse import urlsplit

import nacl.signing

from usir_synapse.common.error_codes import USIR_ADMIN_SESSION_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.common.signing import b64url, canonical_json, signing_input
from usir_synapse.governance.admin import check_version

if TYPE_CHECKING:
    from usir_synapse.common.router import Router
    from usir_synapse.governance.actions import ActionLog

OWNER = "wp10"
ROUTE = "/directory_assertion"
CTX = "usir:directory-assertion:v1"
LIFETIME_MS = 5 * 60 * 1000
SEED_BYTES = 32
KEY_ID_LABEL = b"usir:directory-assertion-key:v1\x00"
KEY_ID_CHARS = 16
SESSION_LABEL = b"usir:directory-assertion-session:v1\x00"
SESSION_ID_BYTES = 16
#: Backend sessions whose first assertion is already in the governance log.
SEEN_MAX = 10_000
#: Host names and IPv4 addresses; an IPv6 literal has no source expression in a CSP.
CONSOLE_HOST = re.compile(r"^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$")
CONSOLE_PATH = re.compile(r"^(/[A-Za-z0-9._~-]+)*/?$")


def parse_console_url(value: Any) -> tuple[str, str]:
    """The directory's address as the backend's browser reaches it, without a trailing
    slash, and its origin: http or https, a host name or an IPv4 address, an optional
    port and path, nothing else."""
    message = (
        "governance.directory_console_url must be an http or https URL with a host name"
        " and no user, query or fragment"
    )
    if not isinstance(value, str) or "?" in value or "#" in value:
        raise ValueError(message)
    try:
        parts = urlsplit(value)
        port = parts.port
    except ValueError:
        raise ValueError(message) from None
    host = parts.hostname or ""
    if (
        parts.scheme not in ("http", "https")
        or not CONSOLE_HOST.match(host)
        or "@" in parts.netloc
        or not CONSOLE_PATH.match(parts.path)
    ):
        raise ValueError(message)
    origin = f"{parts.scheme}://{host}" + (f":{port}" if port is not None else "")
    return origin + parts.path.rstrip("/"), origin


class AssertionKey:
    """The Ed25519 key that signs the assertions, and the key ID derived from it."""

    def __init__(self, seed: bytes) -> None:
        if len(seed) != SEED_BYTES:
            raise ValueError("the key must be 32 bytes")
        self._key = nacl.signing.SigningKey(seed)
        public = bytes(self._key.verify_key)
        self.public_key = b64url(public)
        self.key_id = b64url(hashlib.sha256(KEY_ID_LABEL + public).digest())[:KEY_ID_CHARS]

    @classmethod
    def parse(cls, text: str) -> AssertionKey:
        """Base64, standard or URL-safe, padding optional; whitespace is ignored."""
        compact = "".join(text.split()).replace("-", "+").replace("_", "/")
        compact += "=" * (-len(compact) % 4)
        try:
            seed = base64.b64decode(compact, validate=True)
        except (binascii.Error, ValueError):
            raise ValueError("the key must be base64") from None
        return cls(seed)

    @classmethod
    def from_config(cls, section: Mapping[str, Any]) -> AssertionKey | None:
        """``directory_assertion_key`` (base64) or ``directory_assertion_key_path`` (a
        file holding it)."""
        inline = section.get("directory_assertion_key")
        path = section.get("directory_assertion_key_path")
        if inline is not None and path is not None:
            raise ValueError(
                "governance: give directory_assertion_key or directory_assertion_key_path, not both"
            )
        if path is not None:
            if not isinstance(path, str):
                raise ValueError("governance.directory_assertion_key_path must be a path")
            try:
                inline = Path(path).read_text(encoding="ascii")
            except (OSError, UnicodeDecodeError):
                raise ValueError("governance.directory_assertion_key_path cannot be read") from None
        if inline is None:
            return None
        if not isinstance(inline, str):
            raise ValueError("governance.directory_assertion_key must be base64")
        try:
            return cls.parse(inline)
        except ValueError as e:
            raise ValueError(f"governance.directory_assertion_key: {e}") from None

    def sign(self, obj: dict[str, Any]) -> dict[str, Any]:
        """``obj`` with ``sig``, as contracts/formats/signing.md says."""
        signature = self._key.sign(signing_input(obj)).signature
        return {**obj, "sig": b64url(signature)}

    def assertion(
        self, issuer: str, audience: str, session_id: str, issued_ts: int, expires_ts: int
    ) -> str:
        """The bearer token for the directory ``audience``."""
        signed = self.sign(
            {
                "v": 1,
                "ctx": CTX,
                "issuer": issuer,
                "audience": audience,
                "session_id": session_id,
                "key_id": self.key_id,
                "issued_ts": issued_ts,
                "expires_ts": expires_ts,
            }
        )
        return b64url(canonical_json(signed))

    def directory_line(self) -> str:
        """The line for the directory's ``[admin.keys]``: key ID = public key."""
        return f'"{self.key_id}" = "{self.public_key}"'


def session_id_of(admin_session_id: str) -> str:
    """The assertions' ``session_id`` of one backend session: 16 bytes, base64url."""
    digest = hashlib.sha256(SESSION_LABEL + admin_session_id.encode("utf-8")).digest()
    return b64url(digest[:SESSION_ID_BYTES])


class DirectoryAssertions:
    def __init__(
        self,
        key: AssertionKey,
        issuer: str,
        audience: str,
        log: ActionLog,
        clock_ms: Callable[[], int],
        *,
        console_url: str,
    ) -> None:
        self.key = key
        self._issuer = issuer
        self._audience = audience
        self._log = log
        self._clock_ms = clock_ms
        self.console_url, self.console_origin = parse_console_url(console_url)
        self._seen: OrderedDict[str, None] = OrderedDict()

    def register(self, router: Router) -> None:
        router.add(Group.ADMIN, "POST", ROUTE, self.create, access=Access.ADMIN, owner=OWNER)

    def assertion(self, session_id: str, now: int, session_expires_ts: int) -> tuple[str, int]:
        """The bearer token for the directory and when it expires."""
        expires_ts = min(now + LIFETIME_MS, session_expires_ts)
        token = self.key.assertion(self._issuer, self._audience, session_id, now, expires_ts)
        return token, expires_ts

    async def create(self, call: Call) -> tuple[int, dict[str, Any]]:
        session = call.admin
        if session is None:  # the router checked the session: Access.ADMIN
            raise UsirError(USIR_ADMIN_SESSION_INVALID)
        body = call.json(allow_empty=True)
        if body:
            check_version(body)
        session_id = session_id_of(session.session_id)
        token, expires_ts = self.assertion(session_id, self._clock_ms(), session.expires_ts)
        if session_id not in self._seen:
            await self._log.record(session.actor, "directory.session", session_id, None)
            self._seen[session_id] = None
            while len(self._seen) > SEEN_MAX:
                self._seen.popitem(last=False)
        return 200, {
            "v": 1,
            "assertion": token,
            "expires_ts": expires_ts,
            "directory_url": self.console_url,
        }


def main(argv: list[str] | None = None) -> int:
    """Prints the ``[admin.keys]`` line of the key in the given file."""
    args = sys.argv[1:] if argv is None else argv
    if len(args) != 1:
        print("usage: python -m usir_synapse.governance.assertions <key file>", file=sys.stderr)
        return 2
    try:
        key = AssertionKey.from_config({"directory_assertion_key_path": args[0]})
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    if key is None:  # never: the path is given
        return 1
    print(key.directory_line())
    return 0


if __name__ == "__main__":
    sys.exit(main())
