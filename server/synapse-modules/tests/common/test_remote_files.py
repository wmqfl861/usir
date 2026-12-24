# SPDX-License-Identifier: AGPL-3.0-only
"""Files between servers (``usir_synapse.common.remote_files``): whose allowance counts, how
long one may take, room on the disk, and the queue of those that are sent.

Synapse's own methods run here, over connections in memory, so these tests also tell whether
an upgrade changed what the module relies on. ``tests/integration/test_remote_files.py``
fetches files through a running Synapse."""

from __future__ import annotations

import inspect
import logging
import re
from collections.abc import Iterator
from io import BytesIO
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import RequestSendFailed
from synapse.api.ratelimiting import Ratelimiter
from synapse.config.ratelimiting import FederationRatelimitSettings, RatelimitSettings
from synapse.federation.transport import client as transport_client
from synapse.http.matrixfederationclient import MatrixFederationHttpClient
from synapse.logging.context import (
    ContextRequest,
    LoggingContext,
    PreserveLoggingContext,
    make_deferred_yieldable,
    run_in_background,
)
from synapse.media import media_repository
from synapse.module_api.errors import SynapseError
from synapse.util.async_helpers import Linearizer
from synapse.util.clock import Clock
from synapse.util.ratelimitutils import FederationRateLimiter
from twisted.internet.defer import Deferred
from twisted.internet.error import ConnectionLost
from twisted.internet.testing import MemoryReactorClock, StringTransport
from twisted.python.failure import Failure
from twisted.web._newclient import HTTP11ClientProtocol, Request
from twisted.web.http_headers import Headers

from usir_synapse.common import remote_files
from usir_synapse.common.remote_files import (
    AT_ONCE,
    LOOK_EVERY,
    METHODS,
    READ_S,
    ROOM,
    SENT_AT_ONCE,
    RemoteFiles,
)

MB = 1024 * 1024
ALICE, BOB = "@alice:hs1.usir.test", "@bob:hs1.usir.test"
#: ``max_upload_size``, and what each may fetch in a row.
LARGEST, ALLOWANCE = 16 * MB, 20 * MB
#: What Synapse passes for the address of every request.
ADDRESS = "127.0.0.1"
#: The minute that any answer of another server has (``federation.client_timeout``).
MINUTE = 60.0
#: Around a file, as the federation endpoint sends it.
BEFORE = b"--B\r\nContent-Type: application/json\r\n\r\n{}\r\n--B\r\nContent-Type: a/b\r\n\r\n"
AFTER = b"\r\n--B--\r\n"


