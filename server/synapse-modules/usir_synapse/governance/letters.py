# SPDX-License-Identifier: AGPL-3.0-only
"""The letters that tell the operator of new reports (R10-11).

Nobody sits in front of the back end all day. Where the operator left an address and there
is a mail server to write with (``hooks.write_to_operator``, which ``auth`` answers then),
the server writes to them when something new waits in the back end:

- a report, from a user of this server or handed over by another one;
- where this server's back end also runs the community directory, as on the official
  server, a listing to review there or a report about one (``GET /admin/v1/waiting``,
  directory.yaml).

Email is not encrypted, and whoever carries it reads along. So the letter says how many
wait, the day on which the oldest report came in, and the command that makes a login link:
no accounts, communities, reasons or words of anybody, and no address to follow, which a
forged letter would have, too. It is in Chinese and English (texts/), as the server does
not know the operator's language.

At most one a day goes out, however much comes in, and none when nothing new did, even if
something still waits. The tunable ``governance.report_emails`` turns them off. What the
last one told is kept in ``usir_governance_meta``, so that a restart does not repeat it. If
the mail server does not take one, the next is a day later all the same: it may have
arrived after all.
"""

from __future__ import annotations

import datetime
import json
import logging
import re
import string
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import asdict, dataclass
from importlib import resources
from typing import TYPE_CHECKING, Any

from usir_synapse.governance.assertions import LIFETIME_MS, session_id_of

if TYPE_CHECKING:
    from usir_synapse.common.hooks import Hook
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.service import HttpSender
    from usir_synapse.common.tasks import Tasks
    from usir_synapse.common.tunables import Tunables
    from usir_synapse.governance.assertions import DirectoryAssertions
    from usir_synapse.governance.reports import OpenReports

logger = logging.getLogger(__name__)

TASK = "governance_letters"
#: How often the module looks whether there is something to write about.
TICK_MS = 60 * 60 * 1000
EVERY_MS = 24 * 60 * 60 * 1000
REPORT_EMAILS = "governance.report_emails"
LANGUAGES = ("zh", "en")

WAITING_PATH = "/admin/v1/waiting"
WAITING_TIMEOUT_MS = 10 * 1000
WAITING_MAX_BYTES = 4 * 1024
#: The assertion's session: none of a person's. The directory notes nothing down here.
SESSION_ID = session_id_of("letters")

#: Where the last letter is remembered, in ``usir_governance_meta``.
META = "letters"


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        REPORT_EMAILS,
        True,
        doc=(
            "有新的举报时，给运营者的邮箱发一封信（安装时用 --operator-email 留的那个）；"
            "每天最多一封，只写有几条"
        ),
    )


# ---- The directory's queues ----------------------------------------------------------------


@dataclass(frozen=True)
class Queue:
    count: int
    #: When the newest came in, 0 if there is none.
    newest_ts: int


@dataclass(frozen=True)
class Directory:
    """What waits for an operator in the community directory."""

    review: Queue
    reports: Queue


class DirectoryQueues:
    """Asks the directory at ``url`` what the back end's overview asks it, too."""

    def __init__(self, sender: HttpSender, url: str, assertions: DirectoryAssertions) -> None:
        self.sender = sender
        self._url = url.rstrip("/") + WAITING_PATH
        self._assertions = assertions

    async def ask(self, now: int) -> Directory | None:
        """None without an answer that says it: the letter does without, then."""
        token, _ = self._assertions.assertion(SESSION_ID, now, now + LIFETIME_MS)
        try:
            answer = await self.sender.send(
                "GET", self._url, {"Authorization": f"Bearer {token}"}, None
            )
            if answer.code == 200:
                return parse_waiting(answer.body)
            why = f"status {answer.code}"
        except Exception as e:  # its text could name the host: the type only
            why = type(e).__name__
        logger.warning("the directory did not say what waits there for an operator: %s", why)
        return None


def parse_waiting(raw: bytes) -> Directory:
    body = json.loads(raw)
    return Directory(_queue(body["review"]), _queue(body["reports"]))


def _queue(value: Any) -> Queue:
    count, newest_ts = value["count"], value.get("newest_ts", 0)
    for number in (count, newest_ts):
        if not isinstance(number, int) or isinstance(number, bool) or number < 0:
            raise ValueError("not a number of things that wait")
    return Queue(count, newest_ts if count else 0)


# ---- The letter ----------------------------------------------------------------------------


def _parts(language: str) -> dict[str, string.Template]:
    """The parts of the letter in one language: texts/, a line ``[name]`` before each."""
    path = resources.files("usir_synapse.governance") / "texts" / f"report_email.{language}.txt"
    found = re.split(r"^\[([a-z_]+)\]\n", path.read_text(encoding="utf-8"), flags=re.MULTILINE)
    return {
        name: string.Template(text.strip())
        for name, text in zip(found[1::2], found[2::2], strict=True)
    }


