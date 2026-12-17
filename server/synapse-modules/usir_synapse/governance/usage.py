# SPDX-License-Identifier: AGPL-3.0-only
"""The usage check of WP10, installed into ``ctx.usage`` (the interface is common/usage.py).

- Suspended accounts: every action that goes through the check is refused with 403
  ``M_USER_SUSPENDED`` (admin-governance.yaml, ``suspendAccount``). The module carries
  out many of these actions as its service account, which Synapse's own check for
  suspended accounts does not stop. Whether an account is suspended comes from Synapse.
- What the check counts: ``dm.request``, at most ``governance.dm_requests_per_day`` per
  account and day, and ``dm.nudge`` ("叫对方上线"), at most ``governance.nudges_per_hour``
  per account and contact (the ``target`` parameter) and hour. A check that lets an
  action through counts it, even if the action fails afterwards; a refused one does
  not, so raising a limit helps at once. A window starts with the first action counted
  in it; a refusal says in how many milliseconds it ends (``retry_in_ms`` of
  ``refuse``, which WP1's ``dm`` passes on in ``USIR_DM_REQUEST_LIMIT_EXCEEDED`` and
  ``USIR_DM_NUDGE_LIMIT_EXCEEDED``), or the length of a window when the limit is 0.
  The counters are kept in ``ctx.state`` (memory: the first version runs in one
  process), so a restart forgets them. Other actions are not counted here: their
  sub-packages enforce their own limits (messages per minute, communities, file space)
  and apply the tier through ``scale``.
- Tiers: new accounts of the key identity (``@k`` IDs, contracts/formats/account-id.md)
  are in the low tier until ``governance.low_tier_days`` after Synapse registered them.
  ``scale`` gives them ``governance.low_tier_percent`` (at least 1) of a limit, rounded
  up, so that a positive limit stays at least 1. Everyone else, and these accounts
  afterwards, get the standard limits; moving up needs no job.

Tunables are read on every check, so a change takes effect at once.
"""

from __future__ import annotations

import re
from collections.abc import Callable
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from synapse.api.errors import Codes, SynapseError

from usir_synapse.common.usage import refuse

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.state import StateStore
    from usir_synapse.common.tunables import Tunables

DAY_MS = 24 * 60 * 60 * 1000
HOUR_MS = 60 * 60 * 1000
LOW_TIER_DAYS = "governance.low_tier_days"
LOW_TIER_PERCENT = "governance.low_tier_percent"
DM_REQUESTS_PER_DAY = "governance.dm_requests_per_day"
NUDGES_PER_HOUR = "governance.nudges_per_hour"
KEY_IDENTITY_RE = re.compile(r"@k[a-z2-7]{32}:")


@dataclass(frozen=True)
class Rate:
    """At most the tunable's value per window, per account (and contact)."""

    tunable: str
    window_ms: int
    per_target: bool = False


RATES: dict[str, Rate] = {
    "dm.request": Rate(DM_REQUESTS_PER_DAY, DAY_MS),
    "dm.nudge": Rate(NUDGES_PER_HOUR, HOUR_MS, per_target=True),
}


@dataclass(frozen=True)
class Tier:
    """``tier`` and ``tier_upgrade_ts`` of ``Account`` in admin-governance.yaml."""

    low: bool
    #: When a low-tier account moves to the standard tier; None in the standard tier.
    upgrade_ts: int | None = None

    @property
    def name(self) -> str:
        return "low" if self.low else "standard"


STANDARD = Tier(low=False)


def is_key_identity(user_id: str) -> bool:
    return KEY_IDENTITY_RE.match(user_id) is not None


def percent_of(limit: int, percent: int) -> int:
    """``percent`` % of ``limit``, rounded up, in integers: no floating-point error."""
    return -(-limit * percent // 100)


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        LOW_TIER_DAYS,
        7,
        doc="密钥身份的新账号在注册后多少天内使用低档额度",
        minimum=0,
        maximum=365,
    )
    tunables.define(
        LOW_TIER_PERCENT,
        20,
        doc="低档额度是普通额度的百分之几，向上取整，正数的上限至少为 1",
        minimum=1,
        maximum=100,
    )
    tunables.define(
        DM_REQUESTS_PER_DAY,
        30,
        doc="每个账号每天能发出的私聊请求数",
        minimum=0,
        maximum=10_000,
    )
    tunables.define(
        NUDGES_PER_HOUR,
        3,
        doc="每个账号每小时对同一个人“叫对方上线”的次数",
        minimum=0,
        maximum=100,
    )


class UsageLimits:
    """The checker that ``governance`` installs: ``check`` for ``ctx.usage.check``,
    ``scale`` and ``tier`` for the limits of other sub-packages and the admin API."""

    def __init__(
        self,
        api: ModuleApi,
        tunables: Tunables,
        state: StateStore,
        clock_ms: Callable[[], int],
    ) -> None:
        self._api = api
        self._tunables = tunables
        self._state = state
        self._clock_ms = clock_ms

    def tier_of(self, user_id: str, info: Any) -> Tier:
        """The tier, from Synapse's user info of the account (None: standard)."""
        if info is None or not is_key_identity(user_id) or info.creation_ts is None:
            return STANDARD
        days = int(self._tunables.get(LOW_TIER_DAYS))
        upgrade_ts = int(info.creation_ts) * 1000 + days * DAY_MS
        if self._clock_ms() >= upgrade_ts:
            return STANDARD
        return Tier(low=True, upgrade_ts=upgrade_ts)

    def _scale(self, tier: Tier, limit: int) -> int:
        if not tier.low:
            return limit
        return percent_of(limit, int(self._tunables.get(LOW_TIER_PERCENT)))

    async def tier(self, user_id: str) -> Tier:
        if not is_key_identity(user_id):  # no lookup for most accounts
            return STANDARD
        return self.tier_of(user_id, await self._api.get_userinfo_by_id(user_id))

    async def scale(self, user_id: str, limit: int) -> int:
        """The limit that applies to this account, for a limit of the standard tier."""
        return self._scale(await self.tier(user_id), limit)

    async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
        info = await self._api.get_userinfo_by_id(user_id)
        if info is not None and info.suspended:
            raise SynapseError(403, "this account is suspended", Codes.USER_ACCOUNT_SUSPENDED)
        rate = RATES.get(action)
        if rate is None:
            return
        key = f"usage|{action}|{user_id}"
        if rate.per_target:
            target = params.get("target")
            if not isinstance(target, str) or not target:
                raise ValueError(f"the usage check of {action} needs target")
            key += "|" + target
        limit = self._scale(self.tier_of(user_id, info), int(self._tunables.get(rate.tunable)))
        now = self._clock_ms()
        if await self._state.get(key, now_ms=now) >= limit:
            # The window ends then; a limit of 0 counts nothing, so its own length.
            retry = await self._state.expires_in_ms(key, now_ms=now)
            refuse(action, retry_in_ms=retry or rate.window_ms)
        await self._state.incr(key, amount=1, ttl_ms=rate.window_ms, now_ms=now)
