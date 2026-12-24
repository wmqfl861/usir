# SPDX-License-Identifier: AGPL-3.0-only
"""What stops a server some day unless somebody looks after it (R10-11).

Three things that go well for months, and end badly if nobody is told when they do not:

- the disk: the uploads and the database grow, and on a full one the database stops, and
  the server with it;
- the backups: one that fails every night, or that was never set up, is missed on the day
  on which it is needed. ``bin/backup`` notes down when it made the last one (``BACKUP``);
- the certificates: the ingress proxy renews them in good time by itself. When it cannot,
  because a name leads elsewhere by now, say, all apps lose the server, or on the official
  one the community directory or the push gateway, on the day on which one expires.

The server can put none of them right by itself. So the overview of the back end shows all
three (``GET /_usir/admin/v1/condition``), the log says once a day what needs the operator,
and where they left an address and there is a mail server (``hooks.write_to_operator``,
which ``auth`` answers then), the server writes to them as soon as something does, and
again every week until it is put right. Email is not encrypted, so the letter says no more
than what is the matter and what to do; it is in Chinese and English (texts/).

The tunable ``governance.condition_emails`` turns the letters off, and
``governance.backup_days`` says for how many days a server may be without a new backup, 0
that its operator makes them in another way. What they were told is kept in
``usir_governance_meta``, so that a restart does not repeat it, and in memory for the day on
which the database cannot take it down: a full disk stops the database first, and no letter
matters more than that one.

All of this is about a server that install.sh set up, which says so with the option
``watch_host``, the names that the ingress proxy has certificates for: only there is it known
that the proxy is on this machine, that the container's own files and the uploads are on its
disks, and that ``bin/backup`` makes the backups. A database on a disk of its own is not seen
from here.
"""

from __future__ import annotations

import datetime
import functools
import json
import logging
import shutil
import socket
import ssl
from collections.abc import Awaitable, Callable, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Any

from cryptography import x509

from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER
from usir_synapse.governance.letters import LANGUAGES, day_of, parts_of

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.hooks import Hook
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.router import Router
    from usir_synapse.common.tasks import Tasks
    from usir_synapse.common.tunables import Tunables
    from usir_synapse.governance.files import Files

logger = logging.getLogger(__name__)

ROUTE = "/condition"
TASK = "governance_condition"
#: How often the module looks.
TICK_MS = 60 * 60 * 1000
DAY_MS = 24 * 60 * 60 * 1000
#: How long after a letter another one tells of the same thing.
AGAIN_MS = 7 * DAY_MS
#: How long after a letter that the mail server did not take the next is tried.
RETRY_MS = 6 * 60 * 60 * 1000

EMAILS = "governance.condition_emails"
BACKUP_DAYS = "governance.backup_days"

GB = 1024**3
#: A disk is low, or nearly full, with less room than this share of it, but on a large one
#: than so many bytes: there, a small share lasts for long.
LOW = (15, 20 * GB)
FULL = (5, 5 * GB)
#: The ingress proxy renews a certificate when a third of its time is left, and tries again
#: until it can. With less than a sixth it has not managed to for long, 15 days of 90.
LATE_SHARE = 6

#: Where the ingress proxy answers (server/deploy/compose.yaml).
HTTPS_ADDRESS = ("127.0.0.1", 443)
CERTIFICATE_TIMEOUT_S = 5.0

#: What needs the operator, the most urgent first.
DISK_FULL = "disk_full"
DISK_LOW = "disk_low"
CERTIFICATE_LATE = "certificate_late"
BACKUP_LATE = "backup_late"

#: In ``usir_governance_meta``: the last backup, which ``bin/backup`` writes there
#: (server/deploy/backup.sh), and what the operator was told.
BACKUP = "backup"
META = "condition"


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        EMAILS,
        True,
        doc=(
            "磁盘快满了、几天没有做成备份、证书没有续上时，给运营者的邮箱发一封信"
            "（安装时用 --operator-email 留的那个），没有处理的每周再提醒一次"
        ),
    )
    tunables.define(
        BACKUP_DAYS,
        3,
        minimum=0,
        maximum=365,
        doc="几天没有用 bin/backup 做成备份就提醒运营者；备份另有办法的设成 0，就不看",
    )


