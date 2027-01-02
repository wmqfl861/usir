# SPDX-License-Identifier: AGPL-3.0-only
"""Test doubles for the unit tests of ``usir_synapse`` and its sub-packages.

Never used by the module at run time. Sub-package tests build their context with
``FakeModuleApi`` and drive coroutines with ``resolve``::

    api = FakeModuleApi()
    module = UsirModule(UsirModule.parse_config({"subpackages": ["dm"]}), api,
                        http=FakeAdminApi(api))
    assert resolve(module.started)
    status, body = resolve(module.ctx.router.dispatch(Group.CLIENT, FakeRequest("GET", path)))

``FakeModuleApi`` implements the parts of Synapse's ``ModuleApi`` that ``common`` uses,
on an in-memory SQLite database (``run_db_interaction`` runs each call in one
transaction, like Synapse) and a clock that only moves when a test moves it.
Everything resolves synchronously, so ``resolve`` fails a test that would wait forever.
"""

from __future__ import annotations

import contextlib
import io
import json
import re
import sqlite3
from collections.abc import Awaitable, Callable, Iterable
from dataclasses import dataclass, field
from typing import Any, TypeVar
from urllib.parse import quote, unquote

from synapse.module_api import NOT_SPAM
from synapse.module_api.errors import Codes, SynapseError
from twisted.internet import defer
from twisted.internet.address import IPv4Address, IPv6Address
from twisted.python.failure import Failure
from twisted.web.http_headers import Headers

from usir_synapse.common.service import HttpResponse

T = TypeVar("T")

#: Fixed start of the fake clock: 2026-01-01T00:00:00Z.
START_MS = 1_767_225_600_000

#: The callbacks Synapse 1.167 accepts from modules, by registration method.
_SPAM_CHECKER_CALLBACKS = frozenset(
    {
        "check_event_for_spam",
        "should_drop_federated_event",
        "user_may_join_room",
        "user_may_invite",
        "federated_user_may_invite",
        "user_may_send_3pid_invite",
        "user_may_create_room",
        "user_may_create_room_alias",
        "user_may_publish_room",
        "user_may_send_state_event",
        "check_username_for_spam",
        "check_registration_for_spam",
        "check_media_file_for_spam",
        "check_login_for_spam",
    }
)
_THIRD_PARTY_RULES_CALLBACKS = frozenset(
    {
        "check_event_allowed",
        "on_create_room",
        "check_threepid_can_be_invited",
        "check_visibility_can_be_modified",
        "on_new_event",
        "check_can_shutdown_room",
        "check_can_deactivate_user",
        "on_profile_update",
        "on_user_deactivation_status_changed",
        "on_threepid_bind",
        "on_add_user_third_party_identifier",
        "on_remove_user_third_party_identifier",
    }
)
_MEDIA_REPOSITORY_CALLBACKS = frozenset(
    {
        "get_media_config_for_user",
        "is_user_allowed_to_upload_media_of_size",
        "get_media_upload_limits_for_user",
        "on_media_upload_limit_exceeded",
    }
)
_ACCOUNT_VALIDITY_CALLBACKS = frozenset(
    {
        "is_user_expired",
        "on_user_registration",
        "on_user_login",
        "on_legacy_send_mail",
        "on_legacy_renew",
        "on_legacy_admin_request",
    }
)
#: Besides ``auth_checkers``, which ``register_password_auth_provider_callbacks`` keeps apart.
_PASSWORD_AUTH_PROVIDER_CALLBACKS = frozenset(
    {
        "on_logged_out",
        "check_3pid_auth",
        "get_username_for_registration",
        "get_displayname_for_registration",
        "is_3pid_allowed",
    }
)


def resolve[T](awaitable: Awaitable[T]) -> T:
    """Run a coroutine (or take a Deferred) to its end, which must come synchronously."""
    deferred = defer.ensureDeferred(awaitable)  # type: ignore[arg-type]
    outcome: list[Any] = []
    deferred.addBoth(outcome.append)
    if not outcome:
        raise AssertionError("still waiting: the awaitable did not finish synchronously")
    result = outcome[0]
    if isinstance(result, Failure):
        result.raiseException()
    return result  # type: ignore[no-any-return]


def started[T](awaitable: Awaitable[T]) -> defer.Deferred[T]:
    """Start a coroutine that is expected to wait; check ``.called`` later."""
    return defer.ensureDeferred(awaitable)  # type: ignore[arg-type]


class FakeClock:
    def __init__(self, now_ms: int = START_MS) -> None:
        self.now_ms = now_ms

    def advance(self, ms: int) -> None:
        self.now_ms += ms


