# SPDX-License-Identifier: AGPL-3.0-only
"""Reports find their way to the other server whatever happens on it: requests and answers
get lost, either server restarts or is away for days, the other one has no room to keep a
report, and one blocks the other. Walks at random through some weeks; ``USIR_WALKS`` makes
it take more of them than usual."""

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
    CHECKS_MS,
    EAGER_MS,
    FIRST_RETRY_MS,
    HAND_OVER_MS,
    MAX_RETRY_MS,
    PICKUP_WAIT_MS,
    SLOW_MS,
    TASK_INTERVAL_MS,
    PeerError,
)
from usir_synapse.governance.reports import REPORTS_PER_DAY

STEPS = 50
MINUTE_MS = 60 * 1000
HOUR_MS = 60 * MINUTE_MS
DAY_MS = 24 * HOUR_MS
#: How long it takes until something else happens.
WAITS_MS = [TASK_INTERVAL_MS, 3 * MINUTE_MS, 15 * MINUTE_MS, 15 * MINUTE_MS, 2 * HOUR_MS, DAY_MS]
#: What a run of the task adds to a pause: the next one after it, and the one after that
#: when another report went first.
RUNS_MS = 2 * TASK_INTERVAL_MS
#: The longest that a report waits to be announced again, in its first hour and later.
EAGER_ENOUGH_MS = max(MAX_RETRY_MS, PICKUP_WAIT_MS) + RUNS_MS
ENOUGH_MS = SLOW_MS + RUNS_MS
#: And once it was picked up in vain.
ARRIVED_MS = max(CHECKS_MS) + RUNS_MS
MOST_PICKUPS = len(CHECKS_MS) + 1
#: In the first hour one every ten minutes, and while requests get lost those that double
#: their pauses; then one an hour, and after each pickup the pauses begin anew.
MOST_ANNOUNCEMENTS = EAGER_MS // PICKUP_WAIT_MS + HAND_OVER_MS // SLOW_MS + 6


@dataclass
class Sent:
    """A report, and what it went through."""

    since_ms: int
    #: The longest time that all was well without a break: within its first hour, and while
    #: it is offered.
    eager_calm_ms: int = 0
    calm_ms: int = 0
    announced: int = 0
    #: How often the details went out.
    given: int = 0
    #: It was blocked at some time: nothing has to come of it then.
    blocked: bool = False


