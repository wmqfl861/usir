# SPDX-License-Identifier: AGPL-3.0-only
"""Which texts of requests and events this package takes and stores.

JSON's ``\\u`` escapes can write two things that are no text elsewhere: half of a
surrogate pair, which UTF-8 cannot carry, and U+0000, which PostgreSQL cannot keep. No
text of a request may hold the first, and none that goes into the database as it is the
second; in a text of an event U+0000 is replaced on the way there.
"""

from __future__ import annotations

import re
from typing import Any, TypeGuard

REPLACEMENT = "\ufffd"
#: ``ReportReason`` of client-governance.yaml: why something was reported, or why an account
#: is suspended. Unknown ones are kept, and shown as ``other``.
REASON_RE = re.compile(r"[a-z][a-z0-9_]{0,31}")
#: The one of them for harm to a minor, which an operator looks at first.
MINORS = "minors"


def is_text(value: Any, length: int) -> TypeGuard[str]:
    """Up to ``length`` characters, none of them half of a surrogate pair."""
    if not isinstance(value, str) or len(value) > length:
        return False
    return not any("\ud800" <= c <= "\udfff" for c in value)


def can_store(value: Any, length: int) -> TypeGuard[str]:
    """Up to ``length`` characters that the database can keep."""
    return is_text(value, length) and "\x00" not in value


def to_store(value: str) -> str:
    """A text of an event as the database can keep it."""
    return value.replace("\x00", REPLACEMENT)
