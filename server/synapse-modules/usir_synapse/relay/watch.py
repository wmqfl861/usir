# SPDX-License-Identifier: AGPL-3.0-only
"""Whether the relay answers, and whether what it relays is counted (R10-11).

Two phones that cannot reach each other, or one of whose people hides their IP address, send
a private chat through the relay. Once it has stopped, the app sends it through the server
instead, and what must not go there waits on the phone. Nobody can tell from that that it is
the relay, and coturn keeps no log here, for it would hold the addresses of phones.

So this server asks it now and then, on this machine, what a phone asks it first of all: which
address it is seen under (STUN, RFC 8489). That takes no credentials, relays nothing and counts
for nobody. It says nothing of the way from the phones to it, such as a firewall in between.

Without its reports, which come by way of the statistics (``traffic``), it works as ever, but
nothing holds back who uses it more than an account may in a day. So these belong to it here.
"""

from __future__ import annotations

import re
import secrets
import socket
import struct
from collections.abc import Awaitable, Callable, Sequence
from typing import Any

from usir_synapse.common.deliveries import CONNECT, REPORTS, Outbox, Service
from usir_synapse.relay.traffic import StatsListener

_UDP_URI_RE = re.compile(r"turn:(\[[^]?]+\]|[^][:?]+)(:(?P<port>[0-9]{1,5}))?(\?transport=udp)?")
#: Where a TURN URI names no port (RFC 7065).
_DEFAULT_PORT = 3478
_BINDING_REQUEST, _BINDING_SUCCESS, _MAGIC_COOKIE = 0x0001, 0x0101, 0x2112A442
#: How long it waits for an answer before it asks once more: a datagram may be lost.
WAITS_S = (0.5, 1.0, 2.0)


def udp_port(uris: Sequence[str]) -> int | None:
    """Where the relay listens for datagrams, as the phones are told. None: nowhere."""
    found = (_UDP_URI_RE.fullmatch(uri) for uri in uris)
    return next((int(uri["port"] or _DEFAULT_PORT) for uri in found if uri is not None), None)


def ask_for_address(host: str, port: int) -> None:
    """Asks the relay under which address it sees this server. Raises ``OSError`` without an
    answer. Blocking: run it in a thread."""
    request = struct.pack("!HHI", _BINDING_REQUEST, 0, _MAGIC_COOKIE) + secrets.token_bytes(12)
    success = struct.pack("!H", _BINDING_SUCCESS)
    family, kind, protocol, _, address = socket.getaddrinfo(host, port, type=socket.SOCK_DGRAM)[0]
    with socket.socket(family, kind, protocol) as sock:
        sock.connect(address)
        for wait_s in WAITS_S:
            sock.settimeout(wait_s)
            sock.send(request)
            try:
                answer = sock.recv(2048)
            except TimeoutError:
                continue
            if answer[:2] == success and answer[4:20] == request[4:]:
                return
    raise TimeoutError


def watch(
    host: str,
    port: int,
    listener: StatsListener,
    in_thread: Callable[..., Awaitable[Any]],
    clock_ms: Callable[[], int],
) -> Service:
    asked = Outbox(clock_ms)

    async def ask() -> None:
        try:
            await in_thread(ask_for_address, host, port)
        except OSError as e:
            asked.failed(CONNECT, type(e).__name__)
            return
        if listener.connected.is_set():
            asked.taken()
        else:
            asked.failed(
                REPORTS, re.sub(r"[^A-Za-z0-9_ ]", "", listener.failure)[:64] or "none yet"
            )

    return Service(asked, ask)
