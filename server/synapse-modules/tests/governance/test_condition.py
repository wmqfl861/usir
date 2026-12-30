# SPDX-License-Identifier: AGPL-3.0-only
"""Whether the server's codes, reminders, disk, backups and certificates need the operator, or
what it has to reach: what the back end shows, when a letter goes out and what it says.

That ``auth`` notes down how sending the codes goes is in tests/auth/test_deliveries.py, how it
is seen that no reminders go out in test_pushes.py, and that nothing arrives at other servers in
test_reach.py. How the relay is asked is in tests/relay/test_watch.py, and the directory in
tests/directory/test_asked.py; that ``bin/backup`` notes down what it made in
tests/deploy/test_backup.py, and what it stored in the cloud in
tests/deploy/test_backup_copies.py; that install.sh has the module watch the machine in
tests/deploy/test_official.py.
"""

from __future__ import annotations

import contextlib
import datetime
import json
import logging
import re
import shutil
import socket
import ssl
import threading
from collections.abc import Iterator
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import Any

import pytest
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID
from twisted.internet import defer
from wp10_report_fakes import HERE, World

from tests.restores import forget_the_machine
from usir_synapse import UsirModule
from usir_synapse.auth.service import DEFAULT_DIFFICULTY, difficulty_tunable
from usir_synapse.common.deliveries import (
    CONNECT,
    LOGIN,
    MESSAGE,
    REPORTS,
    Failure,
    Outbox,
    Service,
    SigningKeys,
    SmsDay,
)
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.condition import (
    _TEXTS,
    BACKUP_DAYS,
    BACKUP_LATE,
    CERTIFICATE_LATE,
    COPY_LATE,
    DAY_MS,
    DIRECTORY_FAILING,
    DISK_FULL,
    DISK_LOW,
    EMAILS,
    FAILED_TRIES,
    GB,
    MAIL_FAILING,
    OIDC_FAILING,
    PUSH_FAILING,
    RELAY_FAILING,
    RETRY_MS,
    SERVERS_FAILING,
    SMS_FAILING,
    SMS_SPENT,
    TASK,
    TICK_MS,
    Certificate,
    Condition,
    Disk,
    Seen,
    read_certificates,
    read_disk,
    size,
)
from usir_synapse.governance.letters import LANGUAGES
from usir_synapse.governance.pushes import (
    BROKEN,
    GATEWAY,
    NOT_GATEWAY,
    SILENT,
    TAKEN,
    UNKNOWN_APP,
    Answer,
    Reminders,
)
from usir_synapse.governance.reach import Others, Waiting

ROOT = Path(__file__).parents[4]
HOUR = TICK_MS
#: One of Let's Encrypt.
LIFETIME = 90 * DAY_MS
#: Where the providers publish their keys.
HOSTS = {"google": "www.googleapis.com", "apple": "appleid.apple.com"}
DIRECTORY = "directory.example.org"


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
class Phones:
    """In place of ``Pushes``, which looks how the reminders go."""

    reminders: dict[str, Reminders] = field(default_factory=dict)

    async def look(self) -> dict[str, Reminders]:
        return dict(self.reminders)


@dataclass
class Elsewhere:
    """In place of ``Reach``, which looks how it goes with the other servers."""

    others: Others | None = None
    retried: int = 0
    refuse: bool = False

    async def look(self) -> Others | None:
        return self.others

    async def retry(self) -> int:
        self.retried += 1
        if self.refuse:
            raise ConnectionRefusedError("198.51.100.7: refused")
        return len(self.others.waiting) if self.others is not None else 0


class Asked:
    """What the directory or the relay says: nothing amiss, or a step and what is said there."""

    def __init__(self, server: Server) -> None:
        self.fails: tuple[str, str] | None = None
        self.times = 0
        self.outbox = Outbox(server.ctx.clock_ms)
        self.service = Service(self.outbox, self.ask)

    async def ask(self) -> None:
        self.times += 1
        if self.fails is None:
            self.outbox.taken()
        else:
            self.outbox.failed(*self.fails)


class Server:
    """One that install.sh set up, on a machine that a test makes up. It sends codes by email
    and SMS, as ``auth`` does. ``with_relay`` and ``with_directory`` give it these."""

    def __init__(self, *, address: bool = True, copies: bool = False) -> None:
        self.world = World()
        self.ctx = self.world.module.ctx
        self.operator = Operator()
        if address:
            self.ctx.hooks.write_to_operator.register("test", self.operator.write)
        self.certificates = {HERE: Certificate(self.now, self.now + LIFETIME)}
        #: A month before their end, unless a test says otherwise.
        self.renews = True
        self.disk: Disk | None = Disk(60 * GB, 100 * GB)
        self.condition = self.world.governance.condition
        self.condition.see = self.see
        self.condition.copies = copies
        deliveries = self.ctx.deliveries
        self.mail = deliveries.mail = Outbox(self.ctx.clock_ms)
        self.sms = deliveries.sms = Outbox(self.ctx.clock_ms)
        self.sms_day = SmsDay(used=0, budget=200)
        deliveries.sms_day = lambda: self.sms_day
        self.oidc: dict[str, SigningKeys] = {}
        deliveries.oidc = lambda: self.oidc
        self.phones = Phones()
        self.condition.pushes = self.phones  # type: ignore[assignment]
        self.elsewhere = Elsewhere()
        self.condition.reach = self.elsewhere  # type: ignore[assignment]
        deliveries.directory = None

    def with_relay(self) -> Asked:
        relay = Asked(self)
        self.ctx.deliveries.relay = relay.service
        return relay

    def with_directory(self, *, ours: bool) -> Asked:
        directory = Asked(self)
        self.ctx.deliveries.directory = directory.service
        self.condition.directory = DIRECTORY
        self.condition.here = [HERE, DIRECTORY] if ours else [HERE]
        return directory

    def cut_off(self, hours: int, *, servers: int = 3, again: bool = True) -> None:
        """Nothing has arrived at any other server for so long."""
        since = self.now - hours * HOUR
        waiting = tuple(Waiting(f"s{n}.example", since, self.now + HOUR) for n in range(servers))
        self.elsewhere.others = Others(self.now - 40 * DAY_MS, waiting, since, again)

    async def see(self) -> Seen:
        for name, certificate in self.certificates.items():
            if self.renews and certificate.expires_ts - self.now < LIFETIME // 3:
                self.certificates[name] = Certificate(self.now, self.now + LIFETIME)
        return Seen(self.disk, dict(self.certificates))

    @property
    def now(self) -> int:
        return self.world.api.clock.now_ms

    def wait(self, ms: int) -> None:
        self.world.api.clock.advance(ms)

    def backup(self, made_ts: int | None = None, *, copy: bool = False) -> None:
        """What ``bin/backup`` writes down (server/deploy/backup.sh). ``copy``: the backup is
        in the cloud too."""
        value = json.dumps({"made_ts": self.now if made_ts is None else made_ts})
        for name in ("backup", "backup_copy") if copy else ("backup",):
            self.world.api.db.query(
                "INSERT INTO usir_governance_meta (name, value) VALUES (?, ?)"
                " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
                (name, value),
            )

    def set(self, key: str, value: Any) -> None:
        resolve(self.ctx.tunables.update({key: value}))

    def fail(self, *outboxes: Outbox, times: int = FAILED_TRIES, detail: str = "HTTP 402") -> None:
        for outbox in outboxes:
            for _ in range(times):
                outbox.failed(MESSAGE, detail)

    def no_keys(self, provider: str, step: str, detail: str, *, tries: int = FAILED_TRIES) -> None:
        """The last ``tries`` hourly fetches failed, with none at hand."""
        since_ts = self.now - (tries - 1) * HOUR
        failure = Failure(step, detail, since_ts, self.now, tries)
        self.oidc[provider] = SigningKeys(HOSTS[provider], failure=failure)

    def asleep(self, kind: str, *, hours: int, people: int = 3, says: str = TAKEN) -> None:
        """Nothing has woken that kind of phone for so long."""
        detail = {SILENT: "HttpTimeout", NOT_GATEWAY: "HTTP 403", BROKEN: "HTTP 502"}.get(says)
        self.phones.reminders[kind] = Reminders(
            people, None, self.now - hours * HOUR, people, Answer(says, detail)
        )

    def look(self) -> int:
        """One hourly look; how many letters it brought."""
        before = len(self.operator.letters)
        resolve(self.condition.run())
        return len(self.operator.letters) - before

    def hours(self, count: int, *, backups: bool = True) -> int:
        """That many hourly looks, with a backup in each night."""
        letters = 0
        for hour in range(count):
            self.wait(HOUR)
            if backups and hour % 24 == 0:
                self.backup()
            letters += self.look()
        return letters

    def restart(self, *, copies: bool = False) -> None:
        """The same database, and nothing else of what the process knew. ``copies``: whether
        install.sh has set up cloud storage for the backups."""
        self.condition = Condition(
            HERE,
            self.ctx.hooks.write_to_operator,
            self.ctx.tunables,
            self.ctx.api,
            self.see,
            self.ctx.deliveries,
            self.ctx.clock_ms,
            copies,
            self.phones,  # type: ignore[arg-type]
            self.elsewhere,  # type: ignore[arg-type]
        )

    def shown(self) -> dict[str, Any]:
        status, body = self.world.admin("GET", "/condition")
        assert status == 200
        return dict(body)


