# SPDX-License-Identifier: AGPL-3.0-only
"""SMS codes: phone numbers, the senders, the text, and the daily budget.

Phone numbers come in E.164 form only (``+`` and up to 15 digits). The ``phonenumbers``
library, which Synapse depends on already, checks that the number exists in its
country's numbering plan and is a mobile number (or one of the countries that do not
tell mobile and fixed numbers apart, such as the United States): no SMS goes to a
fixed line, a premium-rate or a made-up number. Like email addresses, numbers are kept
only as keyed hashes (identities.py). Nothing here logs a number, a code or the text;
a failure is logged by its HTTP status or exception type only.

Configuration, under ``auth.sms`` of the module configuration::

    sms:
      provider: webhook                     # the only one so far, see below
      url: https://sms-gateway.example/send
      token_path: /run/secrets/sms_token    # optional (or token): a bearer token
      signature: U社                         # optional, default U社: 【U社】 in the text

``webhook`` posts ``{"to": "+8613800138000", "text": "..."}`` as JSON, with
``Authorization: Bearer <token>`` when a token is set; any 2xx answer means the
provider took the message, and 400 or 422 that it does not take this number. Anything else
is trouble with the gateway, and three in a row are told to the operator
(common/deliveries.py). The development environment's stand-in speaks it
(server/deploy/dev/fakes/fakes.py), and a deployer can put a small gateway in front of
any provider. A sender for a provider that reaches mainland China numbers comes once
the project has chosen one and opened an account. The mainland providers send only
registered templates under a registered signature (a company or trademark name, which
they put in 【】 themselves), and a code template has the code as its only variable:
so every ``Sms`` also names its template (``TEMPLATES``) and carries the code, for such
a sender to map to the provider's template IDs. docs/verification/13-sms-mainland.md
lists the texts to register.

The limits that decide whether a code is sent at all are in service.py: per client
address, per number (one a minute, five an hour, ten a day), per country and hour, and
the daily budget kept here. The budget counts every SMS handed to the provider, per
UTC day, in the database, so that a restart does not reset it.
"""

from __future__ import annotations

import json
import logging
import re
import string
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from importlib import resources
from pathlib import Path
from typing import Any, Protocol

import phonenumbers

from usir_synapse.auth.mail import DeliveryFailedError
from usir_synapse.common.deliveries import CONNECT, MESSAGE, SmsDay
from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.common.service import HttpSender

logger = logging.getLogger(__name__)

PROVIDERS = ("webhook",)
DEFAULT_SIGNATURE = "U社"
#: The longest signature the mainland providers register (Alibaba Cloud: 2 to 18).
MAX_SIGNATURE = 18
_KEYS = frozenset({"provider", "url", "token", "token_path", "signature"})
_E164_RE = re.compile(r"\+[1-9][0-9]{6,14}")
#: Number types that receive SMS (phonenumbers.PhoneNumberType).
_SMS_TYPES = frozenset(
    {phonenumbers.PhoneNumberType.MOBILE, phonenumbers.PhoneNumberType.FIXED_LINE_OR_MOBILE}
)
#: Regions whose users read the Chinese text alone; elsewhere an English line follows.
CHINESE_ONLY = frozenset({"CN", "HK", "MO", "TW"})
DAY_MS = 24 * 60 * 60 * 1000
#: Days of counts kept for the operator, then swept.
KEEP_DAYS = 30
#: What a gateway answers about a number that it does not take.
NUMBER_REFUSED = frozenset({400, 422})


# -- phone numbers -----------------------------------------------------------------


@dataclass(frozen=True)
class PhoneNumber:
    #: ``+8613800138000``: the form that is hashed and sent to.
    e164: str
    #: ISO 3166-1 code of the country or region, such as ``CN``: the per-country limit.
    region: str

    def __repr__(self) -> str:  # never show the number
        return f"PhoneNumber(region={self.region!r})"


def parse_phone(raw: str) -> PhoneNumber:
    """The number, if it is in E.164 form and can receive SMS; ``ValueError`` otherwise.

    The error says nothing about the number, so that it can go into an answer as is.
    """
    text = raw.strip()
    if _E164_RE.fullmatch(text) is None:
        raise ValueError("not a phone number in E.164 form")
    try:
        number = phonenumbers.parse(text, None)
    except phonenumbers.NumberParseException:
        raise ValueError("not a phone number in E.164 form") from None
    if not phonenumbers.is_valid_number(number):
        raise ValueError("not a valid phone number")
    if phonenumbers.number_type(number) not in _SMS_TYPES:
        raise ValueError("not a mobile number")
    region = phonenumbers.region_code_for_number(number)
    if not region or len(region) != 2:
        raise ValueError("not the number of a country")
    e164 = phonenumbers.format_number(number, phonenumbers.PhoneNumberFormat.E164)
    return PhoneNumber(e164, region)