# ---- What there is to see ------------------------------------------------------------------


@dataclass(frozen=True)
class Disk:
    """In bytes. ``free``: what programs other than root's can still use."""

    free: int
    total: int

    def left(self, mark: tuple[int, int]) -> float:
        """How much is free, as a multiple of ``LOW`` or ``FULL``: with less than 1 it is."""
        share, most = mark
        return self.free / min(self.total * share / 100, most)


@dataclass(frozen=True)
class Certificate:
    issued_ts: int
    expires_ts: int

    def late(self, now: int) -> bool:
        return self.expires_ts - now < (self.expires_ts - self.issued_ts) // LATE_SHARE


@dataclass(frozen=True)
class Seen:
    """What could not be read is None, or not among the certificates: it needs nobody."""

    disk: Disk | None
    #: By the name that they are for.
    certificates: Mapping[str, Certificate]


def read_disk(paths: Sequence[str]) -> Disk | None:
    """Of the disks that ``paths`` are on, the one that is the first to be full."""
    disks = []
    for path in paths:
        try:
            usage = shutil.disk_usage(_nearest(path))
        except OSError as e:
            logger.warning("cannot tell how full a disk is: %s", type(e).__name__)
            continue
        if usage.total > 0:
            disks.append(Disk(usage.free, usage.total))
    return min(disks, key=lambda disk: disk.left(LOW), default=None)


def _nearest(path: str) -> Path:
    """The directory itself or, before Synapse has made it, the one that it goes into."""
    wanted = Path(path)
    return next((p for p in (wanted, *wanted.parents) if p.exists()), wanted)


def read_certificates(
    names: Sequence[str], address: tuple[str, int] = HTTPS_ADDRESS
) -> dict[str, Certificate]:
    """Those that whoever connects to this machine under ``names`` is shown, by the ingress
    proxy on it. Only their days matter here: the apps look at the rest, so nothing is
    checked."""
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.check_hostname = False
    context.verify_mode = ssl.CERT_NONE
    found = {}
    for name in names:
        try:
            with (
                socket.create_connection(address, CERTIFICATE_TIMEOUT_S) as plain,
                context.wrap_socket(plain, server_hostname=name) as tls,
            ):
                shown = x509.load_der_x509_certificate(tls.getpeercert(True) or b"")
        except (OSError, ValueError) as e:
            logger.warning("cannot tell until when a certificate is good: %s", type(e).__name__)
            continue
        found[name] = Certificate(_ms(shown.not_valid_before_utc), _ms(shown.not_valid_after_utc))
    return found


def _ms(time: datetime.datetime) -> int:
    return int(time.timestamp() * 1000)


def eyes(api: ModuleApi, files: Files, names: Sequence[str]) -> Callable[[], Awaitable[Seen]]:
    """Looks at this machine from inside Synapse's container, off the reactor's thread."""

    async def see() -> Seen:
        disk = await api.defer_to_thread(read_disk, ("/", files.base_path))
        return Seen(disk, await api.defer_to_thread(read_certificates, names))

    return see


# ---- What needs the operator ---------------------------------------------------------------


@dataclass(frozen=True)
class State:
    now: int
    seen: Seen
    #: When ``bin/backup`` made the last one; None if it made none that this server knows of.
    backup_ts: int | None
    #: The tunable ``BACKUP_DAYS``.
    backup_days: int
    #: When this server first looked, on this machine: a restore starts it anew
    #: (server/deploy/postgres/after-restore.sql). It has as long from then on for its next
    #: backup as after one.
    since_ts: int

    @property
    def needs(self) -> tuple[str, ...]:
        """What the operator has to do something about, the most urgent first."""
        needs, disk = [], self.seen.disk
        if disk is not None and disk.left(LOW) < 1:
            needs.append(DISK_FULL if disk.left(FULL) < 1 else DISK_LOW)
        if self.late():
            needs.append(CERTIFICATE_LATE)
        last_ts = max(self.backup_ts or 0, self.since_ts)
        if self.backup_days > 0 and self.now - last_ts > self.backup_days * DAY_MS:
            needs.append(BACKUP_LATE)
        return tuple(needs)

    def late(self) -> dict[str, Certificate]:
        return {
            name: certificate
            for name, certificate in self.seen.certificates.items()
            if certificate.late(self.now)
        }

    def as_json(self) -> dict[str, Any]:
        """``ServerCondition`` of admin-governance.yaml."""
        backup: dict[str, Any] = {"days": self.backup_days}
        if self.backup_ts is not None:
            backup["made_ts"] = self.backup_ts
        late = self.late()
        body: dict[str, Any] = {
            "v": 1,
            "needs": list(self.needs),
            "backup": backup,
            "certificates": [
                {"name": name, "expires_ts": certificate.expires_ts, "late": name in late}
                for name, certificate in self.seen.certificates.items()
            ],
        }
        if self.seen.disk is not None:
            disk = self.seen.disk
            body["disk"] = {"free_bytes": disk.free, "total_bytes": disk.total}
        return body


