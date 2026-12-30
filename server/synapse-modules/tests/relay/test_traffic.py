# SPDX-License-Identifier: AGPL-3.0-only
"""Daily relay traffic per account: coturn's reports, the cap, cancelled sessions."""

from __future__ import annotations

import logging
import time
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests import contracts
from tests.auth.harness import errcode
from tests.relay.fakes import (
    CLI_PASSWORD,
    PATTERN,
    STATS_PASSWORD,
    FakeCli,
    FakeValkey,
    wait_until,
)
from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.relay import traffic as traffic_module
from usir_synapse.relay.service import DAY_MS, KEEP_DAYS, RelayService, parse_config
from usir_synapse.relay.traffic import (
    CUT_AGAIN_MS,
    MIB,
    Endpoint,
    ProtocolError,
    StatsListener,
    Traffic,
    TrafficConfig,
    cancel_sessions,
    parse_report,
    parse_traffic,
)

SECRET = "relay-test-secret-0123456789"
URIS = ["turn:turn.hs1.usir.test:3478?transport=udp"]
REALM = "hs1.usir.test"
ALICE, BOB = "@alice:hs1.usir.test", "@bob:hs1.usir.test"


@pytest.fixture
def valkey() -> Iterator[FakeValkey]:
    server = FakeValkey()
    yield server
    server.close()


@pytest.fixture
def cli() -> Iterator[FakeCli]:
    server = FakeCli()
    yield server
    server.close()


def traffic_config(valkey_port: int, cli_port: int) -> dict[str, Any]:
    return {
        "stats": {"port": valkey_port, "password": STATS_PASSWORD},
        "cli": {"port": cli_port, "password": CLI_PASSWORD},
    }


class Server:
    """The relay sub-package with traffic counting; the listener runs only if asked."""

    def __init__(
        self,
        cli: FakeCli,
        valkey: FakeValkey | None = None,
        *,
        listen: bool = False,
        traffic: dict[str, Any] | None = None,
        **tunables: Any,
    ) -> None:
        self.api = FakeModuleApi(run_background_tasks=listen)
        relay: dict[str, Any] = {"turn_shared_secret": SECRET, "uris": URIS}
        if traffic is None:
            traffic = traffic_config(valkey.port if valkey else 1, cli.port)
        if traffic:
            relay["traffic"] = traffic
        config: dict[str, Any] = {"subpackages": ["relay"], "relay": relay}
        if tunables:
            config["tunables"] = {f"relay.{k}": v for k, v in tunables.items()}
        self.module = UsirModule(
            UsirModule.parse_config(config), self.api, http=FakeAdminApi(self.api)
        )  # type: ignore[arg-type]
        assert resolve(self.module.started) is True

    @property
    def relay(self) -> RelayService:
        part = self.module.part("relay")
        assert isinstance(part, RelayService)
        return part

    @property
    def traffic(self) -> Traffic:
        assert self.relay.traffic is not None
        return self.relay.traffic

    def stop(self) -> None:
        if self.relay.traffic is not None:
            self.relay.traffic.listener.stop()

    def credentials(self, user: str) -> dict[str, Any]:
        token = self.api.login(user)
        request = FakeRequest(
            "GET", constants.HTTP_CLIENT_V1 + "/relay/credentials", access_token=token
        )
        status, body = contracts.dispatch(self.module.ctx.router, Group.CLIENT, request)
        assert status == 200, body
        return body

    def refused(self, user: str) -> SynapseError:
        with pytest.raises(SynapseError) as raised:
            self.credentials(user)
        return raised.value

    def label(self, user: str) -> str:
        return str(self.credentials(user)["username"].split(":", 1)[1])

    def relayed(self, label: str, size: int) -> None:
        """coturn reports ``size`` bytes under ``label``; then the flush."""
        self.traffic.report(REALM, label, size)
        resolve(self.traffic.flush())

    def usage(self) -> list[tuple[Any, ...]]:
        return self.api.db.query(
            "SELECT user_id, day, bytes FROM usir_relay_usage ORDER BY user_id"
        )

    @property
    def day(self) -> int:
        return self.api.clock.now_ms // DAY_MS


def session(server: Server, cli: FakeCli, session_id: str, label: str) -> None:
    """coturn holds a session under one of ``label``'s user names."""
    cli.sessions[session_id] = f"{server.api.clock.now_ms // 1000 + 3600}:{label}"


# ---- configuration and reports ---------------------------------------------------