def lines(caplog: pytest.LogCaptureFixture) -> list[tuple[str, str]]:
    return [
        (record.levelname, record.getMessage())
        for record in caplog.records
        if record.name == "usir_synapse.governance.condition"
    ]


# ---- What the back end shows ---------------------------------------------------------------


def test_the_back_end_shows_the_disk_the_last_backup_and_the_certificates() -> None:
    server = Server()
    server.backup()
    made_ts = server.now
    server.wait(2 * HOUR)
    server.certificates["directory.example.org"] = Certificate(0, server.now + DAY_MS)
    assert server.shown() == {
        "v": 1,
        "disk": {"free_bytes": 60 * GB, "total_bytes": 100 * GB},
        "backup": {"made_ts": made_ts, "days": 3},
        "certificates": [
            {"name": HERE, "expires_ts": server.certificates[HERE].expires_ts, "late": False},
            {"name": "directory.example.org", "expires_ts": server.now + LIFETIME, "late": False},
        ],
        "mail": {"refused": 0},
        "sms": {"refused": 0, "used_today": 0, "daily_budget": 200},
        "needs": [],
    }


def test_it_shows_no_more_than_the_server_could_read() -> None:
    server = Server()
    server.disk = None
    server.certificates.clear()
    server.ctx.deliveries.mail = server.ctx.deliveries.sms = None
    assert server.shown() == {"v": 1, "backup": {"days": 3}, "certificates": [], "needs": []}


def test_what_needs_the_operator_is_named_the_most_urgent_first() -> None:
    server = Server()
    server.renews = False
    server.look()
    server.wait(80 * DAY_MS)
    server.disk = Disk(4 * GB, 100 * GB)
    server.fail(server.mail, server.sms)
    server.sms_day = SmsDay(200, 200, spent_ts=server.now)
    server.no_keys("google", CONNECT, "TimeoutError")
    server.asleep("ios", hours=24)
    server.cut_off(24)
    for asked in (server.with_relay(), server.with_directory(ours=False)):
        asked.fails = (CONNECT, "TimeoutError")
        resolve(asked.ask())
    for _ in range(25):
        server.shown()
        server.wait(HOUR)
        server.fail(server.mail, server.sms)
        server.sms_day = SmsDay(200, 200, spent_ts=server.now)
        server.no_keys("google", CONNECT, "TimeoutError")
    others = [MAIL_FAILING, SMS_FAILING, SMS_SPENT, OIDC_FAILING, SERVERS_FAILING, PUSH_FAILING]
    others += [RELAY_FAILING, DIRECTORY_FAILING]
    assert server.shown()["needs"] == [DISK_FULL, *others, CERTIFICATE_LATE, BACKUP_LATE]
    server.disk = Disk(10 * GB, 100 * GB)  # not that urgent
    assert server.shown()["needs"] == [*others, DISK_LOW, CERTIFICATE_LATE, BACKUP_LATE]


@pytest.mark.parametrize(
    ("free", "total", "needs"),
    [
        # The smallest server there is (server/deploy/README.md): 15% and 5% of its disk.
        (3 * GB, 20 * GB, []),
        (3 * GB - 1, 20 * GB, [DISK_LOW]),
        (1 * GB, 20 * GB, [DISK_LOW]),
        (1 * GB - 1, 20 * GB, [DISK_FULL]),
        # A large disk has room for long when 15% of it are left.
        (20 * GB, 1000 * GB, []),
        (20 * GB - 1, 1000 * GB, [DISK_LOW]),
        (5 * GB, 1000 * GB, [DISK_LOW]),
        (5 * GB - 1, 1000 * GB, [DISK_FULL]),
        (0, 1000 * GB, [DISK_FULL]),
    ],
)
def test_when_a_disk_is_low_or_almost_full(free: int, total: int, needs: list[str]) -> None:
    server = Server()
    server.disk = Disk(free, total)
    assert server.shown()["needs"] == needs


