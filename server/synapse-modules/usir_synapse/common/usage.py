# SPDX-License-Identifier: AGPL-3.0-only
"""Usage check: every entry point asks before it lets an action through.

The interface is WP1's; counting and account tiers are WP10's (``governance``), which
installs its checker during set-up. Until then the default lets everything through.
A checker that refuses raises ``UsirError(USIR_USAGE_LIMIT_EXCEEDED, action=...)``,
usually through ``refuse``, or 403 ``M_USER_SUSPENDED`` for a suspended account. What
a suspended account may still do (log in, read, leave rooms) does not go through
the check. ``refuse(action, retry_in_ms=...)`` also says when the action is allowed
again, for the entry points that answer with a code of their own that carries it:
``dm`` turns the refusal of ``dm.request`` and ``dm.nudge`` into
``USIR_DM_REQUEST_LIMIT_EXCEEDED`` and ``USIR_DM_NUDGE_LIMIT_EXCEEDED`` with
``retry_in_ms`` (contracts/errors/dm.yaml). ``USIR_USAGE_LIMIT_EXCEEDED`` itself only
carries ``action``.

Actions are named ``<sub>.<verb>`` by the sub-package that performs them, for example
``auth.register``, ``dm.request``, ``community.create`` or ``media.upload``.

Limits that ``common`` counts itself, like the message rate (``messages.py``), are not
checked action by action: they ask the checker for the account's own value of each
limit with ``scale`` (a lower tier gets a smaller number). It works on whole numbers,
so that no rounding of a fraction gets in the way, and runs for every message: keep
it cheap.
"""

from __future__ import annotations

import logging
import re
from typing import Any, NoReturn, Protocol

from usir_synapse.common.error_codes import USIR_USAGE_LIMIT_EXCEEDED
from usir_synapse.common.errors import UsirError

logger = logging.getLogger(__name__)

ACTION_RE = re.compile(r"[a-z]+\.[a-z][a-z0-9_]*")


class UsageChecker(Protocol):
    async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
        """Return to allow; raise ``UsirError`` (normally via ``refuse``) to refuse."""

    async def scale(self, user_id: str, limit: int) -> int:
        """The account's value of a limit whose normal value is ``limit`` (at least 1
        when ``limit`` is positive)."""


class AllowAll:
    async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
        return None

    async def scale(self, user_id: str, limit: int) -> int:
        return limit


class UsageLimitExceeded(UsirError):
    """What ``refuse`` raises: ``USIR_USAGE_LIMIT_EXCEEDED`` with ``action``.

    ``retry_in_ms``: in how many milliseconds the action is allowed again, when the
    checker knows; None otherwise. Not part of the answer.
    """

    def __init__(self, action: str, retry_in_ms: int | None = None) -> None:
        super().__init__(
            USIR_USAGE_LIMIT_EXCEEDED, f"usage limit reached for {action}", action=action
        )
        self.action = action
        self.retry_in_ms = retry_in_ms


def refuse(action: str, *, retry_in_ms: int | None = None) -> NoReturn:
    if retry_in_ms is not None and (
        isinstance(retry_in_ms, bool) or not isinstance(retry_in_ms, int) or retry_in_ms < 0
    ):
        raise ValueError("retry_in_ms must be a whole number of milliseconds, at least 0")
    raise UsageLimitExceeded(action, retry_in_ms)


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
        if not ACTION_RE.fullmatch(action):
            raise ValueError(f"action {action!r} must look like '<sub>.<verb>'")
        await self._checker.check(user_id, action, params)

    async def scale(self, user_id: str, limit: int) -> int:
        """The checker's value of the limit for the account; ``limit`` itself when the
        checker has no ``scale`` or gives a value that makes no sense.

        A broken checker must not stop people from sending messages, so it falls back to
        the normal limit and says so in the log (without the account).
        """
        scale = getattr(self._checker, "scale", None)
        if scale is None:  # a checker written before scale existed
            return limit
        value = await scale(user_id, limit)
        minimum = 1 if limit > 0 else 0
        if isinstance(value, bool) or not isinstance(value, int) or value < minimum:
            logger.error("the usage checker of %s gave an invalid limit", self._owner)
            return limit
        return value
