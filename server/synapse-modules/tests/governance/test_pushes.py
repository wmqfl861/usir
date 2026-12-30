# SPDX-License-Identifier: AGPL-3.0-only
"""Whether the phones still hear of new messages: what is read from Synapse's table about the
pushers, since when nothing has gone out, and what the push gateway says when asked.

That Synapse keeps the table so is in test_synapse_pushes.py, what the operator is told in
test_condition.py.
"""

from __future__ import annotations

import importlib.util
import json
import logging
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest
from synapse.util.json import json_encoder

from usir_synapse.common.constants import APP_ID, PUSH_GATEWAY_URL
from usir_synapse.common.service import HttpResponse
from usir_synapse.common.testing import FakeModuleApi, resolve
from usir_synapse.governance import pushes
from usir_synapse.governance.pushes import (
    ASK_AGAIN_MS,
    BROKEN,
    HOUR_MS,
    NOT_GATEWAY,
    SILENT,
    TAKEN,
    UNKNOWN_APP,
    Answer,
    Pushes,
    Reminders,
    asks,
)

ROOT = Path(__file__).parents[4]
IOS, ANDROID, UNIFIED = (f"{APP_ID}.{kind}" for kind in ("ios", "android", "unifiedpush"))
DAY_MS = 24 * HOUR_MS
#: As in Synapse 1.167, without what nothing here looks at.
TABLE = """
CREATE TABLE pushers (
    user_name TEXT NOT NULL, app_id TEXT NOT NULL, pushkey TEXT NOT NULL, kind TEXT NOT NULL,
    data TEXT, last_success BIGINT, failing_since BIGINT, enabled BOOLEAN,
    UNIQUE (app_id, pushkey, user_name)
)
"""


class Phones:
    """What Synapse writes down about each phone."""

    def __init__(self) -> None:
        self.api = FakeModuleApi()
        self.api.db.query(TABLE)
        self.asked: list[str] = []
        self.says = Answer(TAKEN)
        self.pushes = self.started()

    def started(self) -> Pushes:
        return Pushes(self.api, lambda: self.now, self._ask)

    async def _ask(self, app: str) -> Answer:
        self.asked.append(app)
        return self.says

    @property
    def now(self) -> int:
        return self.api.clock.now_ms

    def wait(self, ms: int) -> None:
        self.api.clock.advance(ms)

    def add(
        self,
        app: str,
        *names: str,
        kind: str = "http",
        enabled: bool | None = None,
        url: str = PUSH_GATEWAY_URL,
    ) -> None:
        data = json_encoder.encode({"url": url, "format": "event_id_only"})
        for name in names:
            user, _, key = name.partition("/")
            self.api.db.query(
                "INSERT INTO pushers (user_name, app_id, pushkey, kind, data, enabled)"
                " VALUES (?, ?, ?, ?, ?, ?)",
                (f"@{user}:hs1.usir.test", app, key or user, kind, data, enabled),
            )

    def _set(self, app: str, names: tuple[str, ...], column: str, ts: int | None) -> None:
        for name in names:
            user, _, key = name.partition("/")
            assert column in ("last_success", "failing_since")
            self.api.db.query(
                f"UPDATE pushers SET {column} = ?"  # noqa: S608
                " WHERE app_id = ? AND user_name = ? AND pushkey = ?",
                (ts, app, f"@{user}:hs1.usir.test", key or user),
            )

    def woken(self, app: str, *names: str) -> None:
        self._set(app, names, "last_success", self.now)
        self._set(app, names, "failing_since", None)

    def missed(self, app: str, *names: str) -> None:
        """Synapse has given up on the message before, if there was one, and counts anew."""
        self._set(app, names, "failing_since", self.now)

    def look(self) -> dict[str, Reminders]:
        return resolve(self.pushes.look())


@pytest.fixture
def phones() -> Phones:
    return Phones()


def test_who_has_which_kind_of_phone_and_when_one_was_last_woken(phones: Phones) -> None:
    assert phones.look() == {}
    phones.add(UNIFIED, "ann")
    phones.add(IOS, "ann", "bob", "bob/ipad")
    phones.add(ANDROID, "cat", enabled=True)
    # None of these is one that the app wakes by way of its gateway.
    phones.add(IOS, "dan", enabled=False)
    phones.add(IOS, "dan/mail", kind="email")
    phones.add(IOS, "dan/elsewhere", url="https://push.example.org/_matrix/push/v1/notify")
    phones.add(f"{APP_ID}.ios.sandbox", "dan")
    phones.add("org.example.app.ios", "dan")
    assert phones.look() == {
        "ios": Reminders(people=2),
        "android": Reminders(people=1),
        "unifiedpush": Reminders(people=1),
    }
    assert list(phones.look()) == ["ios", "android", "unifiedpush"]
    phones.woken(IOS, "ann")
    first = phones.now
    phones.wait(HOUR_MS)
    phones.woken(IOS, "bob/ipad")
    phones.woken(IOS, "dan", "dan/elsewhere")
    assert phones.look()["ios"] == Reminders(people=2, worked_ts=first + HOUR_MS)
    assert phones.asked == []  # nothing is the matter


