# SPDX-License-Identifier: AGPL-3.0-only
"""Log records lose their network addresses, their push keys and the values that a database
error quotes (usir_synapse.common.logs).

The addresses are documentation addresses (RFC 5737, RFC 3849), never real ones.
"""

from __future__ import annotations

import io
import logging
import logging.config
import re
from pathlib import Path

import pytest
import synapse.push

from usir_synapse.common.logs import (
    PUSHER,
    PUSHER_LOGGERS,
    REDACTED,
    RedactAddresses,
    RedactDatabaseErrors,
    RedactPushers,
    redact_addresses,
)

A = REDACTED


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("connect to 203.0.113.7 failed", f"connect to {A} failed"),
        ("from 198.51.100.20.", f"from {A}."),
        ("host='192.0.2.1', port=443", f"host='{A}', port=443"),
        ("198.51.100.20:8448 and [2001:db8::1]:443", f"{A}:8448 and [{A}]:443"),
        ("2001:db8:0:0:0:0:0:7 or 2001:DB8::7", f"{A} or {A}"),
        ("fe80::1%eth0 is link-local", f"{A} is link-local"),
        ("::ffff:203.0.113.7", f"::ffff:{A}"),
        ("10.231.0.20 and 192.168.1.1 are private", f"{A} and {A} are private"),
        # Loopback and unspecified addresses name this host's own services.
        ("127.0.0.1:5432 and [::1]:8008, 0.0.0.0 and ::", None),
        # Not addresses: times, versions, longer dotted numbers, hex words, MACs.
        ("2026-12-17 01:59:26,036 - synapse 1.167.0", None),
        ("v1.2.3.4 and 1.2.3.4.5 and 1.2.3.4567 and 256.1.1.1", None),
        ("aa:bb:cc:dd:ee:ff and 12:34:56 and 0:00:01.5", None),
        ("@kabc:hs1.usir.test sent $event:hs2.usir.test", None),
    ],
)
def test_redact_addresses(text: str, expected: str | None) -> None:
    assert redact_addresses(text) == (text if expected is None else expected)


def logged(redacting: logging.Filter | None = None) -> tuple[logging.Logger, io.StringIO]:
    stream = io.StringIO()
    logger = logging.getLogger("tests.common.test_logs")
    logger.handlers.clear()
    logger.propagate = False
    handler = logging.StreamHandler(stream)
    handler.addFilter(redacting or RedactAddresses())
    handler.setFormatter(logging.Formatter("%(levelname)s %(message)s"))
    logger.addHandler(handler)
    logger.setLevel(logging.DEBUG)
    return logger, stream


def test_messages_arguments_exceptions_and_stacks_lose_their_addresses() -> None:
    logger, stream = logged()
    logger.warning("Request to %s failed: %s", "hs2.usir.test", "198.51.100.20:443 refused")
    logger.info("100%% done, %d left", 0)
    try:
        raise ConnectionError("host='203.0.113.7', port=443")
    except ConnectionError:
        logger.exception("federation to [2001:db8::7]:443")
    logger.warning("where", stack_info=True)
    text = stream.getvalue()
    assert "198.51.100.20" not in text and "203.0.113.7" not in text
    assert "2001:db8::7" not in text
    assert f"Request to hs2.usir.test failed: {A}:443 refused" in text
    assert "100% done, 0 left" in text
    assert f"ConnectionError: host='{A}', port=443" in text
    assert f"federation to [{A}]:443" in text
    assert "Stack (most recent call last)" in text


def test_records_are_never_dropped() -> None:
    record = logging.LogRecord("x", logging.INFO, __file__, 1, "%s %s", ("only one",), None)
    # A broken format string goes on to the handler, which reports it its own way.
    assert RedactAddresses().filter(record) is True
    record = logging.LogRecord("x", logging.INFO, __file__, 1, "nothing here", None, None)
    assert RedactAddresses().filter(record) is True
    assert (record.msg, record.args) == ("nothing here", None)


def test_log_config_finds_the_filter() -> None:
    # What dictConfig does with the filters section of log.config, without changing the
    # logging of the test run.
    configurator = logging.config.DictConfigurator({})
    made = configurator.configure_filter({"()": "usir_synapse.common.logs.RedactAddresses"})
    assert isinstance(made, RedactAddresses)


USER, KEY = "@kabc:hs1.usir.test", "a-push-key-of-a-phone"


