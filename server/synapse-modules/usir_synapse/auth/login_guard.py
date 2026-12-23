# SPDX-License-Identifier: AGPL-3.0-only
"""The login passphrase (登录保护口令): something to know on top of the code.

An account that logs in with an email address or a phone number can set one. From then
on a login with a code, and deleting the account with one, also needs the passphrase, so
that whoever gets the number or the address later (a recycled number, a replaced SIM
card, a mailbox taken over) does not get the account. C3, contracts/http/client-auth.yaml:

- ``GET /auth/login_guard``: whether the account can have one and has one, and how many
  wrong ones came since the last right one.
- ``PUT /auth/login_guard``: sets or changes it. The first one needs only a logged-in
  device, so that someone whose number is gone already can still protect the account;
  changing it needs a credential of the second verification with purpose ``login_guard``
  (reauth.py), used up in the same transaction.
- ``DELETE /auth/login_guard``: removes it, with such a credential.
- ``DELETE /_usir/admin/v1/accounts/{user_id}/login_guard`` (admin.py): the operator
  removes it for someone who forgot it and has no logged-in device left.

``LoginGuard.check`` runs where a right code would otherwise be enough: a login
(service.py) and a second verification for deactivation (reauth.py). It comes after the
code, so nobody else learns that an account has a passphrase, and before the code is used
up, so the app can ask for the passphrase and send the request again.

Passphrases are compared after NFKC normalization and without white space at either end.
A new one needs 8 characters and must not be easy to guess: ``weakness`` below.

Stored: Argon2id with OWASP's minimum parameters over an HMAC of the passphrase with the
identity key, so that a copy of the database alone gives nothing to try passphrases on.
The parameters are part of the stored string; a login re-hashes one made with others.

Guessing: each try is counted as a wrong one before the passphrase is looked at, so
parallel tries get no more comparisons than others, and a right one sets the count back
to zero. Four wrong ones in a row are free, the fifth starts a wait of a minute and each
one after it doubles the wait, up to a day. While the account waits, no passphrase is
looked at, not even the right one, so whoever holds the number can keep its owner from
logging in on a new device; a logged-in device can still set a new passphrase, which
clears the count.

Setting a passphrase also drops the account's unused login grants and second
verifications, ends a takeover in progress and logs every other device out: what a code
alone allowed before it does not count any more. So the old phone, which shows that
another device is logging in, can stop a login that is not its owner's, and so it can a
device that nobody sees (two logins at the same moment, on an account without devices).
The device that sets the passphrase stays. When it is the new one of a takeover, the old
one stays as well, until the takeover is completed.

The logs say what happened, never for which account.
"""

from __future__ import annotations

import contextlib
import logging
import string
from collections.abc import Callable, Collection, Iterator, Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

