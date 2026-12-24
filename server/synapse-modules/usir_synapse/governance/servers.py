# SPDX-License-Identifier: AGPL-3.0-only
"""Which other servers this server deals with (WP10): the block list and the interop probe.

``ServerPolicy.allowed(server)`` is False for a server on the block list
(``usir_governance_blocked_servers``, entries as ``BlockedServerEntry`` in
contracts/http/admin-governance.yaml) and, unless the tunable
``governance.interoperate_with_all_servers`` is on, for a server that does not show
the U社 module in ``GET /_usir/public/v1/version``. The probe is a compatibility
check, not a security boundary: any server can answer it falsely.

A server whose name is not in lower case is never dealt with, whatever the tunable says.
Matrix allows such names and tells servers apart by them, while the contracts know
lower-case names only (``server_name`` in contracts/events/defs.schema.json), so that a
server and its users have one name each. Once inside, nobody could mute or report such a
user, and by changing the capitals one server could pass for many.

Decisions come from memory, so the hot paths (every federated event) never wait. The
block list is loaded at start and re-read every minute (the first version runs in one
process, like the tunables); only until it has been read for the first time does Synapse
wait for it (``ready``). Probe answers are kept a day when they show the
module and an hour otherwise, like the directory does. A server that has not been
probed yet counts as allowed until its answer arrives. Several are asked at once, and only
so many wait for their turn; any more are asked when they come up again. What this can and
cannot keep out is written up in docs/adr/0004-server-blocking.md.
"""

from __future__ import annotations

import logging
import re
from collections.abc import Awaitable, Callable, Iterable
from dataclasses import dataclass
from ipaddress import IPv6Address
from typing import TYPE_CHECKING, Any, TypeGuard

from usir_synapse.common.migrations import DatabaseRunner
from usir_synapse.governance.lanes import Lanes
from usir_synapse.governance.turns import FirstRead

if TYPE_CHECKING:
    from usir_synapse.common.tasks import Tasks

logger = logging.getLogger(__name__)

INTEROPERATE_WITH_ALL = "governance.interoperate_with_all_servers"
VERSION_PATH = "/_usir/public/v1/version"
PROBE_OK_TTL_MS = 24 * 60 * 60 * 1000
PROBE_OTHER_TTL_MS = 60 * 60 * 1000
MAX_PROBED = 10_000
PROBE_TASK = "governance_probe"
#: Servers asked at once, and waiting to be.
PROBES = 8
PROBES_WAITING_MAX = 1000

_SERVER_NAME_RE = re.compile(
    r"([a-z0-9-]+(?:\.[a-z0-9-]+)*|\[(?P<ipv6>[0-9a-f:.]+)\])(?::(?P<port>[0-9]{1,5}))?"
)
_ENTRY_RE = re.compile(r"(\*\.)?[a-z0-9.-]+|\[[0-9a-f:.]+\]")
_HOST_RE = re.compile(r"\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9.-]+")
_FEATURE_RE = re.compile(r"[a-z][a-z0-9_.]{0,63}")


def valid_server_name(value: object) -> TypeGuard[str]:
    """``ServerName`` of the contracts: a host in lower case, with or without a port.

    Of those only names that a server can have, as the directory judges them too
    (``ids.rs``): no empty label, a real IPv6 address, a port up to 65535. Synapse never
    asks any other, and logs an error with a traceback each time it is told to.
    """
    if not isinstance(value, str) or len(value) > 255:
        return False
    name = _SERVER_NAME_RE.fullmatch(value)
    if name is None:
        return False
    ipv6, port = name["ipv6"], name["port"]
    if port is not None and not 0 < int(port) < 65536:
        return False
    return ipv6 is None or _is_ipv6(ipv6)


def _is_ipv6(text: str) -> bool:
    try:
        IPv6Address(text)
    except ValueError:
        return False
    return True


def valid_entry(entry: str) -> bool:
    return len(entry) <= 255 and _ENTRY_RE.fullmatch(entry) is not None


def host_of(server_name: str) -> str | None:
    """The host of a server name, lower case and without the port; None if malformed."""
    host, sep, port = server_name.rpartition(":") if not server_name.endswith("]") else ("", "", "")
    if not sep:
        host = server_name
    elif not port.isdigit() or not host:
        return None
    if _HOST_RE.fullmatch(host) is None:
        return None
    return host.lower()


def matches(entry: str, server_name: str) -> bool:
    """An entry matches the server on any port; ``*.domain`` matches every name below
    the domain, not the domain itself."""
    host = host_of(server_name)
    if host is None:
        return False
    if entry.startswith("*."):
        return host.endswith(entry[1:]) and len(host) > len(entry) - 1
    return host == entry


