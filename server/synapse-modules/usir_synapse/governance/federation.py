# SPDX-License-Identifier: AGPL-3.0-only
"""Reading another server's JSON answer with a size limit.

Synapse's federation client buffers a whole answer into memory before it is parsed,
up to ``ByteParser.MAX_RESPONSE_SIZE`` (100 MiB), on the main reactor, and then builds
the Python objects for all of it (where a few MiB of JSON can become a few hundred MB
of objects). The answers governance reads from other servers are either tiny (a
``/version`` dict, a wake, the ``{"v": 1}`` of an announcement) or bounded by the
contract (a handed-over report, at most a few MiB). A peer that answers with more is
not telling the truth about these endpoints, so each read here gets its own limit and
an answer over it counts as no answer: the caller drops it.

``get`` passes the limit straight to ``get_json``'s ``parser`` argument, which Synapse
offers for exactly this. ``post_json`` takes no such argument, so ``post`` runs the
same steps ``post_json`` runs (send the request, then read the response through a
capped parser). Both raise what ``get_json``/``post_json`` raise: ``HttpResponseException``
for an error status, and ``RequestSendFailed`` for 429, 5xx, no answer, and an answer
over the limit (``BodyExceededMaxSize``, which Synapse turns into a non-retryable
``RequestSendFailed``).

The federation client is not part of the stable module API (see
``governance.federation_version_fetcher``); it is pinned together with Synapse
(requirements-dev.txt) and the unit tests exercise these calls. A shared home in
``common`` would let WP2's previews and reachability checks use it too; kept in
governance for now (its first user).
"""

from __future__ import annotations

from typing import Any

# Not part of the stable module API; pinned with Synapse, see the module docstring.
from synapse.http.matrixfederationclient import (
    JsonParser,
    MatrixFederationRequest,
    _handle_response,
)

#: A /version or wake answer is a small object; this is far above either.
SMALL_ANSWER_BYTES = 64 * 1024


class CappedJsonParser(JsonParser):
    """``JsonParser`` (the answer must be a JSON object) that accepts at most
    ``max_bytes``; a longer body makes the read fail before it is all in memory."""

    def __init__(self, max_bytes: int) -> None:
        super().__init__()
        self.MAX_RESPONSE_SIZE = max_bytes


async def get(api: Any, destination: str, path: str, *, timeout_ms: int, max_bytes: int) -> Any:
    """``GET`` through Synapse's federation client, reading at most ``max_bytes``."""
    client = api._hs.get_federation_http_client()
    return await client.get_json(
        destination,
        path,
        timeout=timeout_ms,
        ignore_backoff=True,
        parser=CappedJsonParser(max_bytes),
    )


async def post(
    api: Any, destination: str, path: str, body: dict[str, Any], *, timeout_ms: int, max_bytes: int
) -> Any:
    """``POST`` through Synapse's federation client, reading at most ``max_bytes``.

    The same steps as ``post_json``, with a capped parser: ``post_json`` itself takes
    no parser, so an answer to it would be read up to the 100 MiB default."""
    client = api._hs.get_federation_http_client()
    request = MatrixFederationRequest(method="POST", destination=destination, path=path, json=body)
    start_ms = client.clock.time_msec()
    response = await client._send_request(request, timeout=timeout_ms, ignore_backoff=True)
    return await _handle_response(
        client.clock,
        client.reactor,
        timeout_ms / 1000,
        request,
        response,
        start_ms,
        parser=CappedJsonParser(max_bytes),
    )
