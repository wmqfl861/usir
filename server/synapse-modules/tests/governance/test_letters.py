# SPDX-License-Identifier: AGPL-3.0-only
"""The letters that tell the operator of new reports: when one goes out and what it says.

That ``auth`` sends them is in tests/auth/test_service.py, a letter of a whole Synapse in
tests/integration/test_synapse.py.
"""

from __future__ import annotations

import base64
import json
import logging
import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import pytest
import yaml
from wp10_report_fakes import (
    ALICE,
    BOB,
    CAROL,
    DIRECTORY_URL,
    HERE,
    SPACE,
    THERE,
    World,
    community,
    dm,
    megolm,
    report_body,
)

from usir_synapse.common.service import HttpResponse
from usir_synapse.common.signing import b64url_decode, decode_public_key, verify
from usir_synapse.common.testing import resolve
from usir_synapse.governance.assertions import CTX, LIFETIME_MS, AssertionKey
from usir_synapse.governance.letters import (
    _TEXTS,
    EVERY_MS,
    LANGUAGES,
    REPORT_EMAILS,
    TASK,
    TICK_MS,
    URGENT_EVERY_MS,
    WAITING_PATH,
    Letters,
    day_of,
    parse_waiting,
)

HOUR = TICK_MS
DAY = EVERY_MS
#: How many hourly looks pass before news that does not wait for the day brings a letter.
SOON = URGENT_EVERY_MS // HOUR
URGENT_SUBJECT = "U社 服务器有要马上处理的举报 / Urgent reports on your U社 server"
ASSERTION_KEY = base64.b64encode(bytes(range(100, 132))).decode("ascii")
CONTRACT = Path(__file__).parents[4] / "contracts/http/directory.yaml"


@dataclass
class Operator:
    """Whoever reads the letters. ``refuse``: the mail server does not take them."""

    letters: list[tuple[str, str]] = field(default_factory=list)
    refuse: bool = False

    async def write(self, subject: str, text: str) -> None:
        if self.refuse:
            raise ConnectionRefusedError("operator@example.org: mailbox unavailable")
        self.letters.append((subject, text))


@dataclass
class Directory:
    """Answers with what waits in its two queues, as ``(how many, newest_ts)`` each, and with
    those of the reports that are about harm to a minor."""

    review: tuple[int, int] = (0, 0)
    reports: tuple[int, int] = (0, 0)
    reports_minors: tuple[int, int] = (0, 0)
    answer: HttpResponse | None = None
    error: Exception | None = None
    requests: list[tuple[str, str, dict[str, str], bytes | None]] = field(default_factory=list)

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        self.requests.append((method, url, headers, body))
        if self.error is not None:
            raise self.error
        if self.answer is not None:
            return self.answer
        queues = {
            name: {"count": count, **({"newest_ts": ts} if count else {})}
            for name, (count, ts) in (
                ("review", self.review),
                ("reports", self.reports),
                ("reports_minors", self.reports_minors),
            )
        }
        return HttpResponse(200, json.dumps({"v": 1, **queues}).encode())


class Server:
    def __init__(self, *, runs_directory: bool = False, address: bool = True) -> None:
        self.world = World(assertion_key=ASSERTION_KEY if runs_directory else None)
        self.world.allow_many()
        self.ctx = self.world.module.ctx
        self.operator = Operator()
        if address:
            self.ctx.hooks.write_to_operator.register("test", self.operator.write)
        self.letters: Letters = self.world.governance.letters
        self.directory = Directory()
        if self.letters.directory is not None:
            self.letters.directory.sender = self.directory

    @property
    def now(self) -> int:
        return self.world.api.clock.now_ms

    def wait(self, ms: int) -> None:
        self.world.api.clock.advance(ms)

    def report(self, target: dict[str, Any] | None = None, **extra: Any) -> str:
        status, answer = self.world.report(report_body(target or community(), **extra))
        assert status == 200, answer
        return str(answer["report_id"])

    def resolve(self, report_id: str) -> None:
        body = {"v": 1, "outcome": "no_action"}
        status, _ = self.world.admin("PUT", f"/reports/{report_id}/resolution", body)
        assert status == 200

    def reopen(self, report_id: str) -> None:
        status, _ = self.world.admin("DELETE", f"/reports/{report_id}/resolution")
        assert status == 200

    def hours(self, count: int = 1) -> int:
        """That many hourly looks; how many letters they brought."""
        before = len(self.operator.letters)
        for _ in range(count):
            self.wait(HOUR)
            resolve(self.letters.run())
        return len(self.operator.letters) - before

    def restart(self) -> None:
        """The same database, and nothing else of what the process knew."""
        self.letters = Letters(
            HERE,
            self.ctx.hooks.write_to_operator,
            self.ctx.tunables,
            self.ctx.api,
            self.world.governance.reports.store.open_reports,
            self.letters.directory,
            self.ctx.clock_ms,
        )


