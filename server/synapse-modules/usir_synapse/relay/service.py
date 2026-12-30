# SPDX-License-Identifier: AGPL-3.0-only
"""Temporary credentials for the TURN relay (coturn), GET /_usir/client/v1/relay/credentials.

coturn runs with ``use-auth-secret`` and the same ``static-auth-secret`` as the module
(the TURN REST convention): the user name is ``<expiry unix time>:<label>``, the password
``base64(HMAC-SHA1(secret, user name))``. coturn checks both on its own, and the expiry
only when an allocation is made. The module never sees relayed data.

The label is not the account ID: it is random, one per account and UTC day, and only
the module knows whose it is (``usir_relay_labels``), so that coturn's statistics are
counted per account without coturn ever learning account IDs. A label is kept for
``KEEP_DAYS`` days after its day and after the last traffic coturn reported under it.
With ``relay.traffic`` the module counts each account's traffic per day and enforces
the daily cap (``traffic.py``), and can tell whether the relay answers (``watch.py``).

Configuration (``relay:`` of the module config)::

    relay:
      turn_shared_secret_path: /data/usir/turn_secret   # or turn_shared_secret
      uris:
        - turn:turn.example.org:3478?transport=udp
        - turn:turn.example.org:3478?transport=tcp
        - turns:turn.example.org:443?transport=tcp
      traffic:                                          # optional, see traffic.py
        stats: {port: 6390, password_path: /run/usir/turn_stats_password}
        cli: {port: 5766, password_path: /run/usir/turn_cli_password}

Without the secret and uris, the server has no relay: ``server_info.relay.available``
is false and the credentials answer 404 ``USIR_RELAY_UNAVAILABLE``.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import re
import secrets
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any

from usir_synapse.common.error_codes import USIR_RELAY_UNAVAILABLE
from usir_synapse.common.errors import UsirError
from usir_synapse.common.ratelimit import Limit
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.common.signing import b64url
from usir_synapse.relay.traffic import (
    DAILY,
    DAILY_DEFAULT_MIB,
    Traffic,
    TrafficConfig,
    parse_traffic,
)
from usir_synapse.relay.watch import udp_port, watch

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

OWNER = "wp1"
TTL = "relay.credential_ttl_minutes"
MAX_FILE = "relay.max_file_mib"
DAY_MS = 86_400_000
KEEP_DAYS = 3
SWEEP_INTERVAL_MS = 3_600_000
#: Per account: calls and reconnections fetch credentials, nothing needs more.
CREDENTIALS_LIMIT = Limit(per_second=1 / 30, burst=20)
URI_RE = re.compile(r"turns?:[^\s?#]+(\?transport=(udp|tcp))?")
MAX_URIS = 10
MIN_SECRET_LENGTH = 16
_CONFIG_KEYS = frozenset({"turn_shared_secret", "turn_shared_secret_path", "uris", "traffic"})


@dataclass(frozen=True)
class RelayConfig:
    secret: bytes | None = None
    uris: tuple[str, ...] = ()
    traffic: TrafficConfig | None = None

    def __repr__(self) -> str:  # the secret stays out of logs and tracebacks
        return (
            f"RelayConfig(available={self.available}, uris={list(self.uris)},"
            f" traffic={self.traffic is not None})"
        )

    @property
    def available(self) -> bool:
        return self.secret is not None


def parse_config(raw: Mapping[str, Any]) -> RelayConfig:
    unknown = sorted(set(raw) - _CONFIG_KEYS)
    if unknown:
        raise ValueError(f"usir_synapse.relay: unknown options {unknown}")
    inline, path = raw.get("turn_shared_secret"), raw.get("turn_shared_secret_path")
    if inline is not None and path is not None:
        raise ValueError("relay: give turn_shared_secret or turn_shared_secret_path, not both")
    if path is not None:
        if not isinstance(path, str):
            raise ValueError("relay.turn_shared_secret_path must be a path")
        try:
            inline = Path(path).read_text(encoding="utf-8").strip()
        except (OSError, UnicodeDecodeError):
            raise ValueError("relay.turn_shared_secret_path cannot be read") from None
    uris = raw.get("uris")
    if inline is None and uris is None:
        if raw.get("traffic") is not None:
            raise ValueError("relay.traffic needs the relay: its shared secret and uris")
        return RelayConfig()
    if inline is None or uris is None:
        raise ValueError("relay needs both the shared secret and uris, or neither")
    if not isinstance(inline, str) or len(inline) < MIN_SECRET_LENGTH:
        raise ValueError(f"relay: the shared secret needs at least {MIN_SECRET_LENGTH} characters")
    if (
        not isinstance(uris, list)
        or not 1 <= len(uris) <= MAX_URIS
        or not all(isinstance(u, str) and len(u) <= 256 and URI_RE.fullmatch(u) for u in uris)
    ):
        raise ValueError(
            f"relay.uris must be 1 to {MAX_URIS} TURN URIs like"
            " turn:turn.example.org:3478?transport=udp or turns:turn.example.org:443?transport=tcp"
        )
    traffic = raw.get("traffic")
    return RelayConfig(
        secret=inline.encode("utf-8"),
        uris=tuple(uris),
        traffic=None if traffic is None else parse_traffic(traffic),
    )


def turn_password(secret: bytes, username: str) -> str:
    """coturn's ``use-auth-secret`` password for ``username``."""
    digest = hmac.new(secret, username.encode("utf-8"), hashlib.sha1).digest()
    return base64.b64encode(digest).decode("ascii")