# ---- The letter ----------------------------------------------------------------------------


_TEXTS = {language: parts_of("condition_email", language) for language in LANGUAGES}

#: The part of the letter that says what to do about a need.
WHAT_TO_DO = {
    DISK_FULL: "disk_help",
    DISK_LOW: "disk_help",
    CERTIFICATE_LATE: "certificate_help",
    BACKUP_LATE: "backup_help",
}


def letter(server_name: str, state: State) -> tuple[str, str]:
    """Subject and text about everything that needs the operator."""
    values: dict[str, Any] = {"server_name": server_name}
    if state.seen.disk is not None:
        values["free"] = size(state.seen.disk.free)
        values["total"] = size(state.seen.disk.total)
    if state.backup_ts is not None:
        values["made"] = day_of(state.backup_ts)
        values["days"] = (state.now - state.backup_ts) // DAY_MS
    needs = state.needs
    names: list[str] = []
    for need in needs:
        never = need == BACKUP_LATE and state.backup_ts is None
        names += ["backup_never" if never else need, WHAT_TO_DO[need]]
    subjects, texts = [], []
    for language in LANGUAGES:
        parts = _TEXTS[language]
        about = ""
        for need in needs:
            said = parts[f"subject_{need}"].substitute(values)
            about = parts["subject_more"].substitute(about=about, more=said) if about else said
        subjects.append(parts["subject"].substitute(values, about=about))
        values["certificates"] = "\n".join(
            parts["certificate"].substitute(name=name, expires=day_of(late.expires_ts))
            for name, late in state.late().items()
        )
        written = [parts[name].substitute(values) for name in (*names, "closing")]
        texts.append("\n\n".join(written))
    return " / ".join(subjects), "\n\n\n".join(texts) + "\n"


def size(count: int) -> str:
    """As the console writes it (``formatSize`` in web/admin/src/strings.ts)."""
    value, units = count / 1024, ["KB", "MB", "GB", "TB"]
    while value >= 1024 and len(units) > 1:
        value /= 1024
        del units[0]
    return f"{value:.1f} {units[0]}" if value < 10 else f"{value:.0f} {units[0]}"


# ---- Looking, and telling the operator -----------------------------------------------------


@dataclass(frozen=True)
class Noted:
    """When this server first looked, and when it last wrote about what."""

    since_ts: int
    told: Mapping[str, int] = field(default_factory=dict)


