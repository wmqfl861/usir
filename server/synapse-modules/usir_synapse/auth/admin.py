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

Ending every session. When somebody else may have got in, ``DELETE /sessions`` (a button of
the UI, ``logout-operators`` on the command line) ends all of them, the caller's own
included: it may be the very one that somebody else has. Every link made until then is void
as well (``usir_auth_admin_links``), so from then on only a new one lets anybody in, and
only who can run commands on the server makes those. Nothing changes for the users.

Every change goes into the governance log with the session's actor (``hooks.admin_action``):
``invite.create`` and ``invite.revoke`` with the first group of the code, never the whole
code, ``config.set`` with the key of each tunable and its new value,
``account.remove_login_guard`` with the account ID and the operator's note, and
``session.end_all`` with how many sessions it ended besides the caller's own. Who only looks
around leaves a trace as well: ``session.start`` for each login, before the cookie is given,
and ``session.end`` for each logout, both with the session's ID, which tells two logins of
one name apart. A session that runs out by itself has no entry for that.

A change is logged first and then made, so none is missing in the log: when it cannot be
logged the operator gets an error, nothing has changed, and doing it again is safe. Ending
sessions is the other way round. Whoever is not to be in the back end has to go, also while
the database takes no row.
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
from typing import TYPE_CHECKING, Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.auth import payload
from usir_synapse.auth.identities import SecretKey
from usir_synapse.auth.invites import InviteCode, InviteCodes, display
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

if TYPE_CHECKING:
    from usir_synapse.auth.login_guard import Guards

logger = logging.getLogger(__name__)

OWNER = "wp1"
LINK_LABEL = b"usir:admin-link:v1"
KEY_LABEL = b"usir:admin-link-key:v1"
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
#: The most sessions that are listed, the newest first. Each takes a link of its own.
SESSION_PAGE = 100
MAX_INVITE_USES = 1_000_000
MAX_NOTE = 1000
#: In front of every link token: this, when the link was made, when it expires, its nonce.
#: Version 1 did not say when it was made.
LINK_VERSION = 2
_LINK_HEAD = struct.Struct(">BQQ16s")
_MAC_BYTES = 32
#: The JSON Schema type of each kind of tunable, for the UI's input fields.
_TYPE_NAMES = {bool: "boolean", int: "integer", float: "number", str: "string"}


class AdminLinkKey(SecretKey):
    """The secret behind the login links. Separate from the identity key, so that it can
    be replaced at any time: that voids the links made with it, and ends the sessions that
    they started."""

    def mac(self, server_name: str, data: bytes) -> bytes:
        message = b"\x00".join([LINK_LABEL, server_name.encode("utf-8"), data])
        return hmac.new(self._key, message, hashlib.sha256).digest()

    @property
    def fingerprint(self) -> str:
        """Identifies the key without revealing it: safe to store and to compare."""
        return hashlib.sha256(KEY_LABEL + b"\x00" + self._key).hexdigest()[:32]


@dataclass(frozen=True)
class LoginLink:
    actor: str
    nonce: bytes
    issued_ts: int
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
    data = _LINK_HEAD.pack(LINK_VERSION, now_ms, now_ms + ttl_ms, nonce) + actor.encode("ascii")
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
    version, issued_ts, expires_ts, nonce = _LINK_HEAD.unpack_from(data)
    actor = data[_LINK_HEAD.size :].decode("ascii", "replace")
    if version != LINK_VERSION or ACTOR_RE.fullmatch(actor) is None:
        raise ValueError("not a link token")
    if expires_ts <= now_ms:
        raise ValueError("the link expired")
    return LoginLink(actor, nonce, issued_ts, expires_ts)


def _session_hash(token: str) -> str:
    return hashlib.sha256(b"usir:admin-session:v1\x00" + token.encode("ascii")).hexdigest()


