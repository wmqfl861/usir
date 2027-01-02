#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""A link between two network namespaces that delays every frame, and that
can be a bad one.

The kernel of the development container has no netem, so lab.sh builds an
access link with delay as two TAP devices, one in each namespace, and this
process passes the Ethernet frames between them, each after DELAY_MS. No
frame overtakes another one, unless it may.

    delaylink.py NS_A DEV_A NS_B DEV_B DELAY_MS [CONTROL]

CONTROL is a file with words that make the link worse, both ways alike. It is
read again ten times a second, so a link can change while it runs:

    loss=N     N percent of the frames are lost
    jitter=N   a frame takes up to N milliseconds longer
    reorder=1  and then may overtake others
    rate=N     N kilobits a second; what would have to wait for longer than
               half a second is lost, as in a full router
    down=1     nothing gets through

Prints "ready" once both devices exist; lab.sh then configures them. The
devices go away with the process.
"""

import fcntl
import heapq
import os
import random
import select
import struct
import sys
import time

TUNSETIFF = 0x400454CA
IFF_TAP = 0x0002
IFF_NO_PI = 0x1000

LONGEST_QUEUE = 0.5


def tap_in(namespace: str, name: str) -> int:
    """A new TAP device `name` in `namespace`, and its file descriptor."""
    with open(f"/run/netns/{namespace}") as handle:
        os.setns(handle.fileno(), os.CLONE_NEWNET)
    fd = os.open("/dev/net/tun", os.O_RDWR | os.O_NONBLOCK)
    fcntl.ioctl(fd, TUNSETIFF, struct.pack("16sH", name.encode(), IFF_TAP | IFF_NO_PI))
    return fd


def condition(control: str) -> dict[str, float]:
    """What the control file says now."""
    try:
        with open(control) as file:
            words = file.read().split()
    except OSError:
        return {}
    return {name: float(value) for name, _, value in (word.partition("=") for word in words)}


def main() -> None:
    ns_a, dev_a, ns_b, dev_b, delay_ms = sys.argv[1:6]
    control = sys.argv[6] if len(sys.argv) > 6 else ""
    delay = int(delay_ms) / 1000
    a = tap_in(ns_a, dev_a)
    b = tap_in(ns_b, dev_b)
    other = {a: b, b: a}
    print("ready", flush=True)
    queue: list[tuple[float, int, int, bytes]] = []
    sequence = 0
    state: dict[str, float] = {}
    read_at = 0.0
    # For each way: until when the link is busy with what it took, and when the
    # last frame arrives.
    busy = {a: 0.0, b: 0.0}
    last = {a: 0.0, b: 0.0}
    while True:
        timeout = max(0.0, queue[0][0] - time.monotonic()) if queue else None
        readable, _, _ = select.select([a, b], [], [], timeout)
        now = time.monotonic()
        if control and now - read_at >= 0.1:
            state, read_at = condition(control), now
        for fd in readable:
            while True:
                try:
                    frame = os.read(fd, 65536)
                except BlockingIOError:
                    break
                if state.get("down") or random.random() * 100 < state.get("loss", 0):
                    continue
                due = now
                if rate := state.get("rate"):
                    due = max(now, busy[fd])
                    if due - now > LONGEST_QUEUE:
                        continue
                    due = busy[fd] = due + len(frame) * 8 / (rate * 1000)
                due += delay + random.random() * state.get("jitter", 0) / 1000
                if not state.get("reorder"):
                    due = last[fd] = max(due, last[fd])
                heapq.heappush(queue, (due, sequence, other[fd], frame))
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