class Fetch:
    """A file on its way here. The other server sends what the test has it send."""

    def __init__(self, multipart: bool, size: int) -> None:
        self.size = size
        self.around = (BEFORE, AFTER) if multipart else (b"", b"")
        self.stream = BytesIO()
        self.outcome: Any = None
        #: Set once Synapse asks the other server for it.
        self.connection: HTTP11ClientProtocol | None = None
        #: What Synapse waits for when the other server takes its time to answer at all.
        self.silence: Deferred[None] | None = None

    def answer(self) -> Any:
        """The other server's headers."""
        self.connection = HTTP11ClientProtocol(lambda _: None)
        self.connection.makeConnection(StringTransport())
        answered: list[Any] = []
        request = Request(b"GET", b"/", Headers({b"host": [b"hs2"]}), None)
        self.connection.request(request).addCallback(answered.append)
        length = self.size + sum(map(len, self.around))
        self.connection.dataReceived(
            b"HTTP/1.1 200 OK\r\nContent-Type: multipart/mixed; boundary=B\r\n"
            b"Content-Length: %d\r\n\r\n" % length
        )
        return answered[0]

    def send(self, size: int) -> None:
        assert self.connection is not None
        self.connection.dataReceived(b"x" * size)

    def start(self) -> None:
        assert self.connection is not None
        self.connection.dataReceived(self.around[0])

    def finish(self) -> None:
        assert self.connection is not None
        self.connection.dataReceived(self.around[1])

    def send_all(self) -> None:
        self.start()
        for _ in range(self.size // MB):
            self.send(MB)
        self.finish()

    @property
    def arrived(self) -> bool:
        length = self.outcome[0] if isinstance(self.outcome, tuple) else None
        return length == self.size == len(self.stream.getvalue())

    @property
    def refused(self) -> int | None:
        """The status the app gets for it."""
        return self.outcome.code if isinstance(self.outcome, SynapseError) else None

    @property
    def timed_out(self) -> bool:
        return isinstance(self.outcome, RequestSendFailed)


def request_of(requester: str | None, url: str) -> PreserveLoggingContext:
    """While Synapse works on this request, which ends some time later."""
    request = ContextRequest(
        request_id="GET-1",
        ip_address=ADDRESS,
        site_tag="8008",
        requester=requester,
        authenticated_entity=requester,
        method="GET",
        url=url,
        protocol="1.1",
        user_agent="",
    )
    return PreserveLoggingContext(
        LoggingContext(name="GET-1", server_name="hs1.usir.test", request=request)
    )


class Server:
    """What Synapse's media repository uses to fetch files, with ``RemoteFiles`` around it."""

    def __init__(self, monkeypatch: pytest.MonkeyPatch, method: str) -> None:
        self.method = method
        self.reactor = MemoryReactorClock()
        clock = Clock(self.reactor, server_name="hs1.usir.test")  # type: ignore[arg-type]
        self.client: Any = MatrixFederationHttpClient.__new__(MatrixFederationHttpClient)
        self.client.reactor = self.reactor
        self.client.default_timeout_seconds = MINUTE
        self.client.remote_download_linearizer = Linearizer("remote", clock, max_count=6)
        self.free = 100 * ROOM
        self.waiting: dict[str, Fetch] = {}

        async def send_request(client: Any, request: Any, **_: Any) -> Any:
            # The client itself: so the minute for an answer is what it always was.
            assert client is self.client and client.default_timeout_seconds == MINUTE
            fetch = self.waiting[request.path]
            if fetch.silence is not None:
                await make_deferred_yieldable(fetch.silence)
            return fetch.answer()

        monkeypatch.setattr(MatrixFederationHttpClient, "_send_request", send_request)
        monkeypatch.setattr(
            remote_files.shutil, "disk_usage", lambda path: SimpleNamespace(free=self.free)
        )
        settings = RatelimitSettings(
            key="rc_remote_media_downloads", per_second=MB, burst_count=ALLOWANCE
        )
        self.allowance = Ratelimiter(store=None, clock=clock, cfg=settings)  # type: ignore[arg-type]
        limits = FederationRatelimitSettings(reject_limit=1000)  # baseline.yaml
        requests = FederationRateLimiter("hs1.usir.test", clock, limits)
        self.hs = SimpleNamespace(
            hostname="hs1.usir.test",
            get_federation_http_client=lambda: self.client,
            get_federation_ratelimiter=lambda: requests,
            get_clock=lambda: clock,
            config=SimpleNamespace(
                media=SimpleNamespace(media_store_path="/data/media_store"),
                ratelimiting=SimpleNamespace(rc_federation=limits),
            ),
        )
        RemoteFiles(SimpleNamespace(api=SimpleNamespace(_hs=self.hs))).install()  # type: ignore[arg-type]

    def fetch(
        self,
        account: str | None,
        size: int = MB,
        counted_by: str = ADDRESS,
        silent: bool = False,
    ) -> Fetch:
        """As the media repository does it for a request of this account."""
        fetch = Fetch(self.method == "federation_get_file", size)
        if silent:
            fetch.silence = Deferred()
        path = f"/file/{len(self.waiting)}"
        self.waiting[path] = fetch
        with request_of(account, "/"):
            done = run_in_background(
                getattr(self.client, self.method),
                "hs2.usir.test",
                path,
                output_stream=fetch.stream,
                max_size=LARGEST,
                args={"timeout_ms": "20000"},
                download_ratelimiter=self.allowance,
                ip_address=counted_by,
            )
        done.addCallbacks(
            lambda result: setattr(fetch, "outcome", result),
            lambda failure: setattr(fetch, "outcome", failure.value),
        )
        return fetch

    def close(self) -> None:
        """The other server hangs up on what a test left under way."""
        for _ in self.waiting:  # as one ends, one that waited for its turn may start
            for fetch in self.waiting.values():
                if fetch.silence is not None and not fetch.silence.called:
                    fetch.silence.callback(None)
                if fetch.outcome is None and fetch.connection is not None:
                    fetch.connection.connectionLost(Failure(ConnectionLost()))
            self.reactor.advance(0)


@pytest.fixture(params=METHODS)
def server(
    request: pytest.FixtureRequest,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> Iterator[Server]:
    server = Server(monkeypatch, request.param)
    yield server
    server.close()
    # Synapse complains there when a request's log context gets mixed up with another's.
    complaints = [r.getMessage() for r in caplog.records if r.name == "synapse.logging.context"]
    assert complaints == []


def test_a_file_arrives(server: Server) -> None:
    """The largest one that may be uploaded, and not a larger one."""
    fetch = server.fetch(ALICE, LARGEST)
    fetch.send_all()
    assert fetch.arrived
    assert server.fetch(BOB, LARGEST + MB).refused == 502


# -- whose allowance counts ----------------------------------------------------------------


def test_each_account_has_an_allowance_of_its_own(server: Server) -> None:
    server.fetch(ALICE, 15 * MB).send_all()
    assert server.fetch(ALICE, 15 * MB).refused == 429
    fetch = server.fetch(BOB, 15 * MB)
    fetch.send_all()
    assert fetch.arrived
    # It fills up again with time.
    server.reactor.advance(11)
    fetch = server.fetch(ALICE, 15 * MB)
    fetch.send_all()
    assert fetch.arrived


def test_the_operators_have_one_allowance(server: Server) -> None:
    """They have no account: what governance/files.py passes counts."""
    server.fetch(ALICE, 15 * MB).send_all()
    server.fetch(None, 15 * MB, "usir_governance").send_all()
    assert server.fetch(None, 15 * MB, "usir_governance").refused == 429


def test_six_files_at_a_time_for_each_account(server: Server) -> None:
    files = [server.fetch(ALICE) for _ in range(AT_ONCE + 2)]
    # Whoever waits holds no connection to the other server.
    assert [file.connection is not None for file in files] == [True] * 6 + [False] * 2
    other = server.fetch(BOB)
    other.send_all()
    assert other.arrived
    files[3].send_all()
    server.reactor.advance(0)
    assert files[3].arrived
    assert [file.connection is not None for file in files] == [True] * 7 + [False]


# -- how long a file may take ----------------------------------------------------------------


def test_a_slow_file_arrives(server: Server) -> None:
    fetch = server.fetch(ALICE, 25_000)
    fetch.start()
    for _ in range(25):
        server.reactor.advance(MINUTE - 1)
        fetch.send(1000)
    assert 20 * MINUTE < 25 * (MINUTE - 1) < READ_S
    fetch.finish()
    assert fetch.arrived


def test_a_dead_connection_is_noticed_after_a_minute(server: Server) -> None:
    fetch = server.fetch(ALICE)
    fetch.start()
    server.reactor.advance(MINUTE - 1)
    fetch.send(1000)
    server.reactor.advance(MINUTE - 1)
    assert fetch.outcome is None
    server.reactor.advance(1)
    assert fetch.timed_out


def test_slow_files_do_not_hold_up_the_others(server: Server) -> None:
    """Whoever opens a channel with a few of them still sees its pictures."""

    def a_minute(files: list[Fetch]) -> None:
        for _ in range(2):
            server.reactor.advance(MINUTE / 2)
            for file in files:
                file.send(500)

    def slow_files() -> list[Fetch]:
        files = [server.fetch(ALICE, 5000) for _ in range(AT_ONCE)]
        for file in files:
            file.start()
        return files

    first = slow_files()
    picture = server.fetch(ALICE)
    assert picture.connection is None
    a_minute(first)
    picture.send_all()
    assert picture.arrived
    # So many go on after their minute, and not more.
    others = slow_files()
    a_minute(first + others)
    assert all(file.timed_out for file in others)
    for _ in range(3):
        a_minute(first)
    for file in first:
        file.finish()
        assert file.arrived
    # There is room again.
    more = slow_files()
    for _ in range(5):
        a_minute(more)
    for file in more:
        file.finish()
        assert file.arrived


def test_a_silent_server_does_not_hold_up_the_others(server: Server) -> None:
    files = [server.fetch(ALICE, silent=True) for _ in range(2 * AT_ONCE)]
    picture = server.fetch(ALICE)
    server.reactor.advance(MINUTE)
    server.reactor.advance(MINUTE)
    picture.send_all()
    assert picture.arrived
    # It answers at last: those that were given up are not read.
    for file in files:
        assert file.silence is not None
        file.silence.callback(None)
    server.reactor.advance(0)
    assert [file.timed_out for file in files] == [False] * AT_ONCE + [True] * AT_ONCE


def test_a_file_that_does_not_come_to_an_end(server: Server) -> None:
    fetch = server.fetch(ALICE)
    fetch.start()
    waited = 0.0
    while fetch.outcome is None:
        assert waited < READ_S
        fetch.send(1)
        server.reactor.advance(MINUTE / 4)
        waited += MINUTE / 4
    assert waited == READ_S
    assert fetch.timed_out


# -- room on the disk ------------------------------------------------------------------------


def test_no_file_is_fetched_when_the_disk_has_no_room(
    server: Server, caplog: pytest.LogCaptureFixture
) -> None:
    server.free = ROOM - 1
    fetch = server.fetch(ALICE)
    assert fetch.refused == 429
    assert fetch.connection is None  # the other server was not even asked
    assert "2047 MB are left on the disk" in caplog.text
    server.free = ROOM
    fetch = server.fetch(ALICE)
    fetch.send_all()
    assert fetch.arrived


def test_a_file_stops_when_the_room_is_gone(server: Server) -> None:
    fetch = server.fetch(ALICE, LARGEST)
    fetch.start()
    fetch.send(MB)
    server.free = ROOM - 1  # others filled it
    for _ in range(10):
        fetch.send(MB)
    assert fetch.refused == 429
    assert len(fetch.stream.getvalue()) < LOOK_EVERY


# -- files that are sent ---------------------------------------------------------------------


def test_files_that_are_sent_have_a_queue_of_their_own(server: Server) -> None:
    """Synapse works on three requests of another server at a time, and a file takes long."""
    queue = server.hs.get_federation_ratelimiter()

    def asked(url: str) -> tuple[Any, Any]:
        with request_of(None, url):
            turn = queue.ratelimit("hs2.usir.test")
            return turn, turn.__enter__()

    files = [asked(f"/_matrix/federation/v1/media/download/{n}") for n in range(SENT_AT_ONCE)]
    files.append(asked("/_matrix/federation/v1/media/thumbnail/1?width=96&height=96"))
    others = [asked("/_matrix/federation/v1/user/keys/query") for _ in range(4)]
    server.reactor.advance(1)  # more than ten in a second wait half a second first
    assert [begun.called for _, begun in files] == [True] * SENT_AT_ONCE + [False]
    assert [begun.called for _, begun in others] == [True] * 3 + [False]
    files[0][0].__exit__(None, None, None)  # it is sent
    server.reactor.advance(1)
    assert files[-1][1].called and not others[-1][1].called


# -- the log ---------------------------------------------------------------------------------


def test_the_log_does_not_say_who_fetches(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG)
    files = [server.fetch(ALICE) for _ in range(AT_ONCE + 1)]
    files[0].send_all()
    server.reactor.advance(0)
    server.free = 0
    assert server.fetch(BOB).refused == 429
    assert "Waiting to acquire linearizer lock 'usir_remote_files' for key Fetcher()" in caplog.text
    assert "alice" not in caplog.text and "bob" not in caplog.text


# -- Synapse and test doubles ------------------------------------------------------------------


def test_synapse_fetches_files_in_no_other_way() -> None:
    """If this fails after an upgrade, look at whether common/remote_files.py still fits."""
    source = inspect.getsource(transport_client)
    assert set(re.findall(r"\.client\.(\w*file\w*)\(", source)) == set(METHODS)
    source = inspect.getsource(media_repository)
    found = re.findall(r"await self\.client\.(\w+)\(", source)
    assert sorted(found) == ["download_media", "federation_download_media"]


def test_without_a_homeserver_nothing_is_installed() -> None:
    RemoteFiles(SimpleNamespace(api=SimpleNamespace())).install()  # type: ignore[arg-type]
    client = SimpleNamespace()
    hs = SimpleNamespace(get_federation_http_client=lambda: client)
    RemoteFiles(SimpleNamespace(api=SimpleNamespace(_hs=hs))).install()  # type: ignore[arg-type]
    assert vars(client) == {}
