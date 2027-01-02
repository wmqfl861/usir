# SPDX-License-Identifier: AGPL-3.0-only
"""``common.reconnect``: once this server is back, the others hear of it."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.federation.transport.client import TransportLayerClient
from synapse.http.federation.well_known_resolver import WellKnownResolver, _FetchWellKnownFailure
from synapse.storage.databases.main.transactions import DestinationRetryTimings
from synapse.util.caches.ttlcache import TTLCache
from twisted.internet import defer

from usir_synapse.common.reconnect import (
    AGAIN_MIN_MS,
    ASK_MS,
    AT_ONCE,
    LOOK_MS,
    MOST_ASKED,
    NOBODY_MS,
    PAUSE_S,
    START_MS,
    TASK,
)
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakePolicy,
    resolve,
)
from usir_synapse.common.testing import started as begun
from usir_synapse.module import UsirModule

HS1, HS2, HS3, HS4 = "hs1.test", "hs2.test:8448", "hs3.test", "hs4.test"
HS5, HS6 = "hs5.test", "hs6.test"
MINUTE_MS = 60_000


class Client:
    """Synapse's client for other servers."""

    def __init__(self) -> None:
        self.greeted: list[str] = []
        self.requests: list[dict[str, Any]] = []
        #: Who cannot be reached, and what it is answered with by whom.
        self.gone: set[str] = set()
        self.refuses: dict[str, int] = {}
        #: None of them answers before this.
        self.until: defer.Deferred[None] | None = None

    async def put_json(self, destination: str, path: str, **options: Any) -> dict[str, Any]:
        self.greeted.append(destination)
        self.requests.append({"path": path, **options})
        if self.until is not None:
            await self.until
        if destination in self.gone:
            raise RequestSendFailed(OSError("no route to host"), can_retry=True)
        if (code := self.refuses.get(destination)) is not None:
            refused = HttpResponseException(code, "no", b"{}")
            if code == 429 or code >= 500:  # as in ``MatrixFederationHttpClient._send_request``
                raise RequestSendFailed(refused, can_retry=True)
            raise refused
        return {"pdus": {}}

    async def get_json(self, destination: str, path: str, **options: Any) -> dict[str, Any]:
        self.requests.append({"server": destination, "path": path, **options})
        return {"event": {}}

    def since(self) -> list[str]:
        """Who was greeted since this was asked last."""
        greeted, self.greeted = self.greeted, []
        return sorted(greeted)


class Store:
    """What Synapse notes about other servers and about its own users."""

    def __init__(self, world: World) -> None:
        self._world = world
        self.invitations: dict[str, Any] = {}
        #: The servers that are left alone for a while.
        self.silent: set[str] = set()
        self.noted: dict[str, int] = {}

    def get_room_max_token(self) -> str:
        return "the last event"

    async def get_events_as_list(self, event_ids: list[str]) -> list[Any]:
        return [self.invitations[event_id] for event_id in event_ids]

    async def get_destination_retry_timings_batch(self, servers: list[str]) -> dict[str, Any]:
        now = self._world.api.clock.now_ms
        waits = DestinationRetryTimings(failure_ts=now, retry_last_ts=now, retry_interval=60_000)
        return {server: waits if server in self.silent else None for server in servers}

    async def get_destination_last_successful_stream_ordering(self, server: str) -> int | None:
        return self.noted.get(server)


