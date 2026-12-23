# SPDX-License-Identifier: AGPL-3.0-only
"""Reading another server's answer with a size limit (``governance.federation``).

A peer that answers one of the small endpoints (``/version``, the wake, a receiveReport
acknowledgement) or the bounded one (a report pickup) with a huge body must not make
this server buffer it: the read is capped and an answer over the cap counts as no
answer. These tests drive Synapse's real response reader and parser, with a fake
federation client, so they also fail first if the private federation API changes.
"""

from __future__ import annotations

import inspect
from typing import Any

import pytest
from synapse.api.errors import RequestSendFailed
from synapse.http.client import BodyExceededMaxSize, read_body_with_max_size
from synapse.http.matrixfederationclient import (
    MatrixFederationHttpClient,
    MatrixFederationRequest,
    _handle_response,
)
from twisted.python.failure import Failure
from twisted.web.client import ResponseDone
from twisted.web.http_headers import Headers
from twisted.web.iweb import UNKNOWN_LENGTH

from usir_synapse.common.testing import resolve
from usir_synapse.governance import federation as fed


class FakeTransport:
    def __init__(self) -> None:
        self.aborted = False

    def abortConnection(self) -> None:
        self.aborted = True


class FakeResponse:
    """A Twisted ``IResponse`` that delivers its body in chunks, aborting when told to."""

    def __init__(self, code: int, chunks: list[bytes]) -> None:
        self.code = code
        self.length = UNKNOWN_LENGTH
        self.phrase = b"OK"
        self.headers = Headers({b"Content-Type": [b"application/json"]})
        self._chunks = chunks
        self.transport = FakeTransport()

    def deliverBody(self, protocol: Any) -> None:
        protocol.makeConnection(self.transport)
        for chunk in self._chunks:
            protocol.dataReceived(chunk)
            if self.transport.aborted:
                return
        protocol.connectionLost(Failure(ResponseDone()))


class FakeClock:
    def time_msec(self) -> int:
        return 0

    def call_later(self, delay: Any, f: Any, **kwargs: Any) -> Any:
        return type("Call", (), {"active": lambda self: False, "cancel": lambda self: None})()


class FakeReactor:
    def seconds(self) -> float:
        return 0.0


class FakeGetClient:
    """Records ``get_json`` and answers it; the version probe and wake go through here."""

    def __init__(self, answer: Any) -> None:
        self.answer = answer
        self.calls: list[tuple[str, str, dict[str, Any]]] = []

    async def get_json(self, destination: str, path: str, **kwargs: Any) -> Any:
        self.calls.append((destination, path, kwargs))
        return self.answer


class FakePostClient:
    """Sends the request and hands the canned response to the real ``_handle_response``."""

    def __init__(self, response: FakeResponse) -> None:
        self.response = response
        self.clock = FakeClock()
        self.reactor = FakeReactor()
        self.sent: list[tuple[str, str, Any, int, bool]] = []

    async def _send_request(
        self, request: MatrixFederationRequest, *, timeout: int, ignore_backoff: bool
    ) -> FakeResponse:
        self.sent.append(
            (request.destination, request.path, request.get_json(), timeout, ignore_backoff)
        )
        return self.response


def api_with(client: Any) -> Any:
    hs = type("HS", (), {"get_federation_http_client": lambda self: client})()
    return type("Api", (), {"_hs": hs})()


def test_capped_parser_parses_within_its_size_and_fails_over_it() -> None:
    within = fed.CappedJsonParser(1024)
    resolve(
        read_body_with_max_size(
            FakeResponse(200, [b'{"v":', b" 1}"]), within, within.MAX_RESPONSE_SIZE
        )
    )
    assert within.finish() == {"v": 1}

    over = fed.CappedJsonParser(16)
    body = FakeResponse(200, [b'{"x":"', *([b"a" * 64] * 8), b'"}'])
    with pytest.raises(BodyExceededMaxSize):
        resolve(read_body_with_max_size(body, over, over.MAX_RESPONSE_SIZE))
    assert body.transport.aborted


def test_get_reads_with_the_cap_and_returns_the_object() -> None:
    client = FakeGetClient({"v": 1, "module_version": "0.0.0", "features": []})
    answer = resolve(
        fed.get(
            api_with(client), "u.example", "/v", timeout_ms=9000, max_bytes=fed.SMALL_ANSWER_BYTES
        )
    )
    assert answer == {"v": 1, "module_version": "0.0.0", "features": []}
    destination, path, kwargs = client.calls[0]
    assert (destination, path) == ("u.example", "/v")
    assert kwargs["timeout"] == 9000 and kwargs["ignore_backoff"] is True
    assert kwargs["parser"].MAX_RESPONSE_SIZE == fed.SMALL_ANSWER_BYTES


def test_post_reads_an_answer_within_the_cap() -> None:
    client = FakePostClient(FakeResponse(200, [b'{"report":', b' {"v": 1}}']))
    answer = resolve(
        fed.post(
            api_with(client),
            "u.example",
            "/pickup",
            {"pickup_token": "x"},
            timeout_ms=7000,
            max_bytes=1024,
        )
    )
    assert answer == b'{"report": {"v": 1}}'
    destination, path, body, timeout, ignore = client.sent[0]
    assert (destination, path, body) == ("u.example", "/pickup", {"pickup_token": "x"})
    assert timeout == 7000 and ignore is True


def test_an_answer_is_parsed_as_synapse_parses_one() -> None:
    assert fed.parse(b'{"report": {"v": 1}}') == {"report": {"v": 1}}
    for body in (b"", b"<html>", b"NaN", b'"\xff"', b"[" * 100_000):
        with pytest.raises(ValueError):
            fed.parse(body)


def test_post_refuses_what_does_not_say_that_it_is_json() -> None:
    page = FakeResponse(200, [b"<html>"])
    page.headers = Headers({b"Content-Type": [b"text/html"]})
    with pytest.raises(RequestSendFailed):
        resolve(
            fed.post(
                api_with(FakePostClient(page)), "u.example", "/x", {}, timeout_ms=1, max_bytes=99
            )
        )


def test_post_drops_an_answer_over_the_cap() -> None:
    big = FakeResponse(200, [b'{"x":"', *([b"a" * 64] * 16), b'"}'])
    client = FakePostClient(big)
    with pytest.raises(RequestSendFailed):
        resolve(
            fed.post(api_with(client), "u.example", "/pickup", {}, timeout_ms=7000, max_bytes=32)
        )
    assert big.transport.aborted


def test_the_private_federation_post_api_still_looks_as_expected() -> None:
    # Not part of the module API: fails here first when an upgrade of Synapse changes it.
    assert {"clock", "reactor", "timeout_sec", "request", "response", "start_ms", "parser"} <= set(
        inspect.signature(_handle_response).parameters
    )
    assert {"request", "timeout", "ignore_backoff"} <= set(
        inspect.signature(MatrixFederationHttpClient._send_request).parameters
    )
    request = MatrixFederationRequest(
        method="POST", destination="u.example", path="/p", json={"a": 1}
    )
    assert request.get_json() == {"a": 1}
