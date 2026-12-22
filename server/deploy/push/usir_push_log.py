# SPDX-License-Identifier: AGPL-3.0-only
"""What the push gateway (Sygnal) writes into its log; sygnal.yaml names the two classes.

Sygnal's messages and the texts of errors carry what a request brought: push keys, which
let whoever has one send to that phone, and the address of a phone at its push service.
None of it belongs in a log. What the operator has to know is left: that Apple or Google
refuse the keys, that a push service cannot be reached or refuses, that a server pushes
for an app the gateway does not know.
"""

from __future__ import annotations

import logging
from types import TracebackType

#: The longest line. An app ID in a message is whatever the request said.
MAX_LENGTH = 500


class Brief(logging.Formatter):
    """One line per record. An error is named by its class; only Sygnal's own ones keep
    their text, which is what Apple or Google answered."""

    def formatException(
        self,
        ei: tuple[type[BaseException], BaseException, TracebackType | None]
        | tuple[None, None, None],
    ) -> str:
        kind, error, _ = ei
        if kind is None:
            return ""
        own = kind.__module__.partition(".")[0] == "sygnal"
        return f"{kind.__name__}: {error}" if own else kind.__name__

    def format(self, record: logging.LogRecord) -> str:
        record.exc_text = None
        text = " ".join(super().format(record).split())
        return text if len(text) <= MAX_LENGTH else text[:MAX_LENGTH] + "…"


class PushServices(logging.Filter):
    """Of the web push part (UnifiedPush), only that a push service refused or failed.

    Its messages name the push key, and the hosts of endpoints that are not on the list.
    This one has the push key, the host, the status and the answer; 404 and 410 are not
    trouble, the phone has ended its subscription.
    """

    def filter(self, record: logging.LogRecord) -> bool:
        args = record.args
        if not isinstance(args, tuple) or len(args) != 4 or not isinstance(args[2], int):
            return False
        if args[2] in (404, 410):
            return False
        record.msg, record.args = "push service %s answered %d", (args[1], args[2])
        return True