class World:
    def __init__(self) -> None:
        self.api, self.client, self.store = FakeModuleApi(HS1), Client(), Store(self)
        hs: Any = SimpleNamespace(
            hostname=HS1,
            config=SimpleNamespace(federation=SimpleNamespace(federation_metrics_domains=[])),
            is_mine_server_name=lambda server: server == HS1,
            should_send_federation=lambda: True,
            get_clock=lambda: SimpleNamespace(time_msec=lambda: self.api.clock.now_ms),
            get_datastores=lambda: SimpleNamespace(main=self.store),
            get_federation_client=lambda: self.federation,
            get_federation_http_client=lambda: self.client,
            get_federation_sender=lambda: self.sender,
            # Of ``common.withdrawals``.
            get_room_member_handler=lambda: SimpleNamespace(
                _can_leave_with_room_event=None, _get_out_of_band_invite=None
            ),
        )
        self.api._hs = hs  # type: ignore[attr-defined]
        #: Whom it asked for a join, and the like, in turn.
        self.asked: list[str] = []
        self.federation = SimpleNamespace(
            transport_layer=TransportLayerClient(hs), make_membership_event=self._ask
        )
        #: What Synapse has in memory for another server, and up to where it looked for more.
        self.looked_up_to: list[Any] = []
        self.sender = SimpleNamespace(
            _per_destination_queues={}, notify_new_events=self.looked_up_to.append
        )
        self.api.db.query(
            "CREATE TABLE current_state_events"
            " (room_id TEXT, type TEXT, state_key TEXT, membership TEXT)"
        )
        self.api.db.query(
            "CREATE TABLE local_current_membership (room_id TEXT, user_id TEXT, membership TEXT,"
            " event_id TEXT, event_stream_ordering INTEGER)"
        )
        self.api.db.query(
            "CREATE TABLE destination_rooms"
            " (destination TEXT, room_id TEXT, stream_ordering INTEGER)"
        )
        self.api.db.query("CREATE TABLE events (event_id TEXT, stream_ordering INTEGER)")
        self.policy = FakePolicy()

    async def _ask(self, servers: list[str], *args: Any) -> tuple[Any, ...]:
        self.asked += servers
        return args

    def room(self, room_id: str, **members: str) -> None:
        """Who is what in there, such as ``ann_hs2="join"``."""
        servers = {"hs1": HS1, "hs2": HS2, "hs3": HS3, "hs4": HS4, "hs5": HS5, "hs6": HS6}
        for who, membership in members.items():
            name, server = who.split("_")
            row = (room_id, f"@{name}:{servers[server]}", membership)
            self.api.db.query(
                "INSERT INTO current_state_events VALUES (?, 'm.room.member', ?, ?)", row
            )
            if server == "hs1":
                self._note(*row)

    def _note(self, room_id: str, user_id: str, membership: str) -> None:
        order = len(self.store.invitations) + 1
        self.store.invitations[f"${order}"] = SimpleNamespace(
            sender=user_id, membership=membership, unsigned={}
        )
        row = (room_id, user_id, membership, f"${order}", order)
        self.api.db.query("INSERT INTO local_current_membership VALUES (?, ?, ?, ?, ?)", row)

    def waits(self, membership: str, *, by: str, creator: Any = None) -> None:
        """ann is invited to a room, or has applied for it, of which this server knows no more."""
        self._note("!w", f"@ann:{HS1}", membership)
        create = {"type": "m.room.create", "state_key": "", "sender": creator}
        about = [{"type": "m.room.name", "state_key": "", "sender": f"@x:{HS6}"}, "?", create]
        event = SimpleNamespace(
            sender=by, membership=membership, unsigned={f"{membership}_room_state": about}
        )
        self.store.invitations[f"${len(self.store.invitations)}"] = event

    def sends(self, server: str, *events: tuple[str, str, int]) -> None:
        """Something is there for another server: room, event, place. Synapse notes of each room
        the last only."""
        for room_id, event_id, order in events:
            self.api.db.query("INSERT INTO events VALUES (?, ?)", (event_id, order))
            self.api.db.query(
                "DELETE FROM destination_rooms WHERE destination = ? AND room_id = ?",
                (server, room_id),
            )
            row = (server, room_id, order)
            self.api.db.query("INSERT INTO destination_rooms VALUES (?, ?, ?)", row)

    def has_in_memory(self, server: str, *event_ids: str) -> None:
        queue = SimpleNamespace(_pending_pdus=dict.fromkeys(event_ids))
        self.sender._per_destination_queues[server] = queue

    def sent(self, server: str) -> int | None:
        return resolve(self.store.get_destination_last_successful_stream_ordering(server))

    def starts(self) -> UsirModule:
        config = UsirModule.parse_config({"subpackages": []})
        module = UsirModule(config, self.api, http=FakeAdminApi(self.api))  # type: ignore[arg-type]
        module.ctx.policy.install(self.policy, owner="test")
        resolve(module.started)
        self.reconnect = module._reconnect
        return module

    def goes_on(self, minutes: int) -> None:
        for _ in range(minutes):
            self.api.advance(LOOK_MS)
            self.api.run_looping_call(f"usir_{TASK}")


