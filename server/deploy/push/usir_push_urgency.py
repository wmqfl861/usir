# SPDX-License-Identifier: AGPL-3.0-only
"""Web push that asks the push service to deliver at once (ADR 0027).

Android with Google's push service holds a push back until the phone next wakes unless it
is marked Urgency: high. Sygnal's web push pushkin only ever writes low or normal. The two
Android app IDs — ``<app>.android`` (Google's push service, reached as web push) and
``<app>.unifiedpush`` — use this pushkin instead, so every push asks for high and the
priority the server wrote is not consulted. sygnal.yaml names the class.

It restates the one method of Sygnal that writes the header, with that header changed.
Recheck it against the gateway image whenever the image is bumped (ADR 0012, ADR 0027).
"""

from __future__ import annotations

from io import BytesIO
from typing import TYPE_CHECKING, Any

from sygnal.webpushpushkin import HttpDelayedRequest, HttpRequestFactory, WebpushPushkin
from twisted.web.client import FileBodyProducer
from twisted.web.http_headers import Headers

if TYPE_CHECKING:
    from pywebpush import CaseInsensitiveDict
    from sygnal.helper.proxy.proxyagent_twisted import ProxyAgent
    from sygnal.sygnal import Sygnal
    from twisted.internet import defer
    from twisted.web.iweb import IResponse


class _HighUrgencyRequest(HttpDelayedRequest):
    """Sygnal's delayed request, but every push is marked Urgency: high.

    Mirrors sygnal.webpushpushkin.HttpDelayedRequest.execute from the pinned gateway
    image, with the one header changed.
    """

    def execute(
        self, http_agent: ProxyAgent, low_priority: bool, topic: bytes
    ) -> defer.Deferred[IResponse]:
        body_producer = FileBodyProducer(BytesIO(self.data))
        headers = {
            b"User-Agent": ["sygnal"],
            b"Content-Encoding": [self.vapid_headers["content-encoding"]],
            b"Authorization": [self.vapid_headers["authorization"]],
            b"TTL": [self.vapid_headers["ttl"]],
            b"Urgency": ["high"],
        }
        if topic:
            headers[b"Topic"] = [topic]
        return http_agent.request(
            b"POST",
            self.endpoint.encode(),
            headers=Headers(headers),
            bodyProducer=body_producer,
        )


class _HighUrgencyRequestFactory(HttpRequestFactory):
    """Hands pywebpush a request that writes Urgency: high."""

    def post(
        self,
        endpoint: str,
        data: bytes,
        headers: CaseInsensitiveDict,
        timeout: int,
    ) -> _HighUrgencyRequest:
        return _HighUrgencyRequest(endpoint, data, headers)


class HighUrgencyWebpushPushkin(WebpushPushkin):
    """A web push pushkin whose pushes all ask for Urgency: high; see the module docstring."""

    def __init__(self, name: str, sygnal: Sygnal, config: dict[str, Any]) -> None:
        super().__init__(name, sygnal, config)
        self.http_request_factory = _HighUrgencyRequestFactory()