def lines(caplog: pytest.LogCaptureFixture) -> list[tuple[str, str]]:
    return [
        (record.levelname, record.getMessage())
        for record in caplog.records
        if record.name == "usir_synapse.governance.letters"
    ]


# ---- What it says --------------------------------------------------------------------------


def test_a_letter_says_how_many_reports_wait_and_since_when() -> None:
    server = Server()
    first = server.report()
    server.wait(3 * DAY)
    second = server.report(dm())
    server.report()
    assert server.hours() == 1
    ((subject, text),) = server.operator.letters
    assert subject == "U社 服务器有新的举报 / New reports on your U社 server"
    day = day_of(server.now - HOUR - 3 * DAY)
    assert f"{HERE} 上有 3 条举报等着处理，最早的一条是 {day}（UTC）收到的。" in text
    assert f"Reports waiting for you on {HERE}: 3. The oldest came in on {day} (UTC)." in text
    assert "目录" not in text and "directory" not in text

    # What is dealt with is out of the count.
    server.resolve(first)
    server.resolve(second)
    server.wait(DAY)
    server.report()
    assert server.hours() == 1
    text = server.operator.letters[-1][1]
    assert "有 2 条举报" in text and f"是 {day_of(server.now - HOUR - DAY - HOUR)}（UTC）" in text


def test_a_letter_names_nobody_and_nothing(caplog: pytest.LogCaptureFixture) -> None:
    """Email is not encrypted, and the log is no place for it either."""
    server = Server()
    with caplog.at_level(logging.INFO, "usir_synapse"):
        said = {"comment": "群里发辱骂", "reason": "hate"}
        about = report_body(community(), megolm("$a3"), **said)
        status, answer = server.world.report(about)
        assert status == 200
        server.report(dm(), reason="threats")
        assert server.hours() == 1
    ((subject, text),) = server.operator.letters
    secrets = (ALICE, BOB, CAROL, "alice", "carol", THERE, SPACE, "桌游", "辱骂", "hate")
    for secret in (*secrets, "threats", "$a3", answer["report_id"]):
        assert secret not in subject + text
    # Nothing to follow: a forged letter could bring any address.
    assert not re.search(r"https?:|//|www\.", subject + text)
    assert lines(caplog) == [("INFO", "wrote to the operator: 2 open reports")]


def test_the_letter_is_whole_in_both_languages() -> None:
    zh, en = (_TEXTS[language] for language in LANGUAGES)
    assert zh.keys() == en.keys()
    for name, text in zh.items():
        assert sorted(text.get_identifiers()) == sorted(en[name].get_identifiers()), name
        assert re.search(r"[\u4e00-\u9fff]", text.template) and text.is_valid(), name
        assert not re.search(r"[\u4e00-\u9fff]", en[name].template.replace("U社", "")), name
        assert en[name].is_valid(), name
    for language in LANGUAGES:
        assert (
            f"usir-admin config set {REPORT_EMAILS}=false" in _TEXTS[language]["closing"].template
        )


# ---- When it goes out ----------------------------------------------------------------------


def test_one_a_day_at_most() -> None:
    server = Server()
    sent = []
    for hour in range(3 * 24):
        server.report()
        if server.hours():
            sent.append(hour)
    assert sent == [0, 24, 48]


def test_nothing_new_brings_no_letter() -> None:
    server = Server()
    assert server.hours(24) == 0
    waiting = server.report()
    assert server.hours() == 1
    # It still waits, but the operator knows.
    assert server.hours(3 * 24) == 0
    # What was dealt with before the day is over needs none, and opened again it is not new.
    server.resolve(server.report())
    assert server.hours() == 0
    server.resolve(waiting)
    assert server.hours() == 0
    server.reopen(waiting)
    assert server.hours() == 0
    server.report()
    assert server.hours() == 1
    assert "有 2 条举报" in server.operator.letters[-1][1]


