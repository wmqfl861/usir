# SPDX-License-Identifier: AGPL-3.0-only
"""SMS codes: numbers, the webhook sender, the text, and the limits on sending."""

from __future__ import annotations

import json
import logging
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import ADDRESS, IDENTITY_KEY, SMS, Server, errcode, make_server
from usir_synapse.auth.mail import DeliveryFailedError
from usir_synapse.auth.reauth import PURPOSES
from usir_synapse.auth.service import (
    RESEND_AFTER_MS,
    SENDS_PER_ADDRESS,
    SMS_COUNTRY_PER_HOUR,
    SMS_DAILY_BUDGET,
    parse_config,
)
from usir_synapse.auth.sms import (
    DAY_MS,
    KEEP_DAYS,
    REAUTH_ACTIONS,
    TEMPLATES,
    Sms,
    SmsConfig,
    WebhookSender,
    code_sms,
    parse_phone,
    parse_sms_config,
    reauth_sms,
)
from usir_synapse.common.deliveries import CONNECT, MESSAGE
from usir_synapse.common.service import HttpResponse
from usir_synapse.common.testing import resolve

# Example numbers: China Mobile's service number 13800138000 and the ones after it, the
# examples of libphonenumber for the UK and Hong Kong, the US range 555-01xx kept for
# fiction. No SMS leaves the tests.
CN = "+8613800138000"
CN_2 = "+8613800138001"
CN_3 = "+8613800138002"
US = "+12015550123"
UK = "+447400123456"
HOUR_MS = 60 * 60 * 1000


@pytest.fixture
def server() -> Server:
    return make_server(sms=True)


def refused(server: Server, path: str, body: Any, **kwargs: Any) -> tuple[int, str, dict[str, Any]]:
    error = server.fails("POST", path, body, **kwargs)
    fields = {k: v for k, v in error.error_dict(None).items() if k not in ("errcode", "error")}
    return error.code, errcode(error), fields


def start_body(server: Server, number: str, **extra: Any) -> dict[str, Any]:
    return {"v": 1, "address": number, "challenge": server.challenge("phone"), **extra}


# -- numbers -------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("raw", "e164", "region"),
    [
        (CN, CN, "CN"),
        (f" {CN} ", CN, "CN"),
        (US, US, "US"),  # the US does not tell mobile and fixed numbers apart
        (UK, UK, "GB"),
        ("+85251234567", "+85251234567", "HK"),
    ],
)
def test_numbers_that_get_sms(raw: str, e164: str, region: str) -> None:
    number = parse_phone(raw)
    assert (number.e164, number.region) == (e164, region)
    assert CN not in repr(parse_phone(CN))


@pytest.mark.parametrize(
    "raw",
    [
        "13800138000",  # no country code
        "+86 138 0013 8000",  # not E.164
        "+86-13800138000",
        "008613800138000",
        "+0123456789",
        "+86138",  # too short
        "+8613800138000123",  # too long
        "+861012345678",  # a fixed line in Beijing
        "+8616012345678",  # no such mobile range
        "+80012345678",  # an international freephone number, no country
        "+449012345678",  # premium rate (libphonenumber's examples from here on)
        "+19002345678",
        "+8616812345",
        "+868001234567",  # toll free
        "+864001234567",  # shared cost
        "+445612345678",  # VoIP
        "",
    ],
)
def test_numbers_that_do_not(raw: str) -> None:
    with pytest.raises(ValueError) as raised:
        parse_phone(raw)
    assert "+" not in str(raised.value)


# -- configuration ---------------------------------------------------------------------


def test_the_configuration() -> None:
    config = parse_sms_config({"provider": "webhook", "url": "https://sms.example/send"})
    assert config == SmsConfig("webhook", "https://sms.example/send", None, "U社")
    with_token = parse_sms_config({**SMS, "token": "t0ken", "signature": "某社"})
    assert (with_token.token, with_token.signature) == ("t0ken", "某社")
    assert "t0ken" not in repr(with_token)


def test_the_token_can_come_from_a_file(tmp_path: Any) -> None:
    path = tmp_path / "token"
    path.write_text("t0ken\n", encoding="utf-8")
    assert parse_sms_config({**SMS, "token_path": str(path)}).token == "t0ken"
    with pytest.raises(ValueError, match="cannot be read"):
        parse_sms_config({**SMS, "token_path": str(tmp_path / "missing")})


