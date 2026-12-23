# SPDX-License-Identifier: AGPL-3.0-only
"""The back end's session, invite codes, tunables and the removal of login passphrases
(contracts/http/admin-auth.yaml).

Logging in. There are no passwords: the deployer runs on the server ::

    python -m usir_synapse.auth.admin_cli -c homeserver.yaml link --name ak

which prints ``<public_baseurl>admin/#link=<token>``. The token is made offline with
the admin link key (``auth.admin_link_key_path``) and names who acts; it is valid for
15 minutes and works once. It sits after ``#`` so that no server or proxy log sees it.
The admin UI posts it to ``POST /_usir/admin/v1/session`` and gets the session cookie
``usir_admin_session``: random, ``HttpOnly``, ``Secure``, ``SameSite=Strict``, only for
``/_usir/admin/``, valid for 8 hours, stored as SHA-256. The router keeps other sites
from using the cookie (common.router, ``Access.ADMIN``), and from logging a browser
into a session of their choosing (``Access.ADMIN_LOGIN``).

Without an admin link key no session can start: every admin call answers 401.

Every change goes into the governance log with the session's actor (``hooks.admin_action``):
``invite.create`` and ``invite.revoke`` with the first group of the code, never the whole
code, ``config.set`` with the key of each tunable and its new value, and
``account.remove_login_guard`` with the account ID and the operator's note.
"""

from __future__ import annotations

import hashlib
import hmac
import json
import logging
import re
import secrets
import struct
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.auth import payload
from usir_synapse.auth.identities import SecretKey
from usir_synapse.auth.invites import InviteCodes, display, normalize
from usir_synapse.auth.nonces import Nonces
from usir_synapse.common.error_codes import USIR_ADMIN_SESSION_INVALID
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import (
    ADMIN_SESSION_COOKIE,
    Access,
    AdminSession,
    Call,
    Group,
    Router,
)
from usir_synapse.common.signing import b64url, b64url_decode
from usir_synapse.common.tunables import LOWER_WAIT_DAYS, TunableError, Tunables

logger = logging.getLogger(__name__)

OWNER = "wp1"
LINK_LABEL = b"usir:admin-link:v1"
LINK_PURPOSE = "admin-link"
LINK_TTL_MS = 15 * 60 * 1000
MAX_LINK_TTL_MS = 24 * 60 * 60 * 1000
SESSION_TTL_MS = 8 * 60 * 60 * 1000
COOKIE_PATH = "/_usir/admin/"
ACTOR_RE = re.compile(r"[a-z0-9][a-z0-9_.-]{0,31}")
#: Refused link exchanges per client address; behind the standard ingress, which passes
#: no address under /_usir/admin/, one limit for all of them. Good links are never counted.
LINK_LIMIT = Limit(per_second=0.2, burst=10)
INVITE_PAGE = 100
MAX_INVITE_USES = 1_000_000
MAX_NOTE = 1000
_LINK_HEAD = struct.Struct(">BQ16s")
_MAC_BYTES = 32
#: The JSON Schema type of each kind of tunable, for the UI's input fields.
_TYPE_NAMES = {bool: "boolean", int: "integer", float: "number", str: "string"}


class AdminLinkKey(SecretKey):
    """The secret behind the login links. Separate from the identity key, so that it can
    be replaced at any time: that only voids links not used yet."""

    def mac(self, server_name: str, data: bytes) -> bytes:
        message = b"\x00".join([LINK_LABEL, server_name.encode("utf-8"), data])
        return hmac.new(self._key, message, hashlib.sha256).digest()


@dataclass(frozen=True)
class LoginLink:
    actor: str
    nonce: bytes
    expires_ts: int


def make_link_token(
    key: AdminLinkKey,
    server_name: str,
    actor: str,
    now_ms: int,
    ttl_ms: int = LINK_TTL_MS,
    nonce: bytes | None = None,
) -> str:
    if ACTOR_RE.fullmatch(actor) is None:
        raise ValueError("a name is 1 to 32 of a-z, 0-9, '_', '.' and '-'")
    if not 0 < ttl_ms <= MAX_LINK_TTL_MS:
        raise ValueError("a link is valid for at most 24 hours")
    nonce = secrets.token_bytes(16) if nonce is None else nonce
    data = _LINK_HEAD.pack(1, now_ms + ttl_ms, nonce) + actor.encode("ascii")
    return b64url(data + key.mac(server_name, data))


