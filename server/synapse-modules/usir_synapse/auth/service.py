# SPDX-License-Identifier: AGPL-3.0-only
"""The auth sub-package put together: tunables, routes, the login check, the sweeps.

Routes (C3, contracts/http/client-auth.yaml), all under /_usir/client/v1:

- ``POST /auth/challenge``: a proof-of-work puzzle for a method (pow.py)
- ``POST /auth/email/start``, ``POST /auth/email/verify``: email codes (codes.py,
  mail.py), accounts found by the keyed hash of the address (identities.py)
- ``POST /auth/phone/start``, ``POST /auth/phone/verify``: SMS codes (codes.py, sms.py),
  the same way by the keyed hash of the number
- ``POST /auth/key/challenge``, ``POST /auth/key/verify``: key identities (keys.py)
- ``POST /auth/oidc/nonce``, ``POST /auth/oidc/google``, ``POST /auth/oidc/apple``:
  Google and Apple identity tokens (oidc.py), accounts found by the keyed hash of
  ``sub``; a registration also needs a solved puzzle
- ``POST /auth/takeover/progress``, ``POST /auth/takeover/complete``,
  ``GET /auth/takeover/status``: single-device takeover (takeover.py)
- ``POST /auth/reauth/start``, ``POST /auth/reauth/verify``: the second verification,
  and the Matrix auth type ``org.usir.reauth`` (reauth.py)
- ``POST /auth/deactivate``: deactivation with a credential of it (deactivate.py)
- ``GET``, ``PUT``, ``DELETE /auth/login_guard``: the login passphrase of an email or
  phone account, which a login with a code then needs too (login_guard.py)
- under /_usir/admin/v1: the back end's session, invite codes and tunables, the removal
  of a login passphrase its owner forgot (admin.py), and whether there is a newer version
  of the server (updates.py)

It also fills ``registration`` of ``server_info``, offers ``Logins`` to
``usir_synapse_dev`` (``registry.LOGIN_ISSUER``) and, with ``auth.operator_email``, writes
to the operator for the other sub-packages (``hooks.write_to_operator``). What becomes of
the emails and SMS goes into ``ctx.deliveries``, for ``governance`` to show to the operator,
and so does whether the signing keys of Google and Apple can be fetched. Once an hour it
tries whether the mail server still lets this server log in, and fetches those keys, for
otherwise only those who want to log in would find out that it cannot.

Endpoints before login are limited per client address in memory (common.ratelimit);
registrations have their own, tunable, limit per address on top. Codes actually sent
are limited per client address and per destination; SMS also per country and hour, and
by a daily budget (sms.py), both set by the operator.

Whether an address has an account here is told only to whoever proves to hold it:
starting a code login answers the same for every address, and the registration rules
(method switched on, invite code, registration limit) are applied when the code is
verified.
"""

from __future__ import annotations