import nacl.exceptions
import nacl.pwhash.argon2id
import phonenumbers
from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.auth import payload
from usir_synapse.auth.identities import normalize_email
from usir_synapse.auth.logins import forget_grants_txn
from usir_synapse.auth.reauth import credential_hash, forget_reauth_txn, use_credential_txn
from usir_synapse.auth.takeover import stop_others_txn
from usir_synapse.common.error_codes import (
    USIR_AUTH_LOGIN_GUARD_INVALID,
    USIR_AUTH_LOGIN_GUARD_REQUIRED,
    USIR_AUTH_REAUTH_INVALID,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import Access, Call, Group

if TYPE_CHECKING:
    from usir_synapse.auth.service import AuthService

logger = logging.getLogger(__name__)

OWNER = "wp1"
#: The second verification's purpose for changing and removing a passphrase.
PURPOSE = "login_guard"
#: The login methods a code is enough for: the only ones that need a passphrase.
KINDS = ("email", "phone")
MIN_CHARS = 8
#: Argon2id: 19 MiB, two passes, one lane; about 20 ms on a server core.
MEMORY_KIB = 19_456
ITERATIONS = 2
#: What a stored hash made with these parameters starts with.
HASH_PREFIX = f"$argon2id$v=19$m={MEMORY_KIB},t={ITERATIONS},p=1$"
#: Wrong ones in a row without a wait; then the first wait, doubled each time up to a day.
FREE_ATTEMPTS = 4
FIRST_WAIT_MS = 60 * 1000
MAX_WAIT_MS = 24 * 60 * 60 * 1000
#: Wrong ones no longer count when none followed for this long.
FORGET_AFTER_MS = 30 * 24 * 60 * 60 * 1000
#: Tries with a passphrase per client address: 30 at once, then 30 an hour.
ATTEMPT_LIMIT = Limit(per_second=30 / 3600, burst=30)
#: Setting, changing and removing, per account.
CHANGE_LIMIT = Limit(per_second=0.1, burst=10)


# -- passphrases ---------------------------------------------------------------------------


#: What people type along a keyboard or count up; backwards as well.
_RUNS = (
    "01234567890123456789",
    "abcdefghijklmnopqrstuvwxyz",
    "qwertyuiopasdfghjklzxcvbnm",
    "1qaz2wsx3edc4rfv5tgb6yhn7ujm8ik9ol0p",
    "qazwsxedcrfvtgbyhnujmikolp",
    "!@#$%^&*()_+",
)
#: Well-known passwords of 8 characters and more that the other rules in ``weakness``
#: miss, in lower case and without punctuation at either end.
_WELL_KNOWN = """
password password1 password12 password123 password1234 passw0rd passw0rd1 p@ssword
p@ssw0rd p@ssw0rd1 pass1234 passpass iloveyou iloveyou1 iloveyou2 sunshine princess
football baseball basketball superman spiderman starwars trustno1 letmein1 letmein123
welcome1 welcome123 whatever computer internet changeme changeme123 dragon123
monkey123 master123 michael1 jennifer admin123 admin1234 admin12345 admin@123
administrator root1234 user1234 guest123 test1234 test12345 testtest login123
secret123 qwerty12 qwerty123 qwerty1234 qwerty12345 qwerty123456 qwertyuiop123
abc12345 abc123456 abc123456789 abcd1234 abcd12345 abcd123456 abcde12345 1234abcd
a1234567 a12345678 a123456789 a1234567890 a1b2c3d4 a1b2c3d4e5 aa123456 aa12345678
aa123456789 1234567a 12345678a 123456789a 123456aa 123456abc 12345qwert 123456qwerty
1234qwer 123qweasd 123qweasdzxc qwe12345 qwe123456 qwer1234 qwerasdf qweasd123
qweasdzxc asd12345 asd123456 asdf1234 asdfasdf asdfghjkl123 zxc12345 zxc123456
zxcv1234 zxcvbnm1 zxcvbnm123 qaz12345 qaz123456 qazwsx123 zaq12wsx zaq1zaq1 1q2w3e4r
1q2w3e4r5t 1q2w3e4r5t6y q1w2e3r4 q1w2e3r4t5 1qazxsw2 qq123456
qq12345678 qq123456789 w123456789 z123456789 s123456789 woaini123 woaini520
woaini521 woaini1314 woaini5201314 woaiwojia 5201314a a5201314 1314520a 520520520
52013145 5201314520 5201314521 1314520520 13145201314 520131452 11223344 1122334455
112233445566 12341234 12344321 123454321 123123123 123321123 1233211234567
123456123 123456123456 123456654321 12345612 147258369 159357159 159753456 147852369
789456123 741852963 963852741 321654987 456456456 789789789 10203040 1029384756
102030405060 13579246810 1357924680 2468013579 16888888
"""
_COMMON = frozenset(_WELL_KNOWN.split())


def weakness(text: str, is_own: Callable[[str, str], bool]) -> str | None:
    """Why ``text`` is no good as a new passphrase, or ``None``.

    An attacker gets 16 tries in a day and a half and then one a day (``wait_after``), so
    what matters is that the passphrase is none of the first guesses: the most used
    passwords, a run of keys, or the address or number itself, which
    ``is_own(kind, value)`` recognizes.
    """
    if len(text) < MIN_CHARS:
        return "too short"
    folded = text.casefold()
    if len(set(folded)) <= 2:
        return "too few different characters"
    if any(folded in run or folded in run[::-1] for run in _RUNS):
        return "too common"
    if folded.strip(string.punctuation) in _COMMON:
        return "too common"
    if any(is_own(kind, value) for kind, value in _as_identity(text)):
        return "the account's own address or number"
    return None


def _as_identity(text: str) -> Iterator[tuple[str, str]]:
    """The addresses and numbers ``text`` may stand for, in the form they are hashed in."""
    with contextlib.suppress(ValueError):
        yield "email", normalize_email(text)
    digits = "".join(char for char in text if char not in " -.()/")
    international = digits.startswith("+")
    digits = digits.lstrip("+0")  # +86 138…, 0086 138…, 0912…
    if not (digits.isascii() and digits.isdigit() and 6 <= len(digits) <= 15):
        return
    yield "phone", f"+{digits}"
    if not international:  # as dialled at home, without the country's code
        for code in phonenumbers.COUNTRY_CODE_TO_REGION_CODE:
            yield "phone", f"+{code}{digits}"


def hash_secret(secret: bytes) -> str:
    """The string to store. CPU and memory heavy: run it in a thread."""
    raw = nacl.pwhash.argon2id.str(secret, opslimit=ITERATIONS, memlimit=MEMORY_KIB * 1024)
    return raw.decode("ascii")


def matches(stored: str, secret: bytes) -> bool:
    """Whether ``stored`` was made from ``secret``. As heavy as ``hash_secret``."""
    try:
        return bool(nacl.pwhash.argon2id.verify(stored.encode("ascii"), secret))
    except nacl.exceptions.InvalidkeyError:
        return False


def wait_after(wrong: int) -> int:
    """How long no passphrase is looked at after the last of ``wrong`` wrong ones."""
    if wrong <= FREE_ATTEMPTS:
        return 0
    return int(min(FIRST_WAIT_MS << min(wrong - FREE_ATTEMPTS - 1, 20), MAX_WAIT_MS))


# -- the table -----------------------------------------------------------------------------


@dataclass(frozen=True)
class Guard:
    set_ts: int
    wrong_attempts: int
    last_wrong_ts: int | None


@dataclass(frozen=True)
class Change:
    """What setting a passphrase did."""

    #: False without the credential that changing one takes: nothing was done.
    done: bool
    #: The devices whose time is over, to be logged out.
    ended: tuple[str, ...] = ()


@dataclass(frozen=True)
class Attempt:
    """A try that was let through (``stored``: compare with this) or has to wait."""

    stored: str | None
    #: How long the account waits: after a wrong try, or already now without ``stored``.
    wait_ms: int


class Guards:
    """The accounts that have a passphrase (``usir_auth_login_guards``)."""

    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms

    async def get(self, user_id: str) -> Guard | None:
        return await self._db.run_db_interaction(
            "usir_auth_login_guard_get", _get_txn, user_id, self._clock_ms()
        )

    async def set(
        self,
        user_id: str,
        device_id: str | None,
        others: Collection[str],
        stored: str,
        credential: str | None,
    ) -> Change:
        """Set the first passphrase, or change it with ``credential``, from ``device_id``.
        ``others``: the account's other devices."""
        return await self._db.run_db_interaction(
            "usir_auth_login_guard_set",
            _set_txn,
            user_id,
            device_id,
            others,
            stored,
            None if credential is None else credential_hash(credential),
            self._clock_ms(),
        )

    async def remove(self, user_id: str, credential: str) -> bool:
        """Remove it at the owner's request; True too when there is none."""
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_login_guard_remove",
                _remove_txn,
                user_id,
                credential_hash(credential),
                self._clock_ms(),
            )
        )

    async def drop(self, user_id: str) -> bool:
        """Remove it whoever asks (the operator, a deactivation); False without one."""
        return bool(
            await self._db.run_db_interaction("usir_auth_login_guard_drop", _drop_txn, user_id)
        )

    async def attempt(self, user_id: str) -> Attempt | None:
        """Count one try, as a wrong one for now; ``None`` without a passphrase."""
        return await self._db.run_db_interaction(
            "usir_auth_login_guard_attempt", _attempt_txn, user_id, self._clock_ms()
        )

    async def passed(self, user_id: str, stored: str, fresh: str) -> bool:
        """Clear the count after a right one and store ``fresh`` in place of ``stored``;
        False when the passphrase was changed or removed meanwhile."""
        return bool(
            await self._db.run_db_interaction(
                "usir_auth_login_guard_passed", _passed_txn, user_id, stored, fresh
            )
        )


