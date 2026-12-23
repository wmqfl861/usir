# SPDX-License-Identifier: AGPL-3.0-only
"""Log records lose their network addresses, their push keys, the values that a database
error quotes and what else is quoted in them (usir_synapse.common.logs).

The addresses are documentation addresses (RFC 5737, RFC 3849), never real ones.
"""

from __future__ import annotations

import ast
import io
import logging
import logging.config
import re
from collections import defaultdict
from collections.abc import Iterator
from pathlib import Path

import pytest
import synapse.push
from synapse.api.errors import SynapseError
from synapse.http.servlet import parse_json_object_from_request

from usir_synapse.common.logs import (
    CONTENT,
    PUSHER,
    PUSHER_LOGGERS,
    QUOTING,
    REDACTED,
    RedactAddresses,
    RedactContent,
    RedactDatabaseErrors,
    RedactPushers,
    redact_addresses,
)
from usir_synapse.common.testing import FakeRequest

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


def logged(
    redacting: logging.Filter | None = None, name: str = "tests.common.test_logs"
) -> tuple[logging.Logger, io.StringIO]:
    stream = io.StringIO()
    logger = logging.getLogger(name)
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


def test_a_request_that_is_no_json_is_not_written_out(monkeypatch: pytest.MonkeyPatch) -> None:
    name = "synapse.http.servlet"
    monkeypatch.setattr(logging.getLogger(name), "handlers", [])
    monkeypatch.setattr(logging.getLogger(name), "propagate", False)
    _, stream = logged(RedactContent(), name)
    path = "/_matrix/client/v3/rooms/r/send/m.room.message/1"
    request = FakeRequest("PUT", path, body=b'{"body": "private')
    with pytest.raises(SynapseError):
        parse_json_object_from_request(request)  # type: ignore[arg-type]
    text = stream.getvalue()
    assert text.startswith(f"WARNING Unable to parse JSON from PUT {path} response: Unterminated")
    assert text.endswith(f"({CONTENT})\n") and "private" not in text


def test_the_other_warnings_that_quote() -> None:
    def left(name: str, message: str, *args: object) -> str:
        record = logging.LogRecord(name, logging.WARNING, __file__, 1, message, args, None)
        assert RedactContent().filter(record) is True
        return record.getMessage()

    warning = "unknown 3pid identifier medium %s, address %r"
    assert left("synapse.handlers.auth", warning, "email", "a@example.invalid") == (
        f"unknown 3pid identifier medium email, address '{CONTENT}'"
    )
    # A client that asks for a user name gets an email address now and then.
    unknown = "Attempted to login as %s but they do not exist"
    assert left("synapse.handlers.auth", unknown, "@a@example.invalid:hs1.usir.test") == (
        f"Attempted to login as {CONTENT} but they do not exist"
    )
    # logging keeps a single mapping as the arguments themselves.
    content = {"msgtype": "m.text", "body": "private"}
    assert left("synapse.handlers.message", "Failed to encode content: %r", content) == (
        f"Failed to encode content: '{CONTENT}'"
    )
    # The other warnings of these loggers stay as they are, and so do other loggers.
    assert left("synapse.handlers.auth", "Failed to run %s", "x") == "Failed to run x"
    assert (
        left("synapse.x", warning, "email", "x")
        == "unknown 3pid identifier medium email, address 'x'"
    )


#: What an argument is called that can hold what people wrote, sent or are reached at.
PERSONAL = re.compile(
    r"content|body|address|email|msisdn|phone|token|password|secret|push_?key|threepid|3pid"
)
#: Loggers whose warnings only sound like it.
HARMLESS = {
    # "Tokens" are positions in a stream.
    "synapse.handlers.appservice",
    "synapse.handlers.presence",
    "synapse.handlers.sliding_sync.extensions",
    "synapse.notifier",
    "synapse.replication.tcp.client",
    "synapse.streams.events",
    # Public keys that another server gave out.
    "synapse.handlers.e2e_keys",
    # Synapse sends no email here and has no single sign-on.
    "synapse.handlers.identity",
    "synapse.handlers.sso",
}


def warnings_of_synapse() -> Iterator[tuple[str, str, list[str]]]:
    """The logger, the message and the arguments of every warning and error in its source."""
    root = Path(synapse.__file__).parent
    for path in root.rglob("*.py"):
        name = ".".join(("synapse", *path.relative_to(root).with_suffix("").parts))
        for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
            match node:
                case ast.Call(
                    func=ast.Attribute(
                        value=ast.Name(id="logger"),
                        attr="warning" | "error" | "exception" | "critical",
                    ),
                    args=[ast.Constant(value=str(message)), *args],
                ):
                    yield name, message, [ast.unparse(arg) for arg in args]


def test_every_warning_of_synapse_that_quotes_is_known() -> None:
    """Fails when a new version of Synapse writes something personal into a warning: look at
    it, and add its logger to ``QUOTING`` or to ``HARMLESS``."""
    personal = defaultdict(list)
    replaced = set()
    for name, message, args in warnings_of_synapse():
        named = [bool(PERSONAL.search(arg)) for arg in args]
        for start in QUOTING.get(name, ()):
            if message.startswith(start):
                replaced.add((name, start))
                assert not any(named[:-1]), "only the last argument is replaced"
        if any(named):
            personal[name].append(message)
    assert replaced == {(name, start) for name, starts in QUOTING.items() for start in starts}
    assert set(personal) == set(QUOTING) | set(PUSHER_LOGGERS) | HARMLESS
    for name, starts in QUOTING.items():
        assert all(message.startswith(starts) for message in personal[name]), name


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