@pytest.mark.parametrize("days", [90, 45, 6])
def test_a_certificate_is_late_once_it_should_have_been_renewed(days: int) -> None:
    server = Server()
    server.renews = False
    lifetime = days * DAY_MS
    server.certificates[HERE] = Certificate(server.now, server.now + lifetime)
    # The ingress proxy renews it when a third is left; it tries for a while.
    server.wait(lifetime * 5 // 6)
    assert server.shown()["needs"] == []
    server.wait(1000)
    assert server.shown()["needs"] == [CERTIFICATE_LATE]
    assert [shown["late"] for shown in server.shown()["certificates"]] == [True]
    server.wait(lifetime)  # over by now
    assert CERTIFICATE_LATE in server.shown()["needs"]


def test_a_backup_is_late_after_as_many_days_as_the_operator_says() -> None:
    server = Server()
    server.look()
    server.backup()
    server.wait(3 * DAY_MS)
    assert server.shown()["needs"] == []
    server.wait(1)
    assert server.shown()["needs"] == [BACKUP_LATE]
    server.set(BACKUP_DAYS, 8)  # who makes one every week
    assert server.shown()["needs"] == []
    server.wait(5 * DAY_MS)
    assert server.shown()["needs"] == [BACKUP_LATE]
    server.set(BACKUP_DAYS, 0)  # who has snapshots
    assert server.shown()["needs"] == []
    assert server.shown()["backup"]["days"] == 0


def test_a_new_server_has_as_long_for_its_first_backup() -> None:
    server = Server()
    assert server.shown()["needs"] == []  # it has not looked by itself yet
    server.wait(HOUR)
    assert server.look() == 0
    server.wait(3 * DAY_MS)
    assert server.shown()["needs"] == []
    server.wait(HOUR)
    assert server.shown()["needs"] == [BACKUP_LATE]
    assert server.shown()["backup"] == {"days": 3}


def test_a_restored_server_begins_anew() -> None:
    """On another machine, with a disk of its own and no backups on it yet. The backup that
    it is from is not the last one that its database knows of, if that knows of any."""
    server = Server()
    server.backup()
    server.disk = Disk(10 * GB, 100 * GB)
    assert server.hours(5 * 24, backups=False) == 2  # the disk, and later the backups
    forget_the_machine(server.world.api.db)
    server.restart()
    assert server.look() == 1
    assert "磁盘只剩" in server.operator.letters[-1][1]
    assert "没有做成备份" not in server.operator.letters[-1][1]
    assert server.hours(3 * 24, backups=False) == 0
    assert server.hours(1, backups=False) == 1
    assert "已经 8 天没有做成备份" in server.operator.letters[-1][1]


def test_a_backup_from_a_wrong_clock_does_not_count_for_years() -> None:
    server = Server()
    server.backup(server.now + 1000 * DAY_MS)
    assert server.shown()["backup"]["made_ts"] == server.now


def test_backups_that_do_not_get_into_the_cloud_need_the_operator() -> None:
    """There is one every night, but only on the server itself."""
    server = Server(copies=True)
    server.look()
    server.backup()
    assert server.shown()["backup"] == {"made_ts": server.now, "days": 3, "copy": {}}
    server.backup(copy=True)
    made_ts = server.now
    for days in range(1, 5):
        server.wait(DAY_MS)
        server.backup()
        assert server.shown()["needs"] == ([COPY_LATE] if days == 4 else [])
    assert server.shown()["backup"]["copy"] == {"made_ts": made_ts}
    server.wait(4 * DAY_MS)  # then none at all: that comes first
    assert server.shown()["needs"] == [BACKUP_LATE]
    server.set(BACKUP_DAYS, 0)
    assert server.shown()["needs"] == []


def test_the_first_copy_has_as_long_from_the_day_on_which_it_was_set_up() -> None:
    server = Server()
    assert server.hours(30 * 24) == 0
    assert "copy" not in server.shown()["backup"]
    for _ in range(2):  # and the same once more, when it was given up for a while
        server.restart(copies=True)
        assert server.hours(3 * 24) == 0
        assert server.hours(2) == 1
        assert "一个也没有存过去" in server.operator.letters[-1][1]
        server.restart()
        assert server.hours(8 * 24) == 0
    server.restart(copies=True)
    server.look()
    server.restart(copies=True)  # which is not another beginning
    server.wait(3 * DAY_MS + 1)
    server.backup()
    assert server.look() == 1


def test_codes_that_do_not_get_out_need_the_operator_after_three_in_a_row() -> None:
    server = Server()
    for outbox, need in ((server.mail, MAIL_FAILING), (server.sms, SMS_FAILING)):
        outbox.taken()
        worked_ts = server.now
        server.wait(HOUR)
        since_ts = server.now
        server.fail(outbox, times=FAILED_TRIES - 1)
        assert server.shown()["needs"] == []
        server.wait(HOUR)
        outbox.failed(CONNECT, "TimeoutError")
        assert server.shown()["needs"] == [need]
        shown = server.shown()["mail" if need == MAIL_FAILING else "sms"]
        assert (shown["worked_ts"], shown["refused"]) == (worked_ts, 0)
        assert shown["failure"] == {
            "step": "connect",
            "detail": "TimeoutError",
            "since_ts": since_ts,
            "last_ts": server.now,
            "count": 3,
        }
        outbox.taken()
        assert server.shown()["needs"] == []


def test_codes_that_nobody_has_wanted_for_a_day_need_nobody() -> None:
    server = Server()
    server.fail(server.sms)
    server.wait(DAY_MS - 1)
    assert server.shown()["needs"] == [SMS_FAILING]
    server.wait(1)
    assert server.shown()["needs"] == []
    assert server.shown()["sms"]["failure"]["count"] == 3  # and still says how it was
    server.sms.failed(MESSAGE, "HTTP 402")
    assert server.shown()["needs"] == [SMS_FAILING]


def test_recipients_that_are_refused_need_nobody() -> None:
    """Anybody can enter addresses that do not exist."""
    server = Server()
    for _ in range(20):
        server.mail.refused()
    assert server.shown()["mail"] == {"refused": 20}
    assert server.hours(24) == 0
    assert server.shown()["needs"] == []


def test_a_day_whose_sms_are_used_up_needs_the_operator_until_it_is_over() -> None:
    server = Server()
    server.sms_day = SmsDay(200, 200)
    assert server.shown()["needs"] == []  # nobody has gone without a code yet
    server.sms_day = SmsDay(200, 200, spent_ts=server.now)
    server.wait(DAY_MS - 1)
    assert server.shown()["needs"] == [SMS_SPENT]
    assert server.shown()["sms"] == {"refused": 0, "used_today": 200, "daily_budget": 200}
    server.wait(1)
    assert server.shown()["needs"] == []


def test_keys_that_do_not_come_need_the_operator_after_three_tries_in_a_row() -> None:
    server = Server()
    assert "oidc" not in server.shown()  # nobody logs in with Google or Apple here
    google = SigningKeys(HOSTS["google"], fetched_ts=server.now, serve_until_ts=server.now + DAY_MS)
    server.oidc = {"google": google, "apple": SigningKeys(HOSTS["apple"])}
    shown = server.shown()
    assert shown["needs"] == []
    assert shown["oidc"] == [
        {
            "provider": "google",
            "host": HOSTS["google"],
            "fetched_ts": server.now,
            "serve_until_ts": server.now + DAY_MS,
            "failing": False,
        },
        {"provider": "apple", "host": HOSTS["apple"], "failing": False},
    ]
    for tries, failing in ((FAILED_TRIES - 1, False), (FAILED_TRIES, True)):
        server.no_keys("apple", MESSAGE, "HTTP 503", tries=tries)
        shown = server.shown()
        assert shown["needs"] == ([OIDC_FAILING] if failing else [])
        assert shown["oidc"][1] == {
            "provider": "apple",
            "host": HOSTS["apple"],
            "failure": {
                "step": "message",
                "detail": "HTTP 503",
                "since_ts": server.now - (tries - 1) * HOUR,
                "last_ts": server.now,
                "count": tries,
            },
            "failing": failing,
        }
        assert shown["oidc"][0]["failing"] is False


def test_phones_that_nothing_wakes_need_the_operator_after_a_day() -> None:
    server = Server()
    assert "push" not in server.shown()  # nobody has one that the gateway wakes
    server.phones.reminders["ios"] = Reminders(12, worked_ts=server.now)
    server.asleep("android", hours=23, people=4, says=SILENT)
    since_ts = server.now - 23 * HOUR
    shown = server.shown()
    assert shown["needs"] == []
    assert shown["push"] == {
        "gateway": GATEWAY,
        "ours": False,
        "phones": [
            {
                "kind": "ios",
                "people": 12,
                "worked_ts": server.now,
                "waiting": 0,
                "failing": False,
            },
            {
                "kind": "android",
                "people": 4,
                "since_ts": since_ts,
                "waiting": 4,
                "answer": {"said": "silent", "detail": "HttpTimeout"},
                "failing": False,
            },
        ],
    }
    server.wait(HOUR)
    shown = server.shown()
    assert shown["needs"] == [PUSH_FAILING]
    assert [phones["failing"] for phones in shown["push"]["phones"]] == [False, True]


def test_whoever_runs_the_gateway_is_told_after_an_hour() -> None:
    server = Server()
    server.condition.here = [HERE, GATEWAY]
    server.asleep("ios", hours=1)
    shown = server.shown()
    assert (shown["needs"], shown["push"]["ours"]) == ([PUSH_FAILING], True)


@pytest.mark.parametrize(("names", "ours"), [([HERE, GATEWAY], True), ([HERE], False), ([], False)])
def test_the_gateway_is_ours_where_the_ingress_proxy_answers_to_its_name(
    names: list[str], ours: bool
) -> None:
    api = FakeModuleApi()
    config = UsirModule.parse_config(
        {"subpackages": ["governance"], "governance": {"watch_host": names}}
    )
    module = UsirModule(config, api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    governance = module.part("governance")
    assert isinstance(governance, Governance)
    assert (GATEWAY in governance.condition.here) is ours


def test_servers_that_wait_are_shown_and_need_nobody() -> None:
    server = Server()
    assert "servers" not in server.shown()  # nothing was ever for another one
    arrived_ts = server.now
    server.elsewhere.others = Others(arrived_ts)
    assert server.shown()["servers"] == {"arrived_ts": arrived_ts, "waiting": [], "more": 0}
    gone = Waiting("gone.example", server.now - 90 * DAY_MS, server.now + DAY_MS)
    server.elsewhere.others = Others(arrived_ts, (gone,))
    shown = server.shown()
    assert shown["servers"]["waiting"] == [
        {
            "server_name": "gone.example",
            "since_ts": gone.since_ts,
            "next_ts": server.now + DAY_MS,
        }
    ]
    assert shown["needs"] == []
    assert server.hours(24) == 0
    assert server.elsewhere.retried == 0


def test_once_nothing_arrives_anywhere_for_a_day_the_operator_is_needed() -> None:
    server = Server()
    server.cut_off(23, servers=1)
    assert server.shown()["needs"] == []
    server.wait(HOUR)
    assert server.shown()["needs"] == [SERVERS_FAILING]
    server.elsewhere.others = Others(server.now)
    assert server.shown()["needs"] == []


def test_while_nothing_arrives_anywhere_all_are_tried_again_every_hour(
    caplog: pytest.LogCaptureFixture,
) -> None:
    server = Server()
    server.cut_off(0, again=False)
    server.look()
    assert server.elsewhere.retried == 0
    server.cut_off(1)
    server.hours(3)
    assert server.elsewhere.retried == 3
    server.shown()
    assert server.elsewhere.retried == 3
    # That this does not go stops nothing else.
    server.elsewhere.refuse = True
    server.disk = Disk(1, 100 * GB)
    with caplog.at_level(logging.INFO, "usir_synapse.governance.condition"):
        assert server.hours(1) == 1
    failed = "cannot have Synapse try other servers again: ConnectionRefusedError"
    assert ("WARNING", failed) in lines(caplog)
    assert "198.51.100.7" not in caplog.text
    server.elsewhere.others = Others(server.now)
    server.hours(3)
    assert server.elsewhere.retried == 4


def test_the_operator_has_them_tried_again_at_once() -> None:
    server = Server()
    server.cut_off(2, servers=4)
    retry = ("POST", "/waiting_servers/retry")
    assert server.world.admin(*retry) == (200, {"v": 1, "tried": 4})
    assert server.elsewhere.retried == 1
    server.condition.reach = None
    assert server.world.admin(*retry) == (200, {"v": 1, "tried": 0})


def test_the_relay_is_asked_whenever_somebody_looks() -> None:
    server = Server()
    assert "relay" not in server.shown()  # none that the module can ask
    relay = server.with_relay()
    worked_ts = server.now
    assert server.shown()["relay"] == {"worked_ts": worked_ts}
    server.wait(59_000)
    server.shown()
    assert relay.times == 1  # whoever waits for it to work reloads
    server.wait(1000)
    relay.fails = (CONNECT, "ConnectionRefusedError")
    since_ts = server.now
    assert server.shown()["relay"] == {
        "worked_ts": worked_ts,
        "failure": {
            "step": "connect",
            "detail": "ConnectionRefusedError",
            "since_ts": since_ts,
            "last_ts": since_ts,
            "count": 1,
        },
    }
    for minutes in (20, 39):  # it may only start again
        server.wait(minutes * 60_000)
        assert server.shown()["needs"] == []
    server.wait(60_000)
    assert server.shown()["needs"] == [RELAY_FAILING]
    relay.fails = None
    server.wait(60_000)
    assert server.shown()["needs"] == []


def test_a_directory_elsewhere_is_asked_only_while_it_does_not_answer() -> None:
    """Its operator need not know of a server where nobody searches."""
    server = Server()
    assert "directory" not in server.shown()
    directory = server.with_directory(ours=False)
    assert server.shown()["directory"] == {"host": DIRECTORY, "ours": False}
    server.hours(48)
    directory.outbox.taken()  # somebody searches
    worked_ts = server.now
    server.hours(48)
    assert directory.times == 0
    assert server.shown()["directory"] == {
        "host": DIRECTORY,
        "ours": False,
        "worked_ts": worked_ts,
    }
    directory.fails = (MESSAGE, "HTTP 502")
    resolve(directory.ask())
    for hour in range(24):
        server.wait(HOUR)
        assert server.shown()["needs"] == ([] if hour < 23 else [DIRECTORY_FAILING])
    assert directory.times == 25
    directory.fails = None
    server.wait(HOUR)
    assert server.shown()["needs"] == []
    server.hours(48)
    assert directory.times == 26


def test_a_directory_on_this_machine_is_asked_every_hour() -> None:
    server = Server()
    directory = server.with_directory(ours=True)
    assert server.shown()["directory"]["ours"] is True
    server.hours(5)
    assert directory.times == 6
    directory.fails = (CONNECT, "HttpTimeout")
    assert server.hours(2) == 0
    assert server.hours(1) == 1
    assert server.shown()["needs"] == [DIRECTORY_FAILING]


@pytest.mark.parametrize(
    ("sections", "host"),
    [
        ({"directory": {"url": f"https://{DIRECTORY}"}}, DIRECTORY),
        ({"directory": {}}, None),
        ({}, None),
    ],
)
def test_where_the_directory_is(sections: dict[str, Any], host: str | None) -> None:
    api = FakeModuleApi()
    config = UsirModule.parse_config({"subpackages": ["governance", *sections], **sections})
    module = UsirModule(config, api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    governance = module.part("governance")
    assert isinstance(governance, Governance)
    assert governance.condition.directory == host


def test_looks_that_wait_wait_at_the_same_time() -> None:
    """Behind a network that lets nothing out, nothing that is asked answers."""
    server = Server()
    begun = []
    answers: dict[str, defer.Deferred[Any]] = {}

    def slow(name: str, answer: Any) -> Any:
        async def look() -> Any:
            begun.append(name)
            answers[name] = defer.Deferred()
            await answers[name]
            return answer

        return look

    outbox = Outbox(server.ctx.clock_ms)
    server.condition.see = slow("machine", Seen(None, {}))
    server.phones.look = slow("phones", {})  # type: ignore[method-assign]
    server.elsewhere.look = slow("servers", Others())  # type: ignore[method-assign]
    server.ctx.deliveries.relay = Service(outbox, slow("relay", None))
    server.with_directory(ours=True)
    server.ctx.deliveries.directory = Service(outbox, slow("directory", None))
    running = defer.ensureDeferred(server.condition.run())
    assert begun == ["machine", "phones", "servers", "relay", "directory"]
    for answer in answers.values():
        assert not running.called
        answer.callback(None)
    assert running.called
    resolve(running)


# ---- The letters ---------------------------------------------------------------------------


def test_nothing_is_written_while_all_is_well() -> None:
    server = Server()
    assert server.hours(24 * 120) == 0


def test_a_low_disk_brings_a_letter_that_says_what_to_do() -> None:
    server = Server()
    server.disk = Disk(int(5.31 * GB), 40 * GB)
    assert server.hours(1) == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：磁盘快满了 / Your U社 server needs you: its disk is filling up"
    )
    chinese, english = text.split("\n\n\n")
    assert chinese.startswith(f"{HERE} 的磁盘只剩 5.3 GB，一共 40 GB。")
    assert english.startswith(f"The disk of {HERE} has only 5.3 GB left of 40 GB.")
    for part in (chinese, english):
        assert "sudo du -xh --max-depth=2 /opt/usir | sort -h | tail" in part
        assert part.rstrip().endswith("usir-admin config set governance.condition_emails=false")
        assert "bin/backup" not in part  # of no other need


def test_every_need_has_its_part_in_one_letter() -> None:
    server = Server()
    server.renews = False
    server.backup()
    assert server.look() == 0
    server.disk = Disk(4 * GB, 100 * GB)
    server.wait(80 * DAY_MS)
    server.certificates["push.example.org"] = Certificate(server.now, server.now + LIFETIME)
    server.certificates["directory.example.org"] = server.certificates[HERE]
    assert server.look() == 1
    subject, text = server.operator.letters[0]
    # Whoever sees only the subject knows of all three.
    zh, en = subject.split(" / ")
    assert zh.endswith("：磁盘马上就满、证书没有续上、好几天没有做成备份")
    assert en.endswith(
        ": its disk is almost full, its certificate has not been renewed, no backup for days"
    )
    chinese, english = text.split("\n\n\n")
    assert "只剩 4.0 GB，一共 100 GB，马上就满" in chinese
    late = f"\n\n{HERE}：2026-04-01（UTC）到期\ndirectory.example.org：2026-04-01（UTC）到期\n\n"
    assert late in chinese  # and not the third one, which is new
    assert "已经 80 天没有做成备份，最近一次是 2026-01-01（UTC）" in chinese
    assert f"\n\n{HERE}: expires on 2026-04-01 (UTC)\ndirectory.example.org: expires" in english
    assert "has not made a backup for 80 days. The last one is from 2026-01-01 (UTC)" in english
    order = [chinese.index(word) for word in ("磁盘只剩", "的证书", "没有做成备份", "这封邮件")]
    assert order == sorted(order)


def test_a_server_that_never_had_a_backup_reads_how_to_make_one_every_day() -> None:
    server = Server()
    assert server.hours(3 * 24 + 1, backups=False) == 0
    assert server.hours(1, backups=False) == 1
    _, text = server.operator.letters[0]
    readme = (ROOT / "server/deploy/README.md").read_text(encoding="utf-8")
    never = ("还没有做过备份", "has never made a backup")
    for part, words in zip(text.split("\n\n\n"), never, strict=True):
        assert words in part
        (daily,) = re.findall(r"^.* --backup-daily .*$", part, re.MULTILINE)
        assert f"\n{daily}\n" in readme
        assert "usir-admin config set governance.backup_days=0" in part


def test_a_letter_about_the_cloud_storage_says_how_to_find_out_why() -> None:
    server = Server(copies=True)
    server.look()
    server.backup(copy=True)
    assert server.hours(3 * 24) == 0
    assert server.hours(1) == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：备份好几天没有存到云存储 / "
        "Your U社 server needs you: no backup went to the cloud storage for days"
    )
    chinese, english = text.split("\n\n\n")
    assert "可是 3 天没有存到云存储去了，那里最新的一个是 2026-01-01（UTC）做的" in chinese
    assert "for 3 days. The last one there is from 2026-01-01 (UTC)" in english
    install = (ROOT / "server/deploy/install.sh").read_text(encoding="utf-8")
    for part in (chinese, english):
        assert "\nsudo /opt/usir/bin/backup --copy-check\n" in part
        (upgrade,) = re.findall(r"^sudo usir-admin upgrade .*$", part, re.MULTILINE)
        for option in re.findall(r"--[a-z-]+", upgrade):
            assert f"{option} " in install


def test_codes_by_sms_that_do_not_go_out_bring_a_letter() -> None:
    server = Server()
    server.fail(server.sms, times=4)
    assert server.hours(1) == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：短信验证码发不出去 / Your U社 server needs you: no codes go out by SMS"
    )
    chinese, english = text.split("\n\n\n")
    assert chinese.startswith(
        f"{HERE} 的短信验证码发不出去：从 2026-01-01（UTC）起，连着 4 条都没有成。"
        "短信网关没有收下，回答的是 HTTP 402。用手机号的人现在登录不了，也注册不了。\n\n"
    )
    assert english.startswith(
        f"{HERE} cannot send codes by SMS: since 2026-01-01 (UTC), 4 in a row have failed. The"
        " SMS gateway did not take them and answered HTTP 402. Nobody can log in"
    )
    server.sms.failed(CONNECT, "TimeoutError")
    server.wait(7 * DAY_MS)
    server.sms.failed(CONNECT, "TimeoutError")
    assert server.look() == 1
    chinese, english = server.operator.letters[1][1].split("\n\n\n")
    assert "连着 6 条都没有成。连不上短信网关（TimeoutError）。用手机号" in chinese
    assert "The SMS gateway cannot be reached (TimeoutError). Nobody" in english