_TEXTS = {language: _parts(language) for language in LANGUAGES}


def letter(
    server_name: str,
    reports: OpenReports,
    *,
    runs_directory: bool = False,
    directory: Directory | None = None,
) -> tuple[str, str]:
    """Subject and text. A server that runs the directory, but got no answer from it
    (``directory``), says so."""
    names = ["reports" if reports.count else "no_reports"]
    values: dict[str, Any] = {
        "server_name": server_name,
        "reports": reports.count,
        "oldest": day_of(reports.oldest_ts),
    }
    if runs_directory:
        names.append("directory" if directory is not None else "directory_silent")
    if directory is not None:
        values["directory_review"] = directory.review.count
        values["directory_reports"] = directory.reports.count
    names.append("closing")
    subject = "subject_directory" if runs_directory else "subject"
    subjects = [_TEXTS[language][subject].substitute(values) for language in LANGUAGES]
    texts = [
        "\n\n".join(_TEXTS[language][name].substitute(values) for name in names)
        for language in LANGUAGES
    ]
    return " / ".join(subjects), "\n\n\n".join(texts) + "\n"


def day_of(ts: int) -> str:
    """The day of a time in milliseconds, in UTC: 2027-01-31."""
    return datetime.datetime.fromtimestamp(ts / 1000, datetime.UTC).date().isoformat()


# ---- When one goes out ---------------------------------------------------------------------


@dataclass(frozen=True)
class Last:
    """The last letter: when it was written, and how far it went. ``newest``: by the queue,
    when the newest thing in it had come in."""

    written_ts: int
    newest: Mapping[str, int]


class Letters:
    def __init__(
        self,
        server_name: str,
        write: Hook,
        tunables: Tunables,
        db: DatabaseRunner,
        open_reports: Callable[[int], Awaitable[OpenReports]],
        directory: DirectoryQueues | None,
        clock_ms: Callable[[], int],
    ) -> None:
        self._server_name = server_name
        self._write = write
        self._tunables = tunables
        self._db = db
        self._open_reports = open_reports
        self.directory = directory
        self._clock_ms = clock_ms
        #: The last try by this process, whatever became of it.
        self._tried_ts: int | None = None

    def start(self, tasks: Tasks) -> None:
        tasks.every(TASK, TICK_MS, self.run)

    async def run(self) -> None:
        """Every hour (``TICK_MS``): write if the last letter is a day old and something new
        waits."""
        if not self._write.owners or not self._tunables.get(REPORT_EMAILS):
            return
        now = self._clock_ms()
        last = await self._db.run_db_interaction("usir_governance_letters_get", _get_txn)
        if last is not None and last.written_ts > now:
            last = None  # the clock was wrong then, and waiting for that day could take years
        for ts in (self._tried_ts, last.written_ts if last is not None else None):
            if ts is not None and 0 <= now - ts < EVERY_MS:
                return
        reports = await self._open_reports(now)
        directory = await self.directory.ask(now) if self.directory is not None else None
        newest = {"reports": reports.newest_ts}
        if directory is not None:
            newest["directory_review"] = directory.review.newest_ts
            newest["directory_reports"] = directory.reports.newest_ts
        told = dict(last.newest) if last is not None else {}
        if not any(ts > told.get(queue, 0) for queue, ts in newest.items()):
            return
        self._tried_ts = now
        subject, text = letter(
            self._server_name,
            reports,
            runs_directory=self.directory is not None,
            directory=directory,
        )
        try:
            await self._write(subject, text)
        except Exception as e:  # its text could carry the address: the type only
            logger.warning("no letter about new reports today: %s", type(e).__name__)
            return
        for queue, ts in newest.items():
            # An empty queue forgets nothing: a report that is opened again is not new. And
            # a clock of the directory that is ahead must not hide what comes in next.
            told[queue] = max(told.get(queue, 0), min(ts, now))
        await self._db.run_db_interaction("usir_governance_letters_put", _put_txn, Last(now, told))
        logger.info("wrote to the operator: %d open reports", reports.count)


def _get_txn(txn: Any) -> Last | None:
    txn.execute("SELECT value FROM usir_governance_meta WHERE name = ?", (META,))
    row = txn.fetchone()
    return None if row is None else Last(**json.loads(row[0]))


def _put_txn(txn: Any, last: Last) -> None:
    txn.execute(
        "INSERT INTO usir_governance_meta (name, value) VALUES (?, ?)"
        " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        (META, json.dumps(asdict(last))),
    )
