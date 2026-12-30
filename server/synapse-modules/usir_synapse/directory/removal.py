# SPDX-License-Identifier: AGPL-3.0-only
"""What the directory's operators tell the owner of a community that they removed (C6).

It comes with the refusal ``removed`` (``Removal`` in directory.yaml), only to this server,
which shows with every submission that it is the community's (``asks``). It is kept with the
refusal, for the owner and for this server's operators, whom the owner may ask, until the
directory says something else.
"""

from __future__ import annotations

import json
import re
from typing import Any

#: The reason of the refusal that comes with a removal.
REMOVED = "removed"
#: ``ReportReason`` and ``OperatorMessage`` of client-governance.yaml.
_RULE_RE = re.compile(r"[a-z][a-z0-9_]{0,31}")
MESSAGE_MAX = 1000
_MAX_TS = 2**53 - 1


def removal_in(refusal: dict[str, Any]) -> dict[str, Any] | None:
    """The ``removal`` of a refusal as the contract has it, None when there is none.

    A reason and a message that are none are left out, so that what the directory of a later
    version says does not hide that the community was removed, and since when.
    """
    removal = refusal.get("removal")
    if refusal.get("reason") != REMOVED or not isinstance(removal, dict):
        return None
    removed_ts = removal.get("removed_ts")
    if type(removed_ts) is not int or not 0 <= removed_ts <= _MAX_TS:
        return None
    kept: dict[str, Any] = {"removed_ts": removed_ts}
    reason, message = removal.get("reason"), removal.get("message")
    if isinstance(reason, str) and _RULE_RE.fullmatch(reason):
        kept["reason"] = reason
    if _is_message(message):
        kept["message"] = message
    return kept


def _is_message(value: Any) -> bool:
    if not isinstance(value, str) or len(value) > MESSAGE_MAX or not value.strip():
        return False
    # U+0000, and half of a surrogate pair, which JSON can write and UTF-8 cannot.
    return not any(c == "\x00" or "\ud800" <= c <= "\udfff" for c in value)


def to_store(removal: dict[str, Any] | None) -> str | None:
    return None if removal is None else json.dumps(removal, ensure_ascii=False)


def from_store(text: str | None) -> dict[str, Any] | None:
    return None if text is None else json.loads(text)
