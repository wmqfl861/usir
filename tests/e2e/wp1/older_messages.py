#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Whoever scrolls back gets every message, across the two development servers.

Older messages of a community on another server are fetched when somebody scrolls back
(``usir_synapse.common.older_messages`` and ``missed_messages``). Without the module's part
some of them stay out in three cases, and nobody can tell (issue 1423). All are played here,
and what the phones have at the end is compared with what was sent:

1. the first members of a community on hs2 scroll back at about the same time, while hs2 still
   fetches the older messages from hs1, a hundred at a time;
2. hs1 and hs2 cannot reach each other for a while, and people go on writing on both. Both
   servers are restarted before they can again, so neither knows any more what it still had
   to send: the other one gets the newest message and the few before it. Phones that were on
   all the time and phones that were off get the rest the way the app fills a gap: they page
   back from where the sync begins to where the last one ended;
3. the only member on hs2 leaves the community and comes back before their phone syncs again,
   and somebody on hs1 writes in between.

To keep the servers apart it stops both ingress proxies, which only the servers use to reach
each other, and starts them again at the end, also when a step fails; nothing else can use
the environment meanwhile. Fresh accounts each run; about a minute and a half.

Usage (the standard library is enough)::

    tools/dev/env.sh up
    python3 tests/e2e/wp1/older_messages.py
