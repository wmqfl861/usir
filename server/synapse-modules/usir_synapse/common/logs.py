# SPDX-License-Identifier: AGPL-3.0-only
"""Log records without network addresses, push keys, and what people wrote or sent.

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

``RedactDatabaseErrors`` is the same for the errors of PostgreSQL, which quote the values
of the row or the key they are about and a piece of the statement: accounts, tokens, the
content of a message. What kind of error it was and in which table stays. PostgreSQL's
own log leaves them out by its settings (server/deploy/compose.yaml).

``RedactContent`` is the same for the few warnings of Synapse that quote what they are
about: a request that is no JSON is written out whole, be it a message or a login with its
token, and a login names the email address or phone number that someone tried, also where
they wrote it as a user name.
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

#: What PostgreSQL adds below the first line of an error, up to the end of its text; in a
#: traceback up to the next one. ``\\n`` as two characters: an error's ``repr``.
_DATABASE_VALUES = re.compile(
    r"(?:\n|\\n)(DETAIL|LINE \d+|CONTEXT):.*?"
    r"(?=\n\n(?:During handling of|The above exception was)|\Z)",
    re.DOTALL,
)
VALUES = "<values>"

#: Synapse's loggers whose messages name pushers: the user, the app and the push key.
PUSHER_LOGGERS = ("synapse.push.httppusher", "synapse.push.pusherpool")
PUSHER = "<pusher>"

#: How Synapse's warnings begin whose last argument is what someone wrote or sent, by
#: logger. ``tests/common/test_logs.py`` finds them in Synapse's source, and new ones.
QUOTING = {
    "synapse.http.servlet": ("Unable to parse JSON from",),  # the body of the request
    "synapse.handlers.auth": (
        "unknown 3pid identifier",  # the email address or number
        "Attempted to login as %s but they do not exist",  # whatever stood for the name
    ),
    "synapse.handlers.message": ("Failed to encode content",),  # the content of an event
    "synapse.storage._base": ("Tried to decode",),  # a damaged row of the database
}
CONTENT = "<content>"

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


def redact_database_values(text: str) -> str:
    """``text`` without the values that PostgreSQL's errors quote."""
    return _DATABASE_VALUES.sub(rf"\n\1: {VALUES}", text)


class _RedactText(logging.Filter):
    """Changes every text of every record a handler writes (never drops one)."""

    def redact(self, text: str) -> str:
        raise NotImplementedError

    def filter(self, record: logging.LogRecord) -> bool:
        try:
            message = record.getMessage()
        except Exception:  # a broken format string: the handler reports it
            return True
        redacted = self.redact(message)
        if redacted != message:
            record.msg, record.args = redacted, None
        if record.exc_info and not record.exc_text:
            record.exc_text = _FORMATTER.formatException(record.exc_info)
        if record.exc_text:
            record.exc_text = self.redact(record.exc_text)
        if record.stack_info:
            record.stack_info = self.redact(record.stack_info)
        return True


class RedactAddresses(_RedactText):
    """Removes network addresses."""

    def redact(self, text: str) -> str:
        return redact_addresses(text)


class RedactDatabaseErrors(_RedactText):
    """Removes the values that PostgreSQL's errors quote."""

    def redact(self, text: str) -> str:
        return redact_database_values(text)


class RedactContent(logging.Filter):
    """Replaces the last argument of the warnings in ``QUOTING``."""

    def filter(self, record: logging.LogRecord) -> bool:
        if record.args and str(record.msg).startswith(QUOTING.get(record.name, ())):
            # logging unpacks a single argument that is a mapping.
            given = record.args if isinstance(record.args, tuple) else (record.args,)
            record.args = (*given[:-1], CONTENT)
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
