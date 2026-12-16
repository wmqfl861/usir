# SPDX-License-Identifier: AGPL-3.0-only
"""Usage check: every entry point asks before it lets an action through.

The interface is WP1's; counting and account tiers are WP10's (``governance``), which
installs its checker during set-up. Until then the default lets everything through.
A checker that refuses raises ``UsirError(USIR_USAGE_LIMIT_EXCEEDED, action=...)``,
usually through ``refuse``.

Actions are named ``<sub>.<verb>`` by the sub-package that performs them, for example
``auth.register``, ``dm.request``, ``community.create`` or ``media.upload``.
"""

from __future__ import annotations

import re
from typing import Any, NoReturn, Protocol

from usir_synapse.common.error_codes import USIR_USAGE_LIMIT_EXCEEDED
from usir_synapse.common.errors import UsirError

ACTION_RE = re.compile(r"^[a-z]+\.[a-z][a-z0-9_]*$")


class UsageChecker(Protocol):
    async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
        """Return to allow; raise ``UsirError`` (normally via ``refuse``) to refuse."""


class AllowAll:
    async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
        return None


def refuse(action: str) -> NoReturn:
    raise UsirError(USIR_USAGE_LIMIT_EXCEEDED, f"usage limit reached for {action}", action=action)


class Usage:
    def __init__(self) -> None:
        self._checker: UsageChecker = AllowAll()
        self._owner: str | None = None

    def install(self, checker: UsageChecker, *, owner: str) -> None:
        """Replace the default. Only one checker: the second ``install`` is a bug."""
        if self._owner is not None:
            raise RuntimeError(f"usage checker already installed by {self._owner}")
        self._checker = checker
        self._owner = owner

    async def check(self, user_id: str, action: str, **params: Any) -> None:
        if not ACTION_RE.match(action):
            raise ValueError(f"action {action!r} must look like '<sub>.<verb>'")
        await self._checker.check(user_id, action, params)
