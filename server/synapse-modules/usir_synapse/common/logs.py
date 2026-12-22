# SPDX-License-Identifier: AGPL-3.0-only
"""Log records without network addresses and push keys.

The server keeps no client addresses (技术方案“不保留 IP”): the ingress proxy passes
none to Synapse, and the modules never log one. Synapse's own warnings can still carry
the address of another server, for instance when a federation connection fails, and
the self-check (server/deploy/selfcheck.py) finds no address in the logs only if none
is written. ``RedactAddresses`` is a filter for the handlers in log.config::

    filters:
      redact_addresses:
        (): usir_synapse.common.logs.RedactAddresses
    handlers:
      console:
        filters: [redact_addresses]

It replaces every IPv4 and IPv6 address in a record's message, exception text and
stack with ``<address>`` before the handler writes it. Loopback and unspecified
addresses stay: they name a service of this host and describe no one.

``RedactPushers`` is the same for Synapse's warnings about notifications. When a push
gateway does not answer, they name whose it was and the push key of the phone, a token
that lets whoever has it send to that phone. The warning stays, without the two.
"""

from __future__ import annotations

import ipaddress
import logging
import re

REDACTED = "<address>"

#: Four dotted numbers that are not part of a longer dotted number or word.
_IPV4 = re.compile(r"(?<![\w.])\d{1,3}(?:\.\d{1,3}){3}(?!\.?\d)(?![\w])")
#: Groups of hex digits with at least two colons, optionally with a zone; only what
#: ``ipaddress`` takes is an address (a time such as 12:34:56 is not).
_IPV6 = re.compile(
    r"(?<![\w:.])[0-9A-Fa-f]{0,4}(?::[0-9A-Fa-f]{0,4}){2,7}(?:%[\w.-]+)?(?![\w:]|\.\d)"
)

#: Synapse's loggers whose messages name pushers: the user, the app and the push key.
PUSHER_LOGGERS = ("synapse.push.httppusher", "synapse.push.pusherpool")
PUSHER = "<pusher>"

_FORMATTER = logging.Formatter()


def _is_address(text: str) -> bool:
    try:
        address = ipaddress.ip_address(text)
    except ValueError:
        return False
    return not (address.is_loopback or address.is_unspecified)


def _redact(match: re.Match[str]) -> str:
    return REDACTED if _is_address(match.group()) else match.group()


def redact_addresses(text: str) -> str:
    """``text`` with every address other than loopback and unspecified replaced."""
    if "." not in text and ":" not in text:
        return text
    return _IPV6.sub(_redact, _IPV4.sub(_redact, text))


class RedactAddresses(logging.Filter):
    """Removes network addresses from every record a handler writes (never drops one)."""

    def filter(self, record: logging.LogRecord) -> bool:
        try:
            message = record.getMessage()
        except Exception:  # a broken format string: the handler reports it
            return True
        redacted = redact_addresses(message)
        if redacted != message:
            record.msg, record.args = redacted, None
        if record.exc_info and not record.exc_text:
            record.exc_text = _FORMATTER.formatException(record.exc_info)
        if record.exc_text:
            record.exc_text = redact_addresses(record.exc_text)
        if record.stack_info:
            record.stack_info = redact_addresses(record.stack_info)
        return True


class RedactPushers(logging.Filter):
    """Replaces every text among the arguments of a record of ``PUSHER_LOGGERS``.

    Synapse passes the user, the app and the push key as such arguments, alone or joined
    into one. Which ones, and the wording around them, may change with its version, so all
    go; what the operator needs is left: the wording, numbers, and the error.
    """

    def filter(self, record: logging.LogRecord) -> bool:
        if record.name in PUSHER_LOGGERS and isinstance(record.args, tuple):
            record.args = tuple(PUSHER if isinstance(a, str) else a for a in record.args)
        return True
