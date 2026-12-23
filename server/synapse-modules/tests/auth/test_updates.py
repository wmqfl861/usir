# SPDX-License-Identifier: AGPL-3.0-only
"""Looking for a newer version of the server, and telling its operator."""

from __future__ import annotations

import json
import logging
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import pytest

from tests.auth.harness import EMAIL, IDENTITY_KEY, RecordingMailer, Server, make_server
from usir_synapse.auth.service import parse_config
from usir_synapse.auth.updates import (
    CHECK_EVERY_MS,
    RETRY_MS,
    TICK_MS,
    Release,
    installed_release,
    parse_release,
    parse_updates_config,
)
from usir_synapse.common.service import HttpResponse
from usir_synapse.common.testing import resolve

URL = "https://files.example.org/release.json"
OPERATOR = "operator@example.org"
OWN = Release(5, 4, "2027-01-10")

_MANIFESTS = json.loads(
    (
        Path(__file__).resolve().parents[4]
        / "contracts"
        / "testvectors"
        / "server-release"
        / "manifest.json"
    ).read_text(encoding="utf-8")
)
_READ = {case["id"]: case for case in _MANIFESTS["read"]}


def manifest(case_id: str) -> tuple[bytes, tuple[str, ...]]:
    """A signed-manifest ``read`` vector: its bytes and the keys to trust."""
    case = _READ[case_id]
    return case["text"].encode(), tuple(case["trusted"])


def release_json(release: int, security: int, date: str = "2027-02-01", **more: Any) -> bytes:
    data = {"v": 1, "release": release, "security": security, "date": date, **more}
    return json.dumps(data).encode()


@dataclass
class FileServer:
    """Answers with ``body``, or fails with ``error``."""

    body: bytes = release_json(5, 4)
    code: int = 200
    error: Exception | None = None
    requests: list[tuple[str, str, dict[str, str], bytes | None]] = field(default_factory=list)

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        self.requests.append((method, url, headers, body))
        if self.error is not None:
            raise self.error
        return HttpResponse(self.code, self.body)


@dataclass
class Setup:
    server: Server
    files: FileServer

    def tick(self, after_ms: int = 0) -> None:
        """The hourly look at the clock, ``after_ms`` later."""
        self.server.api.clock.advance(after_ms)
        assert resolve(self.server.module.ctx.tasks.run_now("auth_updates"))

    def updates(self) -> dict[str, Any]:
        cookie = self.server.admin_login()  # a session lasts 8 hours
        status, answer, _ = self.server.admin_request("GET", "/updates", cookie=cookie)
        assert status == 200, answer
        return answer


def start(
    *,
    email: str | None = None,
    files: FileServer | None = None,
    restart_of: Server | None = None,
    looks: bool = True,
    trusted: Sequence[str] = (),
) -> Setup:
    auth: dict[str, Any] = {"admin_link_key": IDENTITY_KEY}
    if looks:
        auth["updates"] = {"url": URL, **({"email": email} if email is not None else {})}
    if email is not None:
        auth.update({"identity_key": IDENTITY_KEY, "email": EMAIL})
    server = make_server({"auth": auth}, restart_of=restart_of)
    if email is not None:
        server.auth.mailer = RecordingMailer()
    files = files or FileServer()
    server.auth.updates.sender = files
    server.auth.updates.installed = OWN
    server.auth.updates._trusted = tuple(trusted)
    return Setup(server, files)


def lines(caplog: pytest.LogCaptureFixture) -> list[tuple[str, str]]:
    return [
        (record.levelname, record.getMessage())
        for record in caplog.records
        if record.name == "usir_synapse.auth.updates"
    ]


# -- release.json ------------------------------------------------------------------------


def test_the_numbers_and_the_date_are_read_and_nothing_else() -> None:
    raw = release_json(7, 5, "2027-02-01", components={"synapse": "1.170.0"}, later=["x"])
    assert parse_release(raw) == Release(7, 5, "2027-02-01")
    assert parse_release(release_json(1, 0)).security == 0  # no hole closed so far
    assert installed_release().release >= 1


@pytest.mark.parametrize(
    "raw",
    [
        b"",
        b"<html>404</html>",
        b"[]",
        b"{}",
        b"[" * 100_000,
        release_json(0, 0),
        release_json(5, 6),  # the last security release is a release
        release_json(5, -1),
        release_json(1_000_001, 1),
        release_json(True, True),
        release_json(7.0, 5),  # type: ignore[arg-type]
        release_json("7", 5),  # type: ignore[arg-type]
        release_json(7, None),  # type: ignore[arg-type]
        release_json(7, 5, "2027-02-30"),
        release_json(7, 5, "20270201"),
        release_json(7, 5, "2027-02-01 <b>"),
        release_json(7, 5, 20270201),  # type: ignore[arg-type]
    ],
)
def test_anything_else_is_no_release(raw: bytes) -> None:
    with pytest.raises(ValueError):
        parse_release(raw)