def test_a_phone_that_fails_alone_needs_nobody(phones: Phones) -> None:
    """Whoever has chosen a push service that is gone: the others still hear."""
    names = ("ann", "bob", "cat", "dan", "eve")
    phones.add(UNIFIED, *names)
    phones.woken(UNIFIED, *names)
    phones.wait(HOUR_MS)
    phones.missed(UNIFIED, "ann", "bob")
    # At night, when nobody writes to the others.
    assert phones.look()["unifiedpush"].since_ts is None
    phones.missed(UNIFIED, "cat")
    phones.wait(HOUR_MS)
    phones.woken(UNIFIED, "dan")  # three of them fail, but it does work
    assert phones.look() == {"unifiedpush": Reminders(people=5, worked_ts=phones.now)}
    assert phones.asked == []


def test_nothing_goes_out_to_three_people_or_to_all_there_are(phones: Phones) -> None:
    names = ("ann", "bob", "cat", "dan", "eve")
    phones.add(IOS, *names)
    phones.missed(IOS, "ann")  # hers has been broken for long
    phones.wait(HOUR_MS)
    phones.woken(IOS, "bob", "cat", "dan", "eve")
    worked_ts = phones.now
    phones.wait(HOUR_MS)
    phones.missed(IOS, "bob")
    since_ts = phones.now
    phones.wait(HOUR_MS)
    phones.missed(IOS, "cat")
    assert phones.look()["ios"].since_ts is None
    phones.missed(IOS, "dan")
    assert phones.look()["ios"] == Reminders(5, worked_ts, since_ts, 3, Answer(TAKEN))
    # Another kind, of which there are two only, and none has ever been woken.
    phones.add(ANDROID, "ann", "bob", "bob/tablet")
    phones.missed(ANDROID, "bob", "bob/tablet")
    assert phones.look()["android"] == Reminders(2)
    phones.missed(ANDROID, "ann")
    assert phones.look()["android"] == Reminders(2, None, phones.now, 2, Answer(TAKEN))


def test_it_counts_from_the_first_that_did_not_go_out(phones: Phones) -> None:
    """Synapse gives up on a message after a day and counts anew from the next."""
    phones.add(IOS, "ann")
    phones.missed(IOS, "ann")
    began = phones.now
    for _ in range(3):
        assert phones.look()["ios"].since_ts == began
        phones.wait(DAY_MS + HOUR_MS)
        phones.missed(IOS, "ann")
    # Nothing waits for a while, and then something does again: still none has gone out.
    phones._set(IOS, ("ann",), "failing_since", None)
    assert phones.look()["ios"].since_ts is None
    phones.missed(IOS, "ann")
    assert phones.look()["ios"].since_ts == began
    # A restart has forgotten it, and goes by what Synapse has.
    phones.pushes = phones.started()
    assert phones.look()["ios"].since_ts == phones.now
    phones.wait(HOUR_MS)
    phones.woken(IOS, "ann")
    assert phones.look()["ios"] == Reminders(1, phones.now)
    phones.wait(HOUR_MS)
    phones.missed(IOS, "ann")
    assert phones.look()["ios"].since_ts == phones.now


def test_the_gateway_is_asked_for_each_kind_at_most_once_a_minute(phones: Phones) -> None:
    phones.add(IOS, "ann")
    phones.add(ANDROID, "ann")
    phones.add(UNIFIED, "ann")
    phones.missed(IOS, "ann")
    phones.missed(ANDROID, "ann")
    phones.says = Answer(SILENT, "HttpTimeout")
    phones.look()
    assert sorted(phones.asked) == [ANDROID, IOS]
    phones.says = Answer(TAKEN)
    phones.wait(ASK_AGAIN_MS - 1)
    assert phones.look()["ios"].answer == Answer(SILENT, "HttpTimeout")
    assert len(phones.asked) == 2
    phones.wait(1)
    assert phones.look()["ios"].answer == Answer(TAKEN)
    assert len(phones.asked) == 4


def test_the_operator_of_the_gateway_is_told_before_the_others() -> None:
    since_ts = 100 * DAY_MS
    reminders = Reminders(3, since_ts - 1, since_ts, 3, Answer(TAKEN))
    assert reminders.due_ts(ours=True) == since_ts + HOUR_MS
    assert reminders.due_ts(ours=False) == since_ts + DAY_MS
    assert Reminders(3, since_ts).due_ts(ours=True) is None


