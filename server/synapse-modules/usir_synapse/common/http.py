# SPDX-License-Identifier: AGPL-3.0-only
"""HTTP to other services: Synapse's own client, with a time limit and a size limit.

``common.service.SynapseHttpSender`` reads a body to its end, however long, and only
has Synapse's 60 seconds of waiting for the headers. The directory is asked while users
wait (search) and while the directory pulls (submit, up to 15 seconds), and logins wait
for the signing keys of Google and Apple, so here the whole exchange gets a time limit
and the body a size limit.

Synapse's client logs the method, URL and status of every request it sends. Only URLs
without personal data go through here: the directory's paths, never a query string
with what a user typed.
"""

from __future__ import annotations

import io
from collections.abc import Callable
from typing import Any, Protocol

# read_body_with_max_size and PreserveLoggingContext are not part of the stable module
# API, but have been in these places for years (Synapse's own downloads and the router
# use them); the unit tests run both.
from synapse.http.client import BodyExceededMaxSize, read_body_with_max_size
from synapse.logging.context import PreserveLoggingContext
from synapse.module_api import make_deferred_yieldable, run_in_background
from twisted.web.http_headers import Headers

from usir_synapse.common.service import HttpResponse


class HttpTimeout(Exception):
    pass


class ResponseTooLarge(Exception):
    pass


class _Timer(Protocol):
    def active(self) -> bool: ...

    def cancel(self) -> None: ...


class _Api(Protocol):
    """The parts of ``ModuleApi`` this sender uses."""

    @property
    def http_client(self) -> Any: ...

    def delayed_background_call(
        self, msec: float, f: Callable[..., Any], *args: Any, desc: str | None = None
    ) -> _Timer: ...


class TimedHttpSender:
    """An ``HttpSender`` whose exchanges end after ``timeout_ms`` and ``max_bytes``."""

    def __init__(self, api: _Api, *, timeout_ms: int, max_bytes: int) -> None:
        self._api = api
        self.timeout_ms = timeout_ms
        self.max_bytes = max_bytes

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        exchange = run_in_background(self._exchange, method, url, headers, body)
        expired = False

        def expire() -> None:
            nonlocal expired
            if not exchange.called:
                expired = True
                # The waiting request resumes in its own log context, not in the timer's.
                with PreserveLoggingContext():
                    exchange.cancel()

        timer = self._api.delayed_background_call(self.timeout_ms, expire, desc="usir_http_timeout")
        try:
            return await make_deferred_yieldable(exchange)
        except Exception:
            if expired:
                raise HttpTimeout(f"no answer within {self.timeout_ms} ms") from None
            raise
        finally:
            if timer.active():
                timer.cancel()

    async def _exchange(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        response = await self._api.http_client.request(
            method,
            url,
            data=body,
            headers=Headers({k.encode(): [v.encode()] for k, v in headers.items()}),
        )
        buffer = io.BytesIO()
        try:
            # read_body_with_max_size fails once the body reaches the limit.
            await make_deferred_yieldable(
                read_body_with_max_size(response, buffer, self.max_bytes + 1)
            )
        except BodyExceededMaxSize:
            raise ResponseTooLarge(f"answer over {self.max_bytes} bytes") from None
        return HttpResponse(response.code, buffer.getvalue())