class _Transaction:
    """The part of Synapse's ``LoggingTransaction`` that module code may use."""

    def __init__(self, cursor: sqlite3.Cursor) -> None:
        self._cursor = cursor

    def execute(self, sql: str, args: Iterable[Any] = ()) -> None:
        self._cursor.execute(sql, tuple(args))

    def executemany(self, sql: str, rows: Iterable[Iterable[Any]]) -> None:
        self._cursor.executemany(sql, [tuple(row) for row in rows])

    def fetchone(self) -> tuple[Any, ...] | None:
        return self._cursor.fetchone()  # type: ignore[no-any-return]

    def fetchall(self) -> list[tuple[Any, ...]]:
        return self._cursor.fetchall()

    @property
    def rowcount(self) -> int:
        return self._cursor.rowcount


class SqliteDatabase:
    """An in-memory database; each ``run`` is one transaction, rolled back on error."""

    def __init__(self) -> None:
        self.conn = sqlite3.connect(":memory:", isolation_level=None)
        self.interactions: list[str] = []

    def run(self, desc: str, func: Callable[..., T], *args: Any) -> T:
        self.interactions.append(desc)
        cursor = self.conn.cursor()
        cursor.execute("BEGIN")
        try:
            result = func(_Transaction(cursor), *args)
        except BaseException:
            cursor.execute("ROLLBACK")
            raise
        cursor.execute("COMMIT")
        return result

    def query(self, sql: str, args: Iterable[Any] = ()) -> list[tuple[Any, ...]]:
        return self.conn.execute(sql, tuple(args)).fetchall()

    def tables(self) -> set[str]:
        rows = self.query("SELECT name FROM sqlite_master WHERE type = 'table'")
        return {str(name) for (name,) in rows}


@dataclass
class FakeUserId:
    value: str

    def to_string(self) -> str:
        return self.value


@dataclass
class FakeRequester:
    user: FakeUserId
    device_id: str | None


@dataclass
class FakeDelayedCall:
    due_ms: int
    func: Callable[..., Any]
    args: tuple[Any, ...]
    desc: str | None
    cancelled: bool = False
    called: bool = False

    def active(self) -> bool:
        return not (self.cancelled or self.called)

    def cancel(self) -> None:
        if not self.active():
            raise RuntimeError("cancelling a call that is not active")
        self.cancelled = True


@dataclass
class FakeLoopingCall:
    func: Callable[..., Any]
    msec: float
    args: tuple[Any, ...]
    desc: str | None


@dataclass
class FakeUser:
    admin: bool = False
    displayname: str | None = None
    avatar_url: str | None = None
    devices: set[str] = field(default_factory=set)
    deactivated: bool = False
    #: Deactivated with ``erase`` (the admin API's GDPR erasure).
    erased: bool = False
    #: When the account was registered, in seconds like Synapse's ``users.creation_ts``.
    creation_ts: int = 0
    #: Suspended through the admin API (``PUT /_synapse/admin/v1/suspend/<user>``).
    suspended: bool = False


@dataclass(frozen=True)
class FakeUserInfo:
    """The fields of Synapse's ``UserInfo`` that module code reads."""

    user_id: FakeUserId
    is_admin: bool
    is_deactivated: bool
    is_guest: bool = False
    locked: bool = False
    suspended: bool = False
    #: Seconds, as in Synapse.
    creation_ts: int = 0


@dataclass(frozen=True)
class FakeProfile:
    """Synapse's ``ProfileInfo``: what everybody can read of an account."""

    avatar_url: str | None = None
    display_name: str | None = None


class FakePolicy:
    """A policy (``common/policy.py``) for tests: block servers and communities by hand.

    ``ctx.policy.install(FakePolicy(), owner="test")``, then add to the sets. Only on a
    module without ``governance``, which installs its own policy at set-up.
    ``strange_servers`` do not work with this one, but it has not met them yet: they are
    allowed until ``server_allowed_now`` is asked about them.
    """

    def __init__(self) -> None:
        self.blocked_servers: set[str] = set()
        self.blocked_communities: set[str] = set()
        self.strange_servers: set[str] = set()

    def server_allowed(self, server_name: str) -> bool:
        return server_name not in self.blocked_servers

    async def server_allowed_now(self, server_name: str) -> bool:
        if server_name in self.strange_servers:
            self.strange_servers.remove(server_name)
            self.blocked_servers.add(server_name)
        return self.server_allowed(server_name)

    def community_blocked(self, space_id: str) -> bool:
        return space_id in self.blocked_communities


@dataclass
class FakeMedia:
    """A piece of media in Synapse's media repository, as the admin API sees it."""

    #: The uploader, for media of this server; None for another server's media.
    user_id: str | None = None
    media_type: str = "image/png"
    #: None for an upload created ahead of its content.
    media_length: int | None = 1024
    #: Milliseconds.
    created_ts: int = 0
    #: The admin who quarantined it.
    quarantined_by: str | None = None


