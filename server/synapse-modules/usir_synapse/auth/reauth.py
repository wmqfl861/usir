# SPDX-License-Identifier: AGPL-3.0-only
"""Second verification: a short-lived credential for one sensitive action.

Deactivating the account, removing a device, resetting the encryption identity and
changing or removing the login passphrase need the owner to verify once more with a login
method (C3, contracts/http/client-auth.yaml):

- ``POST /auth/reauth/start`` names the purpose and the method, and as they need, the
  account, the Matrix UIA session, the email address or phone number and a solved
  puzzle. It answers a ``reauth_id``.
- ``POST /auth/reauth/verify`` takes the code or the key signature and answers the
  credential: 32 random bytes, valid for 10 minutes, usable once, for one account and
  one purpose, and for ``matrix_uia`` for one UIA session.

The purposes:

- ``matrix_uia``: Matrix user-interactive auth, which Synapse asks for before
  ``DELETE /devices/{id}``, ``POST /delete_devices`` and ``POST /keys/device_signing/upload``.
  The module registers the auth type ``org.usir.reauth`` with the fields ``credential``
  and ``session``; the stage passes with the credential of the account in
  ``identifier`` and of that UIA session. Synapse lists only the types that can pass
  for an account; with password login switched off (the baseline), that is this one.
- ``deactivate``: ``POST /auth/deactivate`` (deactivate.py), which needs no device, so
  the website can call it too. An account with a login passphrase (login_guard.py) also
  needs that at verify: a code alone must not delete an account it cannot log in to. The
  other purposes do not ask for it, because their credentials are of use only to a
  logged-in device.
- ``login_guard``: ``PUT`` and ``DELETE /auth/login_guard`` of an account that has a login
  passphrase, by email or SMS code only: other accounts have none.

Email and phone: the start request carries the address or the number, because the
server keeps only its keyed hash and could not write to the account otherwise. It needs
a solved puzzle for that method, and the sending limits of login codes apply, counted
together with them (for SMS also the limit per country and the daily budget). As at
login, a code goes to whatever address or number is given, so the answer tells nobody
which account it belongs to; verify then checks that it belongs to the account named
at the start, or for deactivation without one, finds the account by it
(``USIR_AUTH_REAUTH_WRONG_ACCOUNT`` otherwise). The email or SMS says what the code
confirms. The code lives in the code sessions with the kind ``reauth_email`` or
``reauth_phone``, which the login endpoints never take, so a second-verification code
cannot log in.

Key: the start request names the account, and the app signs a second-verification
object (``usir:key-reauth:v1``, keys.py) with the account's current key: this server's
name, the ``reauth_id`` and the purpose of the start. It is no login signature, and a
login signature is none of these: their ``ctx`` differ. Login challenges are in another
table besides (nonces.py).

Google and Apple: the app asks the provider for an ID token whose nonce is made from the
``reauth_id`` and this server's name with the label of a second verification
(``oidc.reauth_nonce``, C7's oidc-nonce.md), never a login nonce. verify checks the
token as a login does, then that its ``sub`` is the account's: named at the start, or
for deactivation without one, the account of that Google or Apple account
(``USIR_AUTH_REAUTH_WRONG_ACCOUNT`` otherwise, which ends the verification).

A credential never logs in: Synapse's login check refuses every login the module did
not grant (logins.py), ``org.usir.reauth`` included.

Stored: the SHA-256 of reauth IDs, credentials and UIA session IDs, never the values.
"""

from __future__ import annotations

