# SPDX-License-Identifier: AGPL-3.0-only
"""Whether there is a newer version of the server, and telling its operator (ADR 0019).

The project does not know who runs a server, so nobody can write to the operators when a
hole is closed. Each server looks for itself, once a day: one GET for a public file, this
package's ``release.json`` as it stands on the project's main branch, which it compares
with its own copy. It sends nothing about itself; whoever serves the file sees the address
that asks.

    {"v": 1, "release": 7, "security": 5, "date": "2027-01-10", "components": {...}}

``release`` counts the versions that operators should install. ``security`` is the last of
them that closed a hole, so a server on an older one still has it. Only the two numbers and
the date are read. Nothing is installed, and no text of the answer is shown to anybody: the
worst a false answer can do is to announce a version that is not there, or to hide one.

Once the project has made its release keys, the file read is instead the signed manifest
(contracts/formats/server-release.md), checked against the keys the server trusts; an answer
that does not check out is ignored, so a false one cannot even announce or hide a version.
Only release, security and date are read from it. Before the keys exist the unsigned
release.json is read, as above (ADR 0022).

The operator hears of it where there is a chance that they look: in the back end
(``GET /_usir/admin/v1/updates``), in the log once a day while a security update is missing,
in ``bin/selfcheck``, and by one email for each security update.

Configuration, under ``auth.updates``; without it the server asks nobody::

    updates:
      url: https://raw.githubusercontent.com/<project>/main/<path of release.json>
      email: operator@example.org   # optional: whom to write to; needs auth.email
"""

from __future__ import annotations

import datetime
import json
import logging
import re
from collections.abc import Callable, Mapping, Sequence
from dataclasses import asdict, dataclass
from importlib import resources
from typing import Any

from synapse.module_api import ModuleApi

from usir_synapse.auth import server_release
from usir_synapse.auth.mail import DeliveryFailedError, Mailer, update_mail
from usir_synapse.common import constants
from usir_synapse.common.http import TimedHttpSender
from usir_synapse.common.router import Access, Call, Group, Router
from usir_synapse.common.service import HttpSender
from usir_synapse.common.tasks import Tasks

logger = logging.getLogger(__name__)

OWNER = "wp1"
#: How often the module looks whether it is time to ask.
TICK_MS = 60 * 60 * 1000
CHECK_EVERY_MS = 24 * 60 * 60 * 1000
#: After no answer: the network of some servers never reaches the file.
RETRY_MS = 6 * 60 * 60 * 1000
TIMEOUT_MS = 30 * 1000
MAX_BYTES = 16 * 1024
MAX_RELEASE = 1_000_000
HEADERS = {"Accept": "application/json", "User-Agent": "usir-server"}
#: Where the last answer is kept, in ``usir_auth_meta``.
META = "updates"
_KEYS = frozenset({"url", "email"})
_DATE_RE = re.compile(r"20[0-9]{2}-[0-9]{2}-[0-9]{2}")
#: One bare address; install.sh lets fewer through.
_ADDRESS_RE = re.compile(r"[^\s@<>\"]+@[^\s@<>\"]+")


@dataclass(frozen=True)
class Release:
    release: int
    #: The last release that closed a hole; 0 before the first one.
    security: int
    date: str

    def __post_init__(self) -> None:
        for number in (self.release, self.security):
            if not isinstance(number, int) or isinstance(number, bool):
                raise ValueError("a release is a number")
        if not 1 <= self.release <= MAX_RELEASE or not 0 <= self.security <= self.release:
            raise ValueError("no such release")
        if not isinstance(self.date, str) or _DATE_RE.fullmatch(self.date) is None:
            raise ValueError("not the date of a release")
        datetime.date.fromisoformat(self.date)


def parse_release(raw: bytes) -> Release:
    """What ``release.json`` says; ``ValueError`` for anything else."""
    try:
        data = json.loads(raw)
    except RecursionError:
        raise ValueError("not a release") from None
    if not isinstance(data, dict):
        raise ValueError("not a release")
    return Release(data.get("release"), data.get("security"), data.get("date"))  # type: ignore[arg-type]


def installed_release() -> Release:
    return parse_release((resources.files("usir_synapse") / "release.json").read_bytes())


def trusted_release_keys() -> tuple[str, ...]:
    """The release public keys this build trusts (base64url), empty until the project makes
    them. Empty means the unsigned ``release.json`` is read, as before (ADR 0022)."""
    keys = getattr(constants, "SERVER_RELEASE_KEYS", ())
    return tuple(keys) if keys else ()


def latest_from(body: bytes, trusted: Sequence[str]) -> Release:
    """The release an update answer reports: the signed manifest once the server has release
    keys, the unsigned ``release.json`` before that. Raises ``server_release.ManifestError``
    (a ``ValueError``) when a signed manifest does not check out."""
    if trusted:
        m = server_release.read_manifest(body, trusted)
        return Release(m.release, m.security, m.date)
    return parse_release(body)


@dataclass(frozen=True)
class UpdatesConfig:
    url: str
    email: str | None = None


