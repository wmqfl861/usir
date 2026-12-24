# SPDX-License-Identifier: AGPL-3.0-only
"""Whether the server's disk, backups and certificates need the operator: what the back end
shows, when a letter goes out and what it says.

That ``bin/backup`` notes down what it made is in tests/deploy/test_backup.py, that install.sh
turns this on in tests/deploy/test_official.py.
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
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import pytest
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID
from wp10_report_fakes import HERE, World

from tests.restores import forget_the_machine
from usir_synapse import UsirModule
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.condition import (
    _TEXTS,
    BACKUP_DAYS,
    BACKUP_LATE,
    CERTIFICATE_LATE,
    DAY_MS,
    DISK_FULL,
    DISK_LOW,
    EMAILS,
    GB,
    RETRY_MS,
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

ROOT = Path(__file__).parents[4]
HOUR = TICK_MS
#: One of Let's Encrypt.
LIFETIME = 90 * DAY_MS


@dataclass
class Operator:
    """Whoever reads the letters. ``refuse``: the mail server does not take them."""

    letters: list[tuple[str, str]] = field(default_factory=list)
    refuse: bool = False

    async def write(self, subject: str, text: str) -> None:
        if self.refuse:
            raise ConnectionRefusedError("operator@example.org: mailbox unavailable")
        self.letters.append((subject, text))


class Server:
    """One that install.sh set up, on a machine that a test makes up."""

    def __init__(self, *, address: bool = True) -> None:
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

    def backup(self, made_ts: int | None = None) -> None:
        """What ``bin/backup`` writes down (server/deploy/backup.sh)."""
        value = json.dumps({"made_ts": self.now if made_ts is None else made_ts})
        self.world.api.db.query(
            "INSERT INTO usir_governance_meta (name, value) VALUES ('backup', ?)"
            " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
            (value,),
        )

    def set(self, key: str, value: Any) -> None:
        resolve(self.ctx.tunables.update({key: value}))

    def look(self) -> int:
        """One hourly look; how many letters it brought."""
        before = len(self.operator.letters)
        see = self.condition.see
        assert see is not None
        resolve(self.condition.run(see))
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

    def restart(self) -> None:
        """The same database, and nothing else of what the process knew."""
        self.condition = Condition(
            HERE,
            self.ctx.hooks.write_to_operator,
            self.ctx.tunables,
            self.ctx.api,
            self.see,
            self.ctx.clock_ms,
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
        "needs": [],
    }


def test_it_shows_no_more_than_the_server_could_read() -> None:
    server = Server()
    server.disk = None
    server.certificates.clear()
    assert server.shown() == {"v": 1, "backup": {"days": 3}, "certificates": [], "needs": []}


def test_what_needs_the_operator_is_named_the_most_urgent_first() -> None:
    server = Server()
    server.renews = False
    server.look()
    server.wait(80 * DAY_MS)
    server.disk = Disk(4 * GB, 100 * GB)
    assert server.shown()["needs"] == [DISK_FULL, CERTIFICATE_LATE, BACKUP_LATE]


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
        (cron,) = re.findall(r"^30 3 .*$", part, re.MULTILINE)
        assert cron in readme
        assert "usir-admin config set governance.backup_days=0" in part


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


def test_it_looks_every_hour_where_there_is_something_to_look_after() -> None:
    server = Server()
    # This one was not told so when it started.
    assert TASK not in server.ctx.tasks._periodic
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
    module.ctx.tasks._periodic.pop(TASK)
    governance.condition.start(module.ctx.tasks)
    resolve(module.ctx.tasks.run_now(TASK))
    assert len(operator.letters) == 1


def test_a_server_that_nobody_said_it_of_watches_nothing() -> None:
    world = World()
    assert world.governance.condition.see is None
    assert world.admin("GET", "/condition") == (200, {"v": 1, "needs": []})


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
    assert len(given) == 4
    shown = (ROOT / f"web/admin/src/texts/{language}.ts").read_text(encoding="utf-8")
    for command in given:
        assert f'"{command}"' in shown, command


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