@pytest.mark.parametrize(
    ("raw", "message"),
    [
        ("webhook", "must be a mapping"),
        ({**SMS, "api_key": "x"}, "unknown options"),
        ({**SMS, "provider": "twilio"}, "provider must be one of"),
        ({"provider": "webhook"}, "url must be"),
        ({**SMS, "url": "ftp://sms.example"}, "url must be"),
        ({**SMS, "token": "a", "token_path": "/x"}, "not both"),
        ({**SMS, "token": "a b"}, "token must be"),
        ({**SMS, "signature": "【U社】"}, "signature must be"),
        ({**SMS, "signature": "[U社]"}, "signature must be"),
        ({**SMS, "signature": "U 社"}, "signature must be"),
        ({**SMS, "signature": "U"}, "signature must be"),
        ({**SMS, "signature": "x" * 19}, "signature must be"),
    ],
)
def test_bad_configurations(raw: Any, message: str) -> None:
    with pytest.raises(ValueError, match=message):
        parse_sms_config(raw)


def test_sms_needs_the_identity_key() -> None:
    with pytest.raises(ValueError, match="needs identity_key"):
        parse_config({"sms": SMS})
    assert parse_config({"sms": SMS, "identity_key": IDENTITY_KEY}).sms is not None


# -- the text ----------------------------------------------------------------------------


def test_the_text() -> None:
    sms = code_sms(parse_phone(CN), "123456", minutes=10, signature="U社")
    assert sms == Sms(CN, "【U社】验证码 123456，10 分钟内有效。请勿告诉他人。", "code", "123456")
    abroad = code_sms(parse_phone(UK), "123456", minutes=10, signature="U社")
    assert abroad.text.splitlines() == [
        "【U社】验证码 123456，10 分钟内有效。请勿告诉他人。",
        "U社 code 123456, valid for 10 minutes. Do not share it.",
    ]
    reauth = reauth_sms(
        parse_phone(CN), "654321", purpose="deactivate", minutes=10, signature="U社"
    )
    assert reauth.text == ("【U社】验证码 654321，用于注销账号，10 分钟内有效。请勿告诉他人。")
    assert (reauth.template, reauth.code) == ("reauth_deactivate", "654321")
    assert CN not in repr(sms) and "123456" not in repr(sms)


def test_every_text_has_a_template_name() -> None:
    # A sender for a provider of registered templates maps these names to its IDs.
    assert set(REAUTH_ACTIONS) == set(PURPOSES)
    names = {code_sms(parse_phone(CN), "123456", minutes=10, signature="U社").template}
    for purpose in PURPOSES:
        sms = reauth_sms(parse_phone(CN), "123456", purpose=purpose, minutes=10, signature="U社")
        names.add(sms.template)
    assert names == set(TEMPLATES)


# -- the webhook sender ----------------------------------------------------------------


class Recorder:
    def __init__(self, code: int = 200, error: Exception | None = None) -> None:
        self.code, self.error = code, error
        self.calls: list[tuple[str, str, dict[str, str], bytes | None]] = []

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        self.calls.append((method, url, headers, body))
        if self.error is not None:
            raise self.error
        return HttpResponse(self.code, b'{"id": "1"}')


def test_the_webhook_posts_json() -> None:
    http = Recorder()
    sender = WebhookSender(parse_sms_config(SMS), http)
    resolve(sender.send(Sms(CN, "【U社】验证码 123456", "code", "123456")))
    ((method, url, headers, body),) = http.calls
    assert (method, url) == ("POST", SMS["url"])
    assert headers == {"Content-Type": "application/json"}
    assert json.loads(body or b"") == {"to": CN, "text": "【U社】验证码 123456"}
    with_token = WebhookSender(parse_sms_config({**SMS, "token": "t0ken"}), http)
    resolve(with_token.send(Sms(CN, "x", "code", "123456")))
    assert http.calls[-1][2]["Authorization"] == "Bearer t0ken"