# -- configuration -------------------------------------------------------------------


@dataclass(frozen=True)
class SmsConfig:
    provider: str
    url: str
    token: str | None = None
    signature: str = DEFAULT_SIGNATURE

    def __repr__(self) -> str:  # never show the token
        return f"SmsConfig(provider={self.provider!r}, url={self.url!r})"


def parse_sms_config(raw: Any) -> SmsConfig:
    if not isinstance(raw, Mapping):
        raise ValueError("auth.sms must be a mapping")
    unknown = sorted(set(raw) - _KEYS)
    if unknown:
        raise ValueError(f"auth.sms: unknown options {unknown}")
    provider = raw.get("provider")
    if provider not in PROVIDERS:
        raise ValueError(f"auth.sms.provider must be one of {list(PROVIDERS)}")
    url = raw.get("url")
    if (
        not isinstance(url, str)
        or not url.startswith(("https://", "http://"))
        or any(c.isspace() for c in url)
    ):
        raise ValueError("auth.sms.url must be an http or https URL")
    signature = raw.get("signature", DEFAULT_SIGNATURE)
    if (
        not isinstance(signature, str)
        or not 2 <= len(signature) <= MAX_SIGNATURE
        or any(c.isspace() or c in "【】[]" for c in signature)
    ):
        raise ValueError(
            f"auth.sms.signature must be a name of 2 to {MAX_SIGNATURE} characters,"
            " without spaces or brackets"
        )
    return SmsConfig(provider, url, _token(raw), signature)


def _token(raw: Mapping[str, Any]) -> str | None:
    inline, path = raw.get("token"), raw.get("token_path")
    if inline is not None and path is not None:
        raise ValueError("auth.sms: give token or token_path, not both")
    if path is not None:
        if not isinstance(path, str):
            raise ValueError("auth.sms.token_path must be a path")
        try:
            inline = Path(path).read_text(encoding="utf-8").strip()
        except OSError as e:
            reason = e.strerror or type(e).__name__
            raise ValueError(f"auth.sms.token_path cannot be read: {reason}") from None
    if inline is not None and (
        not isinstance(inline, str) or not inline or any(c.isspace() for c in inline)
    ):
        raise ValueError("auth.sms.token must be a string without spaces")
    return inline


# -- the text ------------------------------------------------------------------------


#: The texts, by the name a template-based sender maps to the provider's template ID.
TEMPLATES = ("code", "reauth_deactivate", "reauth_matrix_uia", "reauth_login_guard")


@dataclass(frozen=True)
class Sms:
    #: The number in E.164 form.
    to: str
    #: The whole text, signature first: what a provider that takes free text sends.
    text: str
    #: Which text it is (``TEMPLATES``), and its one variable: for providers that send
    #: registered templates instead of free text.
    template: str
    code: str

    def __repr__(self) -> str:  # never show the number or the code
        return f"Sms(template={self.template!r})"