class AdminSessionStore:
    """``AdminSessions`` for the router: sessions in ``usir_auth_admin_sessions``.

    Each is good for as long as the server has the key that its link was made with: whoever
    got hold of a key that was replaced since is out, however they came in."""

    def __init__(
        self, db: DatabaseRunner, clock_ms: Callable[[], int], link_key: AdminLinkKey | None
    ) -> None:
        self._db = db
        self._clock_ms = clock_ms
        #: Without a key no session starts, and none that another key started goes on.
        self._key = "" if link_key is None else link_key.fingerprint

    async def create(self, link: LoginLink) -> tuple[str, AdminSession] | None:
        """A session for who opened ``link``, or None when ``end_all`` came after the link."""
        token = b64url(secrets.token_bytes(32))
        digest = _session_hash(token)
        now = self._clock_ms()
        expires_ts = now + SESSION_TTL_MS
        started = await self._db.run_db_interaction(
            "usir_auth_admin_session_create", _create_txn, digest, link, self._key, now, expires_ts
        )
        return (token, AdminSession(digest[:16], link.actor, expires_ts)) if started else None

    async def verify(self, token: str) -> AdminSession | None:
        try:
            digest = _session_hash(token)
        except UnicodeEncodeError:
            return None
        row = await self._db.run_db_interaction(
            "usir_auth_admin_session_get", _get_txn, digest, self._key, self._clock_ms()
        )
        if row is None:
            return None
        actor, expires_ts = row
        return AdminSession(digest[:16], str(actor), int(expires_ts))

    async def open(self) -> list[tuple[AdminSession, int]]:
        """The sessions that still work, the newest first, each with when it started."""
        rows = await self._db.run_db_interaction(
            "usir_auth_admin_session_open", _open_txn, self._key, self._clock_ms()
        )
        return [
            (AdminSession(str(digest)[:16], str(actor), int(expires_ts)), int(created_ts))
            for digest, actor, created_ts, expires_ts in rows
        ]

    async def delete(self, token: str) -> None:
        await self._db.run_db_interaction(
            "usir_auth_admin_session_delete", _delete_txn, _session_hash(token)
        )

    async def end_all(self, own: AdminSession) -> int:
        """Ends every session and voids every link made so far; how many sessions still
        worked besides ``own``."""
        ended = await self._db.run_db_interaction(
            "usir_auth_admin_session_end_all", _end_all_txn, self._key, self._clock_ms()
        )
        return sum(str(digest)[:16] != own.session_id for (digest,) in ended)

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
        login_guards: Guards,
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
        self._login_guards = login_guards

    def setup(self) -> None:
        self._router.install_admin_sessions(self._sessions, owner=OWNER)
        admin, login = Access.ADMIN, Access.ADMIN_LOGIN
        for method, path, handler, access in (
            ("POST", "/session", self.create_session, login),
            ("GET", "/session", self.get_session, admin),
            ("DELETE", "/session", self.delete_session, admin),
            ("GET", "/sessions", self.list_sessions, admin),
            ("DELETE", "/sessions", self.end_sessions, admin),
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
        started, reason = await self._use_link(token)  # type: ignore[arg-type]
        if started is None:
            # Only refusals count: guessing a link is hopeless, this keeps the log quiet.
            await self._limit("auth.admin_link", call.client_address, LINK_LIMIT)
            raise UsirError(USIR_ADMIN_SESSION_INVALID, reason)
        cookie, session = started
        try:
            await self._record(session.actor, "session.start", session.session_id, None)
        except Exception:
            # Nobody gets in without an entry. Nobody has the cookie, so the session would
            # only stand in the list of who is logged in.
            await self._sessions.delete(cookie)
            raise
        _set_cookie(call, cookie, SESSION_TTL_MS // 1000)
        logger.info("admin session started for %s", session.actor)
        return 200, {"v": 1, "expires_ts": session.expires_ts}

    async def _use_link(self, token: str) -> tuple[tuple[str, AdminSession] | None, str]:
        """The session that the link starts, used up now; or None and why not."""
        if self._link_key is None:
            return None, "no admin link key configured"
        try:
            link = read_link_token(self._link_key, self._server_name, token, self._clock_ms())
        except ValueError as e:
            return None, str(e)
        if not await self._nonces.use_once(LINK_PURPOSE, link.nonce, link.expires_ts):
            return None, "the link was used already"
        started = await self._sessions.create(link)
        return started, "" if started else "every login was ended after the link was made"

    async def get_session(self, call: Call) -> tuple[int, dict[str, Any]]:
        """Who is logged in: the UI cannot read the ``HttpOnly`` cookie."""
        own = _session(call)
        return 200, {"v": 1, "actor": own.actor, "expires_ts": own.expires_ts}

    async def delete_session(self, call: Call) -> tuple[int, dict[str, Any]]:
        own = _session(call)
        cookie = call.request.getCookie(ADMIN_SESSION_COOKIE.encode("ascii"))
        if cookie:
            await self._sessions.delete(cookie.decode("ascii", "replace"))
        _set_cookie(call, "", 0)
        await self._record(own.actor, "session.end", own.session_id, None)
        return 200, {"v": 1}

    async def list_sessions(self, call: Call) -> tuple[int, dict[str, Any]]:
        """Who else is logged in, so that a session nobody knows of is seen."""
        own = _session(call)
        items = [
            {
                "actor": session.actor,
                "created_ts": created_ts,
                "expires_ts": session.expires_ts,
                "current": session.session_id == own.session_id,
            }
            for session, created_ts in await self._sessions.open()
        ]
        return 200, {"v": 1, "items": items}

    async def end_sessions(self, call: Call) -> tuple[int, dict[str, Any]]:
        own = _session(call)
        ended = await self._sessions.end_all(own)
        logger.info("admin %s ended every admin session", own.actor)
        await self._record(own.actor, "session.end_all", str(ended), None)
        _set_cookie(call, "", 0)
        return 200, {"v": 1, "ended": ended}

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
        invite = self._invites.new(max_uses=max_uses, expires_ts=expires_ts)
        await self._record(_actor(call), "invite.create", _first_group(invite), None)
        await self._invites.add(invite)
        logger.info("admin %s issued an invite code", _actor(call))
        return 200, invite.body()

    async def revoke_invite(self, call: Call) -> tuple[int, dict[str, Any]]:
        invite = await self._invites.get(call.params["code"])
        if invite is None:
            raise SynapseError(404, "no such invite code", Codes.NOT_FOUND)
        await self._record(_actor(call), "invite.revoke", _first_group(invite), None)
        await self._invites.revoke(invite.code)
        logger.info("admin %s revoked an invite code", _actor(call))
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
            changes = self._tunables.check(values)
        except TunableError as e:
            raise SynapseError(400, str(e), Codes.INVALID_PARAM) from None
        for key, value in sorted(changes.items()):
            await self._record(_actor(call), "config.set", key, json.dumps(value))
        await self._tunables.update(changes)
        logger.info("admin %s changed %s", _actor(call), ", ".join(sorted(changes)) or "nothing")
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
        if await self._login_guards.get(user_id) is None:
            raise SynapseError(404, "no such account with a login passphrase", Codes.NOT_FOUND)
        await self._record(_actor(call), "account.remove_login_guard", user_id, note or None)
        await self._login_guards.drop(user_id)
        logger.info("admin %s removed a login passphrase", _actor(call))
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


def _session(call: Call) -> AdminSession:
    if call.admin is None:  # the router checked it; Access.ADMIN
        raise UsirError(USIR_ADMIN_SESSION_INVALID)
    return call.admin


def _set_cookie(call: Call, value: str, max_age_s: int) -> None:
    call.request.addCookie(
        ADMIN_SESSION_COOKIE,
        value,
        path=COOKIE_PATH,
        max_age=str(max_age_s),
        secure=True,
        httpOnly=True,
        sameSite="strict",
    )


def _actor(call: Call) -> str:
    return call.admin.actor if call.admin is not None else "?"


def _first_group(invite: InviteCode) -> str:
    """Names an invite code in the governance log without giving it away."""
    return display(invite.code).split("-")[0]


def _optional_int(body: dict[str, Any], name: str, minimum: int, maximum: int) -> int | None:
    value = body.get(name)
    if value is None:
        return None
    if not isinstance(value, int) or isinstance(value, bool) or not minimum <= value <= maximum:
        raise payload.invalid(name)
    return value


def _create_txn(
    txn: Any, digest: str, link: LoginLink, key: str, now: int, expires_ts: int
) -> bool:
    # Changes nothing: the row is written so that of this and an ``_end_all_txn`` at the same
    # time the second waits, and then sees the first. A time that is still to come was
    # written while the clock was fast, and would keep everybody out until then.
    txn.execute(
        "UPDATE usir_auth_admin_links SET void_until_ts = void_until_ts"
        " WHERE void_until_ts < ? OR void_until_ts > ?",
        (link.issued_ts, now),
    )
    if txn.rowcount == 0:
        return False
    txn.execute(
        "INSERT INTO usir_auth_admin_sessions"
        " (session_hash, actor, link_key, created_ts, expires_ts) VALUES (?, ?, ?, ?, ?)",
        (digest, link.actor, key, now, expires_ts),
    )
    return True


def _get_txn(txn: Any, digest: str, key: str, now: int) -> tuple[Any, ...] | None:
    txn.execute(
        "SELECT actor, expires_ts FROM usir_auth_admin_sessions"
        " WHERE session_hash = ? AND link_key = ? AND expires_ts > ?",
        (digest, key, now),
    )
    return txn.fetchone()  # type: ignore[no-any-return]


def _open_txn(txn: Any, key: str, now: int) -> list[tuple[Any, ...]]:
    txn.execute(
        "SELECT session_hash, actor, created_ts, expires_ts FROM usir_auth_admin_sessions"
        " WHERE link_key = ? AND expires_ts > ?"
        " ORDER BY created_ts DESC, session_hash LIMIT ?",
        (key, now, SESSION_PAGE),
    )
    return list(txn.fetchall())


def _delete_txn(txn: Any, digest: str) -> None:
    txn.execute("DELETE FROM usir_auth_admin_sessions WHERE session_hash = ?", (digest,))


def _end_all_txn(txn: Any, key: str, now: int) -> list[tuple[Any, ...]]:
    txn.execute("UPDATE usir_auth_admin_links SET void_until_ts = ?", (now,))
    txn.execute(
        "SELECT session_hash FROM usir_auth_admin_sessions WHERE link_key = ? AND expires_ts > ?",
        (key, now),
    )
    ended = list(txn.fetchall())
    txn.execute("DELETE FROM usir_auth_admin_sessions")
    return ended


def _sweep_txn(txn: Any, now: int) -> int:
    txn.execute("DELETE FROM usir_auth_admin_sessions WHERE expires_ts <= ?", (now,))
    return int(txn.rowcount)