@pytest.fixture
def world() -> World:
    world = World()
    world.room("!a", ann_hs1="join", bob_hs2="join", carl_hs3="join", dora_hs2="join")
    world.room("!b", ann_hs1="join", emil_hs4="join", fay_hs3="leave")
    return world


@pytest.fixture
def larger(world: World) -> World:
    world.room("!c", ann_hs1="join", gil_hs5="join", hal_hs6="join")
    return world


def started(world: World) -> World:
    world.starts()
    world.api.advance(START_MS)
    return world


def test_soon_after_the_start_everybody_hears_of_it_once(world: World) -> None:
    world.starts()
    assert world.client.since() == []
    world.api.advance(START_MS)
    assert world.client.since() == [HS2, HS3, HS4]
    request = world.client.requests[0]
    assert request["path"].startswith("/_matrix/federation/v1/send/usir-hello-")
    assert request["ignore_backoff"] is True
    hello = request["data"]
    assert (hello["origin"], hello["pdus"], hello["edus"]) == (HS1, [], [])


def test_only_who_is_in_a_room_with_somebody_of_this_server_or_may_come_in() -> None:
    """Theirs may have declined meanwhile, and wait for a word of this one to tell it."""
    world = World()
    world.room("!a", ann_hs1="join", bob_hs2="invite", carl_hs3="knock", dora_hs4="leave")
    world.room("!a", eve_hs4="ban")
    world.room("!b", ann_hs1="leave", emil_hs4="join")
    world.room("!c", ann_hs1="invite", fay_hs5="join")
    started(world)
    assert world.client.since() == [HS2, HS3]


def test_who_may_have_an_answer_for_somebody_who_is_invited_is_greeted() -> None:
    """Nobody else, whatever they say of the room."""
    world = World()
    world.waits("invite", by=f"@bob:{HS2}", creator=f"@usir-service:{HS3}")
    started(world)
    assert world.client.since() == [HS2]


@pytest.mark.parametrize("creator", [f"@usir-service:{HS3}", None, "usir-service", ["@a:b"]])
def test_who_may_have_an_answer_for_somebody_who_applied_is_greeted(creator: Any) -> None:
    world = World()
    world.waits("knock", by=f"@ann:{HS1}", creator=creator)
    world.waits("leave", by=f"@dora:{HS4}")  # she has the answer
    started(world)
    assert world.client.since() == ([HS3] if creator == f"@usir-service:{HS3}" else [])


def test_a_blocked_server_hears_nothing(world: World) -> None:
    world.policy.blocked_servers.add(HS3)
    started(world)
    assert world.client.since() == [HS2, HS4]


def test_twenty_are_greeted_in_a_second(world: World) -> None:
    """They all begin to send at once."""
    world.starts()
    before_ms = world.api.clock.now_ms
    world.api.advance(START_MS)
    assert world.api.clock.now_ms == before_ms + START_MS + 3 * PAUSE_S * 1000
    assert AT_ONCE / PAUSE_S == 20


def test_only_the_main_process_says_reconnect(world: World) -> None:
    world.starts()  # and sets up the database
    worker = World()
    worker.api.db, worker.api.worker_name = world.api.db, "worker1"
    started(worker)
    assert worker.client.since() == []


def test_they_are_not_greeted_twice_at_the_same_time(world: World) -> None:
    """Many may take longer than until it is looked again."""
    reconnect = world.starts()._reconnect
    world.client.until = defer.Deferred()
    round_ = begun(reconnect.greet_all())
    assert len(world.client.since()) == 3
    world.api.clock.advance(LOOK_MS)
    resolve(reconnect.look())
    assert world.client.since() == []
    world.client.until.callback(None)
    assert round_.called


def test_who_did_not_answer_is_greeted_again_a_few_times(world: World) -> None:
    world.client.gone = {HS3}
    started(world)
    world.client.since()
    greeted = []
    for minute in range(1, 201):
        world.api.advance(MINUTE_MS)
        if HS3 in world.client.since():
            greeted.append(minute)
    assert greeted == [1, 6, 31]
    assert AGAIN_MIN_MS == MINUTE_MS


