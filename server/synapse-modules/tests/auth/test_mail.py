# SPDX-License-Identifier: AGPL-3.0-only
"""The email with a code, the SMTP settings and the SMTP client against a local sink."""

from __future__ import annotations

import logging
import socket
import ssl
from collections.abc import Callable
from datetime import UTC, datetime, timedelta
from email import message_from_bytes
from email.header import decode_header, make_header
from pathlib import Path
from typing import Any

import pytest
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID

from tests.auth.smtp_sink import SmtpSink
from usir_synapse.auth.mail import (
    DeliveryFailedError,
    SmtpConfig,
    SmtpMailer,
    code_mail,
    parse_email_config,
    trial_mail,
)
from usir_synapse.common.deliveries import CONNECT, LOGIN, MESSAGE, SENDER
from usir_synapse.common.testing import FakeClock, resolve

TO = "alice@example.org"


async def run(f: Any, *args: Any) -> Any:
    return f(*args)


def mailer(config: SmtpConfig) -> SmtpMailer:
    return SmtpMailer(config, "hs1.usir.test", run, lambda: FakeClock().now_ms)


# -- settings ------------------------------------------------------------------------------


def test_settings_with_defaults() -> None:
    config = parse_email_config({"smtp_host": "smtp.example.org", "from": "U社 <c@example.org>"})
    assert (config.host, config.port, config.security) == ("smtp.example.org", 587, "starttls")
    assert (config.username, config.password) == (None, None)
    for security, port in (("tls", 465), ("none", 25)):
        raw = {"smtp_host": "h", "smtp_security": security, "from": "c@x.org"}
        assert parse_email_config(raw).port == port


def test_the_password_can_come_from_a_file(tmp_path: Path) -> None:
    secret = tmp_path / "smtp_password"
    secret.write_text("s3cret\n", encoding="utf-8")
    raw = {"smtp_host": "h", "from": "c@x.org", "smtp_user": "u", "smtp_password_path": str(secret)}
    config = parse_email_config(raw)
    assert config.password == "s3cret"
    assert "s3cret" not in repr(config)


@pytest.mark.parametrize(
    ("raw", "message"),
    [
        ([], "mapping"),
        ({"from": "c@x.org"}, "smtp_host"),
        ({"smtp_host": "h"}, "from"),
        ({"smtp_host": "h", "from": "nobody"}, "from"),
        ({"smtp_host": "h", "from": "c@x.org\nBcc: y@x.org"}, "one line"),
        ({"smtp_host": "h", "from": "c@x.org", "smtp_security": "ssl"}, "smtp_security"),
        ({"smtp_host": "h", "from": "c@x.org", "smtp_port": 0}, "smtp_port"),
        ({"smtp_host": "h", "from": "c@x.org", "smtp_port": "25"}, "smtp_port"),
        ({"smtp_host": "h", "from": "c@x.org", "smtp_user": "u"}, "go together"),
        ({"smtp_host": "h", "from": "c@x.org", "smtp_password": "p"}, "go together"),
        (
            {"smtp_host": "h", "from": "c@x.org", "smtp_password": "p", "smtp_password_path": "x"},
            "not both",
        ),
        ({"smtp_host": "h", "from": "c@x.org", "smtp_password_path": "/nonexistent"}, "read"),
        ({"smtp_host": "h", "from": "c@x.org", "smtp_tls": True}, "unknown"),
    ],
)
def test_bad_settings(raw: Any, message: str) -> None:
    with pytest.raises(ValueError, match=message):
        parse_email_config(raw)


# -- the email ------------------------------------------------------------------------------


def test_the_email_has_the_code_in_both_languages() -> None:
    mail = code_mail(TO, "042917", minutes=10, server_name="hs1.usir.test")
    assert mail.to == TO
    assert mail.subject == "U社 验证码 / U社 verification code"
    assert mail.text.count("042917") == 2
    assert mail.text.count("hs1.usir.test") == 2
    assert "10 分钟" in mail.text
    assert "10 minutes" in mail.text
    assert "$" not in mail.text


def test_the_email_to_try_the_way_says_no_more_of_the_server_than_its_name() -> None:
    """A typo in the address takes it to a stranger."""
    mail = trial_mail(TO, server_name="hs1.usir.test")
    assert mail.to == TO
    assert mail.subject == "U社 服务器试寄的一封信 / Test email from a U社 server"
    assert mail.text.count("hs1.usir.test") == 2
    for more in ("http", "usir-admin", "/admin", "@", "$"):
        assert more not in mail.text


# -- SMTP -------------------------------------------------------------------------------------


@pytest.fixture
def sink() -> Any:
    with SmtpSink() as running:
        yield running