def read_link_token(key: AdminLinkKey, server_name: str, token: str, now_ms: int) -> LoginLink:
    """The link in ``token``, or ``ValueError`` (forged, for another server, or expired)."""
    try:
        raw = b64url_decode(token)
    except ValueError:
        raise ValueError("not a link token") from None
    if len(raw) < _LINK_HEAD.size + 1 + _MAC_BYTES:
        raise ValueError("not a link token")
    data, mac = raw[:-_MAC_BYTES], raw[-_MAC_BYTES:]
    if not hmac.compare_digest(mac, key.mac(server_name, data)):
        raise ValueError("not a link token of this server")
    version, expires_ts, nonce = _LINK_HEAD.unpack_from(data)
    actor = data[_LINK_HEAD.size :].decode("ascii", "replace")
    if version != 1 or ACTOR_RE.fullmatch(actor) is None:
        raise ValueError("not a link token")
    if expires_ts <= now_ms:
        raise ValueError("the link expired")
    return LoginLink(actor, nonce, expires_ts)


def _session_hash(token: str) -> str:
    return hashlib.sha256(b"usir:admin-session:v1\x00" + token.encode("ascii")).hexdigest()


class AdminSessionStore:
    """``AdminSessions`` for the router: sessions in ``usir_auth_admin_sessions``."""

    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def create(self, actor: str) -> tuple[str, AdminSession]:
        token = b64url(secrets.token_bytes(32))
        digest = _session_hash(token)
        now = self._clock_ms()
        expires_ts = now + SESSION_TTL_MS
        await self._db.run_db_interaction(
            "usir_auth_admin_session_create", _create_txn, digest, actor, now, expires_ts
        )
        return token, AdminSession(digest[:16], actor, expires_ts)

    async def verify(self, token: str) -> AdminSession | None:
        try:
            digest = _session_hash(token)
        except UnicodeEncodeError:
            return None
        row = await self._db.run_db_interaction(
            "usir_auth_admin_session_get", _get_txn, digest, self._clock_ms()
        )
        if row is None:
            return None
        actor, expires_ts = row
        return AdminSession(digest[:16], str(actor), int(expires_ts))

    async def delete(self, token: str) -> None:
        await self._db.run_db_interaction(
            "usir_auth_admin_session_delete", _delete_txn, _session_hash(token)
        )

    async def sweep(self) -> int:
        return int(
            await self._db.run_db_interaction(
                "usir_auth_admin_session_sweep", _sweep_txn, self._clock_ms()
            )
        )