@dataclass(frozen=True)
class BlockedServer:
    """One entry of the list, as ``BlockedServer`` in admin-governance.yaml."""

    entry: str
    note: str | None
    blocked_ts: int

    def body(self) -> dict[str, Any]:
        body: dict[str, Any] = {"entry": self.entry, "blocked_ts": self.blocked_ts}
        if self.note is not None:
            body["note"] = self.note
        return body


class BlockedServers:
    """The block list: kept in ``usir_governance_blocked_servers`` and in memory.

    Changes go to the database first and then to memory, so they take effect at once.
    """

    def __init__(self, db: DatabaseRunner | None) -> None:
        self._db = db
        self._exact: frozenset[str] = frozenset()
        self._suffixes: tuple[str, ...] = ()
        #: Counts changes, so that a load which began before one does not undo it.
        self._changes = 0
        self._first = FirstRead(self.load)

    async def ready(self) -> None:
        """Returns once the list has been read, see ``FirstRead``."""
        await self._first.wait()

    def replace(self, entries: Iterable[str]) -> None:
        valid = [e for e in entries if valid_entry(e)]
        self._exact = frozenset(e for e in valid if not e.startswith("*."))
        self._suffixes = tuple(sorted(e[1:] for e in valid if e.startswith("*.")))
        self._first.done = True

    def has_entries(self) -> bool:
        return bool(self._exact or self._suffixes)

    def blocks(self, server_name: str) -> bool:
        host = host_of(server_name)
        if host is None:
            return False
        if host in self._exact:
            return True
        return any(host.endswith(s) and len(host) > len(s) for s in self._suffixes)

    async def load(self) -> None:
        if self._db is None:
            self._first.done = True
            return
        changes = self._changes
        rows = await self.list()
        if changes == self._changes:  # otherwise the change loads again
            self.replace(row.entry for row in rows)

    async def list(self) -> list[BlockedServer]:
        """All entries, sorted by entry."""
        if self._db is None:
            return []
        return await self._db.run_db_interaction("usir_governance_blocked_list", _list_txn)

    async def put(
        self, entry: str, note: str | None, now_ms: int, *, along: DatabaseRunner | None = None
    ) -> tuple[BlockedServer, bool]:
        """Adds the entry, or changes only its note; True when it is new. ``along``: what
        logs the change with it (``ActionLog.along``)."""
        if self._db is None:
            raise RuntimeError("no database")
        result = await (along or self._db).run_db_interaction(
            "usir_governance_blocked_put", _put_txn, entry, note, now_ms
        )
        self._changes += 1
        await self.load()
        return result

    async def delete(self, entry: str, *, along: DatabaseRunner | None = None) -> bool:
        if self._db is None:
            return False
        deleted = await (along or self._db).run_db_interaction(
            "usir_governance_blocked_delete", _delete_txn, entry
        )
        self._changes += 1
        await self.load()
        return deleted


def _list_txn(txn: Any) -> list[BlockedServer]:
    txn.execute(
        "SELECT entry, note, blocked_ts FROM usir_governance_blocked_servers ORDER BY entry"
    )
    return [BlockedServer(entry, note, int(ts)) for entry, note, ts in txn.fetchall()]


def _put_txn(txn: Any, entry: str, note: str | None, now_ms: int) -> tuple[BlockedServer, bool]:
    # ON CONFLICT: when someone else adds the entry at this moment, Synapse runs this
    # again and then finds it. A plain INSERT would fail (UniqueViolation).
    txn.execute(
        "INSERT INTO usir_governance_blocked_servers (entry, note, blocked_ts)"
        " VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        (entry, note, now_ms),
    )
    if txn.rowcount == 1:
        return BlockedServer(entry, note, now_ms), True
    txn.execute(
        "UPDATE usir_governance_blocked_servers SET note = ? WHERE entry = ?", (note, entry)
    )
    txn.execute("SELECT blocked_ts FROM usir_governance_blocked_servers WHERE entry = ?", (entry,))
    return BlockedServer(entry, note, int(txn.fetchone()[0])), False


def _delete_txn(txn: Any, entry: str) -> bool:
    txn.execute("DELETE FROM usir_governance_blocked_servers WHERE entry = ?", (entry,))
    return bool(txn.rowcount)