def test_a_day_whose_sms_are_used_up_brings_one_letter_a_week() -> None:
    server = Server()
    letters = 0
    for _ in range(7):
        server.sms_day = SmsDay(200, 200, spent_ts=server.now)
        letters += server.hours(24)
    assert letters == 1
    subject, text = server.operator.letters[0]
    assert "短信验证码的条数用完了" in subject and "the codes by SMS are used up" in subject
    chinese, english = text.split("\n\n\n")
    assert chinese.startswith(f"{HERE} 每天最多发 200 条短信验证码，已经用完了。")
    assert english.startswith(f"{HERE} sends at most 200 codes a day by SMS, and they are used up.")
    for part in (chinese, english):
        harder = re.search(
            rf"^usir-admin config set {difficulty_tunable('phone')}=(\d+)$", part, re.M
        )
        assert harder is not None
        # Each one more doubles the work: "4 倍", "four times".
        assert int(harder[1]) == DEFAULT_DIFFICULTY["phone"] + 2
    server.sms_day = SmsDay(200, 200, spent_ts=server.now)
    assert server.hours(1) == 1


def test_codes_that_failed_anew_do_not_wait_for_the_week_to_be_over() -> None:
    server = Server()
    server.fail(server.sms)
    assert server.hours(1) == 1
    server.wait(2 * HOUR)
    server.sms.taken()  # the operator has paid, but not for long
    server.fail(server.sms)
    assert server.hours(21) == 0
    server.fail(server.sms)
    assert server.hours(2) == 1
    # What has not worked in between is told of once a week.
    for _ in range(6):
        server.sms.failed(MESSAGE, "HTTP 402")
        assert server.hours(24) == 0


