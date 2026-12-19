#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""A link between two network namespaces that delays every frame.

The kernel of the development container has no netem, so lab.sh builds an
access link with delay as two TAP devices, one in each namespace, and this
process passes the Ethernet frames between them, each after DELAY_MS. The
delay is the same for every frame, so the order stays as it was sent.

    delaylink.py NS_A DEV_A NS_B DEV_B DELAY_MS

Prints "ready" once both devices exist; lab.sh then configures them. The
devices go away with the process.
"""

import fcntl
import heapq
import os
import select
import struct
import sys
import time

TUNSETIFF = 0x400454CA
IFF_TAP = 0x0002
IFF_NO_PI = 0x1000


def tap_in(namespace: str, name: str) -> int:
    """A new TAP device `name` in `namespace`, and its file descriptor."""
    with open(f"/run/netns/{namespace}") as handle:
        os.setns(handle.fileno(), os.CLONE_NEWNET)
    fd = os.open("/dev/net/tun", os.O_RDWR | os.O_NONBLOCK)
    fcntl.ioctl(fd, TUNSETIFF, struct.pack("16sH", name.encode(), IFF_TAP | IFF_NO_PI))
    return fd


def main() -> None:
    ns_a, dev_a, ns_b, dev_b, delay_ms = sys.argv[1:6]
    delay = int(delay_ms) / 1000
    a = tap_in(ns_a, dev_a)
    b = tap_in(ns_b, dev_b)
    other = {a: b, b: a}
    print("ready", flush=True)
    queue: list[tuple[float, int, int, bytes]] = []
    sequence = 0
    while True:
        timeout = max(0.0, queue[0][0] - time.monotonic()) if queue else None
        readable, _, _ = select.select([a, b], [], [], timeout)
        now = time.monotonic()
        for fd in readable:
            while True:
                try:
                    frame = os.read(fd, 65536)
                except BlockingIOError:
                    break
                heapq.heappush(queue, (now + delay, sequence, other[fd], frame))
                sequence += 1
        now = time.monotonic()
        while queue and queue[0][0] <= now:
            _, _, fd, frame = heapq.heappop(queue)
            try:
                os.write(fd, frame)
            except OSError:
                pass  # the device is down: the frame is lost, as on a wire


if __name__ == "__main__":
    main()