def test_the_configuration(tmp_path: Path) -> None:
    secret = tmp_path / "stats"
    secret.write_text(STATS_PASSWORD + "\n")
    config = parse_traffic(
        {"stats": {"password_path": str(secret)}, "cli": {"password": CLI_PASSWORD}}
    )
    assert (config.stats.host, config.stats.port, config.stats.user) == ("127.0.0.1", 6390, "usir")
    assert config.stats.password == STATS_PASSWORD
    assert (config.cli.host, config.cli.port) == ("127.0.0.1", 5766)
    assert STATS_PASSWORD not in repr(config) and CLI_PASSWORD not in repr(config)
    good = {"password": CLI_PASSWORD}
    for bad in (
        None,
        {"stats": good},
        {"stats": good, "cli": good, "other": 1},
        {"stats": {**good, "colour": "red"}, "cli": good},
        {"stats": good, "cli": {**good, "user": "x"}},  # the command line has no users
        {"stats": {**good, "port": 0}, "cli": good},
        {"stats": {**good, "port": True}, "cli": good},
        {"stats": {**good, "host": "a b"}, "cli": good},
        {"stats": {**good, "user": "a b"}, "cli": good},
        {"stats": {}, "cli": good},
        {"stats": {**good, "password_path": str(secret)}, "cli": good},
        {"stats": {"password": "short"}, "cli": good},
        {"stats": {"password": CLI_PASSWORD + "\n"}, "cli": good},
        {"stats": {"password_path": str(tmp_path / "missing")}, "cli": good},
    ):
        with pytest.raises(ValueError):
            parse_traffic(bad)
    with pytest.raises(ValueError, match="needs the relay"):
        parse_config({"traffic": {"stats": good, "cli": good}})
    relay = parse_config(
        {"turn_shared_secret": SECRET, "uris": URIS, "traffic": {"stats": good, "cli": good}}
    )
    assert relay.traffic is not None and "traffic=True" in repr(relay)


LABEL = "AAAAAAAAAAAAAAAAAAAAAA"
CHANNEL = f"turn/realm/{REALM}/user/1797484207:{LABEL}/allocation/001000000000000001/traffic"


@pytest.mark.parametrize(
    ("channel", "data", "expected"),
    [
        (CHANNEL, "rcvp=2048, rcvb=2053556, sentp=3, sentb=188", (REALM, LABEL, 2053744)),
        (CHANNEL, "rcvp=0, rcvb=0, sentp=0, sentb=0", (REALM, LABEL, 0)),
        (CHANNEL + "/peer", "rcvp=1, rcvb=1, sentp=1, sentb=1", None),
        (CHANNEL.replace("/traffic", "/status"), "deleted", None),
        (CHANNEL.replace("/traffic", "/total_traffic"), "rcvp=1, rcvb=1, sentp=1, sentb=1", None),
        (CHANNEL.replace(LABEL, "selfcheck"), "rcvp=1, rcvb=1, sentp=1, sentb=1", None),
        (CHANNEL.replace("1797484207:", ""), "rcvp=1, rcvb=1, sentp=1, sentb=1", None),
        (CHANNEL, "rcvp=1, rcvb=x, sentp=1, sentb=1", None),
        (CHANNEL, "rcvp=1, rcvb=1, sentp=1, sentb=1, more=1", None),
        (CHANNEL, "rcvp=1, rcvb=" + "9" * 20 + ", sentp=1, sentb=1", None),
    ],
)
def test_reports(channel: str, data: str, expected: Any) -> None:
    assert parse_report(channel.encode(), data.encode()) == expected


def test_reports_that_are_not_ascii() -> None:
    assert parse_report(CHANNEL.encode() + b"\xff", b"rcvp=1, rcvb=1, sentp=1, sentb=1") is None
    assert parse_report(CHANNEL.encode(), "rcvp=1, rcvb=1, sentp=1, sentb=١".encode()) is None


# ---- counting --------------------------------------------------------------------


def test_traffic_counts_per_account_and_day(cli: FakeCli) -> None:
    server = Server(cli)
    alice, bob = server.label(ALICE), server.label(BOB)
    server.traffic.report(REALM, alice, 1000)
    server.traffic.report(REALM, alice, 500)
    server.traffic.report(REALM, bob, 7)
    server.traffic.report(REALM, "B" * 22, 99)  # nobody's label: dropped
    server.traffic.report("other.example", alice, 99)  # coturn serving another realm
    resolve(server.traffic.flush())
    assert server.usage() == [(ALICE, server.day, 1500), (BOB, server.day, 7)]
    assert server.traffic.other_realm == 1
    server.relayed(alice, 1)
    assert server.usage()[0] == (ALICE, server.day, 1501)
    # Nothing came in: a flush writes nothing.
    resolve(server.traffic.flush())
    assert server.usage()[0] == (ALICE, server.day, 1501)
    assert cli.accepted == 0  # far from the cap: the command line is never asked


