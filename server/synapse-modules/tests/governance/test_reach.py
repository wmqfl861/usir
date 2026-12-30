# SPDX-License-Identifier: AGPL-3.0-only
"""Whether what is written here arrives at other servers: what is read from Synapse's tables,
since when nothing has arrived, and when that is this server's own fault.

That Synapse keeps the tables so is in test_synapse_reach.py, what the operator is told in
test_condition.py.
"""

from __future__ import annotations

import logging

import pytest

from usir_synapse.common.testing import FakeModuleApi, resolve
from usir_synapse.governance.reach import DAY_MS, RETRIED, SHOWN, Others, Reach, Waiting

HOUR_MS = 60 * 60 * 1000
#: As in Synapse 1.167, without what nothing here looks at.
TABLES = (
    "CREATE TABLE destinations (destination TEXT PRIMARY KEY, retry_last_ts BIGINT,"
    " retry_interval BIGINT, failure_ts BIGINT, last_successful_stream_ordering BIGINT)",
    "CREATE TABLE destination_rooms (destination TEXT NOT NULL, room_id TEXT NOT NULL,"
    " stream_ordering BIGINT NOT NULL, PRIMARY KEY (destination, room_id))",
    "CREATE TABLE device_federation_outbox (destination TEXT NOT NULL, stream_id BIGINT NOT NULL)",
    "CREATE TABLE events (stream_ordering INTEGER PRIMARY KEY, received_ts BIGINT)",
    # And one of this module's own (governance/migrations/011_meta.sql).
    "CREATE TABLE usir_governance_meta (name TEXT PRIMARY KEY, value TEXT NOT NULL)",
)


class Servers:
    """What Synapse writes down while it sends events to other servers."""

    def __init__(self) -> None:
        self.api = FakeModuleApi()
        for table in TABLES:
            self.api.db.query(table)
        self.events = self.messages = 0
        self.blocked: set[str] = set()
        self.tried: list[str] = []
        self.reach = Reach(
            self.api, lambda: self.now, lambda name: name in self.blocked, self._retry
        )

    async def _retry(self, server_name: str) -> bool:
        self.tried.append(server_name)
        return server_name != "back.example"

    @property
    def now(self) -> int:
        return self.api.clock.now_ms

    def wait(self, ms: int) -> None:
        self.api.clock.advance(ms)

    def write(self, *servers: str, room: str = "!r") -> None:
        """An event in a room that people of these servers are in."""
        self.events += 1
        self.api.db.query("INSERT INTO events VALUES (?, ?)", (self.events, self.now))
        for name in servers:
            self.api.db.query(
                "INSERT INTO destination_rooms VALUES (?, ?, ?) ON CONFLICT DO UPDATE"
                " SET stream_ordering = excluded.stream_ordering",
                (name, room, self.events),
            )

    def tell_device(self, name: str) -> None:
        """A message for a device there, such as a key, that is in no room."""
        self.messages += 1
        self.api.db.query(
            "INSERT INTO device_federation_outbox VALUES (?, ?)", (name, self.messages)
        )

    def device_told(self, name: str) -> None:
        self.api.db.query("DELETE FROM device_federation_outbox WHERE destination = ?", (name,))
        self._put(name, None, 0, 0)

    def arrives(self, *servers: str, event: int | None = None) -> None:
        """All that is written by now, or up to an event."""
        for name in servers:
            self._put(name, None, 0, 0)
            self.api.db.query(
                "UPDATE destinations SET last_successful_stream_ordering = ? WHERE destination = ?",
                (event or self.events, name),
            )

    def fails(self, *servers: str, since: int | None = None, again: int = HOUR_MS) -> None:
        for name in servers:
            self._put(name, self.now if since is None else since, self.now, again)

    def calls(self, name: str) -> None:
        """That server sends something here: Synapse takes it for reachable again."""
        self._put(name, None, 0, 0)

    def _put(self, name: str, failure_ts: int | None, last_ts: int, interval: int) -> None:
        self.api.db.query(
            "INSERT INTO destinations (destination, failure_ts, retry_last_ts, retry_interval)"
            " VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET failure_ts = excluded.failure_ts,"
            " retry_last_ts = excluded.retry_last_ts, retry_interval = excluded.retry_interval",
            (name, failure_ts, last_ts, interval),
        )

    def look(self) -> Others:
        others = resolve(self.reach.look())
        assert others is not None
        return others


@pytest.fixture
def servers() -> Servers:
    return Servers()


def test_a_server_with_nobody_elsewhere_has_nothing_to_tell(servers: Servers) -> None:
    servers.write()
    assert resolve(servers.reach.look()) is None


def test_what_has_arrived_waits_for_nobody(servers: Servers) -> None:
    servers.write("a.example", "b.example")
    sent = servers.now
    servers.arrives("a.example", "b.example")
    servers.wait(HOUR_MS)
    assert servers.look() == Others(sent)
    # The next one is on its way: it has not failed.
    servers.write("a.example")
    assert servers.look() == Others(sent)