class AdminApi:
    """The routes of admin-auth.yaml."""

    def __init__(
        self,
        *,
        router: Router,
        sessions: AdminSessionStore,
        nonces: Nonces,
        invites: InviteCodes,
        tunables: Tunables,
        link_key: AdminLinkKey | None,
        server_name: str,
        clock_ms: Callable[[], int],
        limit: Callable[[str, str, Limit], Any],
        record: Callable[[str, str, str, str | None], Awaitable[None]],
        drop_login_guard: Callable[[str], Awaitable[bool]],
    ) -> None:
        self._router = router
        self._sessions = sessions
        self._nonces = nonces
        self._invites = invites
        self._tunables = tunables
        self._link_key = link_key
        self._server_name = server_name
        self._clock_ms = clock_ms
        self._limit = limit
        self._record = record
        self._drop_login_guard = drop_login_guard

    def setup(self) -> None:
        self._router.install_admin_sessions(self._sessions, owner=OWNER)
        admin, login = Access.ADMIN, Access.ADMIN_LOGIN
        for method, path, handler, access in (
            ("POST", "/session", self.create_session, login),
            ("GET", "/session", self.get_session, admin),
            ("DELETE", "/session", self.delete_session, admin),
            ("GET", "/invite_codes", self.list_invites, admin),
            ("POST", "/invite_codes", self.create_invite, admin),
            ("DELETE", "/invite_codes/{code}", self.revoke_invite, admin),
            ("GET", "/config", self.get_config, admin),
            ("PATCH", "/config", self.update_config, admin),
            ("DELETE", "/accounts/{user_id}/login_guard", self.remove_login_guard, admin),
        ):
            self._router.add(Group.ADMIN, method, path, handler, access=access, owner=OWNER)

    # -- the session ---------------------------------------------------------------------

    async def create_session(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        token = payload.string(body, "link_token", required=True, max_length=512)
        link, reason = await self._use_link(token)  # type: ignore[arg-type]
        if link is None:
            # Only refusals count: guessing a link is hopeless, this keeps the log quiet.
            await self._limit("auth.admin_link", call.client_address, LINK_LIMIT)
            raise UsirError(USIR_ADMIN_SESSION_INVALID, reason)
        cookie, session = await self._sessions.create(link.actor)
        call.request.addCookie(
            ADMIN_SESSION_COOKIE,
            cookie,
            path=COOKIE_PATH,
            max_age=str(SESSION_TTL_MS // 1000),
            secure=True,
            httpOnly=True,
            sameSite="strict",
        )
        logger.info("admin session started for %s", link.actor)
        return 200, {"v": 1, "expires_ts": session.expires_ts}

    async def _use_link(self, token: str) -> tuple[LoginLink | None, str]:
        """The link, used up now; or None and why not."""
        if self._link_key is None:
            return None, "no admin link key configured"
        try:
            link = read_link_token(self._link_key, self._server_name, token, self._clock_ms())
        except ValueError as e:
            return None, str(e)
        if not await self._nonces.use_once(LINK_PURPOSE, link.nonce, link.expires_ts):
            return None, "the link was used already"
        return link, ""

    async def get_session(self, call: Call) -> tuple[int, dict[str, Any]]:
        """Who is logged in: the UI cannot read the ``HttpOnly`` cookie."""
        session = call.admin
        if session is None:  # the router checked it; Access.ADMIN
            raise UsirError(USIR_ADMIN_SESSION_INVALID)
        return 200, {"v": 1, "actor": session.actor, "expires_ts": session.expires_ts}

    async def delete_session(self, call: Call) -> tuple[int, dict[str, Any]]:
        cookie = call.request.getCookie(ADMIN_SESSION_COOKIE.encode("ascii"))
        if cookie:
            await self._sessions.delete(cookie.decode("ascii", "replace"))
        call.request.addCookie(
            ADMIN_SESSION_COOKIE,
            "",
            path=COOKIE_PATH,
            max_age="0",
            secure=True,
            httpOnly=True,
            sameSite="strict",
        )
        return 200, {"v": 1}

    # -- invite codes --------------------------------------------------------------------

    async def list_invites(self, call: Call) -> tuple[int, dict[str, Any]]:
        after = call.query("cursor")
        if after is not None and (len(after) > 64 or not after.isalnum()):
            raise payload.invalid("cursor")
        page = await self._invites.list(after=after, limit=INVITE_PAGE)
        answer: dict[str, Any] = {"v": 1, "items": [invite.body() for invite in page]}
        if len(page) == INVITE_PAGE:
            answer["next_cursor"] = page[-1].code
        return 200, answer

    async def create_invite(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        max_uses = _optional_int(body, "max_uses", 1, MAX_INVITE_USES)
        expires_ts = _optional_int(body, "expires_ts", self._clock_ms() + 1, 2**53)
        invite = await self._invites.create(max_uses=max_uses, expires_ts=expires_ts)
        logger.info("admin %s issued an invite code", _actor(call))
        await self._record(_actor(call), "invite.create", _first_group(invite.code), None)
        return 200, invite.body()

    async def revoke_invite(self, call: Call) -> tuple[int, dict[str, Any]]:
        code = call.params["code"]
        if not await self._invites.revoke(code):
            raise SynapseError(404, "no such invite code", Codes.NOT_FOUND)
        logger.info("admin %s revoked an invite code", _actor(call))
        await self._record(_actor(call), "invite.revoke", _first_group(code), None)
        return 200, {"v": 1}

    # -- tunables --------------------------------------------------------------------

    async def get_config(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, self._config()

    async def update_config(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        values = body.get("values")
        if not isinstance(values, dict):
            raise payload.missing("values") if values is None else payload.invalid("values")
        try:
            changed = await self._tunables.update(values)
        except TunableError as e:
            raise SynapseError(400, str(e), Codes.INVALID_PARAM) from None
        logger.info("admin %s changed %s", _actor(call), ", ".join(sorted(changed)) or "nothing")
        for key, value in sorted(changed.items()):
            await self._record(_actor(call), "config.set", key, json.dumps(value))
        return 200, self._config()

    def _config(self) -> dict[str, Any]:
        return config_body(self._tunables)

    # -- login passphrases -------------------------------------------------------------

    async def remove_login_guard(self, call: Call) -> tuple[int, dict[str, Any]]:
        """For an owner who forgot the passphrase and has no logged-in device left."""
        body = call.json(allow_empty=True)
        if body:
            payload.version(body)
        note = body.get("note")
        if note is not None and (
            not isinstance(note, str) or len(note) > MAX_NOTE or not payload.is_text(note)
        ):
            raise payload.invalid("note")
        user_id = call.params["user_id"]
        if not await self._drop_login_guard(user_id):
            raise SynapseError(404, "no such account with a login passphrase", Codes.NOT_FOUND)
        logger.info("admin %s removed a login passphrase", _actor(call))
        await self._record(_actor(call), "account.remove_login_guard", user_id, note or None)
        return 200, {"v": 1}


def config_body(tunables: Tunables) -> dict[str, Any]:
    """The ``Config`` of admin-auth.yaml: every tunable with its value and limits, but for
    those that only tests change."""
    values: dict[str, Any] = {}
    current = tunables.snapshot()
    for tunable in tunables.definitions():
        if tunable.tests_only:
            continue
        entry: dict[str, Any] = {
            "value": current[tunable.key],
            "default": tunable.default,
            "type": _TYPE_NAMES[tunable.kind],
            "description": tunable.doc,
        }
        if tunable.minimum is not None:
            entry["min"] = tunable.minimum
        if tunable.maximum is not None:
            entry["max"] = tunable.maximum
        if tunable.choices is not None:
            entry["choices"] = list(tunable.choices)
        if tunable.lowering_deletes:
            entry["lower_after_days"] = LOWER_WAIT_DAYS
        coming = tunables.coming(tunable.key)
        if coming is not None:
            entry["next_value"], entry["next_from_ts"] = coming
        values[tunable.key] = entry
    return {"v": 1, "values": values}


def _actor(call: Call) -> str:
    return call.admin.actor if call.admin is not None else "?"


def _first_group(code: str) -> str:
    """Names an invite code in the governance log without giving it away."""
    return display(normalize(code) or "").split("-")[0]


def _optional_int(body: dict[str, Any], name: str, minimum: int, maximum: int) -> int | None:
    value = body.get(name)
    if value is None:
        return None
    if not isinstance(value, int) or isinstance(value, bool) or not minimum <= value <= maximum:
        raise payload.invalid(name)
    return value


def _create_txn(txn: Any, digest: str, actor: str, now: int, expires_ts: int) -> None:
    txn.execute(
        "INSERT INTO usir_auth_admin_sessions (session_hash, actor, created_ts, expires_ts)"
        " VALUES (?, ?, ?, ?)",
        (digest, actor, now, expires_ts),
    )


def _get_txn(txn: Any, digest: str, now: int) -> tuple[Any, ...] | None:
    txn.execute(
        "SELECT actor, expires_ts FROM usir_auth_admin_sessions"
        " WHERE session_hash = ? AND expires_ts > ?",
        (digest, now),
    )
    return txn.fetchone()  # type: ignore[no-any-return]


def _delete_txn(txn: Any, digest: str) -> None:
    txn.execute("DELETE FROM usir_auth_admin_sessions WHERE session_hash = ?", (digest,))


def _sweep_txn(txn: Any, now: int) -> int:
    txn.execute("DELETE FROM usir_auth_admin_sessions WHERE expires_ts <= ?", (now,))
    return int(txn.rowcount)
