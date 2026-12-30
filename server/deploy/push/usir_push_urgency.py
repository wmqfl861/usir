# SPDX-License-Identifier: AGPL-3.0-only
"""Web push that asks the push service to deliver at once (ADR 0027), and that says so when
the push service does not take a push (ADR 0012).

Android with Google's push service holds a push back until the phone next wakes unless it
is marked Urgency: high. Sygnal's web push pushkin only ever writes low or normal. The two
Android app IDs — ``<app>.android`` (Google's push service, reached as web push) and
``<app>.unifiedpush`` — use this pushkin instead, so every push asks for high and the
priority the server wrote is not consulted. sygnal.yaml names the class.

When a push service is busy, has a fault or refuses the gateway's key, Sygnal's pushkin
drops the push and answers the homeserver as if it had been delivered. Here it answers 502,
as it does for Apple: the homeserver then tries again for up to a day, and can tell its
operator that nothing gets through to such phones (usir_synapse/governance/pushes.py).

Two methods of Sygnal are behind this: ``HttpDelayedRequest.execute``, restated here with the
one header changed, and ``WebpushPushkin._handle_response``, whose answer is used here (true
for 404 and 410, false for everything else, a failure included). Recheck both against the
gateway image whenever the image is bumped (ADR 0012, ADR 0027).
"""

from __future__ import annotations

from io import BytesIO
from typing import TYPE_CHECKING, Any

from sygnal.exceptions import NotificationDispatchException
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
    """A web push pushkin whose pushes all ask for Urgency: high, and fail when the push
    service does not take them; see the module docstring."""

    def __init__(self, name: str, sygnal: Sygnal, config: dict[str, Any]) -> None:
        super().__init__(name, sygnal, config)
        self.http_request_factory = _HighUrgencyRequestFactory()

    def _handle_response(
        self, response: IResponse, response_text: str, pushkey: str, endpoint_domain: str
    ) -> bool:
        """Whether the phone has ended its subscription (404 and 410), as Sygnal says. What is
        neither that nor a success has not been delivered."""
        ended: bool = super()._handle_response(response, response_text, pushkey, endpoint_domain)
        if not ended and not 200 <= response.code < 300:
            raise NotificationDispatchException(str(response.code))
        return ended