import contextlib
import hashlib
import hmac
import logging
import re
import secrets
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.auth import keys, oidc, payload
from usir_synapse.auth.codes import CODE_DIGITS, CODE_TTL_MS
from usir_synapse.auth.identities import normalize_email
from usir_synapse.auth.mail import reauth_mail
from usir_synapse.auth.pow import METHODS as ALL_METHODS
from usir_synapse.auth.sms import reauth_sms
from usir_synapse.common.error_codes import (
    USIR_AUTH_CODE_EXPIRED,
    USIR_AUTH_KEY_SUPERSEDED,
    USIR_AUTH_METHOD_DISABLED,
    USIR_AUTH_OIDC_NONCE_MISMATCH,
    USIR_AUTH_REAUTH_WRONG_ACCOUNT,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.common.signing import b64url, b64url_decode

if TYPE_CHECKING:
    from usir_synapse.auth.service import AuthService

logger = logging.getLogger(__name__)

OWNER = "wp1"
#: The Matrix auth type, and the fields Synapse hands its checker besides the identifier.
UIA_TYPE = "org.usir.reauth"
UIA_FIELDS = ("credential", "session")
#: The methods that can verify again: all the login methods.
METHODS = ("email", "phone", "key", "google", "apple")
#: Kind of the code sessions of a second verification (codes.py).
CODE_KINDS = {"email": "reauth_email", "phone": "reauth_phone"}
#: The purposes, each with the methods that verify for it.
PURPOSES = {"matrix_uia": METHODS, "deactivate": METHODS, "login_guard": tuple(CODE_KINDS)}
ID_BYTES = 32
CREDENTIAL_BYTES = 32
KEY_TTL_MS = keys.CHALLENGE_TTL_MS
#: Google and Apple: as long as a login's server nonce, for the web flow's sake.
OIDC_TTL_MS = oidc.SERVER_NONCE_TTL_MS
CREDENTIAL_TTL_MS = 10 * 60 * 1000
#: Per client address. Starting costs a puzzle as well for an email or SMS; verifying is
#: also limited to five codes per session.
START_LIMIT = Limit(per_second=0.5, burst=20)
VERIFY_LIMIT = Limit(per_second=0.2, burst=10)
_CODE_RE = re.compile(rf"[0-9]{{{CODE_DIGITS}}}")


def _hash(label: bytes, value: str) -> str:
    return hashlib.sha256(label + b"\x00" + value.encode("utf-8")).hexdigest()


def reauth_hash(reauth_id: str) -> str:
    return _hash(b"usir:reauth:v1", reauth_id)


def credential_hash(credential: str) -> str:
    return _hash(b"usir:reauth-credential:v1", credential)


def uia_hash(session: str) -> str:
    return _hash(b"usir:reauth-uia:v1", session)


@dataclass(frozen=True)
class Pending:
    method: str
    purpose: str
    user_id: str | None
    uia_hash: str | None
    expires_ts: int


@dataclass(frozen=True)
class Credential:
    credential_hash: str
    user_id: str
    purpose: str
    uia_hash: str | None
    expires_ts: int


class Reauths:
    """Second verifications in progress and the credentials they gave."""

    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def begin(
        self,
        reauth_id: str,
        method: str,
        purpose: str,
        user_id: str | None,
        uia_session: str | None,
        expires_ts: int,
    ) -> None:
        await self._db.run_db_interaction(
            "usir_auth_reauth_begin",
            _begin_txn,
            reauth_hash(reauth_id),
            method,
            purpose,
            user_id,
            None if uia_session is None else uia_hash(uia_session),
            expires_ts,
        )

    async def pending(self, reauth_id: str) -> Pending | None:
        return await self._db.run_db_interaction(
            "usir_auth_reauth_pending", _pending_txn, reauth_hash(reauth_id), self._clock_ms()
        )

    async def finish(self, reauth_id: str) -> bool:
        """End a verification in progress; True exactly once, before it expires."""
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_reauth_finish", _finish_txn, reauth_hash(reauth_id), self._clock_ms()
            )
        )

    async def issue(
        self, user_id: str, purpose: str, uia: str | None, *, key_position: int | None = None
    ) -> tuple[str, int]:
        """A new credential (``uia`` is a hashed UIA session); returns it and its expiry.

        ``key_position``: the position of the key that signed; refused with
        ``USIR_AUTH_KEY_SUPERSEDED`` if a rotation made another key current meanwhile.
        """
        credential = b64url(secrets.token_bytes(CREDENTIAL_BYTES))
        expires_ts = self._clock_ms() + CREDENTIAL_TTL_MS
        held = Credential(credential_hash(credential), user_id, purpose, uia, expires_ts)
        issued = await self._db.run_db_interaction(
            "usir_auth_reauth_issue", _issue_new_txn, held, key_position
        )
        if not issued:
            raise UsirError(USIR_AUTH_KEY_SUPERSEDED, "the key was rotated meanwhile")
        return credential, expires_ts

    async def held(self, credential: str, purpose: str) -> Credential | None:
        """The valid credential for ``purpose``, without using it up."""
        return await self._db.run_db_interaction(
            "usir_auth_reauth_held",
            _held_txn,
            credential_hash(credential),
            purpose,
            self._clock_ms(),
        )

    async def use(self, credential: str, purpose: str, user_id: str, uia: str | None) -> bool:
        """Use the credential up; True exactly once, and only for that account and use."""
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_reauth_use",
                use_credential_txn,
                credential_hash(credential),
                purpose,
                user_id,
                uia,
                self._clock_ms(),
            )
        )

    async def restore(self, held: Credential) -> None:
        """Give a used credential back, when what it was used for failed."""
        await self._db.run_db_interaction("usir_auth_reauth_restore", _issue_txn, held)

    async def forget_user(self, user_id: str) -> None:
        await self._db.run_db_interaction("usir_auth_reauth_forget", forget_reauth_txn, user_id)

    async def sweep(self) -> int:
        return int(
            await self._db.run_db_interaction(
                "usir_auth_reauth_sweep", _sweep_txn, self._clock_ms()
            )
        )