@pytest.mark.parametrize(
    ("http", "step", "detail"),
    [
        (Recorder(code=500), MESSAGE, "HTTP 500"),
        (Recorder(code=402), MESSAGE, "HTTP 402"),
        (Recorder(code=302), MESSAGE, "HTTP 302"),
        (Recorder(error=OSError(CN)), CONNECT, "OSError"),
        # Only this number. Anybody can make one up, so it says nothing about the provider.
        (Recorder(code=400), None, "HTTP 400"),
        (Recorder(code=422), None, "HTTP 422"),
    ],
)
def test_a_provider_that_does_not_take_it(
    http: Recorder, step: str | None, detail: str, caplog: pytest.LogCaptureFixture
) -> None:
    sender = WebhookSender(parse_sms_config(SMS), http)
    with caplog.at_level(logging.INFO), pytest.raises(DeliveryFailedError) as raised:
        resolve(sender.send(Sms(CN, "【U社】验证码 123456", "code", "123456")))
    assert (raised.value.step, raised.value.detail) == (step, detail)
    assert "SMS provider" in caplog.text
    assert CN not in caplog.text and "123456" not in caplog.text


# -- logging in --------------------------------------------------------------------------


def test_a_new_number_registers_then_logs_in(server: Server) -> None:
    started = server.phone_start(CN)
    assert set(started) == {"v", "session_id", "expires_ts", "resend_after_ms"}
    (sms,) = server.sms.sent
    assert sms.to == CN
    result = server.phone_verify(started["session_id"], server.sms.code(CN))
    assert result["new_account"] is True
    server.api.clock.advance(RESEND_AFTER_MS)
    again = server.phone_login(CN)
    assert (again["user_id"], again["new_account"]) == (result["user_id"], False)


def test_starting_looks_the_same_with_and_without_an_account(server: Server) -> None:
    server.phone_login(CN)
    server.api.clock.advance(RESEND_AFTER_MS)
    with_account, without = server.phone_start(CN), server.phone_start(CN_2)
    assert set(with_account) == set(without)
    assert with_account["resend_after_ms"] == without["resend_after_ms"]
    first, second = (server.sms.to(number)[-1] for number in (CN, CN_2))
    assert first.text.replace(first.code, "") == second.text.replace(second.code, "")
    assert first.template == second.template == "code"


def test_server_info_lists_phone_only_with_sms() -> None:
    _, info = make_server(sms=True).request("GET", "/server_info")
    assert "phone" in info["registration"]["methods"]
    assert "phone" in info["registration"]["challenge"]
    plain = make_server()
    _, info = plain.request("GET", "/server_info")
    assert "phone" not in info["registration"]["login_methods"]
    body = {"v": 1, "address": CN, "challenge": {"challenge_id": "x", "solution": "x"}}
    assert refused(plain, "/auth/phone/start", body)[:2] == (403, "USIR_AUTH_METHOD_DISABLED")


def test_email_and_phone_are_different_identities() -> None:
    server = make_server(sms=True, email=True)
    by_phone = server.phone_login(CN)["user_id"]
    assert server.email_login("alice@example.org")["user_id"] != by_phone


@pytest.mark.parametrize("raw", ["13800138000", "+861012345678", "+86 138 0013 8000"])
def test_a_number_that_cannot_get_sms_is_refused(server: Server, raw: str) -> None:
    code, err, _ = refused(server, "/auth/phone/start", start_body(server, raw))
    assert (code, err) == (400, "M_INVALID_PARAM")
    assert server.sms.sent == []


def test_a_failed_send_is_a_502_and_leaves_no_session(server: Server) -> None:
    server.sms.fail = 1
    code, err, _ = refused(server, "/auth/phone/start", start_body(server, CN))
    assert (code, err) == (502, "USIR_AUTH_DELIVERY_FAILED")
    server.api.clock.advance(RESEND_AFTER_MS)
    assert server.phone_login(CN)["new_account"] is True


def test_a_code_by_sms_does_not_log_in_by_email() -> None:
    server = make_server(sms=True, email=True)
    started = server.phone_start(CN)
    body = {"v": 1, "session_id": started["session_id"], "code": server.sms.code(CN)}
    assert refused(server, "/auth/email/verify", body)[1] == "USIR_AUTH_CODE_EXPIRED"


# -- limits --------------------------------------------------------------------------


def test_one_number_gets_one_sms_a_minute_and_five_an_hour(server: Server) -> None:
    server.phone_start(CN)
    code, err, fields = refused(server, "/auth/phone/start", start_body(server, CN))
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    assert 0 < fields["retry_in_ms"] <= RESEND_AFTER_MS
    for _ in range(4):
        server.api.clock.advance(RESEND_AFTER_MS)
        server.phone_start(CN)
    server.api.clock.advance(RESEND_AFTER_MS)
    code, err, fields = refused(server, "/auth/phone/start", start_body(server, CN))
    assert err == "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED"
    assert fields["retry_in_ms"] > RESEND_AFTER_MS  # the hourly limit, not the spacing
    assert len(server.sms.to(CN)) == 5
    server.phone_start(CN_2)  # another number is not held up