def test_a_plain_delivery(sink: SmtpSink) -> None:
    config = SmtpConfig("127.0.0.1", sink.port, "none", "U社 <codes@hs1.usir.test>")
    resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="hs1.usir.test")))
    (envelope,) = sink.received
    assert envelope.mail_from == "codes@hs1.usir.test"
    assert envelope.rcpt_to == [TO]
    assert envelope.helo == "hs1.usir.test"
    message = message_from_bytes(envelope.data)
    subject = str(make_header(decode_header(message["Subject"])))
    assert subject == "U社 验证码 / U社 verification code"
    assert message["To"] == TO
    assert message["Auto-Submitted"] == "auto-generated"
    assert message["Message-ID"].endswith("@hs1.usir.test>")
    body = message.get_payload(decode=True).decode(message.get_content_charset())
    assert body.count("042917") == 2


def test_login_when_configured(sink: SmtpSink) -> None:
    config = SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test", "user", "pw")
    resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="x")))
    assert sink.logins == [("user", "pw")]


def test_starttls_is_required_when_asked_for(
    sink: SmtpSink, caplog: pytest.LogCaptureFixture
) -> None:
    config = SmtpConfig("127.0.0.1", sink.port, "starttls", "codes@hs1.usir.test")
    with caplog.at_level(logging.DEBUG), pytest.raises(DeliveryFailedError):
        resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="x")))
    assert sink.received == []
    assert TO not in caplog.text
    assert "042917" not in caplog.text


@pytest.fixture
def certificate(tmp_path: Path) -> Callable[..., ssl.SSLContext]:
    """Makes the certificate of a mail server, which is in ``trusted.pem`` afterwards."""

    def make(name: str, *, days: int = 1) -> ssl.SSLContext:
        key = ec.generate_private_key(ec.SECP256R1())
        subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)])
        end = datetime.now(UTC) + timedelta(days=days)
        signed = (
            x509.CertificateBuilder()
            .subject_name(subject)
            .issuer_name(subject)
            .public_key(key.public_key())
            .serial_number(x509.random_serial_number())
            .not_valid_before(end - timedelta(days=30))
            .not_valid_after(end)
            .add_extension(x509.SubjectAlternativeName([x509.DNSName(name)]), critical=False)
            .add_extension(x509.BasicConstraints(ca=True, path_length=None), critical=True)
            .sign(key, hashes.SHA256())
        )
        public = signed.public_bytes(serialization.Encoding.PEM)
        private = key.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
        (tmp_path / "trusted.pem").write_bytes(public)
        (tmp_path / "server.pem").write_bytes(private + public)
        context = ssl.create_default_context(ssl.Purpose.CLIENT_AUTH)
        context.load_cert_chain(tmp_path / "server.pem")
        return context

    return make


@pytest.mark.parametrize("security", ["tls", "starttls"])
def test_an_encrypted_delivery(
    certificate: Callable[..., ssl.SSLContext],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    security: str,
) -> None:
    """The ways that mail servers take emails from others today: neither the password nor the
    address nor the code is readable on the way."""
    with SmtpSink(certificate("localhost"), security) as sink:
        monkeypatch.setenv("SSL_CERT_FILE", str(tmp_path / "trusted.pem"))
        config = SmtpConfig("localhost", sink.port, security, "codes@hs1.usir.test", "user", "pw")
        resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="x")))
    (envelope,) = sink.received
    assert (envelope.helo, envelope.rcpt_to) == ("hs1.usir.test", [TO])
    assert sink.logins == [("user", "pw")]
    assert sink.readable == ([] if security == "tls" else ["EHLO", "STARTTLS"])


@pytest.mark.parametrize("security", ["tls", "starttls"])
@pytest.mark.parametrize("wrong", ["name", "issuer", "date"])
def test_nothing_goes_to_a_mail_server_with_another_certificate(
    certificate: Callable[..., ssl.SSLContext],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    security: str,
    wrong: str,
) -> None:
    name = "other.example.org" if wrong == "name" else "localhost"
    with SmtpSink(certificate(name, days=-1 if wrong == "date" else 1), security) as sink:
        if wrong != "issuer":
            monkeypatch.setenv("SSL_CERT_FILE", str(tmp_path / "trusted.pem"))
        error = send(
            SmtpConfig("localhost", sink.port, security, "codes@hs1.usir.test", "user", "pw")
        )
    assert (error.step, error.detail) == (CONNECT, "SSLCertVerificationError")
    assert (sink.logins, sink.received) == ([], [])
    assert set(sink.commands) <= {"EHLO", "STARTTLS"}


