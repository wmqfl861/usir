# SPDX-License-Identifier: AGPL-3.0-only
"""Reports find their way to the other server while requests and answers get lost, either
server restarts, and one blocks the other, if only the network works for some minutes of
their hour. Walks at random; ``USIR_WALKS`` makes it take more of them than usual."""

from __future__ import annotations

import itertools
import os
import random
from dataclasses import dataclass
from typing import Any

import pytest
from wp10_handover_fakes import servers
from wp10_report_fakes import DM_CAROL, HERE, OPEN, THERE, community, dm, megolm, report_body, room

from usir_synapse.common.testing import resolve
from usir_synapse.governance.handover import (
    ANNOUNCE_PATH,
    FIRST_RETRY_MS,
    MAX_RETRY_MS,
    PICKUP_WAIT_MS,
    TASK_INTERVAL_MS,
    TTL_MS,
    PeerError,
)
from usir_synapse.governance.reports import REPORTS_PER_DAY

STEPS = 60
#: The longest that it takes to be told again, once the network works.
ENOUGH_MS = max(MAX_RETRY_MS, PICKUP_WAIT_MS) + 2 * TASK_INTERVAL_MS
#: One every ten minutes, and while requests get lost those that double their pauses.
MOST_ANNOUNCEMENTS = TTL_MS // PICKUP_WAIT_MS + 6


@dataclass
class Sent:
    """A report, and what it went through."""

    since_ms: int
    #: The longest time within its hour that the network worked without a break.
    calm_ms: int = 0
    announced: int = 0
    #: It was blocked at some time: nothing has to come of it then.
    blocked: bool = False
    #: The details went out, and did not arrive: a token works once.
    lost: bool = False


class Walk:
    def __init__(self, seed: int) -> None:
        self.random = random.Random(seed)  # noqa: S311 - dice, not secrets
        self.hs1, self.hs2, self.network, _ = servers()
        for world in (self.hs1, self.hs2):
            resolve(world.module.ctx.tunables.update({REPORTS_PER_DAY: 1000}))
        self.sent: dict[str, Sent] = {}
        self.numbers = itertools.count()
        self.blocked = False
        #: How many of the requests to a server fail; some of those get there all the same.
        self.failing = {HERE: 0.0, THERE: 0.0}
        self.calm_since: int | None = 0
        self._post = self.network.post
        self.network.post = self.post  # type: ignore[method-assign]

    async def post(self, origin: str, to: str, path: str, body: dict[str, Any]) -> dict[str, Any]:
        sent = self.sent.get(body.get("report_id") or path.split("/")[-2])
        if sent is not None and path == ANNOUNCE_PATH:
            sent.announced += 1
        luck = self.random.random()
        if luck < self.failing[to] * 0.8:
            raise PeerError(None)
        answer = await self._post(origin, to, path, body)
        if luck < self.failing[to]:
            if sent is not None and path != ANNOUNCE_PATH:
                sent.lost = True
            raise PeerError(None)
        return answer

    # -- what happens ------------------------------------------------------------------

    def report(self) -> None:
        about = self.random.choice(
            [(dm(), room(DM_CAROL, "$carol")), (community(), megolm("$a3"), room(OPEN, "$spam"))]
        )
        # Each one is another: the same report is taken once.
        status, answer = self.hs1.report(report_body(*about, comment=str(next(self.numbers))))
        assert status == 200
        if any(r.get("server_name") == THERE for r in answer["recipients"]):
            now = self.hs1.api.clock.now_ms
            self.sent[answer["report_id"]] = Sent(now, blocked=self.blocked)

    def weather(self) -> None:
        if self.random.random() < 0.5:
            self.failing = {HERE: 0.0, THERE: 0.0}
        else:
            self.failing = {name: self.random.choice([0.0, 0.5, 1.0]) for name in (HERE, THERE)}

    def restart(self) -> None:
        if self.random.random() < 0.5:
            self.hs1.governance.handovers._pending.clear()
        else:
            self.hs2.governance.inbound._waiting.clear()

    def block(self) -> None:
        self.blocked = not self.blocked
        servers = self.hs1.governance.blocked
        resolve(servers.put(THERE, None, 1) if self.blocked else servers.delete(THERE))
        for sent in self.sent.values():
            sent.blocked |= self.blocked

    def tick(self) -> None:
        """Half a minute passes, and both servers do what is due."""
        calm = not any(self.failing.values()) and not self.blocked
        for world in (self.hs1, self.hs2):
            world.api.clock.advance(TASK_INTERVAL_MS)
        resolve(self.hs1.governance.handovers.run())
        self.network.settle()
        now = self.hs1.api.clock.now_ms
        self.calm_since = (self.calm_since or now - TASK_INTERVAL_MS) if calm else None
        for sent in self.sent.values():
            if calm and self.calm_since and now < sent.since_ms + TTL_MS:
                sent.calm_ms = max(sent.calm_ms, now - max(self.calm_since, sent.since_ms))

    # -- what has to be so -------------------------------------------------------------

    def look(self) -> None:
        for report_id, sent in self.sent.items():
            there = resolve(self.hs2.governance.reports.store.has_source(HERE, report_id))
            [state] = [
                entry["state"]
                for entry in resolve(self.hs1.governance.handovers.handed_over(report_id))
                if entry["server_name"] == THERE
            ]
            assert (state == "picked_up") is (there or sent.lost), sent
            if sent.calm_ms >= ENOUGH_MS and not sent.blocked:
                assert state == "picked_up", sent
            assert sent.announced <= MOST_ANNOUNCEMENTS, sent

    def run(self) -> None:
        happens = [self.report] * 5 + [self.weather] * 4 + [self.restart] * 2 + [self.block]
        for _ in range(STEPS):
            self.random.choice(happens)()
            for _ in range(self.random.choice([1, 2, 5, 20])):
                self.tick()
            self.look()


@pytest.mark.parametrize("seed", range(int(os.environ.get("USIR_WALKS", "20"))))
def test_a_report_arrives_if_only_the_network_works_for_some_minutes(seed: int) -> None:
    assert FIRST_RETRY_MS <= TASK_INTERVAL_MS  # what is due again is due at a tick
    Walk(seed).run()