def test_a_server_that_does_not_answer_is_shown_since_when(servers: Servers) -> None:
    servers.write("a.example", "b.example", "c.example")
    sent = servers.now
    servers.arrives("a.example")
    servers.fails("b.example", again=HOUR_MS // 6)
    since = servers.now
    servers.wait(HOUR_MS)
    servers.fails("c.example")
    assert servers.look() == Others(
        sent,
        (
            Waiting("c.example", servers.now, servers.now + HOUR_MS),
            # It is due, and will be tried as soon as Synapse comes to it.
            Waiting("b.example", since, servers.now),
        ),
    )
    assert servers.look().cut_off_ts is None


def test_one_that_nothing_waits_for_is_left_out(servers: Servers) -> None:
    """Such as one where only a profile could not be fetched."""
    servers.write("a.example")
    servers.arrives("a.example")
    servers.fails("a.example")
    servers.fails("b.example")
    assert servers.look().waiting == ()


def test_neither_is_one_that_this_server_blocks(servers: Servers) -> None:
    servers.write("a.example", "b.example")
    servers.fails("a.example", "b.example")
    servers.blocked.add("a.example")
    assert [server.server_name for server in servers.look().waiting] == ["b.example"]


def test_when_nothing_arrives_anywhere_the_operator_has_a_day(servers: Servers) -> None:
    servers.write("a.example", "b.example", "c.example")
    servers.arrives("a.example", "b.example")
    sent = servers.now
    servers.wait(HOUR_MS)
    servers.write("a.example")
    assert servers.look() == Others(sent)  # on its way
    servers.fails("a.example")
    since = servers.now
    assert servers.look().cut_off_ts == since
    servers.wait(HOUR_MS)
    servers.write("b.example")
    servers.fails("b.example")
    others = servers.look()
    assert (others.arrived_ts, others.cut_off_ts) == (sent, since)
    assert others.due_ts == since + DAY_MS
    assert [server.server_name for server in others.waiting] == ["b.example", "a.example"]
    # Something from before arrives, so there is a way out: the day begins anew.
    servers.wait(HOUR_MS)
    servers.arrives("c.example", event=1)
    assert servers.look().cut_off_ts == servers.now
    servers.wait(HOUR_MS)
    servers.arrives("b.example")
    assert servers.look().due_ts is None
    assert [server.server_name for server in servers.look().waiting] == ["a.example"]


def test_a_server_that_has_to_do_with_one_other_only(servers: Servers) -> None:
    """Such as the official one: it is told as well, although it may be that one that stopped."""
    servers.write("a.example")
    servers.fails("a.example")
    since = servers.now
    servers.look()
    servers.wait(DAY_MS)
    servers.write("a.example")
    assert servers.look() == Others(
        None, (Waiting("a.example", since, servers.now),), since, again=True
    )
    assert servers.look().due_ts == servers.now


def test_what_is_written_since_arrives_elsewhere(servers: Servers) -> None:
    """Three servers have stopped at the same time, and a fourth goes on."""
    names = ("a.example", "b.example", "c.example")
    servers.write(*names, "d.example")
    servers.fails(*names)
    assert servers.look().due_ts is not None
    servers.arrives("d.example")
    assert servers.look().due_ts is None
    servers.wait(90 * DAY_MS)
    assert servers.look().due_ts is None
    assert len(servers.look().waiting) == 3
    # The day does not begin when they stopped, but with what nobody has got since.
    servers.write(*names, "d.example")
    assert servers.look().cut_off_ts == servers.now


def test_while_nothing_arrives_all_are_tried_again(servers: Servers) -> None:
    names = ("a.example", "b.example")
    servers.write(*names)
    servers.fails(*names)
    # It may be one event that nobody has got yet.
    assert not servers.look().again
    servers.wait(HOUR_MS)
    assert servers.look().again
    assert resolve(servers.reach.retry()) == 2
    servers.wait(HOUR_MS)
    assert servers.look().again
    # The network is back, and one has called here meanwhile. The others are not to wait
    # until Synapse comes to them, not even if this server starts again before.
    servers.arrives("a.example")
    assert servers.look().cut_off_ts is None
    servers.wait(HOUR_MS)
    assert servers.look().again
    assert resolve(servers.reach.retry()) == 1
    assert not servers.look().again
    assert [server.server_name for server in servers.look().waiting] == ["b.example"]


def test_a_server_that_reaches_some_leaves_the_others_to_synapse(servers: Servers) -> None:
    """At each look, the last event is for one that has stopped long ago."""
    servers.write("a.example", "gone.example")
    servers.fails("gone.example")
    for _ in range(3):
        servers.write("a.example")
        servers.arrives("a.example")
        servers.write("gone.example")
        assert servers.look().cut_off_ts == servers.now
        assert not servers.look().again
        servers.wait(HOUR_MS)


def test_a_server_that_calls_here_has_got_nothing_yet(servers: Servers) -> None:
    """Behind a firewall that lets calls in and none out: Synapse takes whoever calls for
    reachable, tries it again, and begins to count anew."""
    names = ("a.example", "b.example", "c.example")
    servers.write(*names)
    servers.fails(*names)
    since = servers.now
    servers.look()
    for _ in range(3):
        servers.wait(HOUR_MS)
        servers.calls("a.example")
        assert Waiting("a.example", since, servers.now) in servers.look().waiting
        servers.fails("a.example")
        assert Waiting("a.example", since, servers.now + HOUR_MS) in servers.look().waiting
    assert servers.look().due_ts == since + DAY_MS
    # Then something does arrive there, and the next does not.
    servers.arrives("a.example")
    assert [server.server_name for server in servers.look().waiting] == ["b.example", "c.example"]
    servers.wait(HOUR_MS)
    servers.write("a.example")
    servers.fails("a.example")
    assert servers.look().waiting[0] == Waiting("a.example", servers.now, servers.now + HOUR_MS)


def test_what_arrived_between_two_looks_counts_as_well(servers: Servers) -> None:
    servers.write("a.example")
    servers.fails("a.example")
    servers.look()
    servers.wait(HOUR_MS)
    servers.arrives("a.example")
    servers.write("a.example")
    servers.fails("a.example")
    assert servers.look().waiting == (Waiting("a.example", servers.now, servers.now + HOUR_MS),)


def test_a_message_for_a_device_waits_as_well(servers: Servers) -> None:
    """What sets up a private chat is in no room."""
    servers.tell_device("a.example")
    servers.fails("a.example")
    since = servers.now
    assert servers.look().waiting == (Waiting("a.example", since, since + HOUR_MS),)
    servers.wait(HOUR_MS)
    servers.tell_device("a.example")
    servers.calls("a.example")
    assert servers.look().waiting == (Waiting("a.example", since, servers.now),)
    servers.write("a.example")  # both wait
    assert servers.look().waiting == (Waiting("a.example", since, servers.now),)
    servers.device_told("a.example")
    servers.arrives("a.example")
    assert servers.look().waiting == ()
    # One that has got there since the last look, and the next one, which is on its way.
    servers.tell_device("a.example")
    servers.fails("a.example")
    servers.look()
    servers.device_told("a.example")
    servers.tell_device("a.example")
    assert servers.look().waiting == ()


def test_such_messages_alone_do_not_tell_that_nothing_arrives(servers: Servers) -> None:
    """Synapse does not note down when one of them has arrived."""
    for name in ("a.example", "b.example", "c.example"):
        servers.tell_device(name)
        servers.fails(name)
    assert len(servers.look().waiting) == 3
    assert servers.look().due_ts is None


def test_an_event_that_was_deleted_leaves_the_time_of_the_one_before(servers: Servers) -> None:
    servers.write("a.example")
    first = servers.now
    servers.wait(HOUR_MS)
    servers.write("a.example")
    servers.arrives("a.example")
    servers.api.db.query("DELETE FROM events WHERE stream_ordering = 2")
    assert servers.look().arrived_ts == first
    servers.api.db.query("DELETE FROM events")
    assert servers.look().arrived_ts is None


def test_a_time_from_a_clock_that_was_wrong_is_now(servers: Servers) -> None:
    servers.write("a.example")
    servers.fails("a.example", since=servers.now + DAY_MS)
    assert servers.look().waiting == (Waiting("a.example", servers.now, servers.now + HOUR_MS),)


def test_the_overview_shows_so_many_of_them(servers: Servers) -> None:
    names = [f"s{n:03}.example" for n in range(SHOWN + 5)]
    servers.write(*names)
    for name in names:
        servers.wait(1000)
        servers.fails(name)
    shown = servers.look().as_json()
    assert [server["server_name"] for server in shown["waiting"]] == names[::-1][:SHOWN]
    assert shown["waiting"][0] == {
        "server_name": names[-1],
        "since_ts": servers.now,
        "next_ts": servers.now + HOUR_MS,
    }
    assert shown["more"] == 5
    assert "arrived_ts" not in shown
    assert Others(5).as_json() == {"waiting": [], "more": 0, "arrived_ts": 5}


def test_those_that_wait_are_tried_again_at_once(servers: Servers) -> None:
    servers.write("a.example", "back.example", "c.example", "d.example")
    servers.arrives("c.example")
    servers.fails("a.example", "back.example")
    # "back.example" was reached in the meantime.
    assert resolve(servers.reach.retry()) == 1
    assert servers.tried == ["a.example", "back.example"]


def test_no_more_are_tried_at_once_than_a_server_can_bear(servers: Servers) -> None:
    names = [f"s{n:03}.example" for n in range(RETRIED + 5)]
    servers.write(*names)
    servers.fails(*names)
    assert resolve(servers.reach.retry()) == RETRIED
    assert servers.tried == names[:RETRIED]


def test_without_the_tables_nobody_can_tell(caplog: pytest.LogCaptureFixture) -> None:
    async def retry(_: str) -> bool:
        raise AssertionError

    reach = Reach(FakeModuleApi(), lambda: 0, lambda _: False, retry)
    with caplog.at_level(logging.WARNING):
        assert resolve(reach.look()) is None
        assert resolve(reach.retry()) == 0
    assert "cannot tell whether other servers are reached: OperationalError" in caplog.text