class Condition:
    def __init__(
        self,
        server_name: str,
        write: Hook,
        tunables: Tunables,
        db: DatabaseRunner,
        see: Callable[[], Awaitable[Seen]] | None,
        clock_ms: Callable[[], int],
    ) -> None:
        """``see``: None where nobody said that there is something to watch (``watch_host``)."""
        self._server_name = server_name
        self._write = write
        self._tunables = tunables
        self._db = db
        self.see = see
        self._clock_ms = clock_ms
        #: What the last look found in the database, or put there.
        self._backup_ts: int | None = None
        self._noted: Noted | None = None
        #: The last letter of this process that the mail server did not take.
        self._failed_ts: int | None = None
        self._logged_ts: int | None = None

    def register(self, router: Router) -> None:
        router.add(Group.ADMIN, "GET", ROUTE, self.get, access=Access.ADMIN, owner=OWNER)

    def start(self, tasks: Tasks) -> None:
        if self.see is not None:
            tasks.every(TASK, TICK_MS, functools.partial(self.run, self.see))

    async def get(self, call: Call) -> tuple[int, dict[str, Any]]:
        if self.see is None:
            return 200, {"v": 1, "needs": []}
        backup_ts, noted = await self._db.run_db_interaction("usir_governance_condition", _get_txn)
        now = self._clock_ms()
        since_ts = noted.since_ts if noted is not None else now
        return 200, self._state(await self.see(), now, backup_ts, since_ts).as_json()

    def _state(self, seen: Seen, now: int, backup_ts: int | None, since_ts: int) -> State:
        # One made later than now: the clock was wrong then, or is now.
        backup_ts = None if backup_ts is None else min(backup_ts, now)
        return State(now, seen, backup_ts, self._tunables.get(BACKUP_DAYS), since_ts)

    async def run(self, see: Callable[[], Awaitable[Seen]]) -> None:
        """Every hour (``TICK_MS``): write if something needs the operator that they were not
        told of in the last week."""
        now = self._clock_ms()
        noted = await self._recall(now)
        state = self._state(await see(), now, self._backup_ts, noted.since_ts)
        needs = state.needs
        if not needs:
            return
        if not _within(DAY_MS, self._logged_ts, now):
            self._logged_ts = now
            logger.warning("this server needs its operator: %s", ", ".join(needs))
        told = {need: ts for need, ts in noted.told.items() if _within(AGAIN_MS, ts, now)}
        if told.keys() >= set(needs) or _within(RETRY_MS, self._failed_ts, now):
            return
        if not self._write.owners or not self._tunables.get(EMAILS):
            return
        try:
            await self._write(*letter(self._server_name, state))
        except Exception as e:  # its text could carry the address: the type only
            self._failed_ts = now
            logger.warning("no letter about the server's condition: %s", type(e).__name__)
            return
        logger.info("wrote to the operator about the server's condition")
        told |= dict.fromkeys(needs, now)
        if DISK_FULL in needs:
            told[DISK_LOW] = now  # no news once there is a little more room
        await self._note(Noted(noted.since_ts, told))

    async def _recall(self, now: int) -> Noted:
        """What the database holds, if it answers, and what this process has told since: it
        may not have been able to take that down."""
        told = self._noted.told if self._noted is not None else {}
        try:
            self._backup_ts, stored = await self._db.run_db_interaction(
                "usir_governance_condition", _get_txn
            )
        except Exception as e:
            logger.warning("cannot read what the operator was told: %s", type(e).__name__)
            return self._noted or Noted(now)
        if stored is None or stored.since_ts > now:
            noted = Noted(now, told)
            await self._note(noted)
        else:
            noted = self._noted = Noted(stored.since_ts, {**stored.told, **told})
        return noted

    async def _note(self, noted: Noted) -> None:
        self._noted = noted
        try:
            await self._db.run_db_interaction("usir_governance_condition_put", _put_txn, noted)
        except Exception as e:
            logger.warning("cannot take down what the operator was told: %s", type(e).__name__)


def _within(span_ms: int, since: int | None, now: int) -> bool:
    """Whether it is less than ``span_ms`` ago. Not if it is in the future: the clock was
    wrong then, and waiting for it could take years."""
    return since is not None and 0 <= now - since < span_ms


def _get_txn(txn: Any) -> tuple[int | None, Noted | None]:
    """When the last backup was made, and what the operator was told."""
    txn.execute("SELECT name, value FROM usir_governance_meta WHERE name IN (?, ?)", (BACKUP, META))
    found = {str(name): json.loads(value) for name, value in txn.fetchall()}
    backup, noted = found.get(BACKUP), found.get(META)
    return (
        int(backup["made_ts"]) if backup is not None else None,
        Noted(noted["since_ts"], noted["told"]) if noted is not None else None,
    )


def _put_txn(txn: Any, noted: Noted) -> None:
    txn.execute(
        "INSERT INTO usir_governance_meta (name, value) VALUES (?, ?)"
        " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        (META, json.dumps({"since_ts": noted.since_ts, "told": dict(noted.told)})),
    )