"""

from __future__ import annotations

import json
import secrets
import subprocess
import sys
import time
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from typing import Any

from dm_rules import COMPOSE, HS1, HS2, Account, E2EError, check, login, ok, q, wait_for

#: What the new members scroll through: hs2 has to ask for it four times.
OLD_MESSAGES = 330
CHANNELS = 2
#: How they do it: who, how many messages in a page, and how many seconds after the first.
#: The first one has two phones.
SCROLLING = (
    ("ben", 100, 0),
    ("ben", 100, 0.15),
    ("cleo", 50, 0.4),
    ("dan", 30, 0.8),
    ("eve", 20, 1.2),
)
#: What is written on each server while they are apart. A server asks for ten messages at
#: most when it sees that some are missing before a new one.
APART = {HS1: 60, HS2: 30}
SYNAPSE = ("hs1", "hs2")
#: How the app syncs and fills a gap (core/usir-matrix/src/client.rs).
TIMELINE = 20
GAP_PAGE = 50


class Phone:
    """What one device has of one channel."""

    def __init__(self, account: Account, channel: str) -> None:
        self.account, self.channel = account, channel
        self.since: str | None = None
        self.has: set[str] = set()

    def keep(self, events: list[dict[str, Any]]) -> None:
        self.has |= {e["content"]["body"] for e in events if e["type"] == "m.room.message"}

    def sync(self) -> dict[str, Any]:
        """One sync, and what it brought of the channel."""
        room = {
            "rooms": [self.channel],
            "timeline": {"limit": TIMELINE},
            "state": {"lazy_load_members": True},
        }
        path = f"/_matrix/client/v3/sync?filter={q(json.dumps({'room': room}))}"
        if self.since is not None:
            path += f"&since={q(self.since)}&timeout=1000"
        answer = self.account.must("GET", path)
        self.since = str(answer["next_batch"])
        joined = answer.get("rooms", {}).get("join", {}).get(self.channel, {})
        timeline: dict[str, Any] = joined.get("timeline", {})
        self.keep(timeline.get("events", []))
        return timeline

    def begin(self) -> str:
        """Syncs until the channel is there; returns where its older messages begin. For the
        first member on a server that may be a moment after the join."""
        what = f"the channel on the phone of {self.account.name}"
        return wait_for(what, lambda: self.sync().get("prev_batch"))

    def page_back(self, start: str, limit: int, end: str | None = None) -> None:
        """All pages before a position, down to another one or to the beginning."""
        page: str | None = start
        while page is not None:
            path = f"/_matrix/client/v3/rooms/{q(self.channel)}/messages"
            path += f"?dir=b&limit={limit}&from={q(page)}"
            if end is not None:
                path += f"&to={q(end)}"
            answer = self.account.must("GET", path)
            self.keep(answer["chunk"])
            page = answer.get("end")

    def catch_up(self) -> None:
        """One sync, and what it left out."""
        before = self.since
        timeline = self.sync()
        if timeline.get("limited") and before is not None:
            self.page_back(timeline["prev_batch"], GAP_PAGE, before)

    def wait_for(self, text: str) -> None:
        def arrived() -> bool | None:
            self.catch_up()
            return text in self.has or None

        wait_for(f"“{text}” on the phone of {self.account.name}", arrived, 90)

    def lacks(self, sent: set[str]) -> str | None:
        missing = sorted(sent - self.has, key=lambda text: (text.split()[0], int(text.split()[1])))
        if not missing:
            return None
        some = f"{missing[0]} … {missing[-1]}"
        return f"{self.account.name} lacks {len(missing)} of {len(sent)}: {some}"


def community(owner: Account, name: str) -> tuple[str, str]:
    """An open community; its space and its chat channel."""
    body = {"v": 1, "name": name, "join_mode": "open"}
    space = str(owner.must("POST", "/_usir/client/v1/communities", body)["space_id"])

    def channel() -> str | None:
        path = f"/_matrix/client/v3/rooms/{q(space)}/state/org.usir.community.status"
        status, answer = owner.call("GET", path)
        found: str | None = answer.get("channels", {}).get("general") if status == 200 else None
        return found

    return space, wait_for("the chat channel", channel)


def enter(member: Account, *rooms: str) -> None:
    for room_id in rooms:
        wait_for(
            f"{member.name} to join",
            lambda room_id=room_id: member.join(room_id, via=HS1)[0] == 200 or None,
        )


def write(member: Account, channel: str, *texts: str) -> set[str]:
    for text in texts:
        content = {"msgtype": "m.text", "body": text}
        status, answer = member.send(channel, "m.room.message", content)
        check(status == 200, f"{member.name} writes: {status} {answer}")
    return set(texts)


def scrolls_back(phone: Phone, limit: int, after: float) -> None:
    time.sleep(after)
    phone.page_back(phone.begin(), limit)


def all_at_once(suffix: str) -> None:
    owner = login(HS1, f"old-owner-{suffix}")
    for n in range(CHANNELS):
        space, channel = community(owner, "很久以前的消息")
        sent = write(owner, channel, *(f"old {i}" for i in range(OLD_MESSAGES)))
        members = {name: login(HS2, f"old-{name}{n}-{suffix}") for name, _, _ in SCROLLING}
        for member in members.values():
            enter(member, space, channel)
        phones = [Phone(members[name], channel) for name, _, _ in SCROLLING]
        with ThreadPoolExecutor(len(phones)) as pool:
            _, limits, starts = zip(*SCROLLING, strict=True)
            list(pool.map(scrolls_back, phones, limits, starts))
        lacking = [lack for phone in phones if (lack := phone.lacks(sent))]
        check(not lacking, f"scrolling back at the same time: {'; '.join(lacking)}")
    ok(f"five phones of hs2 scroll back at the same time, in {CHANNELS} channels: nothing missing")


def left_and_came_back(suffix: str) -> None:
    owner, member = login(HS1, f"back-owner-{suffix}"), login(HS2, f"back-member-{suffix}")
    space, channel = community(owner, "出去又回来")
    enter(member, space, channel)
    phone = Phone(member, channel)
    phone.begin()
    sent = write(owner, channel, "before 0")
    phone.wait_for("before 0")
    for room_id in (channel, space):
        member.must("POST", f"/_matrix/client/v3/rooms/{q(room_id)}/leave", {})
    sent |= write(owner, channel, "meanwhile 0")
    enter(member, space, channel)
    sent |= write(owner, channel, "after 0")
    phone.wait_for("after 0")
    lack = phone.lacks(sent)
    check(lack is None, f"coming back before the next sync: {lack}")
    ok("somebody leaves and comes back before their phone syncs again: nothing missing")


def compose(*command: str) -> None:
    result = subprocess.run(  # noqa: S603
        ["docker", "compose", "-f", str(COMPOSE), *command],  # noqa: S607
        capture_output=True,
        text=True,
        check=False,
        timeout=120,
    )
    check(result.returncode == 0, f"docker compose {command[0]}: {result.stderr[-500:]}")


@contextmanager
def apart(accounts: dict[str, Account]) -> Iterator[None]:
    """hs1 and hs2 cannot reach each other. Clients do not come through the ingress."""
    ingress = ("hs1-ingress", "hs2-ingress")
    compose("stop", "-t", "2", *ingress)
    try:
        yield
        compose("stop", "-t", "10", *SYNAPSE)
    finally:
        # The way in first: a server that finds no way to another one when it starts looks
        # for it again only minutes later.
        compose("start", *ingress)
        compose("start", *SYNAPSE)
    for account in accounts.values():
        wait_for(f"the server of {account.name}", lambda a=account: up(a), 90)
    # Each has given up on the other for some minutes by now, until it hears of it again.
    # A server always asks for a profile, whether it has given up or not.
    for asking, asked in ((HS1, HS2), (HS2, HS1)):
        path = f"/_matrix/client/v3/profile/{q(accounts[asked].user_id)}"
        wait_for(
            f"{asking} to reach {asked}",
            lambda path=path, a=accounts[asking]: a.call("GET", path)[0] == 200 or None,
        )


def up(account: Account) -> bool | None:
    try:
        return account.call("GET", "/_matrix/client/versions")[0] == 200 or None
    except OSError:
        return None


def apart_for_a_while(suffix: str) -> None:
    on = {server: login(server, f"apart-on-{suffix}") for server in (HS1, HS2)}
    off = {server: login(server, f"apart-off-{suffix}") for server in (HS1, HS2)}
    space, channel = community(on[HS1], "断开又接上")
    for member in (on[HS2], *off.values()):
        enter(member, space, channel)
    phones = {server: (Phone(on[server], channel), Phone(off[server], channel)) for server in on}
    write(on[HS1], channel, "before 0")
    for phone in (*phones[HS1], *phones[HS2]):
        phone.wait_for("before 0")
    sent = set()
    with apart(on):
        for server, count in APART.items():
            texts = [f"{server} {i}" for i in range(count)]
            sent |= write(on[server], channel, *texts)
            phones[server][0].wait_for(texts[-1])
    last = {server: write(on[server], channel, f"after-{server} 0") for server in on}
    for phone in (*phones[HS1], *phones[HS2]):
        for texts in last.values():
            phone.wait_for(*texts)
    lacking = [lack for each in phones.values() for p in each if (lack := p.lacks(sent))]
    check(not lacking, f"after the servers were apart: {'; '.join(lacking)}")
    written = " and ".join(f"{count} on {server.split('.')[0]}" for server, count in APART.items())
    ok(f"apart for a while, {written} written: phones that were on or off get all of them")


def main() -> int:
    suffix = secrets.token_hex(3)
    try:
        all_at_once(suffix)
        left_and_came_back(suffix)
        apart_for_a_while(suffix)
    except E2EError as e:
        print(f"FAIL {e}", flush=True)
        return 1
    print("nobody misses a message", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