def shows_module(answer: Any) -> bool:
    """Whether a /version answer shows the U社 module (public-governance.yaml)."""
    if not isinstance(answer, dict) or answer.get("v") != 1:
        return False
    version, features = answer.get("module_version"), answer.get("features")
    if not isinstance(version, str) or not 0 < len(version) <= 64:
        return False
    return isinstance(features, list) and all(
        isinstance(f, str) and _FEATURE_RE.fullmatch(f) for f in features
    )


# Fetches /version of a server: the answer's JSON, or raises on any failure.
VersionFetcher = Callable[[str], Awaitable[Any]]


@dataclass(frozen=True)
class _Probed:
    usir: bool
    expires_ms: int


class InteropProbe:
    def __init__(self, fetch: VersionFetcher, clock_ms: Callable[[], int]) -> None:
        self._fetch = fetch
        self._clock_ms = clock_ms
        self._answers: dict[str, _Probed] = {}
        self._pending: set[str] = set()

    def known(self, server_name: str) -> bool | None:
        """The last answer, or None when there is none that is still fresh."""
        answer = self._answers.get(server_name)
        if answer is None or answer.expires_ms <= self._clock_ms():
            return None
        return answer.usir

    def pending(self, server_name: str) -> bool:
        return server_name in self._pending

    async def probe(self, server_name: str) -> bool | None:
        """Ask the server; None when it cannot be reached, which is not remembered."""
        self._pending.add(server_name)
        try:
            answer = await self._fetch(server_name)
        except Exception as e:  # any failure means no answer
            logger.info("interop probe got no answer (%s)", type(e).__name__)
            return None
        finally:
            self._pending.discard(server_name)
        usir = shows_module(answer)
        ttl = PROBE_OK_TTL_MS if usir else PROBE_OTHER_TTL_MS
        if len(self._answers) >= MAX_PROBED:
            now = self._clock_ms()
            self._answers = {k: v for k, v in self._answers.items() if v.expires_ms > now}
            if len(self._answers) >= MAX_PROBED:
                self._answers.pop(next(iter(self._answers)))
        self._answers[server_name] = _Probed(usir, self._clock_ms() + ttl)
        return usir


class ProbeQueue:
    """The probes in the background, oldest first."""

    def __init__(self, probe: InteropProbe, tasks: Tasks) -> None:
        self._probe = probe
        self._waiting: dict[str, None] = {}
        self._lanes = Lanes(tasks, PROBE_TASK, PROBES, self._run)

    def add(self, server_name: str) -> None:
        if server_name not in self._waiting and len(self._waiting) < PROBES_WAITING_MAX:
            self._waiting[server_name] = None
            self._lanes.kick()

    async def _run(self) -> None:
        while self._waiting:
            server_name = next(iter(self._waiting))
            del self._waiting[server_name]
            await self._probe.probe(server_name)


class ServerPolicy:
    def __init__(
        self,
        server_name: str,
        blocked: BlockedServers,
        probe: InteropProbe,
        interoperate_with_all: Callable[[], bool],
        schedule_probe: Callable[[str], None],
    ) -> None:
        self.server_name = server_name
        self.blocked = blocked
        self.probe = probe
        self._interoperate_with_all = interoperate_with_all
        self._schedule_probe = schedule_probe

    def is_blocked(self, server_name: str) -> bool:
        return server_name != self.server_name and self.blocked.blocks(server_name)

    def _known(self, server_name: str) -> bool | None:
        """The answer, from memory; None when it takes a probe."""
        if server_name == self.server_name:
            return True
        if not valid_server_name(server_name) or self.blocked.blocks(server_name):
            return False
        if self._interoperate_with_all():
            return True
        return self.probe.known(server_name)

    def refuses(self, server_name: str) -> bool:
        """Whether this server is known not to deal with it. Never waits, and never sets
        off a probe: for names that nobody has proved, which anyone can make up."""
        return self._known(server_name) is False

    async def ready(self, server_name: str) -> None:
        """Returns once the block list has been read, which the answer about any other
        server goes by. For what Synapse asks: it does not wait for the module to start."""
        if server_name != self.server_name:
            await self.blocked.ready()

    def allowed(self, server_name: str) -> bool:
        """From memory, never waits. An unprobed server is allowed and probed in the
        background."""
        known = self._known(server_name)
        if known is None:
            if not self.probe.pending(server_name):
                self._schedule_probe(server_name)
            return True
        return known

    async def allowed_now(self, server_name: str) -> bool:
        """Like ``allowed`` but probes first when there is no fresh answer; for what a
        person waits for anyway: joins and invites, previews and new private chats.
        Unreachable counts as allowed: what was asked for then fails on its own."""
        await self.ready(server_name)
        known = self._known(server_name)
        if known is None:
            known = await self.probe.probe(server_name)
        return known is not False
