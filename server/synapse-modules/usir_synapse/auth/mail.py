# SPDX-License-Identifier: AGPL-3.0-only
"""Sending email over SMTP: login codes, second-verification codes, and what the server
writes to its operator: that a security update is out (updates.py), what other sub-packages
have to say (``hooks.write_to_operator``), and one to try whether it arrives
(``usir-admin test-email``).

The module has its own small SMTP client instead of ``ModuleApi.send_mail``, because
Synapse logs every recipient address (``Sending email to ...``), and addresses must
never reach a log. Nothing here logs an address or a code: a failure is logged by its
exception type and SMTP status only, since smtplib's exceptions carry the recipients. The
error that it raises says no more than that, too, and at which step it went wrong
(common/deliveries.py).

Configuration, under ``auth.email`` of the module configuration::

    email:
      smtp_host: smtp.example.org
      smtp_port: 587                # default: 587 for starttls, 465 for tls, 25 for none
      smtp_security: starttls       # starttls (default), tls, or none (local relays only)
      smtp_user: codes@example.org  # optional, then also a password
      smtp_password_path: /run/secrets/smtp_password   # or smtp_password
      from: "U社 <codes@example.org>"

``auth.operator_email`` is the address of the operator, optional: without it nobody is
written to. It needs ``auth.email``.

``starttls`` and ``tls`` check the server's certificate against the system CAs and its
name. The text of the email is in texts/ (Chinese and English, both in one email: the
server does not know the reader's language).
"""

from __future__ import annotations

import contextlib
import email.utils
import logging
import re
import smtplib
import ssl
import string
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass
from email.message import EmailMessage
from importlib import resources
from pathlib import Path
from typing import Any, Protocol

from usir_synapse.common.deliveries import CONNECT, LOGIN, MESSAGE, SENDER

logger = logging.getLogger(__name__)

SECURITY = ("starttls", "tls", "none")
DEFAULT_PORTS = {"starttls": 587, "tls": 465, "none": 25}
TIMEOUT_S = 15.0
LANGUAGES = ("zh", "en")
_KEYS = frozenset(
    {
        "smtp_host",
        "smtp_port",
        "smtp_security",
        "smtp_user",
        "smtp_password",
        "smtp_password_path",
        "from",
    }
)


#: One bare address; install.sh lets fewer through.
_ADDRESS_RE = re.compile(r"[^\s@<>\"]+@[^\s@<>\"]+")


class DeliveryFailedError(Exception):
    """The mail server did not take the email, or the SMS gateway the SMS. Carries no address.

    ``step`` and ``detail`` are those of a ``Failure`` (common/deliveries.py). Without a step
    it was only this recipient that was refused.
    """

    def __init__(self, step: str | None = None, detail: str = "") -> None:
        super().__init__(step, detail)
        self.step = step
        self.detail = detail


@dataclass(frozen=True)
class Mail:
    to: str
    subject: str
    text: str


class Mailer(Protocol):
    async def send(self, mail: Mail) -> None:
        """Deliver ``mail`` or raise ``DeliveryFailedError``."""

    async def check(self) -> None:
        """Return if the mail server lets this server log in, or raise the same. Sends
        nothing."""


@dataclass(frozen=True)
class SmtpConfig:
    host: str
    port: int
    security: str
    sender: str
    username: str | None = None
    password: str | None = None

    def __repr__(self) -> str:  # never show the password
        return f"SmtpConfig(host={self.host!r}, port={self.port}, security={self.security!r})"


def parse_email_config(raw: Any) -> SmtpConfig:
    if not isinstance(raw, Mapping):
        raise ValueError("auth.email must be a mapping")
    unknown = sorted(set(raw) - _KEYS)
    if unknown:
        raise ValueError(f"auth.email: unknown options {unknown}")
    host = raw.get("smtp_host")
    if not isinstance(host, str) or not host or any(c.isspace() for c in host):
        raise ValueError("auth.email.smtp_host must be a host name")
    security = raw.get("smtp_security", "starttls")
    if security not in SECURITY:
        raise ValueError(f"auth.email.smtp_security must be one of {list(SECURITY)}")
    port = raw.get("smtp_port", DEFAULT_PORTS[security])
    if not isinstance(port, int) or isinstance(port, bool) or not 1 <= port <= 65535:
        raise ValueError("auth.email.smtp_port must be a port number")
    sender = raw.get("from")
    if isinstance(sender, str) and ("\n" in sender or "\r" in sender):
        raise ValueError("auth.email.from must be one line")
    if not isinstance(sender, str) or "@" not in email.utils.parseaddr(sender)[1]:
        raise ValueError('auth.email.from must be an address, e.g. "U社 <codes@example.org>"')
    username = raw.get("smtp_user")
    if username is not None and (not isinstance(username, str) or not username):
        raise ValueError("auth.email.smtp_user must be a string")
    password = _password(raw)
    if (username is None) != (password is None):
        raise ValueError("auth.email: smtp_user and a password go together")
    return SmtpConfig(host, port, security, sender, username, password)