def test_an_account_hears_how_much_it_was(cli: FakeCli) -> None:
    server = Server(cli)
    first = server.day
    server.relayed(server.label(ALICE), 42)
    server.api.clock.advance(DAY_MS)
    server.relayed(server.label(ALICE), 7)
    server.relayed(server.label(BOB), 99)
    days = [{"day_ts": first * DAY_MS, "bytes": 42}, {"day_ts": server.day * DAY_MS, "bytes": 7}]
    assert resolve(server.module.ctx.hooks.own_data(ALICE)) == {"relay_traffic": days}
    assert resolve(server.module.ctx.hooks.own_data("@carol:hs1.usir.test")) == {
        "relay_traffic": []
    }


def test_a_label_counts_on_the_day_the_traffic_comes(cli: FakeCli) -> None:
    server = Server(cli)
    label = server.label(ALICE)
    server.api.clock.advance(DAY_MS)  # the session outlives its credential's day
    server.relayed(label, 42)
    assert server.usage() == [(ALICE, server.day, 42)]
    (last_day,) = server.api.db.query("SELECT last_day FROM usir_relay_labels")[0]
    assert last_day == server.day


def test_labels_that_still_relay_are_kept(cli: FakeCli) -> None:
    server = Server(cli)
    relaying, quiet = server.label(ALICE), server.label(BOB)
    first_day = server.day
    server.relayed(relaying, 1)
    for _ in range(KEEP_DAYS + 2):
        server.api.clock.advance(DAY_MS)
        server.relayed(relaying, 1)
        resolve(server.relay.sweep())
    labels = server.api.db.query("SELECT label FROM usir_relay_labels")
    assert labels == [(relaying,)] and quiet != relaying
    # Only the last few days of counts stay.
    days = [day for _, day, _ in server.usage()]
    assert min(days) > first_day and len(days) == KEEP_DAYS
    # A quiet label goes KEEP_DAYS after its last traffic.
    server.api.clock.advance(KEEP_DAYS * DAY_MS)
    resolve(server.relay.sweep())
    assert server.api.db.query("SELECT COUNT(*) FROM usir_relay_labels") == [(0,)]
    assert server.usage() == []


# ---- the cap ---------------------------------------------------------------------