def test_refused_recipients_leave_no_address_in_the_log(
    sink: SmtpSink, caplog: pytest.LogCaptureFixture
) -> None:
    sink.refuse_rcpt = True
    config = SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test")
    with caplog.at_level(logging.DEBUG), pytest.raises(DeliveryFailedError) as raised:
        resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="x")))
    assert "SMTPRecipientsRefused" in caplog.text
    assert TO not in caplog.text
    assert TO not in repr(raised.value)
    assert raised.value.__cause__ is None


def test_an_unreachable_server_fails_cleanly(caplog: pytest.LogCaptureFixture) -> None:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    config = SmtpConfig("127.0.0.1", port, "none", "codes@hs1.usir.test")
    with caplog.at_level(logging.DEBUG), pytest.raises(DeliveryFailedError):
        resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="x")))
    assert TO not in caplog.text


def send(config: SmtpConfig) -> DeliveryFailedError:
    """The error of an email that does not go out."""
    with pytest.raises(DeliveryFailedError) as raised:
        resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="x")))
    return raised.value


@pytest.mark.parametrize(
    ("command", "answer", "step", "detail"),
    [
        ("EHLO", "", CONNECT, "SMTPServerDisconnected"),
        ("AUTH", f"535 5.7.8 not {TO}", LOGIN, "SMTP 535"),
        ("AUTH", "", LOGIN, "SMTPServerDisconnected"),
        ("MAIL", f"553 5.7.1 not yours, {TO}", SENDER, "SMTP 553"),
        ("DATA", "", MESSAGE, "SMTPServerDisconnected"),
        (".", f"554 5.7.1 no spam for {TO}", MESSAGE, "SMTP 554"),
        # Most often mistyped, and anybody can make one up: not a step that went wrong.
        ("RCPT", f"550 5.1.1 no such user {TO}", None, "SMTPRecipientsRefused"),
        ("RCPT", f"421 4.7.0 too many errors {TO}", None, "SMTPRecipientsRefused"),
    ],
)
def test_the_step_that_fails_is_told_apart(
    sink: SmtpSink,
    caplog: pytest.LogCaptureFixture,
    command: str,
    answer: str,
    step: str | None,
    detail: str,
) -> None:
    sink.answers[command] = answer
    config = SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test", "user", "pw")
    with caplog.at_level(logging.DEBUG):
        error = send(config)
    assert (error.step, error.detail) == (step, detail)
    at = f" at {step}" if step is not None else ""
    assert caplog.messages == [f"email delivery failed: {detail}{at}"]


def test_a_server_that_greets_nobody_is_not_reached(sink: SmtpSink) -> None:
    sink.answers.update(EHLO="501 5.5.4 bad name", HELO="501 5.5.4 bad name")
    error = send(SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test"))
    assert (error.step, error.detail) == (CONNECT, "SMTP 501")


def test_an_address_that_the_mail_server_cannot_write_is_refused(sink: SmtpSink) -> None:
    config = SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test")
    with pytest.raises(DeliveryFailedError) as raised:
        resolve(
            mailer(config).send(code_mail("爱丽丝@example.org", "1", minutes=1, server_name="x"))
        )
    assert (raised.value.step, raised.value.detail) == (None, "SMTPNotSupportedError")


@pytest.mark.parametrize("answer", ["250 2.0.0 OK", "500 5.5.1 what?", ""])
def test_an_email_that_was_taken_has_gone_out_whatever_comes_after_it(
    sink: SmtpSink, answer: str
) -> None:
    sink.answers["QUIT"] = answer
    config = SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test")
    resolve(mailer(config).send(code_mail(TO, "042917", minutes=10, server_name="x")))
    assert len(sink.received) == 1


# -- whether the mail server lets this server log in -------------------------------------------


def test_the_check_logs_in_and_leaves(sink: SmtpSink) -> None:
    config = SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test", "user", "pw")
    resolve(mailer(config).check())
    assert sink.logins == [("user", "pw")]
    assert sink.commands == ["EHLO", "AUTH", "QUIT"]


def test_the_check_of_a_relay_without_a_login_only_greets_it(sink: SmtpSink) -> None:
    resolve(mailer(SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test")).check())
    assert sink.commands == ["EHLO", "QUIT"]


def test_a_check_that_fails_says_where_and_tries_once(
    sink: SmtpSink, caplog: pytest.LogCaptureFixture
) -> None:
    sink.answers["AUTH"] = "535 5.7.8 no, codes@example.org"
    config = SmtpConfig("127.0.0.1", sink.port, "none", "codes@hs1.usir.test", "user", "pw")
    with caplog.at_level(logging.DEBUG), pytest.raises(DeliveryFailedError) as raised:
        resolve(mailer(config).check())
    assert (raised.value.step, raised.value.detail) == (LOGIN, "SMTP 535")
    assert caplog.messages == ["the mail server does not let this server in: SMTP 535 at login"]
    assert sink.commands.count("AUTH") == 1
