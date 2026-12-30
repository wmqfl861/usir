# SPDX-License-Identifier: AGPL-3.0-only
"""What stops a server some day unless somebody looks after it (R10-11).

Six things that go well for months, and end badly if nobody is told when they do not:

- the disk: the uploads and the database grow, and on a full one the database stops, and
  the server with it;
- the codes: an account with a mail provider that has expired, or an SMS gateway that has
  used up what was paid for, and nobody can log in by email or phone any more, or register.
  ``auth`` notes down how sending them goes (``ctx.deliveries``);
- the signing keys of Google and Apple, where people log in with an account there: this
  server fetches them once an hour, and a network that does not let it leaves those people
  out. ``auth`` notes that down as well;
- the reminders on the phones: Apple may refuse the key of the push gateway, or a firewall
  keep this server from reaching it, and nobody hears of new messages any more
  (governance/pushes.py);
- the backups: one that fails every night, or that was never set up, is missed on the day
  on which it is needed. ``bin/backup`` notes down when it made the last one (``BACKUP``)
  and, where they are stored in the cloud as well, from when the newest there is (``COPY``):
  should the machine itself be lost, only those are left;
- the certificates: the ingress proxy renews them in good time by itself. When it cannot,
  because a name leads elsewhere by now, say, all apps lose the server, or on the official
  one the community directory or the push gateway, on the day on which one expires.

The server can put none of them right by itself. So the overview of the back end shows them
(``GET /_usir/admin/v1/condition``), the log says once a day what needs the operator, and
where they left an address and there is a mail server (``hooks.write_to_operator``, which
``auth`` answers then), the server writes to them as soon as something does, and again every
week until it is put right. Email is not encrypted, so the letter says no more than what is
the matter and what to do; it is in Chinese and English (texts/). Of email itself no letter
can tell: a server whose emails do not go out says so on the overview, in the log and when
``bin/selfcheck`` runs.

The tunable ``governance.condition_emails`` turns the letters off, and
``governance.backup_days`` says for how many days a server may be without a new backup, and
without a new one in the cloud, 0 that its operator makes them in another way. What they
were told is kept in ``usir_governance_meta``, so that a restart does not repeat it, and in
memory for the day on which the database cannot take it down: a full disk stops the database
first, and no letter matters more than that one.

The codes, the keys and the reminders are watched on every server. The rest is about one
that install.sh set up, which says so with the option ``watch_host``, the names that the
ingress proxy has certificates for: only there is it known that the proxy is on this machine,
that the container's own files and the uploads are on its disks, and that ``bin/backup`` makes
the backups. A database on a disk of its own is not seen from here.
"""

from __future__ import annotations

import datetime
import json
import logging
import shutil
import socket
import ssl
import string
from collections.abc import Awaitable, Callable, Mapping, Sequence
from dataclasses import asdict, dataclass, field, replace
from pathlib import Path
from typing import TYPE_CHECKING, Any

from cryptography import x509

from usir_synapse.common.deliveries import (
    CONNECT,
    Deliveries,
    Failure,
    Sending,
    SigningKeys,
    SmsDay,
)
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER
from usir_synapse.governance.letters import LANGUAGES, day_of, parts_of, time_of
from usir_synapse.governance.pushes import (
    GATEWAY,
    NOT_GATEWAY,
    SILENT,
    Answer,
    Pushes,
    Reminders,
)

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

#: So many codes in a row that did not get out are no accident. The count is of tries, and the
#: mail server is tried once an hour when nobody wants a code (auth/service.py).
FAILED_TRIES = 3
#: After as long without another one that failed, nobody is waiting for a code.
FAILED_FOR_MS = DAY_MS

#: What needs the operator, the most urgent first.
DISK_FULL = "disk_full"
MAIL_FAILING = "mail_failing"
SMS_FAILING = "sms_failing"
SMS_SPENT = "sms_spent"
OIDC_FAILING = "oidc_failing"
PUSH_FAILING = "push_failing"
DISK_LOW = "disk_low"
CERTIFICATE_LATE = "certificate_late"
BACKUP_LATE = "backup_late"
COPY_LATE = "copy_late"

NEEDS = (
    DISK_FULL,
    MAIL_FAILING,
    SMS_FAILING,
    SMS_SPENT,
    OIDC_FAILING,
    PUSH_FAILING,
    DISK_LOW,
    CERTIFICATE_LATE,
    BACKUP_LATE,
    COPY_LATE,
)

