# SPDX-License-Identifier: AGPL-3.0-only
"""What an operator tells the owner of an account that they suspend, or of a community that
they close, and whoever wrote a message that they delete: which rule was broken, and a few
words (``Told`` in admin-governance.yaml).

They read it in the app and nobody else does, whereas the operators' note is for the
operators alone. Both are optional and kept apart, so that a note written for a colleague
never reaches them by mistake.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from usir_synapse.governance.admin import check_version, invalid, note_in
from usir_synapse.governance.texts import REASON_RE, can_store

if TYPE_CHECKING:
    from usir_synapse.common.router import Call

#: ``OperatorMessage`` of client-governance.yaml.
MESSAGE_MAX = 1000


@dataclass(frozen=True)
class Told:
    #: The rule that was broken: one of the reasons of a report (``ReportReason``), which the
    #: app has in the user's language.
    reason: str | None = None
    message: str | None = None

    def body(self) -> dict[str, str]:
        """``Told`` of admin-governance.yaml."""
        parts = {"reason": self.reason, "message": self.message}
        return {name: part for name, part in parts.items() if part is not None}

    def for_the_log(self) -> str:
        """The note of ``account.tell``, ``community.tell`` and ``report.tell_sender``."""
        return json.dumps(self.body(), ensure_ascii=False)


#: They only see that it happened.
NOTHING = Told()


def note_and_told(call: Call) -> tuple[str | None, Told]:
    """The ``NoteAndTold`` body of admin-governance.yaml, or no body at all."""
    body = call.json(allow_empty=True)
    if body:
        check_version(body)
    return note_in(body), _told_in(body)


def _told_in(body: dict[str, Any]) -> Told:
    told = body.get("told")
    if told is None:
        return NOTHING
    if not isinstance(told, dict):
        raise invalid("told")
    reason, message = told.get("reason"), told.get("message")
    if reason is not None and not (isinstance(reason, str) and REASON_RE.fullmatch(reason)):
        raise invalid("told.reason")
    if message is not None and not (can_store(message, MESSAGE_MAX) and message.strip()):
        raise invalid("told.message")
    return Told(reason, message)
