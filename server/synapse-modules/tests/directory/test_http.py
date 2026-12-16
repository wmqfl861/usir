# SPDX-License-Identifier: AGPL-3.0-only
"""The HTTP sender for the directory: a time limit and a size limit (AC5)."""

from __future__ import annotations

from typing import Any

import pytest
from twisted.internet import defer
from twisted.python.failure import Failure
from twisted.web.client import ResponseDone
from twisted.web.iweb import UNKNOWN_LENGTH

from usir_synapse.common.testing import FakeModuleApi, resolve, started
from usir_synapse.directory.http import HttpTimeout, ResponseTooLarge, TimedHttpSender


class FakeTransport:
    def __init__(self) -> None:
        self.aborted = False

    def abortConnection(self) -> None:
        self.aborted = True


class FakeResponse:
    """A Twisted ``IResponse`` that delivers its body in chunks."""

    def __init__(self, code: int, chunks: list[bytes], *, length: Any = UNKNOWN_LENGTH) -> None:
        self.code = code
        self.length = length
        self._chunks = chunks
        self.transport = FakeTransport()

    def deliverBody(self, protocol: Any) -> None:
        protocol.makeConnection(self.transport)
        for chunk in self._chunks:
            protocol.dataReceived(chunk)
            if self.transport.aborted:
                return
        protocol.connectionLost(Failure(ResponseDone()))


class FakeHttpClient:
    def __init__(self) -> None:
        self.requests: list[tuple[str, str, bytes | None, dict[bytes, list[bytes]]]] = []
        self.response: Any = FakeResponse(200, [b'{"v":', b" 1}"])

    async def request(self, method: str, url: str, data: Any = None, headers: Any = None) -> Any:
        self.requests.append((method, url, data, dict(headers.getAllRawHeaders())))
        if isinstance(self.response, defer.Deferred):
            return await self.response
        return self.response


def sender(api: FakeModuleApi, *, timeout_ms: int = 10_000, max_bytes: int = 16) -> TimedHttpSender:
    api.http_client = FakeHttpClient()  # type: ignore[assignment]
    return TimedHttpSender(api, timeout_ms=timeout_ms, max_bytes=max_bytes)


def test_an_answer_within_the_limits() -> None:
    api = FakeModuleApi()
    s = sender(api)
    response = resolve(
        s.send("POST", "https://d.test/v1/submit", {"Content-Type": "application/json"}, b"{}")
    )
    assert (response.code, response.body) == (200, b'{"v": 1}')
    [(method, url, data, headers)] = api.http_client.requests  # type: ignore[attr-defined]
    assert (method, url, data) == ("POST", "https://d.test/v1/submit", b"{}")
    assert headers[b"Content-Type"] == [b"application/json"]
    # The timer is gone once the answer is in.
    assert [c.active() for c in api.delayed_calls] == [False]


def test_a_body_at_the_limit_is_read_and_one_over_is_refused() -> None:
    api = FakeModuleApi()
    s = sender(api, max_bytes=8)
    api.http_client.response = FakeResponse(200, [b"1234", b"5678"])  # type: ignore[attr-defined]
    assert resolve(s.send("GET", "https://d.test/v1/categories", {}, None)).body == b"12345678"
    too_large = FakeResponse(200, [b"1234", b"56789", b"more"])
    api.http_client.response = too_large  # type: ignore[attr-defined]
    with pytest.raises(ResponseTooLarge):
        resolve(s.send("GET", "https://d.test/v1/categories", {}, None))
    assert too_large.transport.aborted
    # A declared length over the limit is not even read.
    api.http_client.response = FakeResponse(200, [b"x" * 100], length=100)  # type: ignore[attr-defined]
    with pytest.raises(ResponseTooLarge):
        resolve(s.send("GET", "https://d.test/v1/categories", {}, None))


def test_an_exchange_that_takes_too_long_is_cancelled() -> None:
    api = FakeModuleApi()
    s = sender(api, timeout_ms=10_000)
    pending: defer.Deferred[Any] = defer.Deferred()
    api.http_client.response = pending  # type: ignore[attr-defined]
    result = started(s.send("POST", "https://d.test/v1/search", {}, b"{}"))
    api.advance(9_999)
    assert not result.called
    api.advance(1)
    assert result.called
    with pytest.raises(HttpTimeout):
        resolve(result)
    assert pending.called  # cancelled: Twisted drops the connection


def test_other_errors_pass_through() -> None:
    api = FakeModuleApi()
    s = sender(api)
    failing: defer.Deferred[Any] = defer.fail(ConnectionRefusedError())
    api.http_client.response = failing  # type: ignore[attr-defined]
    with pytest.raises(ConnectionRefusedError):
        resolve(s.send("GET", "https://d.test/v1/categories", {}, None))