# -- settings ------------------------------------------------------------------------------


def test_settings() -> None:
    assert parse_updates_config({"url": URL}).email is None
    assert parse_updates_config({"url": URL, "email": OPERATOR}).email == OPERATOR


@pytest.mark.parametrize(
    ("raw", "message"),
    [
        ([], "mapping"),
        ({}, "url"),
        ({"url": "ftp://files.example.org/x"}, "url"),
        ({"url": URL, "mail": OPERATOR}, "unknown options"),
        ({"url": URL, "email": "operator"}, "email"),
        ({"url": URL, "email": "a@example.org\nBcc: b@example.org"}, "email"),
        ({"url": URL, "email": "Ops <operator@example.org>"}, "email"),
        ({"url": URL, "email": "<operator@example.org>"}, "email"),
        ({"url": URL, "email": "a@example.org,b@example.org"}, "email"),
        ({"url": URL, "email": ["operator@example.org"]}, "email"),
    ],
)
def test_bad_settings(raw: Any, message: str) -> None:
    with pytest.raises(ValueError, match=message):
        parse_updates_config(raw)


def test_writing_to_the_operator_needs_a_mail_server() -> None:
    with pytest.raises(ValueError, match=r"needs auth\.email"):
        parse_config({"updates": {"url": URL, "email": OPERATOR}})


# -- the signed manifest, once the project has release keys -------------------------------


def test_with_release_keys_the_signed_manifest_is_read() -> None:
    body, trusted = manifest("signed")  # release 7, security 5
    setup = start(trusted=trusted, files=FileServer(body=body))
    setup.tick()
    answer = setup.updates()
    assert answer["newer"]["release"] == 7
    assert answer["newer"]["date"] == "2027-01-10"
    assert setup.files.requests  # it did ask


def test_a_manifest_that_does_not_check_out_is_ignored(caplog: pytest.LogCaptureFixture) -> None:
    body, trusted = manifest("changed-release")  # the release was changed after signing
    setup = start(trusted=trusted, files=FileServer(body=body))
    with caplog.at_level(logging.WARNING):
        setup.tick()
    assert "newer" not in setup.updates()
    assert ("WARNING", "the manifest of newer versions is refused: bad_signature") in lines(caplog)


def test_with_release_keys_an_unsigned_file_is_not_taken() -> None:
    _body, trusted = manifest("signed")
    setup = start(trusted=trusted, files=FileServer(body=release_json(9, 8)))
    setup.tick()
    assert "newer" not in setup.updates()  # a plain release.json is not a signed manifest


def test_plain_http_is_for_development_servers_only() -> None:
    plain = {"auth": {"updates": {"url": "http://127.0.0.1:9/release.json"}}}
    make_server(plain)
    with pytest.raises(ValueError, match="https"):
        make_server(plain, server_name="chat.example.org")


# -- asking --------------------------------------------------------------------------------


def test_the_request_says_nothing_about_the_server() -> None:
    setup = start()
    setup.tick()
    headers = {"Accept": "application/json", "User-Agent": "usir-server"}
    assert setup.files.requests == [("GET", URL, headers, None)]