# -- the endpoints and the check -------------------------------------------------------------


class LoginGuard:
    def __init__(self, service: AuthService) -> None:
        self.service = service
        self.ctx = service.ctx
        self.guards = Guards(self.ctx.api, self.ctx.clock_ms)

    def setup(self) -> None:
        for method, handler in (("GET", self.get), ("PUT", self.put), ("DELETE", self.delete)):
            self.ctx.router.add(
                Group.CLIENT,
                method,
                "/auth/login_guard",
                handler,
                access=Access.USER,
                owner=OWNER,
            )

    async def check(self, user_id: str, passphrase: str | None, address: str) -> None:
        """Let a request with a right code for the account pass, or raise.

        ``passphrase`` is what ``payload.passphrase`` read, ``address`` the client's.
        """
        if await self.guards.get(user_id) is None:
            return
        if passphrase is None:
            raise UsirError(USIR_AUTH_LOGIN_GUARD_REQUIRED)
        await self.ctx.limiter.check("auth.login_guard", address, ATTEMPT_LIMIT)
        attempt = await self.guards.attempt(user_id)
        if attempt is None:  # removed meanwhile
            return
        if attempt.stored is None:
            raise UsirError(
                USIR_AUTH_LOGIN_GUARD_INVALID,
                "too many wrong passphrases",
                retry_in_ms=attempt.wait_ms,
            )
        secret = self._secret(passphrase)
        run = self.ctx.api.defer_to_thread
        if not await run(matches, attempt.stored, secret):
            logger.info("a right code came with a wrong login passphrase")
            raise UsirError(USIR_AUTH_LOGIN_GUARD_INVALID, retry_in_ms=attempt.wait_ms)
        fresh = attempt.stored
        if not fresh.startswith(HASH_PREFIX):
            fresh = await run(hash_secret, secret)
        if not await self.guards.passed(user_id, attempt.stored, fresh):
            raise UsirError(
                USIR_AUTH_LOGIN_GUARD_INVALID, "the passphrase changed meanwhile", retry_in_ms=0
            )

    def _secret(self, passphrase: str) -> bytes:
        return self.service.identity_key().passphrase_mac(passphrase)

    async def _identities(self, user_id: str) -> dict[str, str]:
        """The hashed address and number the account logs in with, by kind."""
        if self.service.config.identity_key is None:
            return {}  # no email and no SMS here: nobody logs in with a code
        held = await self.service.identities.digests_of(user_id)
        return {kind: digest for kind, digest in held if kind in KINDS}

    async def get(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id = _me(call)
        guard = await self.guards.get(user_id)
        body: dict[str, Any] = {
            "v": 1,
            "available": bool(await self._identities(user_id)),
            "enabled": guard is not None,
        }
        if guard is not None:
            body["set_ts"] = guard.set_ts
            body["wrong_attempts"] = guard.wrong_attempts
            if guard.last_wrong_ts is not None:
                body["last_wrong_ts"] = guard.last_wrong_ts
        return 200, body

    async def put(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        user_id = _me(call)
        passphrase = payload.passphrase(body, "passphrase")
        if passphrase is None:
            raise payload.missing("passphrase")
        credential = payload.string(body, "credential", max_length=64)
        await self.ctx.limiter.check("auth.login_guard_change", user_id, CHANGE_LIMIT)
        own = await self._identities(user_id)
        if not own:
            raise SynapseError(
                403, "Only for accounts that log in with an email or SMS code", Codes.FORBIDDEN
            )
        reason = weakness(passphrase, self._recognizes(own))
        if reason is not None:
            raise SynapseError(400, f"passphrase: {reason}", Codes.WEAK_PASSWORD)
        stored = await self.ctx.api.defer_to_thread(hash_secret, self._secret(passphrase))
        # An access token without a device is an operator's, who acts as the user.
        others = []
        if call.device_id is not None:
            devices = await self.ctx.admin.list_devices(user_id)
            others = [device_id for device_id in devices if device_id != call.device_id]
        change = await self.guards.set(user_id, call.device_id, others, stored, credential)
        if not change.done:
            raise UsirError(USIR_AUTH_REAUTH_INVALID)
        logger.info("an account set a login passphrase")
        if change.ended:
            await self.service.logouts.log_out(user_id, change.ended)
        return 200, {"v": 1}

    def _recognizes(self, own: Mapping[str, str]) -> Callable[[str, str], bool]:
        digest = self.service.identity_key().digest
        return lambda kind, value: kind in own and digest(kind, value) == own[kind]

    async def delete(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        payload.version(body)
        user_id = _me(call)
        credential = payload.string(body, "credential", required=True, max_length=64)
        await self.ctx.limiter.check("auth.login_guard_change", user_id, CHANGE_LIMIT)
        if not await self.guards.remove(user_id, credential):  # type: ignore[arg-type]
            raise UsirError(USIR_AUTH_REAUTH_INVALID)
        logger.info("an account removed its login passphrase")
        return 200, {"v": 1}


def _me(call: Call) -> str:
    if call.user_id is None:  # the router authenticates Access.USER routes
        raise RuntimeError("user route without a user")
    return call.user_id


def _get_txn(txn: Any, user_id: str, now: int) -> Guard | None:
    txn.execute(
        "SELECT set_ts, wrong_attempts, last_wrong_ts FROM usir_auth_login_guards"
        " WHERE user_id = ?",
        (user_id,),
    )
    row = txn.fetchone()
    if row is None:
        return None
    set_ts, wrong, last_wrong_ts = row
    if last_wrong_ts is None or int(last_wrong_ts) <= now - FORGET_AFTER_MS:
        return Guard(int(set_ts), 0, None)
    return Guard(int(set_ts), int(wrong), int(last_wrong_ts))


def _set_txn(
    txn: Any,
    user_id: str,
    device_id: str | None,
    others: Collection[str],
    stored: str,
    credential: str | None,
    now: int,
) -> Change:
    txn.execute(
        "INSERT INTO usir_auth_login_guards"
        " (user_id, passphrase_hash, set_ts, wrong_attempts, last_wrong_ts, retry_ts)"
        " VALUES (?, ?, ?, 0, NULL, 0) ON CONFLICT (user_id) DO NOTHING",
        (user_id, stored, now),
    )
    if int(txn.rowcount) != 1:  # there is one: changing it takes a credential
        if credential is None:
            return Change(done=False)
        if not use_credential_txn(txn, credential, PURPOSE, user_id, None, now):
            return Change(done=False)
        txn.execute(
            "UPDATE usir_auth_login_guards SET passphrase_hash = ?, set_ts = ?,"
            " wrong_attempts = 0, last_wrong_ts = NULL, retry_ts = 0 WHERE user_id = ?",
            (stored, now, user_id),
        )
    forget_grants_txn(txn, user_id)
    forget_reauth_txn(txn, user_id)
    return Change(done=True, ended=stop_others_txn(txn, user_id, device_id, others, now))


def _remove_txn(txn: Any, user_id: str, credential: str, now: int) -> bool:
    txn.execute("SELECT 1 FROM usir_auth_login_guards WHERE user_id = ?", (user_id,))
    if txn.fetchone() is None:
        return True
    if not use_credential_txn(txn, credential, PURPOSE, user_id, None, now):
        return False
    _drop_txn(txn, user_id)
    return True


def _drop_txn(txn: Any, user_id: str) -> bool:
    txn.execute("DELETE FROM usir_auth_login_guards WHERE user_id = ?", (user_id,))
    return int(txn.rowcount) == 1


def _attempt_txn(txn: Any, user_id: str, now: int) -> Attempt | None:
    # The update takes the row first: tries at the same time are counted one by one.
    txn.execute(
        "UPDATE usir_auth_login_guards SET last_wrong_ts = ?, wrong_attempts ="
        " CASE WHEN last_wrong_ts <= ? THEN 1 ELSE wrong_attempts + 1 END"
        " WHERE user_id = ? AND retry_ts <= ?",
        (now, now - FORGET_AFTER_MS, user_id, now),
    )
    counted = int(txn.rowcount) == 1
    txn.execute(
        "SELECT passphrase_hash, wrong_attempts, retry_ts FROM usir_auth_login_guards"
        " WHERE user_id = ?",
        (user_id,),
    )
    row = txn.fetchone()
    if row is None:
        return None
    stored, wrong, retry_ts = row
    if not counted:
        return Attempt(None, max(0, int(retry_ts) - now))
    wait_ms = wait_after(int(wrong))
    if wait_ms:
        txn.execute(
            "UPDATE usir_auth_login_guards SET retry_ts = ? WHERE user_id = ?",
            (now + wait_ms, user_id),
        )
    return Attempt(str(stored), wait_ms)


def _passed_txn(txn: Any, user_id: str, stored: str, fresh: str) -> bool:
    txn.execute(
        "UPDATE usir_auth_login_guards SET passphrase_hash = ?, wrong_attempts = 0,"
        " last_wrong_ts = NULL, retry_ts = 0 WHERE user_id = ? AND passphrase_hash = ?",
        (fresh, user_id, stored),
    )
    return int(txn.rowcount) == 1
