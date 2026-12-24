# SPDX-License-Identifier: AGPL-3.0-only
"""What the login part notes of the codes that it sends, for the operator to be told
(governance/condition.py), and the hourly look at the mail server."""

from __future__ import annotations

import pytest

from tests.auth.harness import EMAIL, IDENTITY_KEY, Server, make_server
from usir_synapse.auth.mail import DeliveryFailedError
from usir_synapse.auth.service import (
    MAIL_CHECK_MS,
    MAIL_CHECK_TASK,
    RESEND_AFTER_MS,
    SMS_DAILY_BUDGET,
)
from usir_synapse.auth.sms import DAY_MS
from usir_synapse.common.deliveries import CONNECT, LOGIN, MESSAGE, Outbox, Sending, SmsDay
from usir_synapse.common.testing import resolve

ALICE = "alice@example.org"
OPERATOR = "operator@example.org"
CN = "+8613800138000"
UK = "+447400123456"


@pytest.fixture
def server() -> Server:
    return make_server(email=True, sms=True)


def mails(server: Server) -> Sending:
    outbox = server.module.ctx.deliveries.mail
    assert isinstance(outbox, Outbox)
    return outbox.now


def texts(server: Server) -> Sending:
    outbox = server.module.ctx.deliveries.sms
    assert isinstance(outbox, Outbox)
    return outbox.now


def day(server: Server) -> SmsDay:
    today = server.module.ctx.deliveries.sms_day
    assert today is not None
    return today()


def start(server: Server, method: str, address: str) -> None:
    """A code to ``address``, or a try at one."""
    server.api.clock.advance(RESEND_AFTER_MS)
    body = {"v": 1, "address": address, "challenge": server.challenge(method)}
    if server.mailer.fail or server.sms.fail:
        assert server.fails("POST", f"/auth/{method}/start", body).code == 502
    else:
        server.post(f"/auth/{method}/start", body)


def test_a_server_that_sends_no_codes_has_nothing_to_note() -> None:
    server = make_server()
    deliveries = server.module.ctx.deliveries
    assert (deliveries.mail, deliveries.sms, deliveries.sms_day) == (None, None, None)
    assert MAIL_CHECK_TASK not in server.module.ctx.tasks._periodic


def test_each_code_by_email_is_noted(server: Server) -> None:
    assert mails(server) == Sending()
    start(server, "email", ALICE)
    worked_ts = server.api.clock.now_ms
    assert mails(server) == Sending(worked_ts)
    server.mailer.fail, server.mailer.how = 2, DeliveryFailedError(MESSAGE, "SMTP 554")
    start(server, "email", ALICE)
    start(server, "email", ALICE)
    failure = mails(server).failure
    assert failure is not None
    assert (failure.step, failure.detail, failure.count) == (MESSAGE, "SMTP 554", 2)
    assert failure.last_ts - failure.since_ts == RESEND_AFTER_MS
    start(server, "email", ALICE)
    assert mails(server) == Sending(server.api.clock.now_ms)
    assert texts(server) == Sending()


def test_a_recipient_that_is_refused_is_no_failure(server: Server) -> None:
    server.mailer.fail, server.sms.fail = 1, 0
    start(server, "email", ALICE)
    server.sms.fail = 1
    start(server, "phone", CN)
    assert mails(server) == texts(server) == Sending(refused=1)


def test_each_code_by_sms_is_noted_and_counted(server: Server) -> None:
    start(server, "phone", CN)
    server.sms.fail, server.sms.how = 1, DeliveryFailedError(MESSAGE, "HTTP 402")
    start(server, "phone", CN)
    failure = texts(server).failure
    assert failure is not None and (failure.detail, failure.count) == ("HTTP 402", 1)
    # The budget counts what the gateway was given, taken or not.
    assert day(server) == SmsDay(used=2, budget=200)


def test_second_verifications_count_as_well(server: Server) -> None:
    server.reauth_start("deactivate", "email", email=ALICE)
    assert mails(server) == Sending(server.api.clock.now_ms)
    body = {"v": 1, "purpose": "deactivate", "method": "phone", "address": CN}
    server.post("/auth/reauth/start", {**body, "challenge": server.challenge("phone")})
    assert texts(server) == Sending(server.api.clock.now_ms)