def test_a_letter_about_the_keys_says_until_when_people_can_still_log_in() -> None:
    server = Server()
    server.wait(100 * HOUR + 5 * 60 * 1000)
    server.backup()
    server.no_keys("google", CONNECT, "HttpTimeout")
    server.no_keys("apple", MESSAGE, "HTTP 503", tries=4)
    fetched_ts = server.now - 4 * HOUR
    server.oidc["apple"] = replace(
        server.oidc["apple"], fetched_ts=fetched_ts, serve_until_ts=fetched_ts + DAY_MS
    )
    assert server.look() == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：取不到第三方登录要用的公钥 / Your U社 server needs you: it cannot get"
        " the keys for logins with Google or Apple"
    )
    chinese, english = text.split("\n\n\n")
    assert chinese.startswith(
        f"有人用 Google 或者 Apple 的账号登录时，{HERE} 要用那边公布的公钥核对。现在它取不到：\n\n"
        "Google：从 2026-01-05 02:05（UTC）起，连着 3 次都没有取到。连不上 www.googleapis.com"
        "（HttpTimeout）。用 Google 账号的人现在登录不了，也注册不了。\n\n"
        "Apple：从 2026-01-05 01:05（UTC）起，连着 4 次都没有取到。appleid.apple.com 回答的不是公钥"
        "（HTTP 503）。以前取到的最晚用到 2026-01-06 00:05（UTC），那以后，用 Apple 账号的人"
        "登录不了，也注册不了。\n\n"
    )
    assert (
        "\n\nGoogle: since 2026-01-05 02:05 (UTC), 3 tries in a row have failed."
        " www.googleapis.com cannot be reached (HttpTimeout). Nobody can log in or register with"
        " Google now.\n\nApple: since 2026-01-05 01:05 (UTC), 4 tries in a row have failed."
        " appleid.apple.com answered with something else than keys (HTTP 503). The keys that it"
        " got before serve until 2026-01-06 00:05 (UTC) at the latest. After that, nobody can log"
        " in or register with Apple.\n\n"
    ) in english
    # Only about those that fail.
    server.oidc["google"] = SigningKeys(HOSTS["google"], server.now, server.now + DAY_MS)
    server.wait(7 * DAY_MS)
    server.no_keys("apple", MESSAGE, "HTTP 503", tries=8 * 24)
    assert server.look() == 1
    assert "Google：从" not in server.operator.letters[1][1]