class ReauthFlow:
    """The endpoints of the second verification and the Matrix auth checker."""

    def __init__(self, service: AuthService) -> None:
        self.service = service
        self.ctx = service.ctx
        self.store = Reauths(self.ctx.api, self.ctx.clock_ms)

    def setup(self) -> None:
        router = self.ctx.router
        for path, handler in (
            ("/auth/reauth/start", self.start),
            ("/auth/reauth/verify", self.verify),
        ):
            router.add(Group.CLIENT, "POST", path, handler, access=Access.NONE, owner=OWNER)
        self.ctx.api.register_password_auth_provider_callbacks(
            auth_checkers={(UIA_TYPE, UIA_FIELDS): self.check_uia}
        )

    # -- start ---------------------------------------------------------------------------

    async def start(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        purpose = payload.choice(body, "purpose", PURPOSES)
        method = payload.choice(body, "method", ALL_METHODS)
        user_id = payload.user_id(body)
        uia_session = payload.string(body, "uia_session", max_length=255)
        if purpose == "matrix_uia":
            if uia_session is None:
                raise payload.missing("uia_session")
        elif uia_session is not None:
            raise payload.invalid("uia_session")
        if user_id is None and purpose != "deactivate":
            raise payload.missing("user_id")
        if method not in PURPOSES[purpose]:
            raise payload.invalid("method")
        if user_id is not None and not self.ctx.api.is_mine(user_id):
            raise payload.invalid("user_id")
        await self.ctx.limiter.check("auth.reauth", call.client_address, START_LIMIT)
        if method not in METHODS:
            raise UsirError(USIR_AUTH_METHOD_DISABLED, method=method)
        self.service.require_available(method)
        if method in ("key", *oidc.PROVIDERS):
            if method == "key" and user_id is None:
                raise payload.missing("user_id")
            reauth_id = b64url(secrets.token_bytes(ID_BYTES))
            ttl_ms = KEY_TTL_MS if method == "key" else OIDC_TTL_MS
            expires_ts = self.ctx.clock_ms() + ttl_ms
            await self.store.begin(reauth_id, method, purpose, user_id, uia_session, expires_ts)
            return 200, {"v": 1, "reauth_id": reauth_id, "method": method, "expires_ts": expires_ts}
        raw = payload.string(body, "address", required=True, max_length=320)
        number = self.service.phone_number(raw) if method == "phone" else None  # type: ignore[arg-type]
        if number is not None:
            destination = number.e164
        else:
            try:
                destination = normalize_email(raw)  # type: ignore[arg-type]
            except ValueError:
                raise payload.invalid("address") from None
        minutes = CODE_TTL_MS // 60_000

        async def begin(session_id: str, expires_ts: int) -> None:
            await self.store.begin(session_id, method, purpose, user_id, uia_session, expires_ts)

        async def deliver(to: str, code: str) -> None:
            if number is not None:
                signature = self.service.sms_signature()
                sms = reauth_sms(
                    number, code, purpose=purpose, minutes=minutes, signature=signature
                )
                await self.service.send_sms(sms)
                return
            mail = reauth_mail(
                to, code, purpose=purpose, minutes=minutes, server_name=self.ctx.api.server_name
            )
            await self.service.send_mail(mail)

        sent = await self.service.send_code(
            call,
            method,
            destination,
            body.get("challenge"),
            None,
            deliver,
            session_kind=CODE_KINDS[method],
            on_session=begin,
            number=number,
        )
        return 200, {
            "v": 1,
            "reauth_id": sent["session_id"],
            "method": method,
            "expires_ts": sent["expires_ts"],
            "resend_after_ms": sent["resend_after_ms"],
        }

    # -- verify --------------------------------------------------------------------------

    async def verify(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        reauth_id = payload.string(body, "reauth_id", required=True, max_length=64)
        await self.ctx.limiter.check("auth.reauth_verify", call.client_address, VERIFY_LIMIT)
        pending = await self.store.pending(reauth_id)  # type: ignore[arg-type]
        if pending is None:
            # Unknown, used or expired: answered as the method of the request would be.
            if body.get("signature") is not None:
                keys.refuse("wrong_reauth_id")
            if body.get("id_token") is not None:
                raise UsirError(USIR_AUTH_OIDC_NONCE_MISMATCH, "reauth_id unknown, used or expired")
            raise UsirError(USIR_AUTH_CODE_EXPIRED)
        self.service.require_available(pending.method)
        key_position = None
        if pending.method == "key":
            user_id, key_position = await self._check_key(body, reauth_id, pending)  # type: ignore[arg-type]
        elif pending.method in oidc.PROVIDERS:
            user_id = await self._check_oidc(body, reauth_id, pending)  # type: ignore[arg-type]
        else:
            user_id = await self._check_code(call, body, reauth_id, pending)  # type: ignore[arg-type]
        credential, expires_ts = await self.store.issue(
            user_id, pending.purpose, pending.uia_hash, key_position=key_position
        )
        logger.info("second verification by %s for %s", pending.method, pending.purpose)
        return 200, {"v": 1, "credential": credential, "expires_ts": expires_ts, "user_id": user_id}

    async def _check_code(
        self, call: Call, body: dict[str, Any], reauth_id: str, pending: Pending
    ) -> str:
        code = payload.string(body, "code", required=True, max_length=CODE_DIGITS)
        if _CODE_RE.fullmatch(code) is None:  # type: ignore[arg-type]
            raise payload.invalid("code")
        passphrase = payload.passphrase(body, "login_guard")
        codes = self.service.code_sessions()
        session = await codes.attempt(reauth_id, CODE_KINDS[pending.method], code)  # type: ignore[arg-type]
        owner = await self.service.identities.owner(pending.method, session.digest)
        info = None if owner is None else await self.ctx.api.get_userinfo_by_id(owner)
        if info is None or owner != (pending.user_id or owner):
            # The address is not the account's: this verification can never succeed.
            with contextlib.suppress(UsirError):
                await codes.consume(session)
            await self.store.finish(reauth_id)
            raise UsirError(USIR_AUTH_REAUTH_WRONG_ACCOUNT)
        if info.is_deactivated:
            raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
        if pending.purpose == "deactivate":
            await self.service.login_guard.check(str(owner), passphrase, call.client_address)
        await codes.consume(session)
        if not await self.store.finish(reauth_id):
            raise UsirError(USIR_AUTH_CODE_EXPIRED)
        return str(owner)

    async def _check_key(
        self, body: dict[str, Any], reauth_id: str, pending: Pending
    ) -> tuple[str, int]:
        """The account and the position of the key that signed."""
        api = self.ctx.api
        user_id = pending.user_id
        account = None if user_id is None else await self.service.keys.account(user_id)
        if account is None:
            # Not a key identity: no key of this account can sign.
            keys.refuse("bad_signature")
        keys.check_reauth_signature(
            body.get("signature"),
            account.current_key,
            api.server_name,
            reauth_id=reauth_id,
            purpose=pending.purpose,
            now_ms=self.ctx.clock_ms(),
        )
        info = await api.get_userinfo_by_id(account.user_id)
        if info is None:
            keys.refuse("bad_signature")
        if info.is_deactivated:
            raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
        if not await self.store.finish(reauth_id):
            keys.refuse("wrong_reauth_id")  # used meanwhile
        return account.user_id, account.position

    async def _check_oidc(self, body: dict[str, Any], reauth_id: str, pending: Pending) -> str:
        provider = pending.method
        text = payload.string(body, "id_token", required=True, max_length=oidc.MAX_TOKEN_CHARS)
        token = await self.service.check_id_token(provider, text)  # type: ignore[arg-type]
        expected = oidc.reauth_nonce(b64url_decode(reauth_id), self.ctx.api.server_name)
        if token.nonce is None or not hmac.compare_digest(
            token.nonce.encode("utf-8"), expected.encode("ascii")
        ):
            raise UsirError(USIR_AUTH_OIDC_NONCE_MISMATCH)
        digest = self.service.identity_key().digest(provider, token.subject)
        owner = await self.service.identities.owner(provider, digest)
        info = None if owner is None else await self.ctx.api.get_userinfo_by_id(owner)
        if info is None or owner != (pending.user_id or owner):
            # Another Google or Apple account: this verification can never succeed.
            await self.store.finish(reauth_id)
            raise UsirError(USIR_AUTH_REAUTH_WRONG_ACCOUNT)
        if info.is_deactivated:
            raise SynapseError(403, "This account has been deactivated", Codes.USER_DEACTIVATED)
        if not await self.store.finish(reauth_id):
            raise UsirError(USIR_AUTH_OIDC_NONCE_MISMATCH, "reauth_id used meanwhile")
        return str(owner)

    # -- Matrix user-interactive auth -------------------------------------------------------

    async def check_uia(
        self, username: str, login_type: str, login_dict: Mapping[str, Any]
    ) -> tuple[str, None] | None:
        """Synapse's auth checker for ``org.usir.reauth``.

        Passes with an unused credential of purpose ``matrix_uia`` for the account in the
        identifier and the UIA session in ``session``; uses it up. On ``/login`` the same
        check runs, and Synapse's login check then refuses the login (logins.py).
        """
        credential, session = login_dict.get("credential"), login_dict.get("session")
        if (
            login_type != UIA_TYPE
            or not isinstance(username, str)
            or not isinstance(credential, str)
            or not isinstance(session, str)
            or not all(map(payload.is_text, (username, credential, session)))
        ):
            return None
        user_id = self.ctx.api.get_qualified_user_id(username)
        if not await self.store.use(credential, "matrix_uia", user_id, uia_hash(session)):
            logger.info("refused a second-verification credential")
            return None
        logger.info("a second verification passed a Matrix UIA stage")
        return user_id, None


def _begin_txn(
    txn: Any,
    digest: str,
    method: str,
    purpose: str,
    user_id: str | None,
    uia: str | None,
    expires_ts: int,
) -> None:
    txn.execute(
        "INSERT INTO usir_auth_reauth (reauth_hash, method, purpose, user_id, uia_hash, expires_ts)"
        " VALUES (?, ?, ?, ?, ?, ?)",
        (digest, method, purpose, user_id, uia, expires_ts),
    )


def _pending_txn(txn: Any, digest: str, now: int) -> Pending | None:
    txn.execute(
        "SELECT method, purpose, user_id, uia_hash, expires_ts FROM usir_auth_reauth"
        " WHERE reauth_hash = ? AND expires_ts > ?",
        (digest, now),
    )
    row = txn.fetchone()
    if row is None:
        return None
    method, purpose, user_id, uia, expires_ts = row
    return Pending(
        str(method),
        str(purpose),
        None if user_id is None else str(user_id),
        None if uia is None else str(uia),
        int(expires_ts),
    )


def _finish_txn(txn: Any, digest: str, now: int) -> bool:
    txn.execute(
        "DELETE FROM usir_auth_reauth WHERE reauth_hash = ? AND expires_ts > ?", (digest, now)
    )
    return int(txn.rowcount) == 1


def _issue_txn(txn: Any, held: Credential) -> None:
    txn.execute(
        "INSERT INTO usir_auth_reauth_credentials"
        " (credential_hash, user_id, purpose, uia_hash, expires_ts) VALUES (?, ?, ?, ?, ?)",
        (held.credential_hash, held.user_id, held.purpose, held.uia_hash, held.expires_ts),
    )


def _issue_new_txn(txn: Any, held: Credential, key_position: int | None) -> bool:
    if key_position is not None and not keys.hold_current_txn(txn, held.user_id, key_position):
        return False
    _issue_txn(txn, held)
    return True


def _held_txn(txn: Any, digest: str, purpose: str, now: int) -> Credential | None:
    txn.execute(
        "SELECT user_id, uia_hash, expires_ts FROM usir_auth_reauth_credentials"
        " WHERE credential_hash = ? AND purpose = ? AND expires_ts > ?",
        (digest, purpose, now),
    )
    row = txn.fetchone()
    if row is None:
        return None
    user_id, uia, expires_ts = row
    uia = None if uia is None else str(uia)
    return Credential(digest, str(user_id), purpose, uia, int(expires_ts))


def use_credential_txn(
    txn: Any, digest: str, purpose: str, user_id: str, uia: str | None, now: int
) -> bool:
    """Use up the credential of that hash; see ``Reauths.use``."""
    if uia is None:
        txn.execute(
            "DELETE FROM usir_auth_reauth_credentials WHERE credential_hash = ? AND purpose = ?"
            " AND user_id = ? AND uia_hash IS NULL AND expires_ts > ?",
            (digest, purpose, user_id, now),
        )
    else:
        txn.execute(
            "DELETE FROM usir_auth_reauth_credentials WHERE credential_hash = ? AND purpose = ?"
            " AND user_id = ? AND uia_hash = ? AND expires_ts > ?",
            (digest, purpose, user_id, uia, now),
        )
    return int(txn.rowcount) == 1


def forget_reauth_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_auth_reauth WHERE user_id = ?", (user_id,))
    txn.execute("DELETE FROM usir_auth_reauth_credentials WHERE user_id = ?", (user_id,))


def _sweep_txn(txn: Any, now: int) -> int:
    txn.execute("DELETE FROM usir_auth_reauth WHERE expires_ts <= ?", (now,))
    removed = int(txn.rowcount)
    txn.execute("DELETE FROM usir_auth_reauth_credentials WHERE expires_ts <= ?", (now,))
    return removed + int(txn.rowcount)