class RelayService:
    def __init__(self, ctx: ModuleContext, config: RelayConfig) -> None:
        self.ctx = ctx
        self.config = config
        self.traffic = None if config.traffic is None else Traffic(ctx, config.traffic)

    def setup(self) -> None:
        ctx = self.ctx
        ctx.tunables.define(TTL, 60, doc="中继凭据的有效期，分钟", minimum=5, maximum=24 * 60)
        ctx.tunables.define(
            MAX_FILE, 200, doc="经中继传送的单个文件最大多少 MiB", minimum=0, maximum=100_000
        )
        ctx.tunables.define(
            DAILY,
            DAILY_DEFAULT_MIB,
            doc="每个账号每天经中继的流量上限，MiB，手机和中继之间两个方向合计；0 不让用中继。"
            "要配置 relay.traffic 才执行",
            minimum=0,
            maximum=10_000_000,
        )
        ctx.router.add(
            Group.CLIENT,
            "GET",
            "/relay/credentials",
            self.credentials,
            access=Access.USER,
            owner=OWNER,
        )
        ctx.server_info.provide("relay", self.server_info, owner=OWNER)
        ctx.tasks.every("relay_sweep", SWEEP_INTERVAL_MS, self.sweep)
        ctx.hooks.account_suspended.register(OWNER, self.account_suspended)
        ctx.hooks.account_deactivated.register(OWNER, self.account_deactivated)
        ctx.hooks.own_data.register(OWNER, self.own_data)
        if self.traffic is not None:
            self.traffic.setup()
            # Its command line says on which machine the relay is.
            host, port = self.traffic.config.cli.host, udp_port(self.config.uris)
            if port is not None:
                ctx.deliveries.relay = watch(
                    host, port, self.traffic.listener, ctx.api.defer_to_thread, ctx.clock_ms
                )

    def max_file_bytes(self) -> int:
        return int(self.ctx.tunables.get(MAX_FILE)) * 1024 * 1024

    def server_info(self) -> dict[str, Any]:
        if not self.config.available:
            return {"available": False}
        return {"available": True, "max_file_bytes": self.max_file_bytes()}

    async def credentials(self, call: Call) -> tuple[int, dict[str, Any]]:
        secret = self.config.secret
        if secret is None:
            raise UsirError(USIR_RELAY_UNAVAILABLE)
        user_id = call.user_id
        if user_id is None:  # the router checked the token: Access.USER
            raise UsirError(USIR_RELAY_UNAVAILABLE)
        await self.ctx.limiter.check("relay.credentials", user_id, CREDENTIALS_LIMIT)
        await self.ctx.usage.check(user_id, "relay.credentials")
        if self.traffic is not None:
            await self.traffic.check(user_id)
        now = self.ctx.clock_ms()
        label = await self.label(user_id, now // DAY_MS)
        ttl_ms = int(self.ctx.tunables.get(TTL)) * 60_000
        expires_s = (now + ttl_ms) // 1000
        username = f"{expires_s}:{label}"
        return 200, {
            "v": 1,
            "username": username,
            "password": turn_password(secret, username),
            "ttl_ms": expires_s * 1000 - now,
            "uris": list(self.config.uris),
            "max_file_bytes": self.max_file_bytes(),
        }

    async def label(self, user_id: str, day: int) -> str:
        """This account's label for ``day``: made on first use, the same all day."""
        return str(
            await self.ctx.api.run_db_interaction(
                "usir_relay_label", _label_txn, day, user_id, b64url(secrets.token_bytes(16))
            )
        )

    async def sweep(self) -> int:
        oldest = self.ctx.clock_ms() // DAY_MS - KEEP_DAYS + 1
        return int(await self.ctx.api.run_db_interaction("usir_relay_sweep", _sweep_txn, oldest))

    async def account_suspended(self, user_id: str) -> None:
        """governance suspended the account: its relay sessions end."""
        if self.traffic is not None:
            await self.traffic.cut(user_id, "that was suspended", again=True)

    async def account_deactivated(self, user_id: str) -> None:
        """auth deactivated the account: its sessions end, its labels and counts go."""
        if self.traffic is not None:
            await self.traffic.cut(user_id, "that was deactivated", again=True)
        await self.ctx.api.run_db_interaction("usir_relay_forget", _forget_txn, user_id)

    async def own_data(self, user_id: str) -> dict[str, Any]:
        """``relay_traffic`` of ``OwnData``: how much went through the relay, by day. The label
        that coturn knows them by is an accident of the day and says nothing about them."""
        days = await self.ctx.api.run_db_interaction("usir_relay_own_data", _usage_txn, user_id)
        return {"relay_traffic": [{"day_ts": day * DAY_MS, "bytes": size} for day, size in days]}


def _label_txn(txn: Any, day: int, user_id: str, candidate: str) -> str:
    txn.execute(
        "INSERT INTO usir_relay_labels (day, user_id, label) VALUES (?, ?, ?)"
        " ON CONFLICT (day, user_id) DO NOTHING",
        (day, user_id, candidate),
    )
    txn.execute("SELECT label FROM usir_relay_labels WHERE day = ? AND user_id = ?", (day, user_id))
    return str(txn.fetchone()[0])


def _sweep_txn(txn: Any, oldest: int) -> int:
    txn.execute(
        "DELETE FROM usir_relay_labels WHERE day < ? AND (last_day IS NULL OR last_day < ?)",
        (oldest, oldest),
    )
    removed = int(txn.rowcount)
    txn.execute("DELETE FROM usir_relay_usage WHERE day < ?", (oldest,))
    return removed


def _usage_txn(txn: Any, user_id: str) -> list[tuple[int, int]]:
    txn.execute(
        "SELECT day, bytes FROM usir_relay_usage WHERE user_id = ? ORDER BY day", (user_id,)
    )
    return [(int(day), int(size)) for day, size in txn.fetchall()]


def _forget_txn(txn: Any, user_id: str) -> None:
    txn.execute("DELETE FROM usir_relay_labels WHERE user_id = ?", (user_id,))
    txn.execute("DELETE FROM usir_relay_usage WHERE user_id = ?", (user_id,))
