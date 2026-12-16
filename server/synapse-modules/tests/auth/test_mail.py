# SPDX-License-Identifier: AGPL-3.0-only
"""The email with a code, the SMTP settings and the SMTP client against a local sink."""

from __future__ import annotations

import logging
import socket
from email import message_from_bytes
from email.header import decode_header, make_header
from pathlib import Path
from typing import Any

import pytest

from tests.auth.smtp_sink import SmtpSink
from usir_synapse.auth.mail import (
    DeliveryFailedError,
    SmtpConfig,
    SmtpMailer,
    code_mail,
    parse_email_config,
)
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