def parse_operator_email(raw: Any) -> str:
    """``auth.operator_email``: whom the server writes to about itself."""
    if not isinstance(raw, str) or _ADDRESS_RE.fullmatch(raw) is None:
        raise ValueError("auth.operator_email must be an address like operator@example.org")
    return raw


def _password(raw: Mapping[str, Any]) -> str | None:
    inline, path = raw.get("smtp_password"), raw.get("smtp_password_path")
    if inline is not None and path is not None:
        raise ValueError("auth.email: give smtp_password or smtp_password_path, not both")
    if path is not None:
        if not isinstance(path, str):
            raise ValueError("auth.email.smtp_password_path must be a path")
        try:
            inline = Path(path).read_text(encoding="utf-8").strip()
        except OSError as e:
            reason = e.strerror or type(e).__name__
            raise ValueError(f"auth.email.smtp_password_path cannot be read: {reason}") from None
    if inline is not None and (not isinstance(inline, str) or not inline):
        raise ValueError("auth.email.smtp_password must be a string")
    return inline


# -- the email text ----------------------------------------------------------------


def _template(name: str, language: str) -> tuple[str, string.Template]:
    path = resources.files("usir_synapse.auth") / "texts" / f"{name}.{language}.txt"
    text = path.read_text(encoding="utf-8")
    subject, _, body = text.partition("\n\n")
    return subject.strip(), string.Template(body.strip())


_TEMPLATES = {
    (name, language): _template(name, language)
    for name in ("code_email", "reauth_email", "update_email", "trial_email")
    for language in LANGUAGES
}
#: What a second-verification code confirms, by purpose (reauth.py), in each language.
REAUTH_ACTIONS = {
    "deactivate": {"zh": "注销账号", "en": "delete your account"},
    "matrix_uia": {
        "zh": "移除登录设备或重置加密身份",
        "en": "remove a signed-in device or reset your encryption identity",
    },
    "login_guard": {
        "zh": "更改或关闭登录保护口令",
        "en": "change or turn off your login passphrase",
    },
}


def _mail(to: str, name: str, values: Mapping[str, Mapping[str, Any]]) -> Mail:
    """Template ``name`` in every language, one after another, with each language's values."""
    subjects = [_TEMPLATES[name, lang][0] for lang in LANGUAGES]
    bodies = [_TEMPLATES[name, lang][1].substitute(values[lang]) for lang in LANGUAGES]
    return Mail(to=to, subject=" / ".join(subjects), text="\n\n\n".join(bodies) + "\n")


def code_mail(to: str, code: str, *, minutes: int, server_name: str) -> Mail:
    """The email that carries a login code, in Chinese and English."""
    values = {"code": code, "minutes": minutes, "server_name": server_name}
    return _mail(to, "code_email", dict.fromkeys(LANGUAGES, values))


def reauth_mail(to: str, code: str, *, purpose: str, minutes: int, server_name: str) -> Mail:
    """The email with a second-verification code; it says what the code confirms."""
    common = {"code": code, "minutes": minutes, "server_name": server_name}
    actions = REAUTH_ACTIONS[purpose]
    values = {lang: {**common, "action": actions[lang]} for lang in LANGUAGES}
    return _mail(to, "reauth_email", values)


def update_mail(to: str, *, server_name: str) -> Mail:
    """The email that tells the operator of a security update."""
    values = {"server_name": server_name}
    return _mail(to, "update_email", dict.fromkeys(LANGUAGES, values))


def trial_mail(to: str, *, server_name: str) -> Mail:
    """The email that shows whether emails arrive. A typo in the address takes it to a stranger,
    so it says nothing of the server but its name."""
    values = {"server_name": server_name}
    return _mail(to, "trial_email", dict.fromkeys(LANGUAGES, values))