def test_it_asks_once_a_day_and_a_restart_does_not_ask_again() -> None:
    setup = start()
    setup.tick()
    for _ in range(CHECK_EVERY_MS // TICK_MS - 1):
        setup.tick(TICK_MS)
    assert len(setup.files.requests) == 1
    again = start(files=setup.files, restart_of=setup.server)
    again.tick()
    assert len(setup.files.requests) == 1
    again.tick(TICK_MS)
    assert len(setup.files.requests) == 2


def test_a_server_that_was_not_told_to_look_asks_nobody() -> None:
    setup = start(looks=False)
    setup.server.auth.updates.installed = installed_release()
    setup.tick()
    own = installed_release()
    assert setup.updates() == {
        "v": 1,
        "release": own.release,
        "date": own.date,
        "checking": False,
    }
    assert setup.files.requests == []


def test_what_was_known_is_not_shown_once_it_stops_looking() -> None:
    before = start(files=FileServer(body=release_json(6, 6)))
    before.tick()
    after = start(looks=False, restart_of=before.server)
    assert after.updates() == {"v": 1, "release": 5, "date": "2027-01-10", "checking": False}


def test_a_clock_that_was_ahead_keeps_it_from_asking_only_until_it_is_right() -> None:
    year = 365 * CHECK_EVERY_MS
    setup = start()
    setup.tick()
    setup.tick(-year)
    assert len(setup.files.requests) == 2
    setup.files.code = 503
    setup.tick(CHECK_EVERY_MS)
    setup.tick(-year)
    assert len(setup.files.requests) == 4


@pytest.mark.parametrize(
    ("files", "said"),
    [
        (FileServer(code=404), "status 404"),
        (FileServer(code=301), "status 301"),
        (FileServer(body=b"<html>"), "JSONDecodeError"),
        (FileServer(error=ConnectionRefusedError("198.51.100.7")), "ConnectionRefusedError"),
    ],
)
def test_without_an_answer_it_waits_and_keeps_the_last_one(
    files: FileServer, said: str, caplog: pytest.LogCaptureFixture
) -> None:
    setup = start(files=FileServer(body=release_json(6, 4)))
    setup.tick()
    first = setup.updates()
    setup.server.auth.updates.sender = files
    with caplog.at_level(logging.INFO, "usir_synapse"):
        setup.tick(CHECK_EVERY_MS)
        setup.tick(TICK_MS)
    assert len(files.requests) == 1  # not again after an hour
    assert lines(caplog) == [("WARNING", f"no answer about newer versions: {said}")]
    assert setup.updates() == first
    setup.tick(RETRY_MS - TICK_MS)
    assert len(files.requests) == 2


# -- telling the operator --------------------------------------------------------------------


def test_the_back_end_shows_what_is_known() -> None:
    setup = start()
    own = {"v": 1, "release": 5, "date": "2027-01-10", "checking": True}
    assert setup.updates() == own  # nothing asked yet
    setup.tick()
    known = {**own, "checked_ts": setup.server.api.clock.now_ms}
    assert setup.updates() == known

    setup.files.body = release_json(6, 4, "2027-02-01")
    setup.tick(CHECK_EVERY_MS)
    known["checked_ts"] += CHECK_EVERY_MS
    newer = {"release": 6, "date": "2027-02-01", "security": False}
    assert setup.updates() == {**known, "newer": newer}

    # The last hole was closed by the release that this server runs.
    setup.files.body = release_json(7, 5, "2027-02-10")
    setup.tick(CHECK_EVERY_MS)
    known["checked_ts"] += CHECK_EVERY_MS
    newer = {"release": 7, "date": "2027-02-10", "security": False}
    assert setup.updates() == {**known, "newer": newer}

    # A hole closed by a release in between counts: this server still has it.
    setup.files.body = release_json(8, 7, "2027-03-01")
    setup.tick(CHECK_EVERY_MS)
    known["checked_ts"] += CHECK_EVERY_MS
    newer = {"release": 8, "date": "2027-03-01", "security": True}
    assert setup.updates() == {**known, "newer": newer}

    # Upgraded: the notice is gone at once, without asking again.
    setup.server.auth.updates.installed = Release(8, 7, "2027-03-01")
    assert "newer" not in setup.updates()


def test_the_back_end_needs_a_session() -> None:
    status, _, _ = start().server.admin_request("GET", "/updates")
    assert status == 401


def test_the_log_names_a_missing_security_update_once_a_day(
    caplog: pytest.LogCaptureFixture,
) -> None:
    setup = start(files=FileServer(body=release_json(6, 4)))
    with caplog.at_level(logging.INFO, "usir_synapse"):
        setup.tick()
        assert lines(caplog) == []  # a newer version, but no hole closed
        setup.files.body = release_json(6, 6)
        for _ in range(2 * CHECK_EVERY_MS // TICK_MS - 1):
            setup.tick(TICK_MS)
    ((level, text),) = lines(caplog)
    assert level == "WARNING"
    assert "runs release 5, and release 6 closed a hole" in text
    assert text.endswith("sudo usir-admin upgrade")


def test_the_operator_gets_one_email_for_each_security_update(
    caplog: pytest.LogCaptureFixture,
) -> None:
    setup = start(email=OPERATOR, files=FileServer(body=release_json(6, 4)))
    sent = setup.server.mailer.sent
    with caplog.at_level(logging.INFO, "usir_synapse"):
        setup.tick()
        assert sent == []
        for release, security, emails in ((7, 7, 1), (7, 7, 1), (8, 7, 1), (9, 9, 2)):
            setup.files.body = release_json(release, security)
            setup.tick(CHECK_EVERY_MS)
            assert len(sent) == emails, (release, security)
    assert {mail.to for mail in sent} == {OPERATOR}
    assert "hs1.usir.test" in sent[0].text and "\nsudo usir-admin upgrade\n" in sent[0].text
    assert "安全更新" in sent[0].subject and "Security update" in sent[0].subject
    assert OPERATOR not in caplog.text


def test_an_email_that_does_not_go_out_is_tried_again_the_next_day() -> None:
    setup = start(email=OPERATOR, files=FileServer(body=release_json(6, 6)))
    mailer = setup.server.mailer
    mailer.fail = 1
    setup.tick()
    setup.tick(TICK_MS)
    assert mailer.sent == []
    setup.tick(CHECK_EVERY_MS)
    assert [mail.to for mail in mailer.sent] == [OPERATOR]


def test_an_operator_who_gives_an_address_later_hears_of_what_is_still_missing() -> None:
    before = start(files=FileServer(body=release_json(6, 6)))
    before.tick()
    after = start(email=OPERATOR, files=before.files, restart_of=before.server)
    after.tick(CHECK_EVERY_MS)
    assert [mail.to for mail in after.server.mailer.sent] == [OPERATOR]