def parse_updates_config(raw: Any) -> UpdatesConfig:
    if not isinstance(raw, Mapping):
        raise ValueError("auth.updates must be a mapping")
    unknown = sorted(set(raw) - _KEYS)
    if unknown:
        raise ValueError(f"auth.updates: unknown options {unknown}")
    url = raw.get("url")
    if not isinstance(url, str) or not url.startswith(("https://", "http://")):
        raise ValueError("auth.updates.url must be an https:// URL")
    address = raw.get("email")
    if address is not None and (
        not isinstance(address, str) or _ADDRESS_RE.fullmatch(address) is None
    ):
        raise ValueError("auth.updates.email must be an address like operator@example.org")
    return UpdatesConfig(url, address)


@dataclass(frozen=True)
class Known:
    """The last answer, and the last security release the operator was written to about."""

    latest: Release
    checked_ts: int
    told: int = 0


class Updates:
    def __init__(
        self,
        api: ModuleApi,
        clock_ms: Callable[[], int],
        config: UpdatesConfig | None,
        mailer: Callable[[], Mailer | None],
        trusted: Sequence[str] | None = None,
    ) -> None:
        self._api = api
        self._clock_ms = clock_ms
        self._config = config
        self._mailer = mailer
        self._trusted = tuple(trusted) if trusted is not None else trusted_release_keys()
        max_bytes = server_release.MAX_BYTES if self._trusted else MAX_BYTES
        self.sender: HttpSender = TimedHttpSender(api, timeout_ms=TIMEOUT_MS, max_bytes=max_bytes)
        self.installed = installed_release()
        self._failed_ts: int | None = None

    def setup(self, router: Router, tasks: Tasks) -> None:
        router.add(
            Group.ADMIN, "GET", "/updates", self.get_updates, access=Access.ADMIN, owner=OWNER
        )
        tasks.every("auth_updates", TICK_MS, self.check)

    async def get_updates(self, call: Call) -> tuple[int, dict[str, Any]]:
        own = self.installed
        answer: dict[str, Any] = {
            "v": 1,
            "release": own.release,
            "date": own.date,
            "checking": self._config is not None,
        }
        known = await self._load() if self._config is not None else None
        if known is not None:
            answer["checked_ts"] = known.checked_ts
            if known.latest.release > own.release:
                answer["newer"] = {
                    "release": known.latest.release,
                    "date": known.latest.date,
                    "security": self._missing(known.latest),
                }
        return 200, answer

    def _missing(self, latest: Release) -> bool:
        return latest.security > self.installed.release

    async def check(self) -> None:
        """Every hour (``TICK_MS``): ask if the last answer is a day old."""
        if self._config is None:
            return
        now = self._clock_ms()
        known = await self._load()
        if known is not None and _less_than(CHECK_EVERY_MS, known.checked_ts, now):
            return
        if self._failed_ts is not None and _less_than(RETRY_MS, self._failed_ts, now):
            return
        latest = await self._ask(self._config.url)
        if latest is None:
            self._failed_ts = now
            return
        self._failed_ts = None
        known = Known(latest, now, known.told if known is not None else 0)
        await self._store(known)
        if not self._missing(latest):
            return
        logger.warning(
            "this server lacks a security update: it runs release %d, and release %d closed a"
            " hole. Upgrade it: sudo usir-admin upgrade",
            self.installed.release,
            latest.security,
        )
        if known.told < latest.security and await self._tell(self._config.email):
            await self._store(Known(latest, now, latest.security))

    async def _ask(self, url: str) -> Release | None:
        try:
            answer = await self.sender.send("GET", url, dict(HEADERS), None)
            if answer.code != 200:
                logger.warning("no answer about newer versions: status %d", answer.code)
                return None
            return self._read(answer.body)
        except server_release.ManifestError as e:  # a signed manifest that does not check out
            logger.warning("the manifest of newer versions is refused: %s", e.reason)
            return None
        except Exception as e:  # whatever keeps the answer away, it must not stop the sweeps
            logger.warning("no answer about newer versions: %s", type(e).__name__)
            return None

    def _read(self, body: bytes) -> Release:
        return latest_from(body, self._trusted)

    async def _tell(self, address: str | None) -> bool:
        """Whether the operator has been written to. If not, the next day's check tries again."""
        mailer = self._mailer()
        if address is None or mailer is None:
            return False
        try:
            await mailer.send(update_mail(address, server_name=self._api.server_name))
        except DeliveryFailedError:
            return False
        logger.info("wrote to the operator about the security update")
        return True

    # -- the last answer --------------------------------------------------------------

    async def _load(self) -> Known | None:
        text = await self._api.run_db_interaction("usir_auth_updates_get", _get_txn)
        if text is None:
            return None
        data = json.loads(text)
        return Known(Release(**data["latest"]), data["checked_ts"], data["told"])

    async def _store(self, known: Known) -> None:
        text = json.dumps(asdict(known))
        await self._api.run_db_interaction("usir_auth_updates_put", _put_txn, text)


def _less_than(span_ms: int, since: int, now: int) -> bool:
    """Whether less than ``span_ms`` have passed. Not if ``since`` is in the future: the clock
    was wrong then, and waiting for it could take years."""
    return 0 <= now - since < span_ms


def _get_txn(txn: Any) -> str | None:
    txn.execute("SELECT value FROM usir_auth_meta WHERE name = ?", (META,))
    row = txn.fetchone()
    return None if row is None else str(row[0])


def _put_txn(txn: Any, value: str) -> None:
    txn.execute(
        "INSERT INTO usir_auth_meta (name, value) VALUES (?, ?)"
        " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        (META, value),
    )