def email_message(mail: Mail, *, sender: str, server_name: str, now_ms: int) -> EmailMessage:
    message = EmailMessage()
    message["From"] = sender
    message["To"] = mail.to
    message["Subject"] = mail.subject
    message["Date"] = email.utils.formatdate(now_ms / 1000, usegmt=True)
    message["Message-ID"] = email.utils.make_msgid(domain=server_name)
    # RFC 3834: an automatic message, so that out-of-office replies stay away.
    message["Auto-Submitted"] = "auto-generated"
    message.set_content(mail.text)
    return message


# -- SMTP ------------------------------------------------------------------------------


class SmtpMailer:
    """``Mailer`` over SMTP; the blocking client runs on Synapse's thread pool."""

    def __init__(
        self,
        config: SmtpConfig,
        server_name: str,
        run_in_thread: Callable[..., Awaitable[Any]],
        clock_ms: Callable[[], int],
    ) -> None:
        self._config = config
        self._server_name = server_name
        self._client = SmtpClient(config, server_name)
        self._run_in_thread = run_in_thread
        self._clock_ms = clock_ms

    async def send(self, mail: Mail) -> None:
        message = email_message(
            mail,
            sender=self._config.sender,
            server_name=self._server_name,
            now_ms=self._clock_ms(),
        )
        await self._try("email delivery failed", self._client.deliver, message)

    async def check(self) -> None:
        await self._try("the mail server does not let this server in", self._client.log_in)

    async def _try(self, what: str, work: Callable[..., None], *args: Any) -> None:
        try:
            await self._run_in_thread(work, *args)
        except DeliveryFailedError as e:
            logger.warning("%s: %s%s", what, e.detail, f" at {e.step}" if e.step else "")
            raise


class SmtpClient:
    """Blocking, and one connection each time (codes are rare and must not queue). What goes
    wrong is a ``DeliveryFailedError``."""

    def __init__(self, config: SmtpConfig, server_name: str) -> None:
        self._config = config
        self._server_name = server_name

    def deliver(self, message: EmailMessage) -> None:
        self._talk(message)

    def log_in(self) -> None:
        """Connects, logs in if there is a user name, and leaves."""
        self._talk(None)

    def _talk(self, message: EmailMessage | None) -> None:
        config, step = self._config, CONNECT
        client: smtplib.SMTP | None = None
        try:
            client = self._connect()
            self._greet(client)
            if config.username is not None:
                step = LOGIN
                client.login(config.username, config.password or "")
            if message is not None:
                step = MESSAGE
                client.send_message(message)
        except Exception as e:
            # smtplib's exceptions name the recipients: only the type or the status goes on.
            status = getattr(e, "smtp_code", None)
            known = isinstance(status, int) and status > 0
            detail = f"SMTP {status}" if known else type(e).__name__
            raise DeliveryFailedError(_failed_at(e, step), detail) from None
        finally:
            if client is not None:
                # What the server says to that changes nothing: it has taken the email.
                with contextlib.suppress(smtplib.SMTPException, OSError):
                    client.quit()
                client.close()

    def _connect(self) -> smtplib.SMTP:
        host, port, name = self._config.host, self._config.port, self._server_name
        if self._config.security == "tls":
            context = ssl.create_default_context()
            return smtplib.SMTP_SSL(
                host, port, local_hostname=name, timeout=TIMEOUT_S, context=context
            )
        return smtplib.SMTP(host, port, local_hostname=name, timeout=TIMEOUT_S)

    def _greet(self, client: smtplib.SMTP) -> None:
        client.ehlo_or_helo_if_needed()
        if self._config.security == "starttls":
            client.starttls(context=ssl.create_default_context())
            client.ehlo_or_helo_if_needed()


def _failed_at(error: Exception, step: str) -> str | None:
    """What the mail server refused or broke off, while this server was at ``step``. None if it
    was the recipient, or how their address is written."""
    if step != MESSAGE:
        return step
    recipient = (smtplib.SMTPRecipientsRefused, smtplib.SMTPNotSupportedError, ValueError)
    if isinstance(error, recipient):
        return None
    return SENDER if isinstance(error, smtplib.SMTPSenderRefused) else MESSAGE