def test_so_do_the_letters_to_the_operator() -> None:
    auth = {"identity_key": IDENTITY_KEY, "email": EMAIL, "operator_email": OPERATOR}
    server = make_server({"auth": auth}, email=True)
    write = server.module.ctx.hooks.write_to_operator
    server.mailer.fail, server.mailer.how = 1, DeliveryFailedError(LOGIN, "SMTP 535")
    with pytest.raises(DeliveryFailedError):
        resolve(write("subject", "text"))
    failure = mails(server).failure
    assert failure is not None and (failure.step, failure.count) == (LOGIN, 1)
    resolve(write("subject", "text"))
    assert mails(server) == Sending(server.api.clock.now_ms)


# -- the hourly look -----------------------------------------------------------------------


def hour(server: Server) -> None:
    # A little less since the last one was through: logging in takes its time as well.
    server.api.clock.advance(MAIL_CHECK_MS - 5_000)
    resolve(server.module.ctx.tasks.run_now(MAIL_CHECK_TASK))


def test_the_mail_server_is_tried_once_an_hour_when_nobody_wants_a_code(server: Server) -> None:
    for count in (1, 2, 3):
        hour(server)
        assert server.mailer.checks == count
        assert mails(server) == Sending(server.api.clock.now_ms)
    assert server.mailer.sent == []


def test_a_password_that_has_expired_shows_without_anybody_logging_in(server: Server) -> None:
    server.mailer.fail, server.mailer.how = 5, DeliveryFailedError(LOGIN, "SMTP 535")
    for _ in range(5):
        hour(server)
    failure = mails(server).failure
    assert failure is not None
    assert (failure.step, failure.detail, failure.count) == (LOGIN, "SMTP 535", 5)
    # Once an hour, also while it fails: some providers lock the account otherwise.
    assert server.mailer.checks == 5
    hour(server)
    assert mails(server) == Sending(server.api.clock.now_ms)


def test_a_login_does_not_say_that_the_emails_are_taken_again(server: Server) -> None:
    server.mailer.fail, server.mailer.how = 1, DeliveryFailedError(MESSAGE, "SMTP 554")
    start(server, "email", ALICE)
    hour(server)
    assert mails(server).worked_ts == server.api.clock.now_ms
    assert mails(server).failure is not None


def test_an_email_that_has_just_gone_out_is_try_enough(server: Server) -> None:
    server.api.clock.advance(MAIL_CHECK_MS // 2 + RESEND_AFTER_MS)
    start(server, "email", ALICE)
    server.api.clock.advance(MAIL_CHECK_MS // 2 - 1)
    resolve(server.module.ctx.tasks.run_now(MAIL_CHECK_TASK))
    assert server.mailer.checks == 0
    hour(server)
    assert server.mailer.checks == 1


def test_an_unknown_error_of_the_check_is_one_of_the_mail_server(server: Server) -> None:
    server.mailer.fail = 1
    hour(server)
    failure = mails(server).failure
    assert failure is not None and failure.step == CONNECT


# -- the daily budget -----------------------------------------------------------------------


def spend(server: Server, *numbers: str) -> None:
    for number in numbers:
        server.api.clock.advance(RESEND_AFTER_MS)
        body = {"v": 1, "address": number, "challenge": server.challenge("phone")}
        try:
            server.post("/auth/phone/start", body)
        except Exception as e:
            assert getattr(e, "code", None) == 429, e


def test_a_budget_that_is_used_up_shows_once_somebody_gets_no_code() -> None:
    server = make_server(sms=True, tunables={SMS_DAILY_BUDGET: 2})
    spend(server, CN, UK)
    assert day(server) == SmsDay(used=2, budget=2)
    spend(server, "+447400123457")
    spent_ts = server.api.clock.now_ms
    assert day(server) == SmsDay(used=2, budget=2, spent_ts=spent_ts)
    # Still so on the next day, for who looks only then, though the count starts anew.
    server.api.clock.advance(DAY_MS - 1)
    assert day(server) == SmsDay(used=0, budget=2, spent_ts=spent_ts)
    # The operator allows more: nothing is lacking any more.
    resolve(server.module.ctx.tunables.update({SMS_DAILY_BUDGET: 3}))
    assert day(server) == SmsDay(used=0, budget=3)


def test_a_server_that_sends_no_sms_on_purpose_lacks_none() -> None:
    server = make_server(sms=True, tunables={SMS_DAILY_BUDGET: 0})
    spend(server, CN)
    assert day(server) == SmsDay(used=0, budget=0)