def test_one_number_gets_ten_sms_a_day(server: Server) -> None:
    for _hours in range(2):
        for _ in range(5):
            server.phone_start(CN)
            server.api.clock.advance(RESEND_AFTER_MS)
        server.api.clock.advance(HOUR_MS)  # the hourly limit is full again
    code, err, _ = refused(server, "/auth/phone/start", start_body(server, CN))
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    assert len(server.sms.to(CN)) == 10
    server.api.clock.advance(3 * HOUR_MS)  # ten a day: one more every 2.4 hours
    server.phone_start(CN)
    assert len(server.sms.to(CN)) == 11


def test_each_country_has_an_hourly_limit(caplog: pytest.LogCaptureFixture) -> None:
    server = make_server(sms=True, tunables={SMS_COUNTRY_PER_HOUR: 2})
    server.phone_start(CN)
    server.phone_start(CN_2, address="203.0.113.8")
    with caplog.at_level(logging.WARNING):
        code, err, fields = refused(
            server, "/auth/phone/start", start_body(server, CN_3), address="203.0.113.9"
        )
        refused(server, "/auth/phone/start", start_body(server, CN_3), address="203.0.113.9")
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    assert fields["retry_in_ms"] > 0
    # Alerted once, by country: no number.
    assert caplog.text.count("SMS codes to CN reached the limit of 2 an hour") == 1
    assert "138" not in caplog.text and "150" not in caplog.text
    server.phone_start(UK)  # other countries go on
    server.api.clock.advance(HOUR_MS)
    server.phone_start(CN_3, address="203.0.113.9")


def test_the_daily_budget(caplog: pytest.LogCaptureFixture) -> None:
    server = make_server(sms=True, tunables={SMS_DAILY_BUDGET: 2})
    clock = server.api.clock
    clock.advance(DAY_MS - clock.now_ms % DAY_MS)  # 00:00 UTC
    clock.advance(HOUR_MS)  # 01:00 UTC
    server.phone_start(CN)
    server.phone_start(UK, address="203.0.113.8")
    with caplog.at_level(logging.ERROR):
        code, err, fields = refused(
            server, "/auth/phone/start", start_body(server, US), address="203.0.113.9"
        )
        refused(server, "/auth/phone/start", start_body(server, CN_2), address="203.0.113.10")
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    assert fields["retry_in_ms"] == 23 * HOUR_MS  # until 00:00 UTC
    assert caplog.text.count("the daily SMS budget of 2 is used up") == 1
    assert server.auth.sms_budget.sent_today() == 2

    # A restart keeps the count of the day.
    restarted = make_server(sms=True, tunables={SMS_DAILY_BUDGET: 2}, restart_of=server)
    assert restarted.auth.sms_budget.sent_today() == 2
    refused(restarted, "/auth/phone/start", start_body(restarted, US), address="203.0.113.9")

    # Raising the budget takes effect at once; the next day starts from zero. (A refused
    # request still counted against its number's limits: one a minute.)
    resolve(restarted.auth.ctx.tunables.update({SMS_DAILY_BUDGET: 3}))
    clock.advance(RESEND_AFTER_MS)
    restarted.phone_start(US, address="203.0.113.9")
    clock.advance(23 * HOUR_MS - RESEND_AFTER_MS)
    restarted.phone_start(CN_2, address="203.0.113.10")
    assert restarted.auth.sms_budget.sent_today() == 1


def test_a_budget_of_zero_sends_nothing(server: Server) -> None:
    resolve(server.auth.ctx.tunables.update({SMS_DAILY_BUDGET: 0}))
    code, err, _ = refused(server, "/auth/phone/start", start_body(server, CN))
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    assert server.sms.sent == []


def test_old_counts_are_swept(server: Server) -> None:
    server.phone_start(CN)
    assert server.api.db.query("SELECT sent FROM usir_auth_sms_sent") == [(1,)]
    server.api.clock.advance(KEEP_DAYS * DAY_MS)
    server.run_sweep()
    assert server.api.db.query("SELECT sent FROM usir_auth_sms_sent") == [(1,)]
    server.api.clock.advance(DAY_MS)
    server.run_sweep()
    assert server.api.db.query("SELECT sent FROM usir_auth_sms_sent") == []