class Walk:
    def __init__(self, seed: int) -> None:
        self.random = random.Random(seed)  # noqa: S311 - dice, not secrets
        self.hs1, self.hs2, self.network, _ = servers()
        for world in (self.hs1, self.hs2):
            resolve(world.module.ctx.tunables.update({REPORTS_PER_DAY: 1000}))
        self.sent: dict[str, Sent] = {}
        self.numbers = itertools.count()
        self.happens = [self.report] * 5 + [self.weather] * 4 + [self.restart] * 2
        if seed % 4 == 0:  # nothing can be said of the reports of that time
            self.happens.append(self.block)
        self.blocked = False
        #: How many of the requests to a server fail; some of those get there all the same.
        self.failing = {HERE: 0.0, THERE: 0.0}
        #: The other server has no room to keep anything.
        self.full = False
        self.calm_since: int | None = self.now
        self._post = self.network.post
        self.network.post = self.post  # type: ignore[method-assign]
        self._insert = self.hs2.governance.reports.store.insert_inbound
        self.hs2.governance.reports.store.insert_inbound = self.insert  # type: ignore[method-assign]

    @property
    def now(self) -> int:
        return int(self.hs1.api.clock.now_ms)

    async def post(self, origin: str, to: str, path: str, body: dict[str, Any]) -> dict[str, Any]:
        report_id = body.get("report_id") or path.split("/")[-2]
        sent = self.sent.get(report_id)
        if sent is not None and path == ANNOUNCE_PATH:
            sent.announced += 1
        luck = self.random.random()
        if luck < self.failing[to] * 0.8:
            raise PeerError(None)
        if path != ANNOUNCE_PATH:
            assert not self.there(report_id), "fetched once more"
        answer = await self._post(origin, to, path, body)
        if sent is not None and path != ANNOUNCE_PATH:
            sent.given += 1
        if luck < self.failing[to]:
            raise PeerError(None)
        return answer

    async def insert(self, report: Any) -> bool:
        if self.full:
            raise OSError("no space left on device")
        return await self._insert(report)

    def there(self, report_id: str) -> bool:
        return bool(resolve(self.hs2.governance.reports.store.has_source(HERE, report_id)))

    # -- what happens ------------------------------------------------------------------

    def report(self) -> None:
        about = self.random.choice(
            [(dm(), room(DM_CAROL, "$carol")), (community(), megolm("$a3"), room(OPEN, "$spam"))]
        )
        # Each one is another: the same report is taken once.
        status, answer = self.hs1.report(report_body(*about, comment=str(next(self.numbers))))
        assert status == 200
        if any(r.get("server_name") == THERE for r in answer["recipients"]):
            self.sent[answer["report_id"]] = Sent(self.now, blocked=self.blocked)

    def weather(self) -> None:
        self.full = self.random.random() < 0.2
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

    def pass_time(self, ms: int) -> None:
        """Both servers do what is due every half minute. What does nothing in between, as
        nothing is due, is left out."""
        end = self.now + ms
        while self.now < end:
            due = resolve(self.hs1.api.run_db_interaction("next", _next_due_txn, self.now))
            at = min(end, self.now + TASK_INTERVAL_MS if due is None else max(due, self.now + 1))
            self.run_at(end if due is None else at)

    def run_at(self, at: int) -> None:
        """The next run of the task that is not before ``at``."""
        runs = max(1, -(-(at - self.now) // TASK_INTERVAL_MS))
        for world in (self.hs1, self.hs2):
            world.api.clock.advance(runs * TASK_INTERVAL_MS)
        resolve(self.hs1.governance.handovers.run())
        self.network.settle()
        calm = not any(self.failing.values()) and not self.blocked and not self.full
        if not calm:
            self.calm_since = None
            return
        if self.calm_since is None:
            self.calm_since = self.now
        for sent in self.sent.values():
            calm_ms = self.now - max(self.calm_since, sent.since_ms)
            if self.now < sent.since_ms + EAGER_MS:
                sent.eager_calm_ms = max(sent.eager_calm_ms, calm_ms)
            if self.now < sent.since_ms + HAND_OVER_MS:
                sent.calm_ms = max(sent.calm_ms, calm_ms)

    # -- what has to be so -------------------------------------------------------------

    def look(self) -> None:
        for report_id, sent in self.sent.items():
            there = self.there(report_id)
            [state] = [
                entry["state"]
                for entry in resolve(self.hs1.governance.handovers.handed_over(report_id))
                if entry["server_name"] == THERE
            ]
            assert (state == "picked_up") is (sent.given > 0), sent
            assert sent.given <= MOST_PICKUPS and sent.announced <= MOST_ANNOUNCEMENTS, sent
            if sent.blocked:
                continue
            assert state != "refused", sent
            if sent.eager_calm_ms >= EAGER_ENOUGH_MS or sent.calm_ms >= ENOUGH_MS:
                assert state == "picked_up", sent
            if sent.calm_ms >= ARRIVED_MS:
                assert there or sent.given == MOST_PICKUPS, sent

    def run(self) -> None:
        for _ in range(STEPS):
            self.random.choice(self.happens)()
            self.pass_time(self.random.choice(WAITS_MS))
            self.look()


def _next_due_txn(txn: Any, now_ms: int) -> int | None:
    txn.execute(
        "SELECT MIN(next_try_ts) FROM usir_governance_handovers WHERE created_ts > ?",
        (now_ms - HAND_OVER_MS,),
    )
    return txn.fetchone()[0]


@pytest.mark.parametrize("seed", range(int(os.environ.get("USIR_WALKS", "20"))))
def test_a_report_arrives_if_all_is_well_for_long_enough(seed: int) -> None:
    assert FIRST_RETRY_MS <= TASK_INTERVAL_MS  # what is due again is due at a run
    Walk(seed).run()