def test_a_database_that_does_not_answer_says_nothing(
    phones: Phones, caplog: pytest.LogCaptureFixture
) -> None:
    phones.api.db.query("DROP TABLE pushers")
    with caplog.at_level(logging.INFO, "usir_synapse.governance.pushes"):
        assert phones.look() == {}
    assert [record.getMessage() for record in caplog.records] == [
        "cannot tell how the reminders go: OperationalError"
    ]


# ---- What the gateway says ------------------------------------------------------------------


class Gateway:
    """In place of the client that Synapse posts to the gateway with."""

    def __init__(self, monkeypatch: pytest.MonkeyPatch) -> None:
        self.answer: Callable[[], HttpResponse] = lambda: HttpResponse(200, b'{"rejected": []}')
        self.requests: list[tuple[str, str, dict[str, str], Any]] = []
        self.clients: list[Any] = []
        monkeypatch.setattr(pushes, "TimedHttpSender", self._sender)

    def _sender(self, api: Any, *, timeout_ms: int, max_bytes: int) -> Any:
        assert (timeout_ms, max_bytes) == (pushes.ASK_TIMEOUT_MS, pushes.MAX_ANSWER_BYTES)
        self.clients.append(api)
        return self

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        assert body is not None
        self.requests.append((method, url, headers, json.loads(body)))
        return self.answer()


class Hs:
    def get_proxied_blocklisted_http_client(self) -> str:
        return "the one of Synapse's pushers"


@pytest.fixture
def gateway(monkeypatch: pytest.MonkeyPatch) -> Gateway:
    return Gateway(monkeypatch)


def ask(app: str = IOS) -> Answer:
    api = FakeModuleApi()
    api._hs = Hs()  # type: ignore[attr-defined]
    return resolve(asks(api)(app))  # type: ignore[arg-type]


def test_a_signal_that_wakes_nobody(gateway: Gateway, monkeypatch: pytest.MonkeyPatch) -> None:
    assert ask() == Answer(TAKEN)
    assert gateway.clients[0].http_client == "the one of Synapse's pushers"
    [(method, url, headers, body)] = gateway.requests
    assert (method, url) == ("POST", PUSH_GATEWAY_URL)
    assert headers == {"Content-Type": "application/json"}
    [device] = body["notification"].pop("devices")
    assert device.pop("pushkey") == pushes.PUSHKEY
    assert device == {"app_id": IOS, "data": {"events_only": True}}
    # The one that the self-check sends, which a real gateway takes for every app that it knows
    # and hands on to nobody (tests/e2e/wp1/push_gateway.sh).
    assert body == {"notification": _signal_of_the_self_check(monkeypatch, device)}


def _signal_of_the_self_check(
    monkeypatch: pytest.MonkeyPatch, device: dict[str, Any]
) -> dict[str, Any]:
    spec = importlib.util.spec_from_file_location("selfcheck", ROOT / "server/deploy/selfcheck.py")
    assert spec is not None and spec.loader is not None
    check = importlib.util.module_from_spec(spec)
    monkeypatch.setitem(sys.modules, "selfcheck", check)  # its dataclasses look there
    spec.loader.exec_module(check)
    sent: list[Any] = []

    def request(method: str, path: str, body: Any, **_: Any) -> tuple[int, Any]:
        sent.append(body["notification"])
        return 200, {"rejected": []}

    check.request = request  # type: ignore[attr-defined]
    check.push_rejected(device["app_id"])
    [signal] = sent
    [other] = signal.pop("devices")
    other.pop("pushkey")
    assert other == device
    return dict(signal)


@pytest.mark.parametrize(
    ("code", "body", "answer"),
    [
        (200, b'{"rejected": ["usir-server"]}', Answer(UNKNOWN_APP)),
        (502, b"", Answer(BROKEN, "HTTP 502")),
        # Somebody else, such as a network that wants a login first.
        (404, b'{"errcode": "M_UNRECOGNIZED"}', Answer(NOT_GATEWAY, "HTTP 404")),
        (302, b"", Answer(NOT_GATEWAY, "HTTP 302")),
        (200, b"<!doctype html>", Answer(NOT_GATEWAY, "HTTP 200")),
        (200, b"[]", Answer(NOT_GATEWAY, "HTTP 200")),
        (200, b"{}", Answer(NOT_GATEWAY, "HTTP 200")),
    ],
)
def test_what_the_gateway_says(gateway: Gateway, code: int, body: bytes, answer: Answer) -> None:
    gateway.answer = lambda: HttpResponse(code, body)
    assert ask() == answer


def test_no_answer_is_named_by_its_type(gateway: Gateway) -> None:
    def refuse() -> HttpResponse:
        raise ConnectionRefusedError("203.0.113.7 refused")

    gateway.answer = refuse
    assert ask() == Answer(SILENT, "ConnectionRefusedError")