def test_limits_are_checked_after_the_puzzle(server: Server) -> None:
    # Without a solved puzzle nothing is counted: the number can still get its SMS.
    body = {"v": 1, "address": CN, "challenge": {"challenge_id": "x", "solution": "AAAAAAAAAAA"}}
    for _ in range(3):
        with pytest.raises(SynapseError):
            server.request("POST", "/auth/phone/start", body)
    server.phone_start(CN)


# -- second verification ---------------------------------------------------------------


def reauth_phone(server: Server, number: str, purpose: str = "deactivate", **fields: Any) -> Any:
    body = {
        "v": 1,
        "purpose": purpose,
        "method": "phone",
        "address": number,
        "challenge": server.challenge("phone"),
        **fields,
    }
    started = server.post("/auth/reauth/start", body)
    code = server.sms.code(number)
    return started, {"v": 1, "reauth_id": started["reauth_id"], "code": code}


def test_a_second_verification_by_sms(server: Server) -> None:
    user_id = server.phone_login(CN)["user_id"]
    server.api.clock.advance(RESEND_AFTER_MS)
    started, verify = reauth_phone(server, CN)
    assert started["method"] == "phone"
    assert "用于注销账号" in server.sms.to(CN)[-1].text
    answer = server.post("/auth/reauth/verify", verify)
    assert answer["user_id"] == user_id
    # The code of a second verification never logs in.
    server.api.clock.advance(RESEND_AFTER_MS)
    started, verify = reauth_phone(server, CN, user_id=user_id)
    body = {"v": 1, "session_id": started["reauth_id"], "code": verify["code"]}
    assert refused(server, "/auth/phone/verify", body)[1] == "USIR_AUTH_CODE_EXPIRED"


def test_a_second_verification_with_another_number_fails(server: Server) -> None:
    user_id = server.phone_login(CN)["user_id"]
    server.phone_login(CN_2)
    server.api.clock.advance(RESEND_AFTER_MS)
    _, verify = reauth_phone(server, CN_2, user_id=user_id)
    code, err, _ = refused(server, "/auth/reauth/verify", verify)
    assert (code, err) == (403, "USIR_AUTH_REAUTH_WRONG_ACCOUNT")


def test_second_verifications_count_against_the_same_limits(server: Server) -> None:
    server.phone_login(CN)
    body = {
        "v": 1,
        "purpose": "deactivate",
        "method": "phone",
        "address": CN,
        "challenge": server.challenge("phone"),
    }
    code, err, _ = refused(server, "/auth/reauth/start", body)
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")


# -- nothing in the logs -----------------------------------------------------------------


def test_numbers_and_codes_stay_out_of_the_logs(caplog: pytest.LogCaptureFixture) -> None:
    with caplog.at_level(logging.DEBUG):
        server = make_server(sms=True)
        server.phone_login(CN)
        server.api.clock.advance(RESEND_AFTER_MS)
        _, verify = reauth_phone(server, CN)
        server.post("/auth/reauth/verify", verify)
    codes = [sms.text.split("验证码 ")[1][:6] for sms in server.sms.sent]
    for secret in [CN, CN[1:], CN[3:], *codes]:
        assert secret not in caplog.text
    assert "sent a code by phone" in caplog.text


def test_one_client_address_gets_ten_sms_then_ten_an_hour(server: Server) -> None:
    for n in range(10):
        server.phone_start(f"+86138001380{n + 10:02d}", address=ADDRESS)
    code, err, fields = refused(server, "/auth/phone/start", start_body(server, CN))
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
    assert 0 < fields["retry_in_ms"] <= HOUR_MS / 10
    server.phone_start(CN, address="203.0.113.8")  # another address goes on


def test_the_operator_can_allow_more_per_address() -> None:
    server = make_server(sms=True, tunables={SENDS_PER_ADDRESS: 30})
    for n in range(30):
        server.api.clock.advance(2000)  # requests and puzzles: one every 2 s per address
        server.phone_start(f"+86138001380{n + 10:02d}", address=ADDRESS)
    code, err, _ = refused(server, "/auth/phone/start", start_body(server, CN))
    assert (code, err) == (429, "USIR_AUTH_DELIVERY_LIMIT_EXCEEDED")
