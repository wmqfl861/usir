# SPDX-License-Identifier: AGPL-3.0-only
"""What the ingress proxy asks before it passes a federation request on (ADR 0004).

The proxy first sends the headers of every request under ``/_matrix/federation/`` here,
without the body (Caddy's ``forward_auth``). 200 lets the request go on to Synapse. 403
USIR_GOVERNANCE_SERVER_BLOCKED, for a request that a server on the block list sent, goes
back to that server as it is.

A server names itself in the ``X-Matrix`` authorization header. The signature in it is
not checked here: a blocked server that gives its own name is refused by this check, and
one that gives another server's name is refused by Synapse, which checks the signature
next. Synapse's own parser reads the header, so both see the same name. A request with
several such headers is refused when any of them names a blocked server; Synapse goes by
the last one. A request without the header, or with one that cannot be read, passes:
Synapse itself answers the few endpoints that need no signature and refuses the rest.

Only the block list counts, not whether the other server runs the U社 module: that is a
compatibility choice, and its probe can be wrong for a while. The answer comes from
memory. It tells no more than the refusal of the request itself would, so nothing
depends on keeping this path from the outside; the proxy does not pass it on anyway.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable
from typing import TYPE_CHECKING, Any

# The parser is not part of the module API; it is pinned together with Synapse
# (requirements-dev.txt).
from synapse.federation.transport.server._base import AuthenticationError, _parse_auth_header
from synapse.module_api import DirectServeJsonResource, SynapseRequest

from usir_synapse.common.error_codes import USIR_GOVERNANCE_SERVER_BLOCKED
from usir_synapse.common.errors import UsirError

if TYPE_CHECKING:
    from usir_synapse.common.router import Gate

#: Named in the proxy's configuration.
PATH = "/_usir/internal/v1/federation_check"
_SCHEME = b"X-Matrix"


def origins(authorization: Iterable[bytes]) -> list[str]:
    """The servers these ``Authorization`` headers name, as Synapse reads them."""
    found = []
    for header in authorization:
        if not header.startswith(_SCHEME):
            continue
        try:
            found.append(_parse_auth_header(header)[0])
        except AuthenticationError:
            continue  # Synapse refuses the whole request for it.
    return found


class FederationCheck(DirectServeJsonResource):
    isLeaf = True

    def __init__(self, gate: Gate, is_blocked: Callable[[str], bool]) -> None:
        super().__init__()
        self._gate = gate
        self._is_blocked = is_blocked

    async def _async_render_GET(self, request: SynapseRequest) -> tuple[int, dict[str, Any]]:
        # The list is read while the module starts; until then nobody passes.
        await self._gate.wait()
        headers = request.requestHeaders.getRawHeaders(b"Authorization") or []
        if any(self._is_blocked(origin) for origin in origins(headers)):
            raise UsirError(USIR_GOVERNANCE_SERVER_BLOCKED)
        return 200, {}
