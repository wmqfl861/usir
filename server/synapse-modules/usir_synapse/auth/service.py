# SPDX-License-Identifier: AGPL-3.0-only
"""The auth sub-package put together: tunables, routes, the login check, the sweeps.

Routes (C3, contracts/http/client-auth.yaml), all under /_usir/client/v1:

- ``POST /auth/challenge``: a proof-of-work puzzle for a method (pow.py)
- ``POST /auth/key/challenge``, ``POST /auth/key/verify``: key identities (keys.py)
- ``POST /auth/takeover/progress``, ``POST /auth/takeover/complete``,
  ``GET /auth/takeover/status``: single-device takeover (takeover.py)

It also fills ``registration`` of ``server_info`` and offers ``Logins`` to
``usir_synapse_dev`` (``registry.LOGIN_ISSUER``).

Endpoints before login are limited per client address in memory (common.ratelimit);
registrations have their own, tunable, limit per address on top.
"""

from __future__ import annotations

import logging
from collections.abc import Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.auth import keys, payload
from usir_synapse.auth.ids import key_localpart
from usir_synapse.auth.invites import InviteCodes
from usir_synapse.auth.logins import DEFAULT_TOKEN_LIFETIME_MS, Logins
from usir_synapse.auth.nonces import Nonces
from usir_synapse.auth.pow import METHODS, PowParams, ProofOfWork
from usir_synapse.auth.takeover import DEFAULT_IDLE_MINUTES, IDLE_TUNABLE, Takeovers
from usir_synapse.common import registry
from usir_synapse.common.error_codes import (
    USIR_AUTH_CHALLENGE_REQUIRED,
    USIR_AUTH_INVITE_CODE_REQUIRED,
    USIR_AUTH_KEY_SIGNATURE_INVALID,
    USIR_AUTH_KEY_SUPERSEDED,
    USIR_AUTH_METHOD_DISABLED,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.common.signing import b64url

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

OWNER = "wp1"
CHALLENGE_TTL_MS = 10 * 60 * 1000
SWEEP_INTERVAL_MS = 30 * 1000
#: Puzzles and key challenges per address: 20 at once, then one every two seconds.
CHALLENGE_LIMIT = Limit(per_second=0.5, burst=20)
KEY_LIMIT = Limit(per_second=0.5, burst=20)

INVITE_REQUIRED = "auth.invite_code_required"
POW_MEMORY = "auth.pow_memory_kib"
POW_ITERATIONS = "auth.pow_iterations"
REGISTRATIONS_PER_HOUR = "auth.registrations_per_hour"
#: Default proof-of-work difficulty per method, aiming at about 1 s on a mid-range phone
#: and 5 s for a key identity (technical plan): 8 MiB and one pass per try take about
#: 4 ms on a server core, an estimated 15 to 30 ms on such a phone, so 2^5 and 2^8 tries.
#: To be calibrated on real phones.
DEFAULT_DIFFICULTY = {"email": 5, "phone": 5, "google": 5, "apple": 5, "key": 8}

_CONFIG_KEYS = frozenset({"login_token_lifetime_ms"})


def registration_tunable(method: str) -> str:
    return f"auth.registration_{method}"


def difficulty_tunable(method: str) -> str:
    return f"auth.pow_difficulty_{method}"


@dataclass(frozen=True)
class AuthConfig:
    login_token_lifetime_ms: int = DEFAULT_TOKEN_LIFETIME_MS


def parse_config(raw: Mapping[str, Any]) -> AuthConfig:
    unknown = sorted(set(raw) - _CONFIG_KEYS)
    if unknown:
        raise ValueError(f"usir_synapse.auth: unknown options {unknown}")
    lifetime = raw.get("login_token_lifetime_ms", DEFAULT_TOKEN_LIFETIME_MS)
    if (
        not isinstance(lifetime, int)
        or isinstance(lifetime, bool)
        or not (10_000 <= lifetime <= 10 * 60 * 1000)
    ):
        raise ValueError("auth.login_token_lifetime_ms must be between 10000 and 600000")
    return AuthConfig(login_token_lifetime_ms=lifetime)


class AuthService:
    def __init__(self, ctx: ModuleContext, config: AuthConfig) -> None:
        self.ctx = ctx
        self.config = config
        api = ctx.api
        self.pow = ProofOfWork(ctx.state, ctx.clock_ms, api.defer_to_thread)
        self.nonces = Nonces(api, ctx.clock_ms)
        self.invites = InviteCodes(api, ctx.clock_ms)
        self.keys = keys.KeyStore(api, ctx.clock_ms)
        self.takeovers = Takeovers(api, ctx.admin, ctx.clock_ms, self._idle_ms)
        self.logins = Logins(
            api,
            ctx.service,
            ctx.admin,
            self.takeovers,
            ctx.clock_ms,
            config.login_token_lifetime_ms,
        )

    # -- set-up --------------------------------------------------------------

    def setup(self) -> None:
        self._define_tunables()
        router, ctx = self.ctx.router, self.ctx
        none, user = Access.NONE, Access.USER
        for method, path, handler, access in (
            ("POST", "/auth/challenge", self.create_challenge, none),
            ("POST", "/auth/key/challenge", self.create_key_challenge, none),
            ("POST", "/auth/key/verify", self.verify_key, none),
            ("POST", "/auth/takeover/progress", self.takeover_progress, user),
            ("POST", "/auth/takeover/complete", self.takeover_complete, user),
            ("GET", "/auth/takeover/status", self.takeover_status, user),
        ):
            router.add(Group.CLIENT, method, path, handler, access=access, owner=OWNER)
        self.logins.register_callbacks()
        registry.provide(ctx.api, registry.LOGIN_ISSUER, self.logins)
        ctx.server_info.provide("registration", self.registration_info, owner=OWNER)
        ctx.tasks.every("auth_sweep", SWEEP_INTERVAL_MS, self.sweep)

    def _define_tunables(self) -> None:
        define = self.ctx.tunables.define
        for method in METHODS:
            define(
                registration_tunable(method),
                True,
                doc=f"新账号可以用 {method} 注册（已有账号的登录不受影响）",
            )
            define(
                difficulty_tunable(method),
                DEFAULT_DIFFICULTY[method],
                doc=f"{method} 注册的人机验证难度：答案的前导零位数，每加 1 位工作量翻倍",
                minimum=0,
                maximum=24,
            )
        define(INVITE_REQUIRED, False, doc="注册新账号必须有邀请码")
        define(
            POW_MEMORY,
            8192,
            doc="人机验证每次尝试用的内存，KiB",
            minimum=1024,
            maximum=262144,
        )
        define(POW_ITERATIONS, 1, doc="人机验证每次尝试的 Argon2id 轮数", minimum=1, maximum=16)
        define(
            REGISTRATIONS_PER_HOUR,
            5,
            doc="同一个地址（IPv6 按 /64）每小时最多注册的账号数",
            minimum=1,
            maximum=10000,
        )
        define(
            IDLE_TUNABLE,
            DEFAULT_IDLE_MINUTES,
            doc="接管中的新设备连续这么多分钟没有报告进展就被下线",
            minimum=1,
            maximum=24 * 60,
        )

    async def start(self) -> None:
        """Nothing to load: every table is read when needed."""

    async def sweep(self) -> None:
        await self.logins.sweep()
        await self.nonces.sweep()
        await self.takeovers.sweep()

    # -- what is switched on ----------------------------------------------------

    def _tunable(self, key: str) -> Any:
        return self.ctx.tunables.get(key)

    def _idle_ms(self) -> int:
        return int(self._tunable(IDLE_TUNABLE)) * 60 * 1000

    def available(self, method: str) -> bool:
        """Whether the method works at all here: existing accounts can log in with it."""
        return method == "key"

    def registration_open(self, method: str) -> bool:
        return self.available(method) and bool(self._tunable(registration_tunable(method)))

    def pow_params(self, method: str) -> PowParams:
        return PowParams(
            memory_kib=int(self._tunable(POW_MEMORY)),
            iterations=int(self._tunable(POW_ITERATIONS)),
            difficulty=int(self._tunable(difficulty_tunable(method))),
        )

    def registration_info(self) -> dict[str, Any]:
        login_methods = [m for m in METHODS if self.available(m)]
        return {
            "methods": [m for m in METHODS if self.registration_open(m)],
            "login_methods": login_methods,
            "invite_code_required": bool(self._tunable(INVITE_REQUIRED)),
            "challenge": {m: self.pow_params(m).public() for m in login_methods},
        }

    def _require_available(self, method: str) -> None:
        if not self.available(method):
            raise UsirError(USIR_AUTH_METHOD_DISABLED, method=method)

    # -- registration ---------------------------------------------------------------

    async def check_registration(self, method: str, body: dict[str, Any]) -> str | None:
        """Cheap checks before anything is used up; returns the invite code to take."""
        if not self.registration_open(method):
            raise UsirError(USIR_AUTH_METHOD_DISABLED, method=method)
        code = None
        given = body.get("invite_code")
        if given is not None:
            code = await self.invites.check(given)
        elif self._tunable(INVITE_REQUIRED):
            raise UsirError(USIR_AUTH_INVITE_CODE_REQUIRED)
        if body.get("challenge") is None:
            raise UsirError(USIR_AUTH_CHALLENGE_REQUIRED)
        return code

    async def admit_registration(
        self, call: Call, method: str, body: dict[str, Any], invite: str | None
    ) -> None:
        """Rate limit, proof of work, invite code: what a registration spends."""
        per_hour = int(self._tunable(REGISTRATIONS_PER_HOUR))
        await self.ctx.limiter.check(
            "auth.register", call.client_address, Limit(per_second=per_hour / 3600, burst=per_hour)
        )
        await self.pow.verify(body.get("challenge"), method, self.pow_params(method))
        if invite is not None:
            await self.invites.take(invite)

    # -- proof of work ----------------------------------------------------------------

    async def create_challenge(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        method = payload.choice(body, "method", METHODS)
        await self.ctx.limiter.check("auth.challenge", call.client_address, CHALLENGE_LIMIT)
        self._require_available(method)
        return 200, self.pow.issue(method, self.pow_params(method), CHALLENGE_TTL_MS)

    # -- key identities --------------------------------------------------------------

    async def create_key_challenge(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        payload.user_id(body)
        await self.ctx.limiter.check("auth.key", call.client_address, KEY_LIMIT)
        self._require_available("key")
        nonce, expires_ts = await self.nonces.issue(keys.CHALLENGE_PURPOSE, keys.CHALLENGE_TTL_MS)
        return 200, {"v": 1, "challenge": b64url(nonce), "expires_ts": expires_ts}

    async def verify_key(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        await self.ctx.limiter.check("auth.key", call.client_address, KEY_LIMIT)
        self._require_available("key")
        public_key = payload.b64url_field(body, "public_key", length=32)
        claimed = payload.user_id(body)
        api = self.ctx.api
        login = keys.check_signature(
            body.get("signature"), public_key, api.server_name, self.ctx.clock_ms()
        )
        derived = api.get_qualified_user_id(key_localpart(public_key))
        user_id = claimed or derived
        account = await self.keys.account(user_id)
        registering = False
        if account is None:
            if user_id != derived:
                # Not the root key of this account ID, or an account that is not ours.
                owner = await self.keys.owner_of(public_key)
                if owner is not None and owner[0] == user_id:
                    raise UsirError(USIR_AUTH_KEY_SUPERSEDED)
                raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "no such key identity")
            info = await api.get_userinfo_by_id(user_id)
            if info is not None and info.is_deactivated:
                raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
            # An account without its key row was created by an interrupted registration:
            # the signature proves the root key, and the ID belongs to that key alone.
            registering = info is None
        elif account.current_key != public_key:
            owner = await self.keys.owner_of(public_key)
            if owner is not None and owner[0] == user_id:
                raise UsirError(USIR_AUTH_KEY_SUPERSEDED)
            raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "not this account's key")
        invite = await self.check_registration("key", body) if registering else None
        if not await self.nonces.consume(keys.CHALLENGE_PURPOSE, login.challenge):
            raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "challenge unknown, used or expired")
        if registering:
            await self.admit_registration(call, "key", body, invite)
            try:
                user_id = await api.register_user(key_localpart(public_key))
                logger.info("registered a key identity")
            except SynapseError as e:
                if invite is not None:
                    await self.invites.give_back(invite)
                if e.errcode != Codes.USER_IN_USE:
                    raise
                # A concurrent request with the same root key won: only its holder signs.
                registering = False
        if account is None:
            await self.keys.add_root(user_id, public_key)
        result = await self.logins.issue(user_id, kind="key", new_account=registering)
        return 200, result.body()

    # -- takeover ----------------------------------------------------------------------

    async def takeover_progress(self, call: Call) -> tuple[int, dict[str, Any]]:
        call.json(allow_empty=True)
        return 200, await self.takeovers.progress(_me(call), call.device_id)

    async def takeover_complete(self, call: Call) -> tuple[int, dict[str, Any]]:
        call.json(allow_empty=True)
        await self.takeovers.complete(_me(call), call.device_id)
        return 200, {"v": 1}

    async def takeover_status(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, await self.takeovers.status(_me(call))


def _me(call: Call) -> str:
    if call.user_id is None:  # the router authenticates Access.USER routes
        raise RuntimeError("user route without a user")
    return call.user_id