@dataclass
class FakeLoginToken:
    user_id: str
    expires_ms: int
    auth_provider_id: str | None
    used: bool = False


@dataclass
class FakeLogin:
    """What ``FakeModuleApi.matrix_login`` returns: the new device and its access token."""

    user_id: str
    device_id: str
    access_token: str


class FakeModuleApi:
    """Synapse's ``ModuleApi``, as far as ``usir_synapse`` uses it."""

    def __init__(
        self,
        server_name: str = "hs1.usir.test",
        *,
        worker_name: str | None = None,
        public_baseurl: str | None = None,
        run_background_tasks: bool = True,
    ) -> None:
        self.server_name = server_name
        self.worker_name = worker_name
        self.public_baseurl = public_baseurl or f"https://{server_name}/"
        self.run_background_tasks = run_background_tasks
        self.clock = FakeClock()
        self.db = SqliteDatabase()
        self.resources: dict[str, Any] = {}
        self.users: dict[str, FakeUser] = {}
        #: access token -> (user ID, device ID)
        self.access_tokens: dict[str, tuple[str, str | None]] = {}
        self.login_tokens: list[tuple[str, int]] = []
        self.ratelimit_override_callbacks: list[Callable[..., Any]] = []
        #: user ID -> (messages_per_second, burst_count): Synapse's ratelimit_override
        #: table, written through the fake admin API
        self.ratelimit_overrides: dict[str, tuple[int, int]] = {}
        #: (server name, media ID) -> media this server holds, uploaded here or cached
        #: from another server; read and changed through the fake admin API.
        self.media: dict[tuple[str, str], FakeMedia] = {}
        #: event ID -> the event in the client format, as this server holds it (a
        #: redacted one pruned): read through the fake admin API's room context.
        self.events: dict[str, dict[str, Any]] = {}
        #: Module callbacks by name (check_event_allowed, user_may_join_room, ...), in
        #: the order they were registered, as Synapse calls them.
        self.module_callbacks: dict[str, list[Callable[..., Any]]] = {}
        self.looping_calls: list[FakeLoopingCall] = []
        self.delayed_calls: list[FakeDelayedCall] = []
        self.background_processes: list[str] = []
        self.register_user_error: Exception | None = None
        #: login token -> what Synapse's login_tokens table would hold
        self.login_token_info: dict[str, FakeLoginToken] = {}
        #: login type -> (fields, checker), from ``register_password_auth_provider_callbacks``
        self.auth_checkers: dict[str, tuple[tuple[str, ...], Callable[..., Any]]] = {}
        self._serial = 0
        self.http_client = None

    def _next(self, prefix: str) -> str:
        self._serial += 1
        return f"{prefix}{self._serial}"

    # -- identity -------------------------------------------------------------

    def get_qualified_user_id(self, localpart: str) -> str:
        return localpart if localpart.startswith("@") else f"@{localpart}:{self.server_name}"

    def get_current_time_msec(self) -> int:
        return self.clock.now_ms

    def is_mine(self, user_id: str) -> bool:
        return user_id.split(":", 1)[-1] == self.server_name

    async def sleep(self, seconds: float) -> None:
        """Moves the clock instead of waiting; runs no delayed calls."""
        self.clock.advance(int(seconds * 1000))

    # -- web resources --------------------------------------------------------

    def register_web_resource(self, path: str, resource: Any) -> None:
        # Synapse keeps the first module's resource for a path; so do we.
        self.resources.setdefault(path, resource)

    # -- accounts and tokens --------------------------------------------------

    async def check_user_exists(self, user_id: str) -> str | None:
        return user_id if user_id in self.users else None

    async def get_userinfo_by_id(self, user_id: str) -> FakeUserInfo | None:
        user = self.users.get(user_id)
        if user is None:
            return None
        return FakeUserInfo(
            FakeUserId(user_id),
            user.admin,
            user.deactivated,
            suspended=user.suspended,
            creation_ts=user.creation_ts,
        )

    async def get_profile_for_user(self, localpart: str) -> FakeProfile:
        user = self.users.get(self.get_qualified_user_id(localpart))
        return FakeProfile() if user is None else FakeProfile(user.avatar_url, user.displayname)

    async def is_user_admin(self, user_id: str) -> bool:
        user = self.users.get(user_id)
        return bool(user and user.admin)

    async def register_user(
        self,
        localpart: str,
        displayname: str | None = None,
        emails: list[str] | None = None,
        admin: bool = False,
    ) -> str:
        if self.register_user_error is not None:
            raise self.register_user_error
        user_id = self.get_qualified_user_id(localpart)
        if user_id in self.users:
            raise SynapseError(400, "User ID already taken.", Codes.USER_IN_USE)
        self.users[user_id] = self._new_user(admin=admin, displayname=displayname)
        return user_id

    def _new_user(self, *, admin: bool = False, displayname: str | None = None) -> FakeUser:
        return FakeUser(admin=admin, displayname=displayname, creation_ts=self.clock.now_ms // 1000)

    async def register_device(
        self,
        user_id: str,
        device_id: str | None = None,
        initial_display_name: str | None = None,
    ) -> tuple[str, str, int | None, str | None]:
        device_id = device_id or self._next("DEVICE")
        if user_id not in self.users:
            self.users[user_id] = self._new_user()
        self.users[user_id].devices.add(device_id)
        token = self._next("syt_fake_")
        self.access_tokens[token] = (user_id, device_id)
        return device_id, token, None, None

    def delete_device(self, user_id: str, device_id: str) -> None:
        """What logging a device out does: the device and all its tokens go, and the
        modules are told, as Synapse tells them once per deleted token (``on_logged_out``)."""
        self.users[user_id].devices.discard(device_id)
        gone = [
            token for token, owner in self.access_tokens.items() if owner == (user_id, device_id)
        ]
        for token in gone:
            del self.access_tokens[token]
        for callback in self.module_callbacks.get("on_logged_out", []):
            for token in gone:
                resolve(callback(user_id, device_id, token))

    def add_media(
        self, media_id: str, *, server_name: str | None = None, **fields: Any
    ) -> FakeMedia:
        """Media in the repository: uploaded here by ``user_id``, or, with another
        ``server_name``, a copy of that server's media."""
        media = FakeMedia(created_ts=self.clock.now_ms, **fields)
        self.media[(server_name or self.server_name, media_id)] = media
        return media

    async def invalidate_access_token(self, access_token: str) -> None:
        owner = self.access_tokens.get(access_token)
        if owner is None:
            raise SynapseError(401, "Unrecognised access token", Codes.UNKNOWN_TOKEN)
        user_id, device_id = owner
        if device_id is not None:
            self.delete_device(user_id, device_id)  # as Synapse does
        else:
            del self.access_tokens[access_token]

    async def create_login_token(
        self,
        user_id: str,
        duration_in_ms: int = 2 * 60 * 1000,
        auth_provider_id: str | None = None,
        auth_provider_session_id: str | None = None,
    ) -> str:
        self.login_tokens.append((user_id, duration_in_ms))
        token = f"login-token-{len(self.login_tokens)}"
        self.login_token_info[token] = FakeLoginToken(
            user_id, self.clock.now_ms + duration_in_ms, auth_provider_id
        )
        return token

    async def get_user_by_req(
        self, req: Any, allow_guest: bool = False, allow_expired: bool = False
    ) -> FakeRequester:
        header = req.requestHeaders.getRawHeaders(b"Authorization") or []
        if not header or not header[0].startswith(b"Bearer "):
            raise SynapseError(401, "Missing access token.", Codes.MISSING_TOKEN)
        owner = self.access_tokens.get(header[0][len(b"Bearer ") :].decode("ascii"))
        if owner is None:
            raise SynapseError(401, "Unrecognised access token.", Codes.UNKNOWN_TOKEN)
        return FakeRequester(FakeUserId(owner[0]), owner[1])

    def login(self, localpart: str, *, admin: bool = False) -> str:
        """Create an account (if needed) with one device; return its access token.

        Goes straight to the device, as an admin or a module would: no login check.
        """
        user_id = self.get_qualified_user_id(localpart)
        if user_id not in self.users:
            self.users[user_id] = self._new_user(admin=admin)
        _, token, _, _ = resolve(self.register_device(user_id))
        return token

    async def matrix_login(
        self,
        token: str | None = None,
        device_id: str | None = None,
        *,
        user_id: str | None = None,
        auth_provider_id: str | None = None,
        initial_display_name: str | None = None,
    ) -> FakeLogin:
        """``POST /_matrix/client/v3/login`` as Synapse 1.167 runs it.

        With ``token``: ``m.login.token`` (the token is used up, even if the login is then
        refused). Without: any other login type that identified ``user_id`` (a password,
        an auth checker, a JWT, an application service), with ``auth_provider_id``. Then
        every ``check_login_for_spam`` callback runs, before the device exists; a refusal
        is HTTP 403 with the callback's code and fields, as ``LoginRestServlet`` raises it.
        Every ``on_user_login`` callback runs once the device exists and before the client
        gets its token; the error one raises is the client's answer.
        """
        login_type = "m.login.token" if token is not None else None
        if token is not None:
            info = self.login_token_info.get(token)
            if info is None or info.used or info.expires_ms <= self.clock.now_ms:
                raise SynapseError(403, "Invalid login token", Codes.FORBIDDEN)
            info.used = True
            user_id, auth_provider_id = info.user_id, info.auth_provider_id
        if user_id is None:
            raise ValueError("matrix_login needs a token or a user_id")
        user = self.users.get(user_id)
        if user is None:
            raise SynapseError(403, "Invalid username or password", Codes.FORBIDDEN)
        if user.deactivated:
            raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
        for callback in self.module_callbacks.get("check_login_for_spam", []):
            result = await callback(
                user_id,
                device_id,
                initial_display_name,
                [("fake-agent", "127.0.0.1")],
                auth_provider_id,
            )
            if result is NOT_SPAM:
                continue
            code, fields = result if isinstance(result, tuple) else (result, {})
            raise SynapseError(
                403, "Login was blocked by the server", errcode=code, additional_fields=fields
            )
        device, access_token, _, _ = await self.register_device(
            user_id, device_id, initial_display_name
        )
        for callback in self.module_callbacks.get("on_user_login", []):
            await callback(user_id, login_type, auth_provider_id)
        return FakeLogin(user_id, device, access_token)

    async def module_type_login(
        self, submission: dict[str, Any], device_id: str | None = None
    ) -> FakeLogin:
        """``POST /_matrix/client/v3/login`` with a type a module's auth checker handles.

        The checker runs first, as in Synapse's ``validate_login``; then the login goes on
        as ``matrix_login`` without a token, with no ``auth_provider_id``.
        """
        user_id = await self._run_auth_checker(submission, status_on_failure=403)
        return await self.matrix_login(user_id=user_id, device_id=device_id)

    async def user_interactive_auth(self, requester: str, auth: dict[str, Any]) -> str:
        """One stage of Matrix user-interactive auth with a module's auth type, as
        Synapse's ``validate_user_via_ui_auth`` runs it for an account with an access token.

        The checker gets the declared fields of ``auth``; a failed stage is HTTP 401, and a
        stage that verified another account than the requester is HTTP 403.
        """
        user_id = await self._run_auth_checker(auth, status_on_failure=401)
        if user_id != requester:
            raise SynapseError(403, "Invalid auth", Codes.FORBIDDEN)
        return user_id

    async def _run_auth_checker(self, submission: dict[str, Any], *, status_on_failure: int) -> str:
        login_type = submission.get("type")
        if not isinstance(login_type, str) or login_type not in self.auth_checkers:
            raise SynapseError(400, f"Unknown login type {login_type}")
        identifier = submission.get("identifier") or {}
        if submission.get("user"):
            identifier = {"type": "m.id.user", "user": submission["user"]}
        if not identifier:
            raise SynapseError(400, "Missing param: identifier", Codes.MISSING_PARAM)
        if identifier.get("type") != "m.id.user":
            raise SynapseError(400, "Unknown login identifier type")
        username = identifier.get("user")
        if not username:
            raise SynapseError(400, "User identifier is missing 'user' key")
        fields, checker = self.auth_checkers[login_type]
        missing = [f for f in fields if f not in submission]
        if missing:
            raise SynapseError(400, f"Missing parameters for login type {login_type}: {missing}")
        result = await checker(username, login_type, {f: submission[f] for f in fields})
        if not result:
            raise SynapseError(status_on_failure, "Invalid username or password", Codes.FORBIDDEN)
        return str(result[0])

    async def deactivate_account(self, user_id: str, *, by_admin: bool = False) -> None:
        """Synapse's ``deactivate_account``: every ``check_can_deactivate_user`` callback
        first (``POST /account/deactivate`` passes ``by_admin`` False, the admin API True),
        then the devices go, the account is marked deactivated, and every
        ``on_user_deactivation_status_changed`` callback runs.
        """
        for callback in self.module_callbacks.get("check_can_deactivate_user", []):
            if not await callback(user_id, by_admin):
                raise SynapseError(403, "Deactivation of this user is forbidden", Codes.FORBIDDEN)
        user = self.users[user_id]
        for device_id in sorted(user.devices):
            self.delete_device(user_id, device_id)
        user.deactivated = True
        await self._deactivation_status_changed(user_id, True, by_admin)

    async def reactivate_account(self, user_id: str) -> None:
        """What ``PUT /_synapse/admin/v2/users/<user_id>`` with ``deactivated`` false does."""
        self.users[user_id].deactivated = False
        await self._deactivation_status_changed(user_id, False, True)

    async def _deactivation_status_changed(
        self, user_id: str, deactivated: bool, by_admin: bool
    ) -> None:
        for callback in self.module_callbacks.get("on_user_deactivation_status_changed", []):
            # Synapse logs what a callback raises and goes on.
            with contextlib.suppress(Exception):
                await callback(user_id, deactivated, by_admin)

    def devices(self, user_id: str) -> set[str]:
        user = self.users.get(user_id)
        return set(user.devices) if user else set()

    # -- callbacks ------------------------------------------------------------

    def register_ratelimit_callbacks(
        self, *, get_ratelimit_override_for_user: Callable[..., Any] | None = None
    ) -> None:
        if get_ratelimit_override_for_user is not None:
            self.ratelimit_override_callbacks.append(get_ratelimit_override_for_user)

    def register_spam_checker_callbacks(self, **callbacks: Callable[..., Any] | None) -> None:
        self._record_callbacks(_SPAM_CHECKER_CALLBACKS, callbacks)

    def register_third_party_rules_callbacks(self, **callbacks: Callable[..., Any] | None) -> None:
        self._record_callbacks(_THIRD_PARTY_RULES_CALLBACKS, callbacks)

    def register_media_repository_callbacks(self, **callbacks: Callable[..., Any] | None) -> None:
        self._record_callbacks(_MEDIA_REPOSITORY_CALLBACKS, callbacks)

    def register_account_validity_callbacks(self, **callbacks: Callable[..., Any] | None) -> None:
        self._record_callbacks(_ACCOUNT_VALIDITY_CALLBACKS, callbacks)

    def register_password_auth_provider_callbacks(
        self,
        *,
        auth_checkers: dict[tuple[str, tuple[str, ...]], Callable[..., Any]] | None = None,
        **callbacks: Callable[..., Any] | None,
    ) -> None:
        """``auth_checkers`` maps (login type, fields) to a checker, as in Synapse."""
        for (login_type, fields), checker in (auth_checkers or {}).items():
            if login_type in self.auth_checkers:
                raise RuntimeError(f"two auth checkers for {login_type}")
            self.auth_checkers[login_type] = (tuple(fields), checker)
        self._record_callbacks(_PASSWORD_AUTH_PROVIDER_CALLBACKS, callbacks)

    def _record_callbacks(
        self, known: frozenset[str], callbacks: dict[str, Callable[..., Any] | None]
    ) -> None:
        unknown = sorted(set(callbacks) - known)
        if unknown:
            raise TypeError(f"Synapse 1.167 has no such callbacks: {unknown}")
        for name, callback in callbacks.items():
            if callback is not None:
                self.module_callbacks.setdefault(name, []).append(callback)

    # -- threads --------------------------------------------------------------

    async def defer_to_thread(self, f: Callable[..., T], *args: Any, **kwargs: Any) -> T:
        """Synapse runs ``f`` in its thread pool; here it simply runs."""
        return f(*args, **kwargs)

    # -- database -------------------------------------------------------------

    async def run_db_interaction(self, desc: str, func: Callable[..., T], *args: Any) -> T:
        return self.db.run(desc, func, *args)

    # -- background work ------------------------------------------------------

    def run_as_background_process(
        self, desc: str, func: Callable[..., Awaitable[T | None]], *args: Any, **kwargs: Any
    ) -> defer.Deferred[T | None]:
        self.background_processes.append(desc)

        async def run() -> T | None:
            try:
                return await func(*args, **kwargs)
            except Exception:  # Synapse logs it and resolves to None
                return None

        return defer.ensureDeferred(run())

    def looping_background_call(
        self,
        f: Callable[..., Any],
        msec: float,
        *args: Any,
        desc: str | None = None,
        run_on_all_instances: bool = False,
        **kwargs: Any,
    ) -> None:
        if self.run_background_tasks or run_on_all_instances:
            self.looping_calls.append(FakeLoopingCall(f, msec, args, desc))

    def should_run_background_tasks(self) -> bool:
        return self.run_background_tasks

    def delayed_background_call(
        self, msec: float, f: Callable[..., Any], *args: Any, desc: str | None = None
    ) -> FakeDelayedCall:
        call = FakeDelayedCall(self.clock.now_ms + int(msec), f, args, desc)
        self.delayed_calls.append(call)
        return call

    def run_looping_call(self, desc: str) -> Any:
        """Run the looping call with this description once, as its timer would."""
        for call in self.looping_calls:
            if call.desc == desc:
                return resolve(_maybe_awaitable(call.func(*call.args)))
        raise KeyError(desc)

    def advance(self, ms: int) -> None:
        """Move the clock and run the delayed calls that became due, in order."""
        self.clock.advance(ms)
        due = sorted(
            (c for c in self.delayed_calls if c.active() and c.due_ms <= self.clock.now_ms),
            key=lambda c: c.due_ms,
        )
        for call in due:
            if call.active():
                call.called = True
                resolve(_maybe_awaitable(call.func(*call.args)))


async def _maybe_awaitable(value: Any) -> Any:
    if isinstance(value, Awaitable):
        return await value
    return value


class FakeRequest:
    """Enough of a ``SynapseRequest`` for ``Router.dispatch``."""

    def __init__(
        self,
        method: str,
        path: str,
        *,
        body: bytes | None = None,
        json_body: Any = None,
        headers: dict[str, str] | None = None,
        cookies: dict[str, str] | None = None,
        query: dict[str, str] | None = None,
        access_token: str | None = None,
        client_address: str = "203.0.113.7",
    ) -> None:
        if json_body is not None:
            body = json.dumps(json_body).encode()
            headers = {"Content-Type": "application/json", **(headers or {})}
        all_headers = dict(headers or {})
        if access_token is not None:
            all_headers["Authorization"] = f"Bearer {access_token}"
        self.method = method.encode("ascii")
        self.path = path.encode("utf-8")
        query = query or {}
        self.args = {k.encode(): [v.encode()] for k, v in query.items()}
        self.uri = self.path + (
            b"?" + "&".join(f"{k}={quote(v)}" for k, v in query.items()).encode() if query else b""
        )
        self.requestHeaders = Headers({k.encode(): [v.encode()] for k, v in all_headers.items()})
        self.content = io.BytesIO(body or b"")
        self._cookies = {k.encode(): v.encode() for k, v in (cookies or {}).items()}
        self._client_address = client_address
        #: Cookies the handler set: name -> value and attributes, as ``addCookie`` got them.
        self.set_cookies: dict[str, dict[str, Any]] = {}

    def getCookie(self, name: bytes) -> bytes | None:
        return self._cookies.get(name)

    def addCookie(self, k: str | bytes, v: str | bytes, **attributes: Any) -> None:
        name = k.decode() if isinstance(k, bytes) else k
        value = v.decode() if isinstance(v, bytes) else v
        self.set_cookies[name] = {"value": value, **attributes}

    def getClientAddress(self) -> IPv4Address | IPv6Address:
        if ":" in self._client_address:
            return IPv6Address("TCP", self._client_address, 50000)
        return IPv4Address("TCP", self._client_address, 50000)


@dataclass
class AdminCall:
    method: str
    path: str
    body: Any
    token: str


class FakeAdminApi:
    """An ``HttpSender`` that plays the local Synapse admin API.

    Checks the bearer token against ``FakeModuleApi`` (401 for unknown tokens, 403 for
    non-admins), records every call and answers from ``responses``: a list of
    ``(method, path regex, status, body)``; unmatched calls answer ``200 {}``.
    """

    def __init__(self, api: FakeModuleApi, base_url: str = "http://127.0.0.1:8008") -> None:
        self._api = api
        self._prefix = base_url.rstrip("/") + "/_synapse/admin"
        self.calls: list[AdminCall] = []
        self.responses: list[tuple[str, str, int, Any]] = []

    def respond(self, method: str, path_regex: str, status: int, body: Any) -> None:
        self.responses.insert(0, (method, path_regex, status, body))

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        if not url.startswith(self._prefix):
            raise AssertionError(f"admin call outside the admin API: {url}")
        path = url[len(self._prefix) :]
        token = headers.get("Authorization", "").removeprefix("Bearer ")
        if body is not None and headers.get("Content-Type") != "application/json":
            raise AssertionError("admin call with a body that is not JSON")
        self.calls.append(AdminCall(method, path, json.loads(body) if body else None, token))
        owner = self._api.access_tokens.get(token)
        if owner is None:
            return _json_response(401, {"errcode": "M_UNKNOWN_TOKEN", "error": "unknown"})
        if not resolve(self._api.is_user_admin(owner[0])):
            return _json_response(403, {"errcode": "M_FORBIDDEN", "error": "not admin"})
        for want_method, regex, status, answer in self.responses:
            if want_method == method and re.fullmatch(regex, path):
                return _json_response(status, answer)
        return self._builtin(method, path, json.loads(body) if body else None, owner[0])

    def _builtin(self, method: str, path: str, body: Any, admin: str) -> HttpResponse:
        """The admin endpoints that act on ``FakeModuleApi``'s accounts, devices and media.

        Listing and deleting devices, suspending, deactivating (with the module's
        ``check_can_deactivate_user``, and ``erase``), and the rate limit override, for
        accounts the fake knows; looking up, deleting, quarantining and releasing media
        as Synapse does (``_media``); an event's room context (``_context``); everything
        else answers ``200 {}``.
        """
        api = self._api
        match = re.fullmatch(r"/v1/users/([^/]+)/override_ratelimit", path)
        if match and unquote(match.group(1)) in api.users:
            user_id = unquote(match.group(1))
            if method == "POST":
                body = body or {}
                values = (body.get("messages_per_second", 0), body.get("burst_count", 0))
                api.ratelimit_overrides[user_id] = values
            elif method == "DELETE":
                api.ratelimit_overrides.pop(user_id, None)
                return _json_response(200, {})
            stored = api.ratelimit_overrides.get(user_id)
            if stored is None:
                return _json_response(200, {})
            return _json_response(200, {"messages_per_second": stored[0], "burst_count": stored[1]})
        match = re.fullmatch(r"/v2/users/([^/]+)/(devices|delete_devices)", path)
        if match and unquote(match.group(1)) in api.users:
            user_id = unquote(match.group(1))
            if method == "GET" and match.group(2) == "devices":
                devices = [{"device_id": d} for d in sorted(api.users[user_id].devices)]
                return _json_response(200, {"devices": devices, "total": len(devices)})
            if method == "POST" and match.group(2) == "delete_devices":
                for device_id in body.get("devices", []):
                    if device_id in api.users[user_id].devices:
                        api.delete_device(user_id, device_id)
                return _json_response(200, {})
        match = re.fullmatch(r"/v1/suspend/([^/]+)", path)
        if match and method == "PUT" and unquote(match.group(1)) in api.users:
            user_id = unquote(match.group(1))
            suspend = (body or {}).get("suspend")
            if not isinstance(suspend, bool):
                return _json_response(400, {"errcode": "M_BAD_JSON", "error": "suspend"})
            api.users[user_id].suspended = suspend
            return _json_response(200, {f"user_{user_id}_suspended": suspend})
        media = self._media(method, path, admin)
        if media is not None:
            return media
        match = re.fullmatch(r"/v1/rooms/([^/]+)/context/([^/?]+)(\?.*)?", path)
        if match and method == "GET":
            return self._context(unquote(match.group(1)), unquote(match.group(2)))
        match = re.fullmatch(r"/v1/deactivate/([^/]+)", path)
        if match and method == "POST" and unquote(match.group(1)) in api.users:
            user_id = unquote(match.group(1))
            try:
                resolve(api.deactivate_account(user_id, by_admin=True))
            except SynapseError as e:
                return _json_response(e.code, {"errcode": e.errcode, "error": e.msg})
            api.users[user_id].erased = bool((body or {}).get("erase"))
            return _json_response(200, {"id_server_unbind_result": "success"})
        return _json_response(200, {})

    def _context(self, room_id: str, event_id: str) -> HttpResponse:
        """Synapse's room context for ``FakeModuleApi.events``, with nothing around the
        event: 404 ``M_NOT_FOUND`` for an unknown event, 404 ``M_UNKNOWN`` for an event of
        another room."""
        event = self._api.events.get(event_id)
        if event is None:
            return _json_response(404, {"errcode": "M_NOT_FOUND", "error": "Event not found."})
        if event.get("room_id") != room_id:
            return _json_response(404, {"errcode": "M_UNKNOWN", "error": "No row found (events)"})
        answer = {"events_before": [], "event": event, "events_after": [], "state": []}
        return _json_response(200, {**answer, "start": "t1-1_0", "end": "t1-1_0"})

    def _media(self, method: str, path: str, admin: str) -> HttpResponse | None:
        """Synapse's answers for media, from ``FakeModuleApi.media``: unknown media is
        404 ``M_NOT_FOUND`` to look up and to delete; only this server's media can be
        deleted (400 otherwise); quarantining unknown media changes nothing."""
        api = self._api
        match = re.fullmatch(r"/v1/media/(quarantine|unquarantine)/([^/]+)/([^/]+)", path)
        if match and method == "POST":
            media = api.media.get((unquote(match.group(2)), unquote(match.group(3))))
            if media is not None:
                media.quarantined_by = admin if match.group(1) == "quarantine" else None
            return _json_response(200, {})
        match = re.fullmatch(r"/v1/media/([^/]+)/([^/]+)", path)
        if not match or method not in ("GET", "DELETE"):
            return None
        server_name, media_id = unquote(match.group(1)), unquote(match.group(2))
        local = server_name == api.server_name
        if method == "DELETE" and not local:
            return _json_response(400, {"errcode": "M_UNKNOWN", "error": "local media only"})
        media = api.media.get((server_name, media_id))
        if media is None:
            return _json_response(404, {"errcode": "M_NOT_FOUND", "error": "Unknown media"})
        if method == "DELETE":
            del api.media[(server_name, media_id)]
            return _json_response(200, {"deleted_media": [media_id], "total": 1})
        info = {
            "media_origin": None if local else server_name,
            "user_id": media.user_id if local else None,
            "media_id": media_id,
            "media_type": media.media_type,
            "media_length": media.media_length,
            "created_ts": media.created_ts,
            "quarantined_by": media.quarantined_by,
        }
        return _json_response(200, {"media_info": info})


def _json_response(status: int, body: Any) -> HttpResponse:
    return HttpResponse(status, json.dumps(body).encode())
