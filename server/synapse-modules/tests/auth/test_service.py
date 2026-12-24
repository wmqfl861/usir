# SPDX-License-Identifier: AGPL-3.0-only
"""The auth sub-package as a whole: tunables, server_info, the challenge endpoint, config."""

from __future__ import annotations

import pytest

from tests.auth.harness import (
    CLIENT,
    EMAIL,
    IDENTITY_KEY,
    RecordingMailer,
    Server,
    errcode,
    make_server,
    seed_of,
)
from usir_synapse.auth.mail import DeliveryFailedError, Mail
from usir_synapse.common import registry
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeRequest, resolve


def server_info(server: Server) -> dict[str, object]:
    request = FakeRequest("GET", CLIENT + "/server_info")
    status, body = resolve(server.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]
    assert status == 200
    return body


def test_server_info_shows_the_registration_settings(server: Server) -> None:
    registration = server_info(server)["registration"]
    assert registration == {
        "methods": ["key"],
        "login_methods": ["key"],
        "invite_code_required": False,
        "challenge": {
            "key": {"alg": "argon2id", "memory_kib": 1024, "iterations": 1, "difficulty": 2}
        },
    }


def test_tunable_changes_show_at_once(server: Server) -> None:
    resolve(
        server.module.ctx.tunables.update(
            {
                "auth.invite_code_required": True,
                "auth.registration_key": False,
                "auth.pow_difficulty_key": 9,
            }
        )
    )
    registration = server_info(server)["registration"]
    assert registration["methods"] == [] and registration["login_methods"] == ["key"]
    assert registration["invite_code_required"] is True
    assert registration["challenge"]["key"]["difficulty"] == 9  # type: ignore[index]


def test_default_tunables() -> None:
    server = make_server({"tunables": {}})
    tunables = server.module.ctx.tunables
    defaults = {t.key: t.default for t in tunables.definitions() if t.key.startswith("auth.")}
    assert defaults["auth.pow_memory_kib"] == 8192
    assert defaults["auth.pow_iterations"] == 1
    assert defaults["auth.pow_difficulty_email"] == 5
    assert defaults["auth.pow_difficulty_key"] == 8
    assert defaults["auth.registrations_per_hour"] == 5
    assert defaults["auth.takeover_idle_minutes"] == 10
    assert defaults["auth.invite_code_required"] is False
    assert all(defaults[f"auth.registration_{m}"] for m in ("email", "phone", "google", "apple"))


def test_challenges_for_methods_that_are_not_here(server: Server) -> None:
    for method in ("email", "phone", "google", "apple"):
        error = server.fails("POST", "/auth/challenge", {"v": 1, "method": method})
        assert (error.code, errcode(error)) == (403, "USIR_AUTH_METHOD_DISABLED")
        assert error.error_dict(None)["method"] == method
    error = server.fails("POST", "/auth/challenge", {"v": 1, "method": "password"})
    assert (error.code, errcode(error)) == (400, "M_INVALID_PARAM")


def test_challenges_are_limited_per_address(server: Server) -> None:
    for _ in range(20):
        server.post("/auth/challenge", {"v": 1, "method": "key"}, address="192.0.2.1")
    error = server.fails("POST", "/auth/challenge", {"v": 1, "method": "key"}, address="192.0.2.1")
    assert (error.code, errcode(error)) == (429, "M_LIMIT_EXCEEDED")


def test_one_part_of_the_sweep_does_not_stop_the_others(
    server: Server, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    result = server.key_login(seed_of("key1"))  # a grant that nobody uses
    server.api.clock.advance(result["expires_in_ms"])
    swept: list[str] = []

    async def fails() -> None:
        raise ConnectionError("the database is restarting")

    async def last() -> None:
        swept.append("SMS budget")

    monkeypatch.setattr(server.auth.nonces, "sweep", fails)
    monkeypatch.setattr(server.auth.sms_budget, "sweep", last)
    server.run_sweep()
    assert server.api.db.query("SELECT 1 FROM usir_auth_login_grants") == []  # before it
    assert swept == ["SMS budget"]  # and after it
    (record,) = [r for r in caplog.records if r.name == "usir_synapse.auth.service"]
    assert record.levelname == "ERROR" and "nonces" in record.getMessage()


def test_the_others_write_to_the_operator_through_a_hook() -> None:
    operator = "operator@example.org"
    auth = {"identity_key": IDENTITY_KEY, "email": EMAIL}
    without = make_server({"auth": auth})
    assert without.module.ctx.hooks.write_to_operator.owners == []

    server = make_server({"auth": {**auth, "operator_email": operator}})
    server.auth.mailer = RecordingMailer()
    write = server.module.ctx.hooks.write_to_operator
    assert write.owners == ["wp1"]
    resolve(write("主题 / Subject", "正文\n"))
    assert server.mailer.sent == [Mail(operator, "主题 / Subject", "正文\n")]
    server.mailer.fail = 1
    with pytest.raises(DeliveryFailedError):
        resolve(write("主题 / Subject", "正文\n"))


def test_the_login_issuer_is_offered_to_other_modules(server: Server) -> None:
    assert registry.lookup(server.api, registry.LOGIN_ISSUER) is server.auth.logins  # type: ignore[arg-type]


@pytest.mark.parametrize(
    "raw",
    [
        {"login_token_lifetime_ms": 5000},
        {"login_token_lifetime_ms": "120000"},
        {"login_token_lifetime_ms": True},
        {"password": True},
    ],
)
def test_bad_auth_config(raw: dict[str, object]) -> None:
    with pytest.raises(ValueError):
        make_server({"auth": raw})


def test_token_lifetime_config() -> None:
    server = make_server({"auth": {"login_token_lifetime_ms": 60_000}})
    assert server.auth.logins.token_lifetime_ms == 60_000