def test_over_the_cap_no_credentials_until_the_next_day(cli: FakeCli) -> None:
    server = Server(cli, daily_mib=2)
    label = server.label(ALICE)
    server.relayed(label, 2 * MIB - 1)
    server.credentials(ALICE)  # just under
    server.relayed(label, 1)
    error = server.refused(ALICE)
    retry = error.error_dict(None)["retry_in_ms"]
    assert (error.code, errcode(error)) == (429, "USIR_RELAY_QUOTA_EXCEEDED")
    assert retry == (server.day + 1) * DAY_MS - server.api.clock.now_ms
    assert error.headers is not None and int(error.headers["Retry-After"]) == -(-retry // 1000)
    server.credentials(BOB)  # others are not affected
    server.api.clock.advance(retry)
    server.credentials(ALICE)  # a new day


def test_the_cap_is_tunable_and_scaled_per_tier(cli: FakeCli) -> None:
    server = Server(cli, daily_mib=8)

    class Tiers:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            return None

        async def scale(self, user_id: str, limit: int) -> int:
            return limit // 4 if user_id == ALICE else limit

    server.module.ctx.usage.install(Tiers(), owner="wp10")
    alice, bob = server.label(ALICE), server.label(BOB)
    server.relayed(alice, 2 * MIB)
    server.relayed(bob, 2 * MIB)
    assert errcode(server.refused(ALICE)) == "USIR_RELAY_QUOTA_EXCEEDED"
    server.credentials(BOB)
    resolve(server.module.ctx.tunables.update({"relay.daily_mib": 1}))
    assert errcode(server.refused(BOB)) == "USIR_RELAY_QUOTA_EXCEEDED"


def test_zero_lets_nobody_use_the_relay(cli: FakeCli) -> None:
    server = Server(cli, daily_mib=0)
    assert errcode(server.refused(ALICE)) == "USIR_RELAY_QUOTA_EXCEEDED"


def test_without_traffic_counting_there_is_no_cap(cli: FakeCli) -> None:
    server = Server(cli, traffic={}, daily_mib=0)
    assert server.relay.traffic is None
    server.credentials(ALICE)
    assert "usir_relay_traffic" not in [call.desc for call in server.api.looping_calls]


# ---- cancelled sessions -----------------------------------------------------------


def test_sessions_over_the_cap_are_cancelled(cli: FakeCli) -> None:
    server = Server(cli, daily_mib=1)
    yesterday = server.label(ALICE)
    server.api.clock.advance(DAY_MS)
    today, bob = server.label(ALICE), server.label(BOB)
    session(server, cli, "001000000000000001", yesterday)
    session(server, cli, "002000000000000001", today)
    session(server, cli, "003000000000000001", today)
    session(server, cli, "004000000000000001", bob)
    server.relayed(today, MIB - 1)
    assert cli.accepted == 0
    server.relayed(yesterday, 1)
    assert sorted(cli.cancelled) == [
        "001000000000000001",
        "002000000000000001",
        "003000000000000001",
    ]
    assert list(cli.sessions) == ["004000000000000001"]
    wait_until("the quit", lambda: cli.commands[-1:] == ["quit"])
    assert cli.commands == [
        f"psp :{yesterday}",
        f"psp :{today}",
        "cs 001000000000000001",
        "cs 002000000000000001",
        "cs 003000000000000001",
        "quit",
    ]
    # A session that got in meanwhile is cancelled once a minute at most.
    session(server, cli, "005000000000000001", today)
    server.relayed(today, 10)
    assert "005000000000000001" in cli.sessions
    server.api.clock.advance(CUT_AGAIN_MS)
    server.relayed(today, 10)
    assert "005000000000000001" not in cli.sessions


def test_only_the_accounts_own_sessions_are_cancelled(cli: FakeCli) -> None:
    server = Server(cli, daily_mib=1)
    label = server.label(ALICE)
    session(server, cli, "001000000000000001", label)
    cli.sessions["002000000000000001"] = f"x{label}"  # psp matches parts of user names
    cli.sessions["003000000000000001"] = f"1797484207:{label}x"
    cli.sessions["004000000000000001"] = label
    server.relayed(label, MIB)
    assert cli.cancelled == ["001000000000000001"]


def test_a_command_line_that_fails(cli: FakeCli, caplog: pytest.LogCaptureFixture) -> None:
    refusing = FakeCli(password="another-password-0123")
    try:
        server = Server(cli, traffic=traffic_config(1, refusing.port), daily_mib=1)
        label = server.label(ALICE)
        session(server, refusing, "001000000000000001", label)
        with caplog.at_level(logging.INFO, logger="usir_synapse.relay.traffic"):
            server.relayed(label, MIB)
        assert refusing.cancelled == [] and "ProtocolError" in caplog.text
        with pytest.raises(ProtocolError):
            cancel_sessions(Endpoint("127.0.0.1", refusing.port, CLI_PASSWORD), [label])
    finally:
        refusing.close()
    # The cut did not count as done: the next report tries again, now that it works.
    stats = server.traffic.config.stats
    server.traffic.config = TrafficConfig(stats, Endpoint("127.0.0.1", cli.port, CLI_PASSWORD))
    session(server, cli, "002000000000000001", label)
    server.relayed(label, 1)
    assert cli.cancelled == ["002000000000000001"]
    # Nothing listens.
    with pytest.raises(OSError):
        cancel_sessions(Endpoint("127.0.0.1", refusing.port, CLI_PASSWORD), [label])


def test_suspension_and_deactivation_end_the_sessions(cli: FakeCli) -> None:
    server = Server(cli)
    alice, bob = server.label(ALICE), server.label(BOB)
    session(server, cli, "001000000000000001", alice)
    session(server, cli, "002000000000000001", bob)
    server.relayed(alice, 5)
    server.relayed(bob, 5)
    hooks = server.module.ctx.hooks
    resolve(hooks.account_suspended(ALICE))
    assert cli.cancelled == ["001000000000000001"]
    resolve(hooks.account_deactivated(BOB))
    assert cli.cancelled == ["001000000000000001", "002000000000000001"]
    # A deactivated account's labels and counts go; a suspended one's stay.
    assert server.api.db.query("SELECT user_id FROM usir_relay_labels") == [(ALICE,)]
    assert [row[0] for row in server.usage()] == [ALICE]


def test_deactivation_forgets_without_traffic_counting(cli: FakeCli) -> None:
    server = Server(cli, traffic={})
    server.credentials(ALICE)
    resolve(server.module.ctx.hooks.account_deactivated(ALICE))
    assert server.api.db.query("SELECT COUNT(*) FROM usir_relay_labels") == [(0,)]


def test_logs_say_nothing_of_accounts_sessions_or_addresses(
    cli: FakeCli, caplog: pytest.LogCaptureFixture
) -> None:
    server = Server(cli, daily_mib=1)
    with caplog.at_level(logging.DEBUG):
        label = server.label(ALICE)
        session(server, cli, "001000000000000001", label)
        server.relayed(label, MIB)
        resolve(server.module.ctx.hooks.account_suspended(ALICE))
    assert "cancelled 1 sessions of an account over its daily traffic" in caplog.text
    for secret in (ALICE, "alice", label, "001000000000000001", "203.0.113", CLI_PASSWORD):
        assert secret not in caplog.text, secret


# ---- the listener ------------------------------------------------------------------


def test_the_listener_subscribes_and_counts(valkey: FakeValkey, cli: FakeCli) -> None:
    server = Server(cli, valkey, listen=True)
    try:
        label = server.label(ALICE)
        assert valkey.subscribed.wait(5)
        assert valkey.commands[:2] == [["AUTH", "usir", STATS_PASSWORD], ["PSUBSCRIBE", PATTERN]]
        channel = (
            f"turn/realm/{REALM}/user/1797484207:{label}/allocation/001000000000000001/traffic"
        )
        valkey.publish(channel, "rcvp=2048, rcvb=2053556, sentp=3, sentb=188")
        valkey.publish(channel.replace("/traffic", "/status"), "deleted")  # not for us
        wait_until("the reports", lambda: server.traffic.listener.ignored == 1)
        resolve(server.traffic.flush())
        assert server.usage() == [(ALICE, server.day, 2053744)]
        # Valkey restarts: the listener comes back and counts on.
        valkey.drop()
        wait_until(
            "a new subscription", lambda: valkey.accepted == 2 and valkey.subscribed.is_set()
        )
        valkey.publish(channel, "rcvp=1, rcvb=100, sentp=1, sentb=0")
        wait_until("the report", lambda: server.traffic._pending.get(label) == 100)
        resolve(server.traffic.flush())
        assert server.usage() == [(ALICE, server.day, 2053844)]
    finally:
        server.stop()


def test_the_listener_runs_only_where_background_tasks_run(
    valkey: FakeValkey, cli: FakeCli
) -> None:
    server = Server(cli, valkey, listen=False)
    time.sleep(0.2)
    assert valkey.accepted == 0
    server.stop()


def test_a_listener_that_is_refused_tries_again(
    cli: FakeCli, caplog: pytest.LogCaptureFixture
) -> None:
    refusing = FakeValkey(password="not-the-password-012")
    reports: list[Any] = []
    listener = StatsListener(
        Endpoint("127.0.0.1", refusing.port, STATS_PASSWORD, "usir"),
        lambda *report: reports.append(report),
    )
    try:
        with caplog.at_level(logging.INFO, logger="usir_synapse.relay.traffic"):
            listener.start()
            wait_until("a second try", lambda: refusing.accepted >= 2)
        warnings = [r for r in caplog.records if r.levelno == logging.WARNING]
        assert len(warnings) == 1 and "ProtocolError" in warnings[0].getMessage()
        assert STATS_PASSWORD not in caplog.text and "WRONGPASS" not in caplog.text
        assert not listener.connected.is_set() and reports == []
    finally:
        listener.stop()
        refusing.close()


def test_a_quiet_subscription_is_pinged(
    valkey: FakeValkey, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(traffic_module, "IDLE_S", 0.1)
    listener = StatsListener(
        Endpoint("127.0.0.1", valkey.port, STATS_PASSWORD, "usir"), lambda *report: None
    )
    try:
        listener.start()
        wait_until("pings", lambda: valkey.pings >= 3)
        assert valkey.accepted == 1  # answered: the same connection
        valkey.silent = True  # a connection that hangs is made again
        wait_until("a new connection", lambda: valkey.accepted >= 2)
    finally:
        listener.stop()


def test_the_listener_stops(valkey: FakeValkey) -> None:
    listener = StatsListener(
        Endpoint("127.0.0.1", valkey.port, STATS_PASSWORD, "usir"), lambda *report: None
    )
    listener.start()
    assert listener.connected.wait(5)
    listener.stop()
    assert listener._thread is not None and not listener._thread.is_alive()