def test_then_one_of_them_is_asked_every_few_minutes_in_turn(world: World) -> None:
    started(world)
    world.client.since()
    world.goes_on(ASK_MS // LOOK_MS - 1)
    assert world.client.since() == []
    world.goes_on(3 * ASK_MS // LOOK_MS)
    assert world.client.since() == [HS2, HS3, HS4]


def test_once_it_is_not_cut_off_any_more_all_of_them_are_greeted(world: World) -> None:
    started(world)
    world.client.since()
    world.client.gone = {HS2, HS3, HS4}
    world.goes_on(ASK_MS // LOOK_MS)
    assert world.client.since() == [HS2, HS3, HS4]  # three are asked, and none answers
    world.goes_on(1)
    assert len(world.client.since()) == 3
    world.client.gone = {HS3}
    world.goes_on(1)
    greeted = world.client.since()
    assert {HS2, HS3, HS4} <= set(greeted)
    assert len(greeted) <= 5  # first one that answers, then all
    world.goes_on(ASK_MS // LOOK_MS - 1)
    assert world.client.since() == [HS3]  # again, after a minute


def test_once_the_database_works_again_all_of_them_are_greeted(world: World) -> None:
    started(world)
    world.client.since()
    for _ in range(3):  # it is full, and now and then somebody sends something
        world.reconnect.database_failed()
        world.goes_on(1)
    assert world.client.since() == []
    world.goes_on(1)
    assert world.client.since() == [HS2, HS3, HS4]
    world.goes_on(4)
    assert world.client.since() == []
    world.goes_on(1)
    assert world.client.since() == [HS2]  # as if nothing had happened


def test_while_the_database_is_away_nobody_is_greeted(
    world: World, monkeypatch: pytest.MonkeyPatch
) -> None:
    started(world)
    world.client.since()

    async def no_database(name: str, function: Any, *args: Any) -> Any:
        raise OSError("connection refused")

    with monkeypatch.context() as away:
        away.setattr(world.api, "run_db_interaction", no_database)
        world.goes_on(20)
        assert world.client.since() == []
    world.goes_on(1)
    assert world.client.since() == [HS2, HS3, HS4]


def test_one_server_that_is_down_does_not_mean_that_this_one_is_cut_off(world: World) -> None:
    started(world)
    world.client.gone = {HS2, HS3}
    world.client.since()
    world.goes_on(3 * ASK_MS // LOOK_MS)
    greeted = world.client.since()
    assert greeted.count(HS4) == 3
    assert len(greeted) <= 9


def test_while_nobody_answers_from_the_start_on_three_are_asked_every_minute(
    larger: World,
) -> None:
    larger.client.gone = all_of_them = {HS2, HS3, HS4, HS5, HS6}
    started(larger)
    assert larger.client.since() == sorted(all_of_them)
    larger.goes_on(10)
    greeted = larger.client.since()
    assert [greeted.count(server) for server in sorted(all_of_them)] == [6] * 5
    larger.client.gone = set()
    larger.goes_on(1)
    assert set(larger.client.since()) == all_of_them


def test_who_did_not_answer_is_not_asked_whether_this_server_is_cut_off(larger: World) -> None:
    larger.client.gone = {HS2, HS3, HS4}
    started(larger)
    larger.api.delayed_calls.clear()  # greeting those again
    larger.client.since()
    larger.goes_on(4 * ASK_MS // LOOK_MS)
    assert larger.client.since() == [HS5, HS5, HS6, HS6]


def test_three_that_do_not_answer_are_enough(larger: World) -> None:
    started(larger)
    larger.client.since()
    larger.client.gone = {HS2, HS3, HS4, HS5, HS6}
    larger.goes_on(ASK_MS // LOOK_MS)
    assert len(larger.client.since()) == 3


@pytest.mark.parametrize("code", [401, 403, 404])
def test_a_refusal_is_an_answer(world: World, code: int) -> None:
    world.client.refuses = dict.fromkeys((HS2, HS3, HS4), code)
    started(world)
    world.client.since()
    world.goes_on(4)
    assert world.client.since() == []  # it is not cut off, and nobody is greeted again


@pytest.mark.parametrize("code", [429, 502])
def test_that_it_is_not_there_is_no_answer(world: World, code: int) -> None:
    """Its proxy says so while it starts."""
    world.client.refuses = {HS3: code}
    started(world)
    world.client.since()
    world.goes_on(AGAIN_MIN_MS // LOOK_MS)
    assert world.client.since() == [HS3]


def test_where_another_server_is_is_looked_up_again_soon(world: World) -> None:
    """It was away, or this one had no network."""
    world.starts()
    clock = SimpleNamespace(time=lambda: world.api.clock.now_ms / 1000)
    caches: list[Any] = [
        TTLCache(cache_name=name, server_name=HS1, timer=clock.time) for name in ("a", "b")
    ]
    resolver = WellKnownResolver(HS1, None, clock, None, b"", *caches)  # type: ignore[arg-type]
    answers: list[Any] = [_FetchWellKnownFailure(temporary=True), (b"hs3.test:443", 3600)]

    async def fetch(server_name: bytes) -> tuple[bytes, float]:
        if isinstance(answer := answers.pop(0), Exception):
            raise answer
        return answer  # type: ignore[no-any-return]

    resolver._fetch_well_known = fetch  # type: ignore[method-assign]
    found = []
    for _ in range(3):
        found.append(resolve(resolver.get_well_known(b"hs3.test")).delegated_server)
        world.api.clock.advance(MINUTE_MS)
    assert found == [None, None, b"hs3.test:443"]


def test_with_nobody_there_it_is_looked_for_somebody_now_and_then() -> None:
    world = started(World())
    world.goes_on(30)
    world.room("!a", ann_hs1="join", bob_hs2="join")
    world.goes_on(15)
    assert world.client.since() == []
    world.goes_on(15 + NOBODY_MS // LOOK_MS)
    assert HS2 in world.client.since()


def test_what_was_written_right_before_it_stopped_goes_out_at_the_start(world: World) -> None:
    world.starts()
    assert world.looked_up_to == ["the last event"]


def test_what_was_sent_first_of_all_is_sent_again_once_synapse_has_it_no_more(
    world: World,
) -> None:
    world.starts()
    assert world.sent(HS2) is None
    world.sends(HS2, ("!a", "$1", 11), ("!b", "$2", 12), ("!a", "$3", 13))
    world.sends(HS3, ("!a", "$4", 5))
    world.has_in_memory(HS2, "$1", "$2", "$3")
    assert world.sent(HS2) is None  # it sends them in turn
    world.has_in_memory(HS2)  # it gave up for more than an hour
    assert world.sent(HS2) == 11
    world.has_in_memory(HS2, "$3")  # somebody wrote since
    assert world.sent(HS2) == 11
    world.sender._per_destination_queues.clear()  # it was started again
    assert world.sent(HS2) == 11
    world.store.noted[HS2] = 12
    assert world.sent(HS2) == 12


def test_a_process_that_sends_nothing_does_not_look_what_is_sent(world: World) -> None:
    world.api._hs.should_send_federation = lambda: False  # type: ignore[attr-defined]
    world.sends(HS2, ("!a", "$1", 11))
    world.starts()
    assert (world.sent(HS2), world.looked_up_to) == (None, [])


def test_who_did_not_answer_is_asked_for_a_join_after_the_others(world: World) -> None:
    world.store.silent = {HS2, HS3, HS5, HS6}
    world.starts()
    servers = (HS2, HS3, HS4, HS5, HS4, HS6)
    ask = world.federation.make_membership_event
    assert resolve(ask(iter(servers), "!a", "@ann:hs1.test")) == ("!a", "@ann:hs1.test")
    assert world.asked == [HS4, HS2, HS3, HS5]
    assert MOST_ASKED == 3


@pytest.mark.parametrize("membership", ["join", "knock", "leave"])
def test_who_did_not_answer_is_asked_all_the_same(world: World, membership: str) -> None:
    world.starts()
    ask = world.federation.transport_layer.make_membership_event
    assert resolve(ask(HS2, "!a", "@ann:hs1.test", membership, {"ver": "12"})) == {"event": {}}
    [request] = world.client.requests
    assert (request["server"], request["ignore_backoff"]) == (HS2, True)
    assert request["path"].startswith(f"/_matrix/federation/v1/make_{membership}/")
    assert (request["args"], request["timeout"]) == ({"ver": "12"}, 20_000)