#: In ``usir_governance_meta``: the last backup and the last one that is in the cloud too,
#: which ``bin/backup`` writes there (server/deploy/backup.sh), and what the operator was told.
BACKUP = "backup"
COPY = "backup_copy"
META = "condition"


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        EMAILS,
        True,
        doc=(
            "磁盘快满了、短信验证码发不出去、取不到 Google 和 Apple 登录要用的公钥、手机上的提醒"
            "送不出去、几天没有做成备份、证书没有续上时，给运营者的邮箱发一封信（安装时用 "
            "--operator-email 留的那个），没有处理的每周再提醒一次"
        ),
    )
    tunables.define(
        BACKUP_DAYS,
        3,
        minimum=0,
        maximum=365,
        doc=(
            "几天没有用 bin/backup 做成备份，或者设置过云存储却几天没有存过去，就提醒运营者；"
            "备份另有办法的设成 0，就不看"
        ),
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
class Machine:
    """A server that install.sh set up."""

    seen: Seen
    #: When ``bin/backup`` made the last one; None if it made none that this server knows of.
    backup_ts: int | None
    #: The tunable ``BACKUP_DAYS``.
    backup_days: int
    #: When this server first looked, on this machine: a restore starts it anew
    #: (server/deploy/postgres/after-restore.sql). It has as long from then on for its next
    #: backup as after one.
    since_ts: int
    #: Where bin/backup stores each backup in the cloud too: since when this server knows
    #: that, and of when the newest there is, None if there is none that it knows of.
    copies_since_ts: int | None = None
    copy_ts: int | None = None

    def needs(self, now: int) -> set[str]:
        needs, disk = set(), self.seen.disk
        if disk is not None and disk.left(LOW) < 1:
            needs.add(DISK_FULL if disk.left(FULL) < 1 else DISK_LOW)
        if self.late(now):
            needs.add(CERTIFICATE_LATE)
        if self._missed(self.backup_ts, self.since_ts, now):
            needs.add(BACKUP_LATE)
        elif self._missed(self.copy_ts, self.copies_since_ts, now):
            needs.add(COPY_LATE)
        return needs

    def _missed(self, last_ts: int | None, since_ts: int | None, now: int) -> bool:
        if since_ts is None or self.backup_days == 0:
            return False
        return now - max(last_ts or 0, since_ts) > self.backup_days * DAY_MS

    def late(self, now: int) -> dict[str, Certificate]:
        return {
            name: certificate
            for name, certificate in self.seen.certificates.items()
            if certificate.late(now)
        }

    def as_json(self, now: int) -> dict[str, Any]:
        backup: dict[str, Any] = {"days": self.backup_days}
        if self.backup_ts is not None:
            backup["made_ts"] = self.backup_ts
        if self.copies_since_ts is not None:
            backup["copy"] = {} if self.copy_ts is None else {"made_ts": self.copy_ts}
        late = self.late(now)
        body: dict[str, Any] = {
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


@dataclass(frozen=True)
class State:
    now: int
    #: None where nobody said that there is something to watch.
    machine: Machine | None
    #: How sending goes, by email and by SMS; None where this server sends none.
    mail: Sending | None = None
    sms: Sending | None = None
    sms_day: SmsDay | None = None
    #: By provider; none where nobody logs in with an account elsewhere.
    oidc: Mapping[str, SigningKeys] = field(default_factory=dict)
    #: By kind of phone; none where nobody has one that the push gateway wakes. ``ours``: the
    #: gateway is on this machine.
    reminders: Mapping[str, Reminders] = field(default_factory=dict)
    ours: bool = False

    @property
    def needs(self) -> tuple[str, ...]:
        """What the operator has to do something about, the most urgent first."""
        needs = self.machine.needs(self.now) if self.machine is not None else set()
        if self.mail is not None and self._failing(self.mail.failure):
            needs.add(MAIL_FAILING)
        if self.sms is not None and self._failing(self.sms.failure):
            needs.add(SMS_FAILING)
        if self.without_keys:
            needs.add(OIDC_FAILING)
        if self.asleep:
            needs.add(PUSH_FAILING)
        if self.sms_day is not None and _within(DAY_MS, self.sms_day.spent_ts, self.now):
            needs.add(SMS_SPENT)
        return tuple(need for need in NEEDS if need in needs)

    @property
    def without_keys(self) -> dict[str, SigningKeys]:
        """The providers whose keys the operator has to do something about."""
        return {name: keys for name, keys in self.oidc.items() if self._failing(keys.failure)}

    @property
    def asleep(self) -> dict[str, Reminders]:
        """The kinds of phones that nothing wakes, where the operator has to do something."""
        due = {kind: some.due_ts(ours=self.ours) for kind, some in self.reminders.items()}
        return {
            kind: self.reminders[kind]
            for kind, due_ts in due.items()
            if due_ts is not None and due_ts <= self.now
        }

    def began(self, need: str) -> int:
        """Since when it has been so, of codes by SMS, of the keys and of the reminders, which
        have to be missing for a while: of the last provider or kind of phone, if there are
        more. 0 of anything else, which nobody knows."""
        sms = [self.sms.failure] if self.sms is not None else []
        keys = [keys.failure for keys in self.without_keys.values()]
        times = {
            SMS_FAILING: [failure.since_ts for failure in sms if failure is not None],
            OIDC_FAILING: [failure.since_ts for failure in keys if failure is not None],
            PUSH_FAILING: [some.due_ts(ours=self.ours) or 0 for some in self.asleep.values()],
        }
        return max(times.get(need, []), default=0)

    def _failing(self, failure: Failure | None) -> bool:
        return (
            failure is not None
            and failure.count >= FAILED_TRIES
            and _within(FAILED_FOR_MS, failure.last_ts, self.now)
        )

    def as_json(self) -> dict[str, Any]:
        """``ServerCondition`` of admin-governance.yaml."""
        body: dict[str, Any] = {"v": 1, "needs": list(self.needs)}
        if self.machine is not None:
            body.update(self.machine.as_json(self.now))
        if self.mail is not None:
            body["mail"] = _sending_json(self.mail)
        if self.sms is not None and self.sms_day is not None:
            body["sms"] = {
                **_sending_json(self.sms),
                "used_today": self.sms_day.used,
                "daily_budget": self.sms_day.budget,
            }
        if self.oidc:
            failing = self.without_keys
            body["oidc"] = [
                {"provider": name, **_known(keys), "failing": name in failing}
                for name, keys in self.oidc.items()
            ]
        if self.reminders:
            asleep = self.asleep
            phones = [
                {"kind": kind, **_known(reminders), "failing": kind in asleep}
                for kind, reminders in self.reminders.items()
            ]
            body["push"] = {"gateway": GATEWAY, "ours": self.ours, "phones": phones}
        return body


def _known(part: SigningKeys | Reminders) -> dict[str, Any]:
    """Without what is None."""
    return asdict(part, dict_factory=lambda pairs: {k: v for k, v in pairs if v is not None})


def _sending_json(sending: Sending) -> dict[str, Any]:
    body: dict[str, Any] = {"refused": sending.refused}
    if sending.worked_ts is not None:
        body["worked_ts"] = sending.worked_ts
    if sending.failure is not None:
        body["failure"] = asdict(sending.failure)
    return body


# ---- The letter ----------------------------------------------------------------------------


_TEXTS = {language: parts_of("condition_email", language) for language in LANGUAGES}

#: The part of the letter that says what to do about a need. A letter that says that no email
#: goes out would not go out either.
WHAT_TO_DO = {
    DISK_FULL: "disk_help",
    SMS_FAILING: "sms_failing_help",
    SMS_SPENT: "sms_spent_help",
    OIDC_FAILING: "oidc_help",
    PUSH_FAILING: "push_help",
    DISK_LOW: "disk_help",
    CERTIFICATE_LATE: "certificate_help",
    BACKUP_LATE: "backup_help",
    COPY_LATE: "copy_help",
}
#: What it calls them.
PROVIDERS = {"google": "Google", "apple": "Apple"}
#: What it says about a need when there has never been one, by the value that it lacks then.
NEVER = {BACKUP_LATE: ("made", "backup_never"), COPY_LATE: ("copied", "copy_never")}


def letter(server_name: str, state: State) -> tuple[str, str]:
    """Subject and text about everything that needs the operator and that a letter tells of."""
    values: dict[str, Any] = {"server_name": server_name}
    machine, failure = state.machine, state.sms.failure if state.sms is not None else None
    if machine is not None and machine.seen.disk is not None:
        values["free"] = size(machine.seen.disk.free)
        values["total"] = size(machine.seen.disk.total)
    if machine is not None and machine.backup_ts is not None:
        values["made"] = day_of(machine.backup_ts)
        values["days"] = (state.now - machine.backup_ts) // DAY_MS
    if machine is not None and machine.copy_ts is not None:
        values["copied"] = day_of(machine.copy_ts)
        values["copy_days"] = (state.now - machine.copy_ts) // DAY_MS
    if state.sms_day is not None:
        values["sms_budget"] = state.sms_day.budget
    if failure is not None:
        values["sms_since"], values["sms_tries"] = day_of(failure.since_ts), failure.count
    needs = [need for need in state.needs if need in WHAT_TO_DO]
    names: list[str] = []
    for need in needs:
        value, never = NEVER.get(need, ("server_name", ""))
        names += [need if value in values else never, WHAT_TO_DO[need]]
    subjects, texts = [], []
    for language in LANGUAGES:
        parts = _TEXTS[language]
        about = ""
        for need in needs:
            said = parts[f"subject_{need}"].substitute(values)
            about = parts["subject_more"].substitute(about=about, more=said) if about else said
        subjects.append(parts["subject"].substitute(values, about=about))
        if machine is not None:
            values["certificates"] = "\n".join(
                parts["certificate"].substitute(name=name, expires=day_of(late.expires_ts))
                for name, late in machine.late(state.now).items()
            )
        if failure is not None:
            why = "sms_unreachable" if failure.step == CONNECT else "sms_refused"
            values["sms_why"] = parts[why].substitute(detail=failure.detail)
        values["oidc_lines"] = "\n\n".join(
            _about_keys(parts, PROVIDERS.get(name, name), keys, keys.failure)
            for name, keys in state.without_keys.items()
            if keys.failure is not None
        )
        values["push_gateway"] = GATEWAY
        values["push_lines"] = "\n\n".join(
            _about_phones(parts, kind, reminders) for kind, reminders in state.asleep.items()
        )
        values["push_advice"] = parts[_advice(state)].substitute(values)
        written = [parts[name].substitute(values) for name in (*names, "closing")]
        texts.append("\n\n".join(written))
    return " / ".join(subjects), "\n\n\n".join(texts) + "\n"


def _about_keys(
    parts: Mapping[str, string.Template], name: str, keys: SigningKeys, failure: Failure
) -> str:
    why = parts["oidc_unreachable" if failure.step == CONNECT else "oidc_no_keys"]
    values = {
        "provider": name,
        "since": time_of(failure.since_ts),
        "tries": failure.count,
        "why": why.substitute(host=keys.host, detail=failure.detail),
    }
    if keys.serve_until_ts is None:
        return parts["oidc_none"].substitute(values)
    return parts["oidc_until"].substitute(values, until=time_of(keys.serve_until_ts))


def _about_phones(parts: Mapping[str, string.Template], kind: str, reminders: Reminders) -> str:
    answer = reminders.answer or Answer(SILENT)
    return parts["push_line"].substitute(
        phones=parts[f"push_phones_{kind}"].substitute(),
        since=time_of(reminders.since_ts or 0),
        people=reminders.waiting,
        why=parts[f"push_{answer.said}"].substitute(detail=answer.detail),
    )


def _advice(state: State) -> str:
    """The part that says what to do about reminders that do not go out."""
    if state.ours:
        return "push_ours"
    said = {reminders.answer.said for reminders in state.asleep.values() if reminders.answer}
    return "push_cut_off" if said & {SILENT, NOT_GATEWAY} else "push_behind"


def size(count: int) -> str:
    """As the console writes it (``formatSize`` in web/admin/src/strings.ts)."""
    value, units = count / 1024, ["KB", "MB", "GB", "TB"]
    while value >= 1024 and len(units) > 1:
        value /= 1024
        del units[0]
    return f"{value:.1f} {units[0]}" if value < 10 else f"{value:.0f} {units[0]}"


# ---- Looking, and telling the operator -----------------------------------------------------


@dataclass(frozen=True)
class Made:
    """What ``bin/backup`` has noted down: of when the last backup is, and the newest that is in
    the cloud too. None: there is none that this server knows of."""

    backup_ts: int | None = None
    copy_ts: int | None = None


@dataclass(frozen=True)
class Noted:
    """When this server first looked, and when it last wrote about what."""

    since_ts: int
    told: Mapping[str, int] = field(default_factory=dict)
    #: When it first saw that the backups are to be stored in the cloud too.
    copies_since_ts: int | None = None


class Condition:
    def __init__(
        self,
        server_name: str,
        write: Hook,
        tunables: Tunables,
        db: DatabaseRunner,
        see: Callable[[], Awaitable[Seen]] | None,
        deliveries: Deliveries,
        clock_ms: Callable[[], int],
        copies: bool = False,
        pushes: Pushes | None = None,
        *,
        ours: bool = False,
    ) -> None:
        """``see``: None where nobody said that there is a machine to watch (``watch_host``).
        ``copies``: whether bin/backup is to store the backups in the cloud too. ``ours``:
        whether the push gateway is on this machine."""
        self._server_name = server_name
        self._write = write
        self._tunables = tunables
        self._db = db
        self.see = see
        self._deliveries = deliveries
        self._clock_ms = clock_ms
        self.copies = copies
        self.pushes = pushes
        self.ours = ours
        #: What the last look found in the database, or put there.
        self._made = Made()
        self._noted: Noted | None = None
        #: The last letter of this process that the mail server did not take.
        self._failed_ts: int | None = None
        self._logged_ts: int | None = None

    def register(self, router: Router) -> None:
        router.add(Group.ADMIN, "GET", ROUTE, self.get, access=Access.ADMIN, owner=OWNER)

    def start(self, tasks: Tasks) -> None:
        tasks.every(TASK, TICK_MS, self.run)

    async def get(self, call: Call) -> tuple[int, dict[str, Any]]:
        made, stored = await self._db.run_db_interaction("usir_governance_condition", _get_txn)
        now = self._clock_ms()
        return 200, (await self._look(now, made, self._since(stored, now))).as_json()

    async def _look(self, now: int, made: Made, noted: Noted) -> State:
        machine, ways = None, self._deliveries
        if self.see is not None:
            machine = Machine(
                await self.see(),
                _by_now(made.backup_ts, now),
                self._tunables.get(BACKUP_DAYS),
                noted.since_ts,
                noted.copies_since_ts,
                _by_now(made.copy_ts, now),
            )
        return State(
            now,
            machine,
            ways.mail.now if ways.mail is not None else None,
            ways.sms.now if ways.sms is not None else None,
            ways.sms_day() if ways.sms_day is not None else None,
            ways.oidc() if ways.oidc is not None else {},
            await self.pushes.look() if self.pushes is not None else {},
            self.ours,
        )

    async def run(self) -> None:
        """Every hour (``TICK_MS``): write if something needs the operator that they were not
        told of in the last week. Codes and reminders that went out again since then and now
        do not, and keys that this server got again: another day is enough."""
        now = self._clock_ms()
        noted = await self._recall(now)
        state = await self._look(now, self._made, noted)
        needs = state.needs
        if not needs:
            return
        if not _within(DAY_MS, self._logged_ts, now):
            self._logged_ts = now
            logger.warning("this server needs its operator: %s", ", ".join(needs))
        told = {
            need: ts
            for need, ts in noted.told.items()
            if _within(DAY_MS if state.began(need) > ts else AGAIN_MS, ts, now)
        }
        tell = WHAT_TO_DO.keys() & needs
        if tell <= told.keys() or _within(RETRY_MS, self._failed_ts, now):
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
        told |= dict.fromkeys(tell, now)
        if DISK_FULL in needs:
            told[DISK_LOW] = now  # no news once there is a little more room
        await self._note(replace(noted, told=told))

    async def _recall(self, now: int) -> Noted:
        """What the database holds, if it answers, and what this process has told since: it
        may not have been able to take that down."""
        told = self._noted.told if self._noted is not None else {}
        try:
            self._made, stored = await self._db.run_db_interaction(
                "usir_governance_condition", _get_txn
            )
        except Exception as e:
            logger.warning("cannot read what the operator was told: %s", type(e).__name__)
            return self._noted or Noted(now)
        known = self._since(stored, now)
        noted = self._noted = replace(known, told={**known.told, **told})
        if known != stored:
            await self._note(noted)
        return noted

    def _since(self, stored: Noted | None, now: int) -> Noted:
        """``stored``, where what is missing begins now: the time that this server has for its
        first backup, and for the first in the cloud."""
        if stored is None or stored.since_ts > now:
            stored = Noted(now)
        copies_ts = _by_now(stored.copies_since_ts, now) or now
        return replace(stored, copies_since_ts=copies_ts if self.copies else None)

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


def _by_now(ts: int | None, now: int) -> int | None:
    """With a time later than now, the clock was wrong then, or is now."""
    return None if ts is None else min(ts, now)


def _get_txn(txn: Any) -> tuple[Made, Noted | None]:
    txn.execute(
        "SELECT name, value FROM usir_governance_meta WHERE name IN (?, ?, ?)",
        (BACKUP, COPY, META),
    )
    found = {str(name): json.loads(value) for name, value in txn.fetchall()}
    made = (int(found[name]["made_ts"]) if name in found else None for name in (BACKUP, COPY))
    noted = found.get(META)
    return Made(*made), (
        Noted(noted["since_ts"], noted["told"], noted.get("copies_since_ts"))
        if noted is not None
        else None
    )


def _put_txn(txn: Any, noted: Noted) -> None:
    txn.execute(
        "INSERT INTO usir_governance_meta (name, value) VALUES (?, ?)"
        " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        (META, json.dumps(asdict(noted))),
    )