@pytest.mark.parametrize(
    ("message", "args", "expected"),
    [
        (
            "Failed to push data to %s: %s %s",
            (f"{USER}/org.usir.app.android/{KEY}", OSError, OSError("refused")),
            f"Failed to push data to {PUSHER}: <class 'OSError'> refused",
        ),
        (
            "Giving up on a notification to user %s, pushkey %s",
            (USER, KEY),
            f"Giving up on a notification to user {PUSHER}, pushkey {PUSHER}",
        ),
        (
            "Pusher incorrectly configured id=%i, user=%s, appid=%s, pushkey=%s: %s",
            (7, USER, "org.usir.app.ios", KEY, ValueError("no url")),
            f"Pusher incorrectly configured id=7, user={PUSHER}, appid={PUSHER},"
            f" pushkey={PUSHER}: no url",
        ),
        ("Exception processing notifs", (), "Exception processing notifs"),
    ],
)
def test_warnings_about_pushes_name_no_user_and_no_push_key(
    message: str, args: tuple[object, ...], expected: str
) -> None:
    for name in PUSHER_LOGGERS:
        record = logging.LogRecord(name, logging.WARNING, __file__, 1, message, args, None)
        assert RedactPushers().filter(record) is True
        assert record.getMessage() == expected
    # Another logger's records stay as they are.
    record = logging.LogRecord("synapse.push", logging.WARNING, __file__, 1, message, args, None)
    assert RedactPushers().filter(record) is True
    assert record.getMessage() == (message % args if args else message)


def test_synapse_logs_pushers_in_those_loggers_only() -> None:
    """Where this version of Synapse writes a push key into a warning or an error."""
    found = set()
    for path in Path(synapse.push.__file__).parent.rglob("*.py"):
        text = path.read_text(encoding="utf-8")
        for call in re.findall(
            r"logger\.(?:warning|error|exception|critical)\((.*?)\n?\s*\)\n", text, re.S
        ):
            if re.search(r"pushkey|self\.name|\bpk\b", call):
                found.add(f"synapse.push.{path.stem}")
    assert found == set(PUSHER_LOGGERS)


#: What psycopg2 says for errors of PostgreSQL 18, with ``private`` where the values are.
DATABASE_ERRORS = {
    "a key that is taken": (
        'duplicate key value violates unique constraint "t_pkey"\n'
        "DETAIL:  Key (a)=(private) already exists.\n"
    ),
    "a row without a value": (
        'null value in column "b" of relation "t" violates not-null constraint\n'
        "DETAIL:  Failing row contains (private, null, private\nprivate).\n"
    ),
    "a wrong statement": (
        "syntax error at or near \"SELEC\"\nLINE 1: SELEC 'private'\n        ^\n"
    ),
    "json": (
        "invalid input syntax for type json\n"
        'LINE 1: SELECT CAST(\'{"body": "private" x}\' AS JSONB)\n                    ^\n'
        'DETAIL:  Token "x" is invalid.\n'
        'CONTEXT:  JSON data, line 1: {"body": "private" x...\n'
    ),
}


@pytest.mark.parametrize("error", DATABASE_ERRORS.values(), ids=DATABASE_ERRORS)
def test_database_errors_quote_no_values(error: str) -> None:
    logger, stream = logged(RedactDatabaseErrors())
    # As a text, as Synapse does when it tries again, and as a repr.
    logger.warning("IntegrityError when upserting into %s; retrying: %s", "t", error)
    logger.warning("failed: %r", Exception(error))
    # In a traceback, also when another error came of it.
    try:
        try:
            raise Exception(error)
        except Exception as e:
            raise ValueError("the second error") from e
    except ValueError:
        logger.exception("a request failed")
    text = stream.getvalue()
    first_line = error.split("\n")[0]
    assert "private" not in text
    assert text.count(first_line) == 3
    assert "The above exception was the direct cause of the following exception" in text
    assert text.endswith("ValueError: the second error\n")


def test_other_errors_stay_as_they_are() -> None:
    logger, stream = logged(RedactDatabaseErrors())
    logger.warning("could not serialize access due to concurrent update\n")
    logger.warning("LINE 1: and DETAIL: in a sentence")
    assert stream.getvalue() == (
        "WARNING could not serialize access due to concurrent update\n\n"
        "WARNING LINE 1: and DETAIL: in a sentence\n"
    )