def _template(name: str) -> tuple[string.Template, string.Template]:
    """The Chinese line and the English line of ``texts/<name>.txt``."""
    path = resources.files("usir_synapse.auth") / "texts" / f"{name}.txt"
    lines = [line for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
    if len(lines) != 2:
        raise RuntimeError(f"texts/{name}.txt must hold a Chinese and an English line")
    return string.Template(lines[0]), string.Template(lines[1])


_TEMPLATES = {name: _template(name) for name in ("code_sms", "reauth_sms")}
#: What a second-verification code confirms, by purpose (reauth.py).
REAUTH_ACTIONS = {
    "deactivate": ("注销账号", "deleting your account"),
    "matrix_uia": ("移除设备或重置加密身份", "removing a device or resetting encryption"),
    "login_guard": ("更改或关闭登录保护口令", "changing or removing your login passphrase"),
}


def _sms(
    number: PhoneNumber,
    code: str,
    template: str,
    text: str,
    values: Mapping[str, Any],
    english: Mapping[str, Any],
) -> Sms:
    chinese_line, english_line = _TEMPLATES[text]
    body = chinese_line.substitute(values)
    if number.region not in CHINESE_ONLY:
        body += "\n" + english_line.substitute(english)
    return Sms(to=number.e164, text=body, template=template, code=code)


def code_sms(number: PhoneNumber, code: str, *, minutes: int, signature: str) -> Sms:
    """The SMS that carries a login code."""
    values = {"signature": signature, "code": code, "minutes": minutes}
    return _sms(number, code, "code", "code_sms", values, values)


def reauth_sms(
    number: PhoneNumber, code: str, *, purpose: str, minutes: int, signature: str
) -> Sms:
    """The SMS with a second-verification code; it says what the code confirms."""
    chinese, english = REAUTH_ACTIONS[purpose]
    values = {"signature": signature, "code": code, "minutes": minutes}
    return _sms(
        number,
        code,
        f"reauth_{purpose}",
        "reauth_sms",
        {**values, "action": chinese},
        {**values, "action": english},
    )


# -- senders -------------------------------------------------------------------------


class SmsSender(Protocol):
    async def send(self, sms: Sms) -> None:
        """Hand ``sms`` to the provider, or raise ``DeliveryFailedError``."""


class WebhookSender:
    """``provider: webhook``: the message as JSON to a URL, see the module docstring."""

    def __init__(self, config: SmsConfig, http: HttpSender) -> None:
        self._config = config
        self._http = http

    async def send(self, sms: Sms) -> None:
        headers = {"Content-Type": "application/json"}
        if self._config.token is not None:
            headers["Authorization"] = f"Bearer {self._config.token}"
        body = json.dumps({"to": sms.to, "text": sms.text}, ensure_ascii=False).encode("utf-8")
        try:
            response = await self._http.send("POST", self._config.url, headers, body)
        except Exception as e:  # any failure to reach the provider
            logger.warning("the SMS provider could not be reached: %s", type(e).__name__)
            raise DeliveryFailedError(CONNECT, type(e).__name__) from None
        if not 200 <= response.code < 300:
            logger.warning("the SMS provider did not take a message: HTTP %d", response.code)
            step = None if response.code in NUMBER_REFUSED else MESSAGE
            raise DeliveryFailedError(step, f"HTTP {response.code}")


def make_sender(config: SmsConfig, http: HttpSender) -> SmsSender:
    if config.provider == "webhook":
        return WebhookSender(config, http)
    raise ValueError(f"no SMS provider {config.provider!r}")  # parse_sms_config checks it


# -- the daily budget ----------------------------------------------------------------


def utc_day(now_ms: int) -> int:
    """Days since 1970-01-01, UTC."""
    return now_ms // DAY_MS


class SmsBudget:
    """SMS handed to the provider per UTC day, against the operator's daily budget.

    The count of today is kept in memory and in ``usir_auth_sms_sent``: one process
    serves the module, so the memory is the truth after ``load``; the database row is
    increased by one for every SMS, so the order in which the writes land does not
    matter.
    """

    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms
        self._day = -1
        self._sent = 0
        self._alerted_day = -1
        #: When somebody last got no SMS because of the budget, and how large it was then.
        self._spent: tuple[int, int] | None = None

    async def load(self) -> None:
        day = utc_day(self._clock_ms())
        sent = await self._db.run_db_interaction("usir_auth_sms_load", _load_txn, day)
        self._day, self._sent = day, int(sent)

    def sent_today(self) -> int:
        self._roll()
        return self._sent

    def today(self, budget: int) -> SmsDay:
        """What the operator is shown."""
        spent_ts, before = self._spent if self._spent is not None else (None, 0)
        return SmsDay(self.sent_today(), budget, spent_ts if 0 < budget <= before else None)

    def _roll(self) -> None:
        day = utc_day(self._clock_ms())
        if day != self._day:
            self._day, self._sent = day, 0

    async def take(self, budget: int) -> int | None:
        """Count one SMS; or, with the budget used up, the milliseconds until 00:00 UTC."""
        self._roll()
        if self._sent >= budget:
            self._spent = (self._clock_ms(), budget)
            if self._alerted_day != self._day:
                self._alerted_day = self._day
                logger.error(
                    "the daily SMS budget of %d is used up: no codes by SMS until 00:00 UTC",
                    budget,
                )
            return (self._day + 1) * DAY_MS - self._clock_ms()
        self._sent += 1
        await self._db.run_db_interaction("usir_auth_sms_count", _count_txn, self._day)
        return None

    async def sweep(self) -> None:
        oldest = utc_day(self._clock_ms()) - KEEP_DAYS
        await self._db.run_db_interaction("usir_auth_sms_sweep", _sweep_txn, oldest)


def _load_txn(txn: Any, day: int) -> int:
    txn.execute("SELECT sent FROM usir_auth_sms_sent WHERE day = ?", (day,))
    row = txn.fetchone()
    return int(row[0]) if row else 0


def _count_txn(txn: Any, day: int) -> None:
    txn.execute(
        "INSERT INTO usir_auth_sms_sent (day, sent) VALUES (?, 1)"
        " ON CONFLICT (day) DO UPDATE SET sent = usir_auth_sms_sent.sent + 1",
        (day,),
    )


def _sweep_txn(txn: Any, oldest: int) -> None:
    txn.execute("DELETE FROM usir_auth_sms_sent WHERE day < ?", (oldest,))
