# SPDX-License-Identifier: AGPL-3.0-only
"""Whether the relay answers, and whether its reports come: how it is asked, and what is noted
down of that. What the operator is told about it is in tests/governance/test_condition.py."""

from __future__ import annotations

import time
from collections.abc import Callable, Iterator
from contextlib import closing
from typing import Any

import pytest

from tests.relay.fakes import STATS_PASSWORD, FakeStun, FakeValkey, wait_until
from usir_synapse import UsirModule
from usir_synapse.common.deliveries import CONNECT, REPORTS, Failure, Sending, Service
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve
from usir_synapse.relay import watch as watch_module
from usir_synapse.relay.traffic import Endpoint, StatsListener
from usir_synapse.relay.watch import udp_port, watch


@pytest.fixture(autouse=True)
def impatient(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(watch_module, "WAITS_S", (0.05, 0.05, 0.05))


@pytest.fixture
def listener() -> StatsListener:
    """One that hears coturn's reports."""
    found = StatsListener(Endpoint("127.0.0.1", 1, STATS_PASSWORD, "usir"), lambda *report: None)
    found.connected.set()
    return found


def service(port: int, listener: StatsListener) -> Service:
    api = FakeModuleApi()
    return watch("127.0.0.1", port, listener, api.defer_to_thread, lambda: 1000)


def asked(service: Service) -> Sending:
    resolve(service.ask())
    return service.asked.now


@pytest.mark.parametrize(
    ("uris", "port"),
    [
        (["turn:turn.example.org:3478?transport=udp"], 3478),
        (["turn:turn.example.org:5000"], 5000),  # UDP, where none is named
        (["turn:turn.example.org"], 3478),
        (["turn:[2001:db8::7]:5000?transport=udp", "turn:turn.example.org:1"], 5000),
        (
            [
                "turn:turn.example.org:443?transport=tcp",
                "turns:turn.example.org:5349?transport=udp",
                "turn:turn.example.org:5000?transport=udp",
            ],
            5000,
        ),
        (["turn:turn.example.org:443?transport=tcp", "turns:turn.example.org:443"], None),
    ],
)
def test_where_the_relay_listens_for_datagrams(uris: list[str], port: int | None) -> None:
    assert udp_port(uris) == port


def test_a_relay_that_answers(listener: StatsListener) -> None:
    with closing(FakeStun()) as relay:
        assert asked(service(relay.port, listener)) == Sending(worked_ts=1000)
    (request,) = relay.asked
    # A binding request with nothing in it: no user, no credentials (RFC 8489, 5).
    assert request[:8] == bytes.fromhex("000100002112a442") and len(request) == 20


def test_each_request_can_be_told_from_the_others(listener: StatsListener) -> None:
    with closing(FakeStun()) as relay:
        one = service(relay.port, listener)
        asked(one), asked(one)
    assert relay.asked[0][8:] != relay.asked[1][8:]


def test_a_datagram_that_is_lost_is_sent_once_more(listener: StatsListener) -> None:
    with closing(FakeStun(ignore=2)) as relay:
        assert asked(service(relay.port, listener)) == Sending(worked_ts=1000)
    assert len(relay.asked) == 3 and len(set(relay.asked)) == 1


@pytest.mark.parametrize(
    "answer",
    [
        lambda request: b"hello",
        lambda request: b"",
        # Of somebody else's request, and an error (RFC 8489, 14.8).
        lambda request: FakeStun.address(b"\x00" * 20),
        lambda request: b"\x01\x11\x00\x00" + request[4:20],
    ],
)
def test_something_else_that_answers_is_no_relay(
    answer: Callable[[bytes], bytes], listener: StatsListener
) -> None:
    with closing(FakeStun(answer)) as relay:
        now = asked(service(relay.port, listener))
    assert now == Sending(failure=Failure(CONNECT, "TimeoutError", 1000, 1000, 1))


def test_nobody_there(listener: StatsListener) -> None:
    with closing(FakeStun()) as relay:
        port = relay.port
    one = service(port, listener)
    began = time.monotonic()
    assert asked(one) == Sending(failure=Failure(CONNECT, "ConnectionRefusedError", 1000, 1000, 1))
    assert time.monotonic() - began < 1  # it does not wait for an answer then
    failure = asked(one).failure
    assert failure is not None and failure.count == 2


@pytest.mark.parametrize(
    ("said", "detail"),
    [
        ("ConnectionRefusedError", "ConnectionRefusedError"),
        ("ProtocolError: WRONGPASS", "ProtocolError WRONGPASS"),
        ("ProtocolError: \x00<b>&\ufffd", "ProtocolError b"),
        ("x" * 100, "x" * 64),
        ("", "none yet"),
    ],
)
def test_without_its_reports_nothing_is_counted(
    said: str, detail: str, listener: StatsListener
) -> None:
    listener.connected.clear()
    listener.failure = said
    with closing(FakeStun()) as relay:
        one = service(relay.port, listener)
        assert asked(one) == Sending(failure=Failure(REPORTS, detail, 1000, 1000, 1))
        listener.connected.set()
        assert asked(one) == Sending(worked_ts=1000)


# ---- as the sub-package sets it up ---------------------------------------------------------


@pytest.fixture
def valkey() -> Iterator[FakeValkey]:
    with closing(FakeValkey()) as server:
        yield server


def deliveries(relay: dict[str, Any]) -> tuple[UsirModule, Service | None]:
    api = FakeModuleApi()
    relay = {"turn_shared_secret": "relay-test-secret-0123456789", **relay}
    config = UsirModule.parse_config({"subpackages": ["relay"], "relay": relay})
    module = UsirModule(config, api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(module.started) is True
    return module, module.ctx.deliveries.relay


def test_the_relay_is_asked_on_the_machine_of_its_command_line(valkey: FakeValkey) -> None:
    stats = {"port": valkey.port, "password": STATS_PASSWORD}
    cli = {"port": 1, "password": "cli-password-0123456789"}
    with closing(FakeStun()) as relay:
        module, watched = deliveries(
            {
                "uris": [f"turn:turn.hs1.usir.test:{relay.port}?transport=udp"],
                "traffic": {"stats": stats, "cli": cli},
            }
        )
        assert watched is not None
        listener = module.part("relay").traffic.listener  # type: ignore[attr-defined]
        try:
            wait_until("the subscription", listener.connected.is_set)
            assert asked(watched).failure is None
        finally:
            listener.stop()
    assert len(relay.asked) == 1


def test_only_a_relay_on_a_known_machine_is_asked() -> None:
    """In the dev environment, say: the module does not know where it is."""
    uris = ["turn:turn.hs1.usir.test:3478?transport=udp"]
    assert deliveries({"uris": uris})[1] is None
