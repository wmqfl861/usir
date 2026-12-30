# SPDX-License-Identifier: AGPL-3.0-only
"""Whether the directory answers this server: what is noted down of each request to it. What the
operator is told about it is in tests/governance/test_condition.py."""

from __future__ import annotations

from typing import Any

import pytest
from wp10_directory_fakes import Answer, Server, categories, said

from usir_synapse.common.deliveries import CONNECT, MESSAGE, Failure, Sending, Service
from usir_synapse.common.http import HttpTimeout
from usir_synapse.common.router import Group
from usir_synapse.common.testing import resolve

SEARCH = "/v1/search"
CATEGORIES = "/v1/categories"


def service(server: Server) -> Service:
    found = server.module.ctx.deliveries.directory
    assert found is not None
    return found


def search(server: Server) -> None:
    """Somebody searches, whatever the app is told."""
    token = server.api.login("alice")
    body = {"v": 1, "q": "桌游"}
    server.request(Group.CLIENT, "POST", "/directory/search", json_body=body, access_token=token)


def test_a_directory_that_nobody_has_asked() -> None:
    server = Server()
    assert service(server).asked.now == Sending()
    assert server.directory_service.requests == []


@pytest.mark.parametrize(
    "answer",
    [
        (200, {"v": 1, "items": []}),
        (400, {"errcode": "M_INVALID_PARAM"}),
        (429, {"errcode": "M_LIMIT_EXCEEDED", "retry_after_ms": 5000}),
    ],
)
def test_whatever_the_directory_says_it_is_there(answer: Answer) -> None:
    server = Server()
    server.directory_service.answer(SEARCH, answer)
    search(server)
    assert service(server).asked.now == Sending(worked_ts=server.api.clock.now_ms)


@pytest.mark.parametrize(
    ("answer", "step", "detail"),
    [
        (HttpTimeout(), CONNECT, "HttpTimeout"),
        (ConnectionRefusedError("198.51.100.1 refused"), CONNECT, "ConnectionRefusedError"),
        ((502, b"<html>"), MESSAGE, "HTTP 502"),
        ((503, {"errcode": "M_UNKNOWN"}), MESSAGE, "HTTP 503"),
        # Somebody else answers there.
        ((200, b"<html>Log in to the network"), MESSAGE, "HTTP 200"),
        ((404, {"errcode": "M_UNRECOGNIZED"}), MESSAGE, "HTTP 404"),
    ],
)
def test_no_answer_of_the_directory(answer: Any, step: str, detail: str) -> None:
    server = Server()
    since = server.api.clock.now_ms
    server.directory_service.answer(SEARCH, answer)
    search(server)
    server.api.clock.advance(1000)
    search(server)
    failure = Failure(step, detail, since, since + 1000, 2)
    assert service(server).asked.now == Sending(failure=failure)
    # What is submitted counts as well.
    server.directory_service.answer("/v1/submit", said("taken"))
    assert server.directory.client is not None
    resolve(server.directory.client.submit("hs1.usir.test", "!space", "secret"))
    assert service(server).asked.now == Sending(worked_ts=since + 1000)


def test_asking_once_more_fetches_the_categories() -> None:
    server = Server()
    server.directory_service.answer(CATEGORIES, HttpTimeout(), (200, categories(2)))
    resolve(service(server).ask())
    failure = service(server).asked.now.failure
    assert failure is not None and failure.step == CONNECT
    server.api.clock.advance(1000)
    resolve(service(server).ask())
    assert service(server).asked.now == Sending(worked_ts=server.api.clock.now_ms)
    # The app is given these, without another request.
    token = server.api.login("alice")
    status, body = server.request(Group.CLIENT, "GET", "/directory/categories", access_token=token)
    assert (status, body["version"]) == (200, 2)
    assert server.directory_service.paths() == [CATEGORIES, CATEGORIES]


def test_a_server_without_a_directory_asks_nobody() -> None:
    assert Server(url=None).module.ctx.deliveries.directory is None