def test_keys_that_went_missing_anew_do_not_wait_for_the_week_to_be_over() -> None:
    server = Server()
    # The network of the server lets it out for some hours only.
    letters = 0
    for hour in range(7 * 24):
        server.wait(HOUR)
        if hour % 24 == 0:
            server.backup()
            server.oidc["google"] = SigningKeys(HOSTS["google"], server.now, server.now + DAY_MS)
        else:
            server.no_keys("google", CONNECT, "TimeoutError", tries=hour % 24)
        letters += server.look()
    assert letters == 7  # each day anew, and no more than one in a day
    # Apple as well now, which is news.
    server.wait(DAY_MS)
    server.no_keys("google", CONNECT, "TimeoutError", tries=48)
    assert server.look() == 0
    server.no_keys("apple", CONNECT, "TimeoutError")
    assert server.look() == 1


def test_a_letter_about_phones_that_nothing_wakes() -> None:
    server = Server()
    server.wait(100 * HOUR + 5 * 60 * 1000)
    server.backup()
    server.asleep("ios", hours=26, people=12, says=SILENT)
    server.asleep("unifiedpush", hours=25, says=NOT_GATEWAY)
    server.asleep("android", hours=2)  # not for long enough
    assert server.look() == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：手机上的提醒送不出去 / Your U社 server needs you: no notifications"
        " reach the phones"
    )
    chinese, english = text.split("\n\n\n")
    assert chinese.startswith(
        f"有新消息时，{HERE} 请推送网关 {GATEWAY} 叫醒手机，网关再交给 Apple、Google 或者别的推送"
        "服务。下面这些手机现在叫不醒，用的人要打开 App 才看得到新消息：\n\n"
        "iPhone：从 2026-01-04 02:05（UTC）起一条也没有送出去，有 12 个人在等。这台服务器连不上"
        "推送网关（HttpTimeout）。\n\n"
        "用 UnifiedPush 的安卓手机：从 2026-01-04 03:05（UTC）起一条也没有送出去，有 3 个人在等。"
        "那里回答的不是推送网关（HTTP 403）。\n\n"
        "多半是服务器所在的网络连不上那边"
    )
    assert (
        "\n\niPhones: nothing has gone out since 2026-01-04 02:05 (UTC). People waiting: 12."
        " This server cannot reach the push gateway (HttpTimeout).\n\n"
        "Android phones with UnifiedPush: nothing has gone out since 2026-01-04 03:05 (UTC)."
        " People waiting: 3. What answers there is not the push gateway (HTTP 403).\n\n"
        "Usually the network that the server is in does not get through to them"
    ) in english
    # How to tell whose fault it is.
    assert f"在自己的电脑上用浏览器打开 {GATEWAY} 就分得出来" in chinese
    assert f"open {GATEWAY} in the browser of your own computer" in english
    assert "/opt/usir" not in text


@pytest.mark.parametrize(
    ("says", "why"),
    [
        (
            BROKEN,
            ("推送网关自己出了故障（HTTP 502）。", "has a fault of its own (HTTP 502)."),
        ),
        (
            TAKEN,
            ("网关连得上，是它没有把提醒交出去。", "can be reached, but does not get them out."),
        ),
        (UNKNOWN_APP, ("推送网关不认得这个 App。", "The push gateway does not know this app.")),
    ],
)
def test_what_is_behind_the_gateway_is_for_whoever_runs_it(says: str, why: tuple[str, str]) -> None:
    server = Server()
    server.backup()
    server.asleep("ios", hours=24, says=says)
    assert server.look() == 1
    server.wait(7 * DAY_MS)
    server.condition.here = [HERE, GATEWAY]
    server.asleep("ios", hours=8 * 24, says=says)
    assert server.look() == 1
    theirs, ours = (text for _, text in server.operator.letters)
    assert all(words in text for words in why for text in (theirs, ours))
    assert "这台服务器上没有要改的" in theirs and "nothing to change on this server" in theirs
    assert "/opt/usir" not in theirs
    for command in (
        "sudo /opt/usir/bin/selfcheck",
        "sudo docker compose -f /opt/usir/compose.yaml logs --tail 50 push",
    ):
        assert ours.count(f"\n\n{command}\n\n") == 2, command


def test_phones_that_fell_asleep_anew_do_not_wait_for_the_week_to_be_over() -> None:
    server = Server()
    server.backup()
    server.asleep("ios", hours=24)
    assert server.look() == 1
    since = server.phones.reminders["ios"]
    server.wait(2 * DAY_MS)
    assert server.look() == 0  # the same still
    # It worked for a while, and has not again for a day.
    server.asleep("ios", hours=24)
    assert server.look() == 1
    # Another kind has begun a little before, and is news once it has gone on for a day.
    server.phones.reminders["ios"] = since
    server.asleep("android", hours=1)
    server.wait(DAY_MS)
    assert server.look() == 1


def test_a_letter_about_the_other_servers() -> None:
    server = Server()
    server.wait(100 * HOUR + 5 * 60 * 1000)
    server.backup()
    server.cut_off(26, servers=4)
    assert server.look() == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：连不上别的服务器 / Your U社 server needs you: it cannot reach other"
        " servers"
    )
    chinese, english = text.split("\n\n\n")
    assert chinese.startswith(
        f"从 2026-01-04 02:05（UTC）起，{HERE} 发给别的服务器的，一条也没有送到，有 4 台在等。"
    )
    assert english.startswith(
        f"Since 2026-01-04 02:05 (UTC), nothing from {HERE} has arrived at any other server, and it"
        " waits for 4 of them."
    )
    # Which ones is on the overview: this travels through other people's mail servers.
    assert ".example" not in text.replace(HERE, "")
    # Told once a week, and again after a day once it has worked in between.
    assert server.hours(48) == 0
    server.cut_off(24)
    assert server.look() == 1


@pytest.mark.parametrize(
    ("fails", "said"),
    [
        (
            (CONNECT, "TimeoutError"),
            (
                f"从 2026-01-01 01:00（UTC）起，{HERE} 的中继没有回答过（TimeoutError）。",
                f"Since 2026-01-01 01:00 (UTC), the relay of {HERE} has not answered"
                " (TimeoutError).",
            ),
        ),
        (
            (REPORTS, "ProtocolError WRONGPASS"),
            (
                f"{HERE} 的中继照常在用，可是从 2026-01-01 01:00（UTC）起，它转发了多少流量没有报"
                "上来（ProtocolError WRONGPASS）。",
                f"The relay of {HERE} works as usual, but since 2026-01-01 01:00 (UTC) it has not"
                " reported how much it relays (ProtocolError WRONGPASS).",
            ),
        ),
    ],
)
def test_a_letter_about_the_relay(fails: tuple[str, str], said: tuple[str, str]) -> None:
    server = Server()
    server.with_relay().fails = fails
    assert server.hours(3) == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：中继出了问题 / Your U社 server needs you: something is wrong with its"
        " relay"
    )
    restart = "sudo docker compose -f /opt/usir/compose.yaml restart turn-stats turn"
    for part, words in zip(text.split("\n\n\n"), said, strict=True):
        assert part.startswith(words)
        assert f"\n\n{restart}\n\n" in part