def test_a_report_of_another_server_counts() -> None:
    from dataclasses import replace

    server = Server()
    store = server.world.governance.reports.store
    taken = resolve(store.get(server.report()))
    assert taken is not None
    server.resolve(taken.report_id)
    inbound = replace(
        taken, report_id="r_" + "B" * 22, origin="inbound", from_server=THERE, source_report_id="x"
    )
    assert resolve(store.insert_inbound(inbound))
    assert server.hours() == 1


def test_harm_to_a_minor_does_not_wait_for_the_next_day() -> None:
    server = Server()
    server.report()
    assert server.hours() == 1
    server.report()
    assert server.hours(2) == 0
    server.report(reason="minors")
    # A few hours after the last letter, whatever else came in: not at once, as somebody
    # could make such reports up all day long.
    assert server.hours(SOON - 3) == 0
    assert server.hours() == 1
    subject, text = server.operator.letters[-1]
    assert subject == URGENT_SUBJECT
    assert f"{HERE} 上有 3 条举报等着处理" in text
    assert "其中 1 条的理由是“伤害未成年人”，请最先处理。" in text
    assert "Of these, about harm to minors: 1. Please deal with them first." in text
    # That letter told of everything, so the day counts from it.
    server.report()
    assert server.hours(DAY // HOUR - 1) == 0
    assert server.hours() == 1
    subject, text = server.operator.letters[-1]
    # The one from before still waits, and is no news.
    assert subject == "U社 服务器有新的举报 / New reports on your U社 server"
    assert "其中 1 条的理由是“伤害未成年人”" in text


def test_reports_of_harm_to_minors_all_day_long_bring_a_few_letters() -> None:
    server = Server()
    sent = []
    for hour in range(24):
        server.report(reason="minors")
        if server.hours():
            sent.append(hour)
    assert sent == [0, SOON, 2 * SOON, 3 * SOON]


def test_harm_to_a_minor_that_was_dealt_with_is_no_news() -> None:
    server = Server()
    waiting = server.report(reason="minors")
    assert server.hours() == 1
    assert server.operator.letters[-1][0] == URGENT_SUBJECT
    server.resolve(server.report(reason="minors"))
    server.resolve(waiting)
    assert server.hours(DAY // HOUR) == 0
    server.reopen(waiting)
    assert server.hours() == 0
    server.report()
    assert server.hours() == 1
    # Nothing is said of harm to minors when none of it waits.
    server.resolve(waiting)
    server.wait(DAY)
    server.report()
    assert server.hours() == 1
    assert "未成年人”，请" not in server.operator.letters[-1][1]
    assert "about harm to minors:" not in server.operator.letters[-1][1]


def test_a_letter_from_before_told_of_harm_to_minors_too() -> None:
    """What the last letter told is in the database as the version before wrote it."""
    server = Server()
    server.report(reason="minors")
    assert server.hours() == 1
    told = {"written_ts": server.now, "newest": {"reports": server.now}}
    store = server.world.governance.reports.store
    resolve(
        store._db.run_db_interaction(
            "test_letters",
            lambda txn: txn.execute(
                "UPDATE usir_governance_meta SET value = ? WHERE name = 'letters'",
                (json.dumps(told),),
            ),
        )
    )
    server.restart()
    assert server.hours(48) == 0
    server.report(reason="minors")
    assert server.hours() == 1


def test_a_restart_does_not_repeat_it() -> None:
    server = Server()
    server.report()
    assert server.hours() == 1
    server.report()
    server.restart()
    assert server.hours(22) == 0
    server.restart()
    assert server.hours() == 0
    assert server.hours() == 1  # a day after the first
    server.restart()
    assert server.hours(48) == 0


def test_one_that_does_not_go_out_is_tried_again_the_next_day(
    caplog: pytest.LogCaptureFixture,
) -> None:
    server = Server()
    server.report()
    server.operator.refuse = True
    with caplog.at_level(logging.INFO, "usir_synapse"):
        server.hours()
        server.operator.refuse = False
        assert server.hours(23) == 0
        assert lines(caplog) == [("WARNING", "no letter about new reports: ConnectionRefusedError")]
        assert server.hours() == 1
    assert "operator@example.org" not in caplog.text


def test_without_an_address_nothing_is_looked_up() -> None:
    server = Server(address=False, runs_directory=True)
    server.report()
    assert server.hours(25) == 0
    assert server.directory.requests == []
    assert resolve(server.ctx.tasks.run_now(TASK))  # the task is there all the same


def test_the_letters_can_be_turned_off() -> None:
    server = Server()
    assert server.ctx.tunables.get(REPORT_EMAILS) is True
    resolve(server.ctx.tunables.update({REPORT_EMAILS: False}))
    server.report()
    assert server.hours(25) == 0
    resolve(server.ctx.tunables.update({REPORT_EMAILS: True}))
    assert server.hours() == 1  # it still waits


def test_a_clock_that_was_wrong_silences_nothing() -> None:
    server = Server()
    year = 365 * DAY
    server.wait(year)
    server.report()
    assert server.hours() == 1
    # The clock is right again: the letter and the report are a year ahead.
    server.wait(-year)
    ahead = server.now
    assert server.hours(2) == 0
    server.report()
    assert server.hours() == 1
    assert "有 1 条举报" in server.operator.letters[-1][1]
    assert day_of(ahead) in server.operator.letters[-1][1]
    server.report()
    assert server.hours(23) == 0
    assert server.hours() == 1


# ---- Where the back end runs the directory -------------------------------------------------


def test_the_directory_is_asked_as_the_console_asks_it() -> None:
    server = Server(runs_directory=True)
    server.report()
    assert server.hours() == 1
    ((method, url, headers, body),) = server.directory.requests
    assert (method, url, body) == ("GET", DIRECTORY_URL + WAITING_PATH, None)
    assert list(headers) == ["Authorization"]
    scheme, token = headers["Authorization"].split(" ")
    assertion = json.loads(b64url_decode(token))
    assert scheme == "Bearer"
    public_key = decode_public_key(AssertionKey.parse(ASSERTION_KEY).public_key)
    verify(assertion, CTX, public_key)  # raises if it is not signed as it should be
    assert (assertion["issuer"], assertion["audience"]) == (HERE, "directory.usir.test")
    assert assertion["issued_ts"] == server.now
    assert assertion["expires_ts"] == server.now + LIFETIME_MS
    assert re.fullmatch(r"[A-Za-z0-9_-]{22}", assertion["session_id"])
    # It is nobody's session: nothing in the governance log.
    assert server.world.actions() == []


def test_the_letter_counts_the_directory_queues() -> None:
    server = Server(runs_directory=True)
    server.directory.review = (2, server.now)
    server.directory.reports = (1, server.now)
    server.report()
    assert server.hours() == 1
    ((subject, text),) = server.operator.letters
    assert subject == (
        "U社 服务器有新的举报，或者等审核的社群"
        " / New reports, or communities to review, on your U社 server"
    )
    assert f"{HERE} 上有 1 条举报等着处理" in text
    assert "社群目录里，等着审核的社群有 2 个，等着处理的举报有 1 条。" in text
    assert "communities waiting for review: 2; reports waiting: 1." in text


def test_harm_to_a_minor_in_the_directory_does_not_wait_either() -> None:
    server = Server(runs_directory=True)
    server.report()
    assert server.hours() == 1
    server.directory.review = (4, server.now)
    server.directory.reports = (3, server.now)
    assert server.hours(SOON) == 0
    server.directory.reports_minors = (2, server.now)
    assert server.hours() == 1
    subject, text = server.operator.letters[-1]
    assert subject == URGENT_SUBJECT
    assert "等着处理的举报有 3 条。\n\n其中 2 条的理由是“伤害未成年人”，请最先处理。" in text
    assert "Of the reports there, about harm to minors: 2." in text
    assert "Of these, about harm to minors" not in text
    assert server.hours(23) == 0


@pytest.mark.parametrize("queue", ["review", "reports"])
def test_something_new_in_the_directory_is_enough(queue: str) -> None:
    server = Server(runs_directory=True)
    assert server.hours(2) == 0
    setattr(server.directory, queue, (1, server.now))
    assert server.hours() == 1
    text = server.operator.letters[-1][1]
    assert f"{HERE} 上没有等着处理的举报。" in text
    assert f"No reports are waiting for you on {HERE}." in text
    assert server.hours(25) == 0  # nothing new since
    setattr(server.directory, queue, (2, server.now))
    assert server.hours() == 1
    # Dealt with, and the one before it is opened again.
    setattr(server.directory, queue, (0, 0))
    assert server.hours(25) == 0
    setattr(server.directory, queue, (1, server.now - 2 * DAY))
    assert server.hours() == 0


def test_a_directory_whose_clock_is_ahead_hides_nothing() -> None:
    server = Server(runs_directory=True)
    server.directory.review = (1, server.now + 30 * DAY)
    assert server.hours() == 1
    server.directory.review = (0, 0)
    assert server.hours(25) == 0
    server.directory.review = (1, server.now)
    assert server.hours() == 1


@pytest.mark.parametrize(
    ("directory", "said"),
    [
        (Directory(answer=HttpResponse(401, b'{"errcode": "x"}')), "status 401"),
        (Directory(answer=HttpResponse(404, b"")), "status 404"),
        (Directory(answer=HttpResponse(200, b"<html>")), "JSONDecodeError"),
        (Directory(answer=HttpResponse(200, b"[]")), "TypeError"),
        (Directory(answer=HttpResponse(200, b"{}")), "KeyError"),
        (Directory(error=ConnectionRefusedError("directory.usir.test")), "ConnectionRefusedError"),
    ],
)
def test_a_directory_that_does_not_answer_holds_no_letter_up(
    directory: Directory, said: str, caplog: pytest.LogCaptureFixture
) -> None:
    server = Server(runs_directory=True)
    assert server.letters.directory is not None
    directory.requests.clear()
    server.letters.directory.sender = directory
    with caplog.at_level(logging.INFO, "usir_synapse"):
        assert server.hours() == 0  # nothing here, and nobody knows about there
        server.report()
        assert server.hours() == 1
    text = server.operator.letters[-1][1]
    assert "社群目录刚才没有回答" in text and "did not answer just now" in text
    assert "等着审核的社群有" not in text
    warning = f"the directory did not say what waits there for an operator: {said}"
    assert lines(caplog)[:-1] == [("WARNING", warning)] * 2
    assert "directory.usir.test" not in "".join(text for _, text in lines(caplog))


def test_what_came_in_while_the_directory_was_silent_is_told_of_later() -> None:
    server = Server(runs_directory=True)
    server.directory.review = (1, server.now)
    assert server.hours() == 1
    server.directory.error = ConnectionRefusedError()
    server.wait(DAY)
    server.report()
    assert server.hours() == 1
    server.directory.error = None
    server.directory.review = (2, server.now)
    assert server.hours(22) == 0
    assert server.hours(2) == 1
    assert "社群有 2 个" in server.operator.letters[-1][1]


def test_the_answer_is_the_contracts() -> None:
    paths = yaml.safe_load(CONTRACT.read_text(encoding="utf-8"))["paths"]
    answer = paths[WAITING_PATH]["get"]["responses"]["200"]["content"]["application/json"]
    example = answer["examples"]["some"]["value"]
    parsed = parse_waiting(json.dumps(example).encode())
    assert (parsed.review.count, parsed.review.newest_ts) == (3, 1766534400000)
    assert (parsed.reports.count, parsed.reports.newest_ts) == (0, 0)
    assert (parsed.reports_minors.count, parsed.reports_minors.newest_ts) == (0, 0)


@pytest.mark.parametrize(
    "queue",
    [
        None,
        [],
        {},
        {"count": -1},
        {"count": True},
        {"count": "3"},
        {"count": 2.5},
        {"count": 1, "newest_ts": "<b>"},
        {"count": 1, "newest_ts": None},
        {"count": 1, "newest_ts": -5},
    ],
)
def test_numbers_only_get_into_a_letter(queue: Any) -> None:
    names = ("review", "reports", "reports_minors")
    good = {name: {"count": 1, "newest_ts": 5} for name in names}
    parse_waiting(json.dumps(good).encode())
    for name in names:
        with pytest.raises((ValueError, TypeError, KeyError, AttributeError)):
            parse_waiting(json.dumps({**good, name: queue}).encode())
