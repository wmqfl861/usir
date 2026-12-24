# SPDX-License-Identifier: AGPL-3.0-only
"""Files of other servers (``usir_synapse.common.remote_files``): whose allowance counts, how
long one may take, room on the disk.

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
from synapse.api.ratelimiting import Ratelimiter
from synapse.config.ratelimiting import RatelimitSettings
from synapse.federation.transport import client as transport_client
from synapse.http.matrixfederationclient import MatrixFederationHttpClient
from synapse.logging.context import ContextRequest, LoggingContext, run_in_background
from synapse.media import media_repository
from synapse.module_api.errors import SynapseError
from synapse.util.async_helpers import Linearizer
from synapse.util.clock import Clock
from twisted.internet.error import ConnectionLost
from twisted.internet.testing import MemoryReactorClock, StringTransport
from twisted.python.failure import Failure
from twisted.web._newclient import HTTP11ClientProtocol, Request
from twisted.web.http_headers import Headers

from usir_synapse.common import remote_files
from usir_synapse.common.remote_files import AT_ONCE, LOOK_EVERY, METHODS, READ_S, ROOM, RemoteFiles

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
            return self.waiting[request.path].answer()

        monkeypatch.setattr(MatrixFederationHttpClient, "_send_request", send_request)
        monkeypatch.setattr(
            remote_files.shutil, "disk_usage", lambda path: SimpleNamespace(free=self.free)
        )
        settings = RatelimitSettings(
            key="rc_remote_media_downloads", per_second=MB, burst_count=ALLOWANCE
        )
        self.allowance = Ratelimiter(store=None, clock=clock, cfg=settings)  # type: ignore[arg-type]
        hs = SimpleNamespace(
            get_federation_http_client=lambda: self.client,
            get_clock=lambda: clock,
            config=SimpleNamespace(media=SimpleNamespace(media_store_path="/data/media_store")),
        )
        RemoteFiles(SimpleNamespace(api=SimpleNamespace(_hs=hs))).install()  # type: ignore[arg-type]

    def fetch(self, account: str | None, size: int = MB, counted_by: str = ADDRESS) -> Fetch:
        """As the media repository does it for a request of this account."""
        fetch = Fetch(self.method == "federation_get_file", size)
        path = f"/file/{len(self.waiting)}"
        self.waiting[path] = fetch
        request = ContextRequest(
            request_id="GET-1",
            ip_address=ADDRESS,
            site_tag="8008",
            requester=account,
            authenticated_entity=account,
            method="GET",
            url="/",
            protocol="1.1",
            user_agent="",
        )
        with LoggingContext(name="GET-1", server_name="hs1.usir.test", request=request):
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
        while left := [fetch for fetch in self.waiting.values() if fetch.outcome is None]:
            for fetch in left:
                if fetch.connection is not None:
                    fetch.connection.connectionLost(Failure(ConnectionLost()))
            self.reactor.advance(0)


@pytest.fixture(params=METHODS)
def server(request: pytest.FixtureRequest, monkeypatch: pytest.MonkeyPatch) -> Iterator[Server]:
    server = Server(monkeypatch, request.param)
    yield server
    server.close()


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
    assert type(fetch.outcome).__name__ == "RequestSendFailed"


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
    assert type(fetch.outcome).__name__ == "RequestSendFailed"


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