@pytest.mark.parametrize(
    ("fails", "ours", "said", "advice"),
    [
        (
            (CONNECT, "HttpTimeout"),
            False,
            ("连不上那里（HttpTimeout）。", "It cannot be reached (HttpTimeout)."),
            (f"用浏览器打开 {DIRECTORY} 就分得出来", f"open {DIRECTORY} in the browser"),
        ),
        (
            (MESSAGE, "HTTP 200"),
            False,
            (
                "那里回答的不是目录的内容（HTTP 200）。",
                "is not what the directory says (HTTP 200).",
            ),
            (f"用浏览器打开 {DIRECTORY} 就分得出来", f"open {DIRECTORY} in the browser"),
        ),
        (
            (MESSAGE, "HTTP 502"),
            False,
            ("（HTTP 502）", "(HTTP 502)"),
            ("这台服务器上没有要改的", "nothing to change on this server"),
        ),
        (
            (MESSAGE, "HTTP 502"),
            True,
            ("（HTTP 502）", "(HTTP 502)"),
            ("目录就在这台服务器上", "The directory is on this server"),
        ),
    ],
)
def test_a_letter_about_the_directory(
    fails: tuple[str, str], ours: bool, said: tuple[str, str], advice: tuple[str, str]
) -> None:
    server = Server()
    directory = server.with_directory(ours=ours)
    directory.fails = fails
    resolve(directory.ask())
    assert server.hours(25) == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：连不上社群目录 / Your U社 server needs you: it cannot reach the"
        " community directory"
    )
    parts = text.split("\n\n\n")
    assert parts[0].startswith(
        f"从 2026-01-01 00:00（UTC）起，{HERE} 问社群目录 {DIRECTORY}，一次也没有得到回答。"
    )
    assert parts[1].startswith(
        f"Since 2026-01-01 00:00 (UTC), {HERE} has asked the community directory {DIRECTORY} and"
        " never got an answer. "
    )
    for part, words, what in zip(parts, said, advice, strict=True):
        assert words in part and what in part
        logs = "sudo docker compose -f /opt/usir/compose.yaml logs --tail 50 directory directory-db"
        assert (f"\n\n{logs}\n\n" in part) is ours
        assert ('\n\nsudo usir-admin upgrade --directory-url ""\n\n' in part) is not ours


def test_no_letter_says_that_no_email_goes_out(caplog: pytest.LogCaptureFixture) -> None:
    server = Server()
    server.mail.failed(LOGIN, "SMTP 535")
    with caplog.at_level(logging.INFO, "usir_synapse.governance.condition"):
        for _ in range(24):
            server.mail.failed(LOGIN, "SMTP 535")
            assert server.hours(1) == 0
        assert lines(caplog) == [("WARNING", "this server needs its operator: mail_failing")]
        # Whatever else is the matter is written all the same: it may arrive.
        server.disk = Disk(1, 100 * GB)
        assert server.hours(1) == 1
    subject, text = server.operator.letters[0]
    assert subject == (
        "U社 服务器要你处理：磁盘马上就满 / Your U社 server needs you: its disk is almost full"
    )
    assert "535" not in text


def test_what_is_not_put_right_is_told_again_every_week() -> None:
    server = Server()
    server.disk = Disk(10 * GB, 100 * GB)
    assert server.hours(1) == 1
    assert server.hours(7 * 24 - 1) == 0
    assert server.hours(1) == 1
    server.restart()
    assert server.hours(7 * 24 - 1) == 0
    assert server.hours(1) == 1


def test_another_need_does_not_wait_for_the_week_to_be_over() -> None:
    server = Server()
    server.disk = Disk(10 * GB, 100 * GB)
    assert server.hours(5) == 1
    server.disk = Disk(4 * GB, 100 * GB)  # almost full by now
    assert server.hours(1) == 1
    assert "磁盘马上就满" in server.operator.letters[-1][0]
    # A little more room, but still not much, is no news.
    server.disk = Disk(6 * GB, 100 * GB)
    assert server.hours(24) == 0
    assert server.hours(4 * 24, backups=False) == 1
    assert "没有做成备份" in server.operator.letters[-1][1]


def test_a_disk_at_the_limit_brings_no_letter_each_time_that_it_crosses_it() -> None:
    server = Server()
    letters = 0
    for _ in range(3 * 24):
        server.disk = Disk(15 * GB - 1, 100 * GB)
        letters += server.hours(1)
        server.disk = Disk(15 * GB, 100 * GB)
        letters += server.hours(1)
    assert letters == 1


def test_the_letters_can_be_turned_off() -> None:
    server = Server()
    server.set(EMAILS, False)
    server.disk = Disk(1, 100 * GB)
    assert server.hours(24) == 0
    server.set(EMAILS, True)
    assert server.hours(1) == 1


def test_without_an_address_only_the_log_says_it(caplog: pytest.LogCaptureFixture) -> None:
    server = Server(address=False)
    server.disk = Disk(1, 100 * GB)
    with caplog.at_level(logging.INFO, "usir_synapse.governance.condition"):
        server.hours(48)
    assert lines(caplog) == 2 * [("WARNING", "this server needs its operator: disk_full")]