import hmac
import logging
import re
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.auth import keys, oidc, payload
from usir_synapse.auth.admin import AdminApi, AdminLinkKey, AdminSessionStore
from usir_synapse.auth.codes import CODE_DIGITS, CODE_TTL_MS, CodeSessions
from usir_synapse.auth.deactivate import Deactivation
from usir_synapse.auth.identities import Identities, IdentityKey, SecretKey, normalize_email
from usir_synapse.auth.ids import key_localpart, regular_localpart
from usir_synapse.auth.invites import InviteCodes
from usir_synapse.auth.login_guard import LoginGuard
from usir_synapse.auth.logins import DEFAULT_TOKEN_LIFETIME_MS, LoginResult, Logins
from usir_synapse.auth.logouts import Logouts
from usir_synapse.auth.mail import (
    DeliveryFailedError,
    Mail,
    Mailer,
    SmtpConfig,
    SmtpMailer,
    code_mail,
    parse_operator_email,
)
from usir_synapse.auth.mail import parse_email_config as parse_email
from usir_synapse.auth.nonces import Nonces
from usir_synapse.auth.own_data import OwnLogins
from usir_synapse.auth.pow import METHODS, PowParams, ProofOfWork
from usir_synapse.auth.reauth import ReauthFlow
from usir_synapse.auth.rotation import Rotations
from usir_synapse.auth.sms import (
    PhoneNumber,
    Sms,
    SmsBudget,
    SmsConfig,
    SmsSender,
    code_sms,
    make_sender,
    parse_phone,
    parse_sms_config,
)
from usir_synapse.auth.takeover import DEFAULT_IDLE_MINUTES, IDLE_TUNABLE, Takeovers
from usir_synapse.auth.updates import Updates, UpdatesConfig, parse_updates_config
from usir_synapse.common import constants, registry
from usir_synapse.common.deliveries import CONNECT, Outbox
from usir_synapse.common.error_codes import (
    USIR_AUTH_CHALLENGE_REQUIRED,
    USIR_AUTH_DELIVERY_FAILED,
    USIR_AUTH_DELIVERY_LIMIT_EXCEEDED,
    USIR_AUTH_INVITE_CODE_REQUIRED,
    USIR_AUTH_KEY_NOT_REGISTERED,
    USIR_AUTH_KEY_SIGNATURE_INVALID,
    USIR_AUTH_KEY_SUPERSEDED,
    USIR_AUTH_METHOD_DISABLED,
    USIR_AUTH_OIDC_NONCE_MISMATCH,
    USIR_AUTH_OIDC_TOKEN_INVALID,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.http import TimedHttpSender
from usir_synapse.common.ratelimit import Limit, RateLimitedError
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.common.service import SynapseHttpSender
from usir_synapse.common.shared import SharedCalls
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
#: Google and Apple: nonces and logins together, per client address.
OIDC_LIMIT = Limit(per_second=0.5, burst=20)
#: Code requests and code attempts per address, before anything else is looked at.
CODE_REQUEST_LIMIT = Limit(per_second=0.5, burst=20)
CODE_VERIFY_LIMIT = Limit(per_second=0.2, burst=10)
#: Codes actually sent: per client address 10, then 10 an hour (tunable, for networks
#: where many people share one address, and for measurements); per destination one a
#: minute and 10, then 10 a day. All in memory, the destination by its keyed hash.
DEFAULT_SENDS_PER_ADDRESS = 10
RESEND_AFTER_MS = 60 * 1000
SEND_SPACING = Limit(per_second=1000 / RESEND_AFTER_MS, burst=1)
SEND_LIMIT_DESTINATION = Limit(per_second=10 / 86400, burst=10)
#: SMS to one number on top of that: five an hour (technical plan, "短信的限额").
SEND_LIMIT_NUMBER_HOURLY = Limit(per_second=5 / 3600, burst=5)
#: A country's hourly limit reached is logged at most once an hour per country.
COUNTRY_ALERT_MS = 60 * 60 * 1000
#: How often to try the mail server when no email goes out. Not more often when it fails,
#: either: some providers lock an account after a few logins with a wrong password.
MAIL_CHECK_MS = 60 * 60 * 1000
MAIL_CHECK_TASK = "auth_mail_check"
KEYS_CHECK_TASK = "auth_oidc_keys"
_CODE_RE = re.compile(rf"[0-9]{{{CODE_DIGITS}}}")

INVITE_REQUIRED = "auth.invite_code_required"
POW_MEMORY = "auth.pow_memory_kib"
POW_ITERATIONS = "auth.pow_iterations"
REGISTRATIONS_PER_HOUR = "auth.registrations_per_hour"
SENDS_PER_ADDRESS = "auth.code_sends_per_address_per_hour"
SMS_DAILY_BUDGET = "auth.sms_daily_budget"
SMS_COUNTRY_PER_HOUR = "auth.sms_country_per_hour"
#: Default proof-of-work difficulty per method, aiming at about 1 s on a mid-range phone
#: and 5 s for a key identity (technical plan): 8 MiB and one pass per try take about
#: 4 ms on a server core, an estimated 15 to 30 ms on such a phone, so 2^5 and 2^8 tries.
#: To be calibrated on real phones.
DEFAULT_DIFFICULTY = {"email": 5, "phone": 5, "google": 5, "apple": 5, "key": 8}

_CONFIG_KEYS = frozenset(
    {
        "login_token_lifetime_ms",
        "identity_key",
        "identity_key_path",
        "admin_link_key",
        "admin_link_key_path",
        "email",
        "operator_email",
        "sms",
        "updates",
        *oidc.PROVIDERS,
    }
)


def registration_tunable(method: str) -> str:
    return f"auth.registration_{method}"


def difficulty_tunable(method: str) -> str:
    return f"auth.pow_difficulty_{method}"


@dataclass(frozen=True)
class AuthConfig:
    login_token_lifetime_ms: int = DEFAULT_TOKEN_LIFETIME_MS
    #: Hashes email addresses, phone numbers, third-party IDs and codes (identities.py).
    identity_key: IdentityKey | None = None
    #: Signs the one-time login links of the admin back end (admin.py).
    admin_link_key: AdminLinkKey | None = None
    email: SmtpConfig | None = None
    #: Whom the server writes to about itself (``hooks.write_to_operator``).
    operator_email: str | None = None
    sms: SmsConfig | None = None
    #: Google and Apple, those configured (oidc.py).
    providers: tuple[oidc.ProviderConfig, ...] = ()
    #: Where to look for a newer version of the server (updates.py).
    updates: UpdatesConfig | None = None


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
    identity_key = _parse_key(raw, "identity_key", IdentityKey)
    admin_link_key = _parse_key(raw, "admin_link_key", AdminLinkKey)
    email = parse_email(raw["email"]) if raw.get("email") is not None else None
    if email is not None and identity_key is None:
        raise ValueError("auth.email needs identity_key: addresses are kept as keyed hashes")
    operator_email = None
    if raw.get("operator_email") is not None:
        operator_email = parse_operator_email(raw["operator_email"])
        if email is None:
            raise ValueError("auth.operator_email needs auth.email: the mail server to write with")
    sms = parse_sms_config(raw["sms"]) if raw.get("sms") is not None else None
    if sms is not None and identity_key is None:
        raise ValueError("auth.sms needs identity_key: numbers are kept as keyed hashes")
    providers = tuple(
        oidc.parse_provider(name, raw[name]) for name in oidc.PROVIDERS if raw.get(name) is not None
    )
    if providers and identity_key is None:
        raise ValueError(
            f"auth.{providers[0].name} needs identity_key: account IDs are kept as keyed hashes"
        )
    updates = parse_updates_config(raw["updates"]) if raw.get("updates") is not None else None
    return AuthConfig(
        login_token_lifetime_ms=lifetime,
        identity_key=identity_key,
        admin_link_key=admin_link_key,
        email=email,
        operator_email=operator_email,
        sms=sms,
        providers=providers,
        updates=updates,
    )


def parse_admin_link_key(raw: Mapping[str, Any]) -> AdminLinkKey | None:
    """Only the admin link key of an ``auth`` section, for the command line (admin_cli)."""
    return _parse_key(raw, "admin_link_key", AdminLinkKey)


def _parse_key[K: SecretKey](raw: Mapping[str, Any], name: str, kind: type[K]) -> K | None:
    """``<name>`` (base64) or ``<name>_path`` (a file holding it), or neither."""
    inline, path = raw.get(name), raw.get(f"{name}_path")
    if inline is not None and path is not None:
        raise ValueError(f"auth: give {name} or {name}_path, not both")
    if path is not None:
        if not isinstance(path, str):
            raise ValueError(f"auth.{name}_path must be a path")
        try:
            inline = Path(path).read_text(encoding="ascii")
        except (OSError, UnicodeDecodeError):
            raise ValueError(f"auth.{name}_path cannot be read") from None
    if inline is None:
        return None
    if not isinstance(inline, str):
        raise ValueError(f"auth.{name} must be base64")
    try:
        return kind.parse(inline)
    except ValueError as e:
        raise ValueError(f"auth.{name}: {e}") from None


class AuthService:
    def __init__(self, ctx: ModuleContext, config: AuthConfig) -> None:
        self.ctx = ctx
        self.config = config
        api = ctx.api
        self.pow = ProofOfWork(ctx.state, ctx.clock_ms, api.defer_to_thread)
        self.nonces = Nonces(api, ctx.clock_ms)
        self.invites = InviteCodes(api, ctx.clock_ms)
        self.keys = keys.KeyStore(api, ctx.clock_ms)
        self.identities = Identities(api, ctx.clock_ms)
        key = config.identity_key
        self.codes = CodeSessions(api, ctx.clock_ms, key) if key is not None else None
        self.mailer: Mailer | None = None
        if config.email is not None:
            self.mailer = SmtpMailer(
                config.email, api.server_name, api.defer_to_thread, ctx.clock_ms
            )
        self.sms: SmsSender | None = None
        if config.sms is not None:
            self.sms = make_sender(config.sms, SynapseHttpSender(api))
        self.sms_budget = SmsBudget(api, ctx.clock_ms)
        self.mails = Outbox(ctx.clock_ms)
        self.texts = Outbox(ctx.clock_ms)
        for provider in config.providers:
            self._require_https(f"{provider.name}.jwks_uri", provider.jwks_uri)
        self.oidc = oidc.OidcVerifier(
            {provider.name: provider for provider in config.providers},
            TimedHttpSender(api, timeout_ms=oidc.FETCH_TIMEOUT_MS, max_bytes=oidc.MAX_JWKS_BYTES),
            ctx.clock_ms,
        )
        self._country_alerts: dict[str, int] = {}
        #: Accounts being created, by the kind and the hash of their identity.
        self._creating: SharedCalls[tuple[str, str], tuple[str, bool]] = SharedCalls()
        self.logouts = Logouts(api, ctx.admin, ctx.clock_ms)
        self.takeovers = Takeovers(api, ctx.admin, self.logouts, ctx.clock_ms, self._idle_ms)
        self.logins = Logins(
            api,
            ctx.service,
            ctx.admin,
            self.takeovers,
            self.logouts,
            ctx.clock_ms,
            config.login_token_lifetime_ms,
        )
        self.login_guard = LoginGuard(self)
        self.admin_sessions = AdminSessionStore(api, ctx.clock_ms, config.admin_link_key)
        self.admin_api = AdminApi(
            router=ctx.router,
            sessions=self.admin_sessions,
            nonces=self.nonces,
            invites=self.invites,
            tunables=ctx.tunables,
            link_key=config.admin_link_key,
            server_name=api.server_name,
            clock_ms=ctx.clock_ms,
            limit=ctx.limiter.check,
            record=ctx.hooks.admin_action,
            login_guards=self.login_guard.guards,
        )
        self.reauth = ReauthFlow(self)
        self.deactivation = Deactivation(self, self.reauth.store)
        self.rotations = Rotations(self)
        if config.updates is not None:
            self._require_https("updates.url", config.updates.url)
        self.updates = Updates(
            api, ctx.clock_ms, config.updates, self.send_mail, config.operator_email
        )

    # -- set-up --------------------------------------------------------------

    def setup(self) -> None:
        self._define_tunables()
        router, ctx = self.ctx.router, self.ctx
        none, user = Access.NONE, Access.USER
        for method, path, handler, access in (
            ("POST", "/auth/challenge", self.create_challenge, none),
            ("POST", "/auth/email/start", self.start_email, none),
            ("POST", "/auth/email/verify", self.verify_email, none),
            ("POST", "/auth/phone/start", self.start_phone, none),
            ("POST", "/auth/phone/verify", self.verify_phone, none),
            ("POST", "/auth/key/challenge", self.create_key_challenge, none),
            ("POST", "/auth/key/verify", self.verify_key, none),
            ("POST", "/auth/oidc/nonce", self.create_oidc_nonce, none),
            ("POST", "/auth/oidc/google", self.verify_google, none),
            ("POST", "/auth/oidc/apple", self.verify_apple, none),
            ("POST", "/auth/takeover/progress", self.takeover_progress, user),
            ("POST", "/auth/takeover/complete", self.takeover_complete, user),
            ("GET", "/auth/takeover/status", self.takeover_status, user),
        ):
            router.add(Group.CLIENT, method, path, handler, access=access, owner=OWNER)
        self.admin_api.setup()
        self.reauth.setup()
        self.login_guard.setup()
        self.deactivation.setup()
        self.rotations.setup()
        self.updates.setup(router, ctx.tasks)
        self.logins.register_callbacks()
        ctx.api.register_account_validity_callbacks(on_user_login=self.on_user_login)
        ctx.api.register_password_auth_provider_callbacks(on_logged_out=self.on_logged_out)
        registry.provide(ctx.api, registry.LOGIN_ISSUER, self.logins)
        if self.config.operator_email is not None:
            ctx.hooks.write_to_operator.register(OWNER, self.write_to_operator)
        ctx.hooks.own_data.register(OWNER, OwnLogins(ctx.api))
        ctx.server_info.provide("registration", self.registration_info, owner=OWNER)
        ctx.tasks.every("auth_sweep", SWEEP_INTERVAL_MS, self.sweep)
        if self.mailer is not None:
            ctx.deliveries.mail = self.mails
            ctx.tasks.every(MAIL_CHECK_TASK, MAIL_CHECK_MS, self.check_mail)
        if self.sms is not None:
            ctx.deliveries.sms = self.texts
            ctx.deliveries.sms_day = lambda: self.sms_budget.today(
                int(self._tunable(SMS_DAILY_BUDGET))
            )
        if self.oidc.providers:
            ctx.deliveries.oidc = self.oidc.keys
            ctx.tasks.every(KEYS_CHECK_TASK, oidc.KEYS_CHECK_MS, self.oidc.renew_keys)

    def _require_https(self, option: str, url: str) -> None:
        if url.startswith("http://") and not _is_dev_server(self.ctx.api.server_name):
            raise ValueError(
                f"auth.{option} must be https:// (http:// only on development servers)"
            )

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
            SENDS_PER_ADDRESS,
            DEFAULT_SENDS_PER_ADDRESS,
            doc="同一个地址（IPv6 按 /64）每小时最多能让服务器发出的验证码条数，邮件和短信分开计",
            minimum=1,
            maximum=100_000,
        )
        define(
            SMS_DAILY_BUDGET,
            200,
            doc="每天（按 UTC 计）最多发出的短信验证码条数。用完后停发并记一条错误日志，"
            "0 点（UTC）恢复",
            minimum=0,
            maximum=10_000_000,
        )
        define(
            SMS_COUNTRY_PER_HOUR,
            60,
            doc="发往同一个国家或地区的短信验证码每小时最多的条数。全部停发请把每日预算设为 0",
            minimum=1,
            maximum=1_000_000,
        )
        define(
            IDLE_TUNABLE,
            DEFAULT_IDLE_MINUTES,
            doc="接管中的新设备连续这么多分钟没有报告进展就被下线",
            minimum=1,
            maximum=24 * 60,
        )

    async def start(self) -> None:
        """Refuse an identity key other than the one the stored identities were made with."""
        if self.config.identity_key is not None:
            await self.identities.check_key(self.config.identity_key)
        await self.sms_budget.load()

    async def on_user_login(
        self, user_id: str, auth_provider_type: str | None, auth_provider_id: str | None
    ) -> None:
        """Synapse's ``on_user_login``: the device of a login is there, and nobody has its
        token yet. What was ended since the login check let it through goes now, however
        long Synapse took: it looks at the account before the check, and not again."""
        info = await self.ctx.api.get_userinfo_by_id(user_id)
        if info is not None and info.is_deactivated:
            logger.info("refused a login whose account was deactivated meanwhile")
            await self.logouts.log_out_everything(user_id)
            raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
        await self.logouts.catch_up(user_id)
        await self.rotations.catch_up(user_id)

    async def on_logged_out(self, user_id: str, device_id: str | None, access_token: str) -> None:
        """Synapse's ``on_logged_out``: a device of the account logged out. End a pending
        takeover whose new device it was (``takeover.py``), so the old device stops showing
        it without waiting for the deadline. The access token is not kept."""
        if device_id is not None:
            await self.takeovers.device_logged_out(user_id, device_id)

    async def write_to_operator(self, subject: str, text: str) -> None:
        """``hooks.write_to_operator``, with ``auth.operator_email`` only."""
        address = self.config.operator_email
        if address is None:  # not registered then
            raise DeliveryFailedError()
        await self.send_mail(Mail(address, subject, text))

    async def check_mail(self) -> None:
        """Every hour (``MAIL_CHECK_MS``), unless the mail server has just taken an email."""
        worked_ts = self.mails.now.worked_ts
        if worked_ts is not None and self.ctx.clock_ms() - worked_ts < MAIL_CHECK_MS // 2:
            return
        try:
            await self._mailer().check()
        except DeliveryFailedError as e:
            self.mails.failed(e.step or CONNECT, e.detail)
        else:
            self.mails.logged_in()

    async def sweep(self) -> None:
        """Every part by itself: one that keeps failing must not stop the others."""
        parts: list[tuple[str, Callable[[], Awaitable[Any]]]] = [
            ("logins", self.logins.sweep),
            ("nonces", self.nonces.sweep),
            ("takeovers", self.takeovers.sweep),
            ("logouts", self.logouts.sweep),
            ("admin sessions", self.admin_sessions.sweep),
            ("second verifications", self.reauth.store.sweep),
            ("deactivations", self.deactivation.sweep),
            ("key rotations", self.rotations.sweep),
            ("SMS budget", self.sms_budget.sweep),
        ]
        if self.codes is not None:
            parts.append(("codes", self.codes.sweep))
        for name, part in parts:
            try:
                await part()
            except Exception:
                logger.exception("sweeping the %s failed; the next round tries again", name)

    # -- what is switched on ----------------------------------------------------

    def _tunable(self, key: str) -> Any:
        return self.ctx.tunables.get(key)

    def _idle_ms(self) -> int:
        return int(self._tunable(IDLE_TUNABLE)) * 60 * 1000

    def available(self, method: str) -> bool:
        """Whether the method works at all here: existing accounts can log in with it."""
        if method == "key":
            return True
        if method == "email":
            return self.mailer is not None and self.codes is not None
        if method == "phone":
            return self.sms is not None and self.codes is not None
        if method in oidc.PROVIDERS:
            return method in self.oidc.providers and self.config.identity_key is not None
        return False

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

    def require_available(self, method: str) -> None:
        if not self.available(method):
            raise UsirError(USIR_AUTH_METHOD_DISABLED, method=method)

    # -- registration ---------------------------------------------------------------

    async def admit_registration(
        self,
        call: Call,
        method: str,
        invite_given: Any,
        challenge: Any,
        *,
        needs_challenge: bool = True,
    ) -> str | None:
        """Every rule about a new account, or its refusal; returns the invite code to take.

        The proof of who registers is used up only after this, so that it can be sent again
        with what was missing or wrong. The solved puzzle is used up here, as the last thing.
        """
        if not self.registration_open(method):
            raise UsirError(USIR_AUTH_METHOD_DISABLED, method=method)
        invite = None
        if invite_given is not None:
            invite = await self.invites.check(invite_given)
        elif self._tunable(INVITE_REQUIRED):
            raise UsirError(USIR_AUTH_INVITE_CODE_REQUIRED)
        if needs_challenge and challenge is None:
            raise UsirError(USIR_AUTH_CHALLENGE_REQUIRED)
        per_hour = int(self._tunable(REGISTRATIONS_PER_HOUR))
        await self.ctx.limiter.check(
            "auth.register", call.client_address, Limit(per_second=per_hour / 3600, burst=per_hour)
        )
        if needs_challenge:
            await self.pow.verify(challenge, method, self.pow_params(method))
        return invite

    # -- proof of work ----------------------------------------------------------------

    async def create_challenge(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        method = payload.choice(body, "method", METHODS)
        await self.ctx.limiter.check("auth.challenge", call.client_address, CHALLENGE_LIMIT)
        self.require_available(method)
        return 200, self.pow.issue(method, self.pow_params(method), CHALLENGE_TTL_MS)

    # -- email and SMS codes ----------------------------------------------------------

    async def start_email(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        raw = payload.string(body, "address", required=True, max_length=320)
        invite_given = payload.string(body, "invite_code", max_length=64)
        await self.ctx.limiter.check("auth.code", call.client_address, CODE_REQUEST_LIMIT)
        self.require_available("email")
        try:
            address = normalize_email(raw)  # type: ignore[arg-type]
        except ValueError:
            raise payload.invalid("address") from None
        return 200, await self.send_code(
            call, "email", address, body.get("challenge"), invite_given, self._email
        )

    async def _email(self, address: str, code: str) -> None:
        mail = code_mail(
            address, code, minutes=CODE_TTL_MS // 60_000, server_name=self.ctx.api.server_name
        )
        await self.send_mail(mail)

    async def send_mail(self, mail: Mail) -> None:
        await self._noting(self.mails, self._mailer().send(mail))

    @staticmethod
    async def _noting(outbox: Outbox, sending: Awaitable[None]) -> None:
        try:
            await sending
        except DeliveryFailedError as e:
            if e.step is None:
                outbox.refused()
            else:
                outbox.failed(e.step, e.detail)
            raise
        outbox.taken()

    async def start_phone(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        raw = payload.string(body, "address", required=True, max_length=320)
        invite_given = payload.string(body, "invite_code", max_length=64)
        await self.ctx.limiter.check("auth.code", call.client_address, CODE_REQUEST_LIMIT)
        self.require_available("phone")
        number = self.phone_number(raw)  # type: ignore[arg-type]

        async def deliver(to: str, code: str) -> None:
            await self.send_sms(
                code_sms(
                    number, code, minutes=CODE_TTL_MS // 60_000, signature=self.sms_signature()
                )
            )

        return 200, await self.send_code(
            call, "phone", number.e164, body.get("challenge"), invite_given, deliver, number=number
        )

    def phone_number(self, raw: str) -> PhoneNumber:
        try:
            return parse_phone(raw)
        except ValueError:
            raise payload.invalid("address") from None

    def sms_signature(self) -> str:
        if self.config.sms is None:  # available() checks this first
            raise RuntimeError("no SMS configured")
        return self.config.sms.signature

    async def send_sms(self, sms: Sms) -> None:
        if self.sms is None:  # available() checks this first
            raise RuntimeError("no SMS configured")
        await self._noting(self.texts, self.sms.send(sms))

    async def verify_phone(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, (await self._verify_code(call, "phone")).body()

    async def send_code(
        self,
        call: Call,
        kind: str,
        destination: str,
        answer: Any,
        invite_given: str | None,
        deliver: Callable[[str, str], Awaitable[None]],
        *,
        session_kind: str | None = None,
        on_session: Callable[[str, int], Awaitable[None]] | None = None,
        number: PhoneNumber | None = None,
    ) -> dict[str, Any]:
        """Proof of work, sending limits, a new session, the code on its way.

        Answers the same whether ``destination`` has an account or not. The session is
        of ``session_kind`` (default ``kind``); ``on_session`` gets its ID and expiry
        before the code goes out. The second verification uses both (reauth.py). An SMS
        names its ``number``, for the limits per country and the daily budget.
        """
        if answer is None:
            raise UsirError(USIR_AUTH_CHALLENGE_REQUIRED)
        invite = await self.invites.check(invite_given) if invite_given is not None else None
        digest = self.identity_key().digest(kind, destination)
        await self.pow.verify(answer, kind, self.pow_params(kind))
        await self._take_sending(call, kind, digest)
        if number is not None:
            await self._take_sms(number)
        codes = self.code_sessions()
        session_id, code, expires_ts = await codes.create(session_kind or kind, digest, invite)
        if on_session is not None:
            await on_session(session_id, expires_ts)
        try:
            await deliver(destination, code)
        except DeliveryFailedError:
            await codes.discard(session_id)
            raise UsirError(USIR_AUTH_DELIVERY_FAILED) from None
        logger.info("sent a code by %s", kind)
        return {
            "v": 1,
            "session_id": session_id,
            "expires_ts": expires_ts,
            "resend_after_ms": RESEND_AFTER_MS,
        }

    async def _take_sending(self, call: Call, kind: str, digest: str) -> None:
        limiter = self.ctx.limiter
        try:
            per_hour = int(self._tunable(SENDS_PER_ADDRESS))
            limit = Limit(per_second=per_hour / 3600, burst=per_hour)
            await limiter.check(f"auth.{kind}_send", call.client_address, limit)
        except RateLimitedError as e:
            wait_ms = e.retry_after_ms
            raise UsirError(USIR_AUTH_DELIVERY_LIMIT_EXCEEDED, retry_in_ms=wait_ms) from None
        now = self.ctx.clock_ms()
        for window, limit in (("spacing", SEND_SPACING), ("total", SEND_LIMIT_DESTINATION)):
            wait_ms = await self.ctx.state.take(
                f"auth.send:{kind}:{window}:{digest}",
                rate_per_s=limit.per_second,
                burst=limit.burst,
                cost=1,
                now_ms=now,
            )
            if wait_ms:
                raise UsirError(USIR_AUTH_DELIVERY_LIMIT_EXCEEDED, retry_in_ms=wait_ms)
        if kind == "phone":
            wait_ms = await self.ctx.state.take(
                f"auth.send:{kind}:hourly:{digest}",
                rate_per_s=SEND_LIMIT_NUMBER_HOURLY.per_second,
                burst=SEND_LIMIT_NUMBER_HOURLY.burst,
                cost=1,
                now_ms=now,
            )
            if wait_ms:
                raise UsirError(USIR_AUTH_DELIVERY_LIMIT_EXCEEDED, retry_in_ms=wait_ms)

    async def _take_sms(self, number: PhoneNumber) -> None:
        """The limit of the number's country, then the daily budget: what an SMS costs."""
        per_hour = int(self._tunable(SMS_COUNTRY_PER_HOUR))
        now = self.ctx.clock_ms()
        wait_ms = await self.ctx.state.take(
            f"auth.send:phone:country:{number.region}",
            rate_per_s=per_hour / 3600,
            burst=per_hour,
            cost=1,
            now_ms=now,
        )
        if wait_ms:
            if now >= self._country_alerts.get(number.region, 0):
                self._country_alerts[number.region] = now + COUNTRY_ALERT_MS
                logger.warning(
                    "SMS codes to %s reached the limit of %d an hour", number.region, per_hour
                )
            raise UsirError(USIR_AUTH_DELIVERY_LIMIT_EXCEEDED, retry_in_ms=wait_ms)
        wait_ms = await self.sms_budget.take(int(self._tunable(SMS_DAILY_BUDGET)))
        if wait_ms is not None:
            raise UsirError(USIR_AUTH_DELIVERY_LIMIT_EXCEEDED, retry_in_ms=wait_ms)

    async def verify_email(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, (await self._verify_code(call, "email")).body()

    async def _verify_code(self, call: Call, kind: str) -> LoginResult:
        body = call.json()
        payload.version(body)
        session_id = payload.string(body, "session_id", required=True, max_length=64)
        code = payload.string(body, "code", required=True, max_length=CODE_DIGITS)
        if _CODE_RE.fullmatch(code) is None:  # type: ignore[arg-type]
            raise payload.invalid("code")
        passphrase = payload.passphrase(body, "login_guard")
        await self.ctx.limiter.check("auth.code_verify", call.client_address, CODE_VERIFY_LIMIT)
        self.require_available(kind)
        codes = self.code_sessions()
        session = await codes.attempt(session_id, kind, code)  # type: ignore[arg-type]

        async def check_owner(owner: str) -> None:
            await self.login_guard.check(owner, passphrase, call.client_address)

        return await self._log_in_identity(
            call,
            kind,
            session.digest,
            session.invite_code,
            lambda: codes.consume(session),
            check_owner=check_owner,
        )

    # -- identities: email, phone, Google, Apple ------------------------------------------

    async def _log_in_identity(
        self,
        call: Call,
        kind: str,
        digest: str,
        invite_given: str | None,
        consume: Callable[[], Awaitable[None]],
        *,
        check_owner: Callable[[str], Awaitable[None]] | None = None,
        needs_challenge: bool = False,
        challenge: Any = None,
    ) -> LoginResult:
        """Log in to the identity's account, or register one; ``consume`` ends the proof.

        ``consume`` runs only once every rule allowed the login, so a refusal (method
        switched off, invite code, registration limit) leaves the proof usable.
        ``check_owner`` refuses a login to an account for reasons of the account's own
        (the login passphrase).
        ``needs_challenge``: a registration also needs the solved puzzle ``challenge``
        (Google and Apple; email and phone solved theirs before the code was sent).
        """
        api = self.ctx.api
        owner = await self.identities.owner(kind, digest)
        if owner is not None:
            info = await api.get_userinfo_by_id(owner)
            if info is not None:
                if info.is_deactivated:
                    raise SynapseError(
                        403, "This account has been deactivated", Codes.USER_DEACTIVATED
                    )
                if check_owner is not None:
                    await check_owner(owner)
                await consume()
                return await self.logins.issue(owner, kind=kind, new_account=False)
            # Bound, but the account was never created: an interrupted registration,
            # finished below under the same ID.
        invite = await self.admit_registration(
            call, kind, invite_given, challenge, needs_challenge=needs_challenge
        )
        await consume()
        if invite is not None:
            await self.invites.take(invite)
        # Two requests can get here at the same moment. The account is created once, and
        # new to one of them.
        first = not self._creating.running((kind, digest))
        try:
            user_id, created = await self._creating.run(
                (kind, digest), lambda: self._create_account(kind, digest, owner)
            )
            created = created and first
        except BaseException:
            if invite is not None:
                await self.invites.give_back(invite)
            raise
        if not created and invite is not None:
            await self.invites.give_back(invite)
        return await self.logins.issue(user_id, kind=kind, new_account=created)

    async def _create_account(self, kind: str, digest: str, owner: str | None) -> tuple[str, bool]:
        """A random account ID bound to the identity; False when the account exists by
        now. One call at a time for an identity (``_creating``).

        ``owner`` is an ID the identity was bound to by an interrupted registration.
        """
        api = self.ctx.api
        fresh = None
        if owner is None:
            fresh = api.get_qualified_user_id(regular_localpart())
            owner = await self.identities.claim(kind, digest, fresh)
        try:
            # Empty name, not the account ID: Synapse falls back to the localpart only when
            # the display name is None (handlers/register.py), and R07-30 keeps the account
            # ID off other members' screens. A key identity starts with no name or avatar.
            await api.register_user(_localpart(owner), displayname="")
        except BaseException as e:
            if owner == fresh:
                # Also when the random ID is taken: it is someone else's, never log in to it.
                await self.identities.release(kind, digest, owner)
            elif isinstance(e, SynapseError) and e.errcode == Codes.USER_IN_USE:
                return owner, False  # another request was first
            raise
        logger.info("registered an account, verified by %s", kind)
        return owner, True

    def identity_key(self) -> IdentityKey:
        if self.config.identity_key is None:  # available() checks this first
            raise RuntimeError("no identity key configured")
        return self.config.identity_key

    def code_sessions(self) -> CodeSessions:
        if self.codes is None:
            raise RuntimeError("no identity key configured")
        return self.codes

    def _mailer(self) -> Mailer:
        if self.mailer is None:
            raise RuntimeError("no email configured")
        return self.mailer

    # -- Google and Apple --------------------------------------------------------------

    async def create_oidc_nonce(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        provider = payload.choice(body, "provider", oidc.PROVIDERS)
        await self.ctx.limiter.check("auth.oidc", call.client_address, OIDC_LIMIT)
        self.require_available(provider)
        nonce, expires_ts = await self.nonces.issue(
            oidc.nonce_purpose(provider), oidc.SERVER_NONCE_TTL_MS
        )
        return 200, {"v": 1, "server_nonce": b64url(nonce), "expires_ts": expires_ts}

    async def verify_google(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, (await self._verify_oidc(call, "google")).body()

    async def verify_apple(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, (await self._verify_oidc(call, "apple")).body()

    async def _verify_oidc(self, call: Call, provider: str) -> LoginResult:
        body = call.json()
        payload.version(body)
        await self.ctx.limiter.check("auth.oidc", call.client_address, OIDC_LIMIT)
        self.require_available(provider)
        text = payload.string(body, "id_token", required=True, max_length=oidc.MAX_TOKEN_CHARS)
        server_nonce = payload.b64url_field(body, "server_nonce", length=oidc.SERVER_NONCE_BYTES)
        token = await self.check_id_token(provider, text)  # type: ignore[arg-type]
        purpose = oidc.nonce_purpose(provider)
        expected = oidc.oidc_nonce(server_nonce, self.ctx.api.server_name).encode("ascii")
        if (
            token.nonce is None
            or not hmac.compare_digest(token.nonce.encode("utf-8"), expected)
            or not await self.nonces.is_valid(purpose, server_nonce)
        ):
            raise UsirError(USIR_AUTH_OIDC_NONCE_MISMATCH)

        async def consume() -> None:
            if not await self.nonces.consume(purpose, server_nonce):
                raise UsirError(USIR_AUTH_OIDC_NONCE_MISMATCH, "server nonce used meanwhile")

        return await self._log_in_identity(
            call,
            provider,
            self.identity_key().digest(provider, token.subject),
            body.get("invite_code"),
            consume,
            needs_challenge=True,
            challenge=body.get("challenge"),
        )

    async def check_id_token(self, provider: str, text: str) -> oidc.IdToken:
        """A checked identity token, or ``USIR_AUTH_OIDC_TOKEN_INVALID``; 502 without keys."""
        try:
            return await self.oidc.check(provider, text)
        except oidc.TokenError as e:
            raise UsirError(USIR_AUTH_OIDC_TOKEN_INVALID, f"identity token: {e.reason}") from None
        except oidc.KeysUnavailableError:
            raise SynapseError(
                502, f"the {provider} signing keys are unavailable", Codes.UNKNOWN
            ) from None

    # -- key identities --------------------------------------------------------------

    async def create_key_challenge(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        payload.user_id(body)
        await self.ctx.limiter.check("auth.key", call.client_address, KEY_LIMIT)
        self.require_available("key")
        nonce, expires_ts = await self.nonces.issue(keys.CHALLENGE_PURPOSE, keys.CHALLENGE_TTL_MS)
        return 200, {"v": 1, "challenge": b64url(nonce), "expires_ts": expires_ts}

    async def verify_key(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        await self.ctx.limiter.check("auth.key", call.client_address, KEY_LIMIT)
        self.require_available("key")
        public_key = payload.b64url_field(body, "public_key", length=32)
        claimed = payload.user_id(body)
        # Recovery never registers (identity.md "恢复"): a key no account has had is
        # answered as such, after the signature and the challenge.
        login_only = payload.flag(body, "login_only")
        api = self.ctx.api
        login = keys.check_signature(
            body.get("signature"), public_key, api.server_name, self.ctx.clock_ms()
        )
        derived = api.get_qualified_user_id(key_localpart(public_key))
        if claimed is not None:
            user_id = claimed
        else:
            # A key the server has recorded stays with its account: after a rotation the
            # current key no longer derives the account ID, and an old key never registers.
            owner = await self.keys.owner_of(public_key)
            user_id = derived if owner is None else owner[0]
        account = await self.keys.account(user_id)
        registering = False
        if account is None:
            if user_id != derived:
                # Not the root key of this account ID, or an account that is not ours.
                raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "no such key identity")
            owner = await self.keys.owner_of(public_key)
            if owner is not None and owner[0] != user_id:
                # Another account rotated to this key: it logs in there and registers
                # nothing here.
                raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "the key of another account")
            info = await api.get_userinfo_by_id(user_id)
            if info is not None and info.is_deactivated:
                raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
            # An account without its key row was created by an interrupted registration:
            # the signature proves the root key, and the ID belongs to that key alone.
            registering = info is None
            if registering and login_only:
                if not await self.nonces.consume(keys.CHALLENGE_PURPOSE, login.challenge):
                    keys.refuse("wrong_challenge")
                raise UsirError(USIR_AUTH_KEY_NOT_REGISTERED)
        elif account.current_key != public_key:
            owner = await self.keys.owner_of(public_key)
            if owner is not None and owner[0] == user_id:
                raise UsirError(USIR_AUTH_KEY_SUPERSEDED)
            raise UsirError(USIR_AUTH_KEY_SIGNATURE_INVALID, "not this account's key")
        else:
            # Deactivation drops the keys; an operator's deactivation leaves them.
            info = await api.get_userinfo_by_id(user_id)
            if info is not None and info.is_deactivated:
                raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
        invite = None
        if registering:
            # Before the puzzle is spent on a signature that no longer counts.
            if not await self.nonces.is_valid(keys.CHALLENGE_PURPOSE, login.challenge):
                keys.refuse("wrong_challenge")
            invite = await self.admit_registration(
                call, "key", body.get("invite_code"), body.get("challenge")
            )
        if not await self.nonces.consume(keys.CHALLENGE_PURPOSE, login.challenge):
            keys.refuse("wrong_challenge")  # unknown, used or expired
        if registering:
            if invite is not None:
                await self.invites.take(invite)
            try:
                user_id = await api.register_user(key_localpart(public_key), displayname="")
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
        result = await self.logins.issue(
            user_id,
            kind="key",
            new_account=registering,
            key_position=0 if account is None else account.position,
        )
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


def _is_dev_server(server_name: str) -> bool:
    """Under the reserved development domain (contracts/constants.yaml)."""
    host = server_name.lower().rsplit(":", 1)[0] if "]" not in server_name else ""
    return host == constants.DEV_DOMAIN or host.endswith("." + constants.DEV_DOMAIN)


def _localpart(user_id: str) -> str:
    return user_id[1:].split(":", 1)[0]


def _me(call: Call) -> str:
    if call.user_id is None:  # the router authenticates Access.USER routes
        raise RuntimeError("user route without a user")
    return call.user_id