def test_a_letter_that_did_not_go_out_is_tried_again(caplog: pytest.LogCaptureFixture) -> None:
    server = Server()
    server.disk = Disk(1, 100 * GB)
    server.operator.refuse = True
    with caplog.at_level(logging.INFO, "usir_synapse.governance.condition"):
        server.hours(1)
        failed = ("WARNING", "no letter about the server's condition: ConnectionRefusedError")
        assert failed in lines(caplog)
        assert "operator@" not in caplog.text
        server.operator.refuse = False
        assert server.hours(RETRY_MS // HOUR - 1) == 0
        assert server.hours(1) == 1
    assert lines(caplog)[-1] == ("INFO", "wrote to the operator about the server's condition")
    assert server.hours(24) == 0


def test_a_disk_that_stopped_the_database_is_told_of_as_well(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    server = Server()
    server.backup()
    assert server.look() == 0
    before = server.world.api.run_db_interaction

    async def stopped(desc: str, func: Any, *args: Any) -> Any:
        raise ConnectionRefusedError("the database system is in recovery mode")

    # What a backup has filled up over night, say.
    server.disk = Disk(0, 100 * GB)
    monkeypatch.setattr(server.world.api, "run_db_interaction", stopped)
    with caplog.at_level(logging.INFO, "usir_synapse.governance.condition"):
        assert server.hours(1, backups=False) == 1
    assert "没有做成备份" not in server.operator.letters[0][1]
    assert [line for line in lines(caplog) if "operator was told" in line[1]] == [
        ("WARNING", "cannot read what the operator was told: ConnectionRefusedError"),
        ("WARNING", "cannot take down what the operator was told: ConnectionRefusedError"),
    ]
    # Once is enough, also after it is back.
    assert server.hours(24, backups=False) == 0
    monkeypatch.setattr(server.world.api, "run_db_interaction", before)
    server.disk = Disk(6 * GB, 100 * GB)
    assert server.hours(24) == 0


def test_a_clock_that_was_ahead_does_not_silence_the_letters() -> None:
    server = Server()
    server.disk = Disk(1, 100 * GB)
    server.world.api.clock.now_ms += 1000 * DAY_MS
    assert server.look() == 1
    server.world.api.clock.now_ms -= 1000 * DAY_MS
    assert server.look() == 1


def test_it_looks_every_hour() -> None:
    api = FakeModuleApi()
    config = UsirModule.parse_config(
        {"subpackages": ["governance"], "governance": {"watch_host": [HERE]}}
    )
    module = UsirModule(config, api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(module.started)
    governance = module.part("governance")
    assert isinstance(governance, Governance)

    async def see() -> Seen:
        return Seen(Disk(1, 100 * GB), {})

    operator = Operator()
    module.ctx.hooks.write_to_operator.register("test", operator.write)
    assert governance.condition.see is not None
    governance.condition.see = see
    resolve(module.ctx.tasks.run_now(TASK))
    assert len(operator.letters) == 1


def test_a_server_that_nobody_said_it_of_watches_its_codes_alone() -> None:
    world = World()
    condition, ctx = world.governance.condition, world.module.ctx
    assert condition.see is None
    directory = {"host": "directory.usir.test", "ours": False}
    shown = {"v": 1, "needs": [], "directory": directory}
    assert world.admin("GET", "/condition") == (200, shown)
    operator = Operator()
    ctx.hooks.write_to_operator.register("test", operator.write)
    for _ in range(10 * 24):  # no backup, which it may well make in another way
        world.api.clock.advance(HOUR)
        resolve(ctx.tasks.run_now(TASK))
    assert operator.letters == []
    ctx.deliveries.sms = Outbox(ctx.clock_ms)
    ctx.deliveries.sms_day = lambda: SmsDay(3, 200)
    for _ in range(FAILED_TRIES):
        ctx.deliveries.sms.failed(MESSAGE, "HTTP 503")
    resolve(ctx.tasks.run_now(TASK))
    assert "短信验证码发不出去" in operator.letters[0][0]
    _, shown = world.admin("GET", "/condition")
    assert shown.keys() == {"v", "needs", "sms", "directory"}
    assert shown["needs"] == [SMS_FAILING]


@pytest.mark.parametrize("value", [True, HERE, None, [""], [HERE, 1]])
def test_the_option_is_a_list_of_names(value: Any) -> None:
    api = FakeModuleApi()
    config = UsirModule.parse_config(
        {"subpackages": ["governance"], "governance": {"watch_host": value}}
    )
    with pytest.raises(ValueError, match="watch_host must be a list of host names"):
        UsirModule(config, api, http=FakeAdminApi(api))  # type: ignore[arg-type]


# ---- The texts -----------------------------------------------------------------------------


def test_both_languages_have_the_same_parts_with_the_same_values() -> None:
    chinese, english = (_TEXTS[language] for language in LANGUAGES)
    assert chinese.keys() == english.keys()
    for name in chinese:
        assert set(chinese[name].get_identifiers()) == set(english[name].get_identifiers()), name
    # Nothing to follow, which a forged letter would have, too.
    assert not [name for part in _TEXTS.values() for name in part if "http" in part[name].template]


def test_the_commands_of_the_letters_are_there() -> None:
    install = (ROOT / "server/deploy/install.sh").read_text(encoding="utf-8")
    named = re.findall(r"/opt/usir/(bin/[a-z-]+)", _TEXTS["zh"]["backup_help"].template)
    assert named
    for path in (*named, "bin/selfcheck"):
        assert path in install, path
    pages = (ROOT / "web/admin/src/texts/zh.ts").read_text(encoding="utf-8")
    for page in re.findall(r"“([^”]+)”页", _TEXTS["zh"]["disk_help"].template):
        assert f'"{page}"' in pages, page


@pytest.mark.parametrize("language", LANGUAGES)
def test_the_console_has_the_same_commands(language: str) -> None:
    """Whoever reads the letter and whoever reads the overview are told the same."""
    texts = [part.template for part in _TEXTS[language].values()]
    given = re.findall(r"^(?:sudo|30 3) .*$", "\n".join(texts), re.M)
    assert len(given) == 18
    shown = (ROOT / f"web/admin/src/texts/{language}.ts").read_text(encoding="utf-8")
    for command in given:
        quote = "'" if '"' in command else '"'
        assert f"{quote}{command}{quote}" in shown, command


@pytest.mark.parametrize("language", LANGUAGES)
def test_the_app_calls_it_so(language: str) -> None:
    """What people can do on their phone is said with the app's own words."""
    console = (ROOT / f"web/admin/src/texts/{language}.ts").read_text(encoding="utf-8")
    for part, key, feature, names in (
        ("push_help", "tell", "me", ("meNotifications", "meNoticeOwn")),
        ("relay_failing", "relayWhy", "messages", ("messagesHideIp", "messagesNeverServer")),
    ):
        arb = ROOT / f"app/lib/features/{feature}/l10n/{feature}_{language}.arb"
        app = json.loads(arb.read_text("utf-8"))
        [shown] = re.findall(rf"^  {key}:\s*\"(.*)\",$", console, re.M)
        for text in (_TEXTS[language][part].template, shown):
            for name in names:
                assert f"“{app[name]}”" in text, name


def test_sizes_are_written_as_in_the_console() -> None:
    assert [size(n) for n in (0, 1536, 9.96 * 1024**2, 3 * GB, 40 * GB, 2.5 * 1024 * GB)] == [
        "0.0 KB",
        "1.5 KB",
        "10.0 MB",
        "3.0 GB",
        "40 GB",
        "2.5 TB",
    ]


# ---- What it looks at ----------------------------------------------------------------------


def test_the_disk_that_will_be_full_first_counts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    disks = {"/": Disk(30 * GB, 100 * GB), str(tmp_path): Disk(4 * GB, 40 * GB)}

    def usage(path: Any) -> Any:
        disk = disks[str(path)]
        return shutil._ntuple_diskusage(disk.total, disk.total - disk.free, disk.free)

    monkeypatch.setattr(shutil, "disk_usage", usage)
    # Synapse makes the directory with the first upload.
    assert read_disk(("/", str(tmp_path / "media_store"))) == Disk(4 * GB, 40 * GB)
    disks[str(tmp_path)] = Disk(39 * GB, 40 * GB)
    assert read_disk(("/", str(tmp_path / "media_store"))) == Disk(30 * GB, 100 * GB)


def test_a_disk_that_cannot_be_read_is_left_out(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    def usage(path: Any) -> Any:
        raise PermissionError(f"not {path}")

    monkeypatch.setattr(shutil, "disk_usage", usage)
    assert read_disk(("/",)) is None
    assert lines(caplog) == [("WARNING", "cannot tell how full a disk is: PermissionError")]


def test_this_machine_has_a_disk() -> None:
    disk = read_disk(("/",))
    assert disk is not None and 0 <= disk.free <= disk.total


@dataclass
class Https:
    """Answers one connection after the other with its certificate, as the ingress proxy
    does, and notes the names that were asked for."""

    address: tuple[str, int]
    names: list[str | None]


@pytest.fixture
def https(tmp_path: Path) -> Iterator[Https]:
    key = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "made up")])
    start = datetime.datetime(2026, 1, 1, tzinfo=datetime.UTC)
    certificate = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(1)
        .not_valid_before(start)
        .not_valid_after(start + datetime.timedelta(days=90))
        .sign(key, hashes.SHA256())
    )
    path = tmp_path / "proxy.pem"
    path.write_bytes(
        key.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
        + certificate.public_bytes(serialization.Encoding.PEM)
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(path)
    names: list[str | None] = []
    context.sni_callback = lambda _socket, asked, _context: names.append(asked)
    listener = socket.create_server(("127.0.0.1", 0))

    def serve() -> None:
        while True:
            try:
                plain, _ = listener.accept()
            except OSError:
                return
            with plain, contextlib.suppress(OSError):
                context.wrap_socket(plain, server_side=True).close()

    thread = threading.Thread(target=serve, daemon=True)
    thread.start()
    yield Https(listener.getsockname(), names)
    listener.shutdown(socket.SHUT_RDWR)
    listener.close()
    thread.join(5)


def test_the_certificates_are_those_that_the_apps_get_whoever_signed_them(https: Https) -> None:
    start = int(datetime.datetime(2026, 1, 1, tzinfo=datetime.UTC).timestamp() * 1000)
    shown = Certificate(start, start + 90 * DAY_MS)
    names = ["chat.example.org", "directory.example.org"]
    assert read_certificates(names, https.address) == dict.fromkeys(names, shown)
    assert https.names == names


def test_no_certificate_to_read_is_no_need(caplog: pytest.LogCaptureFixture) -> None:
    with socket.create_server(("127.0.0.1", 0)) as listener:
        address = listener.getsockname()
    assert read_certificates(["chat.example.org"], address) == {}
    assert lines(caplog) == [
        ("WARNING", "cannot tell until when a certificate is good: ConnectionRefusedError")
    ]
