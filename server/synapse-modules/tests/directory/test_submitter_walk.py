# SPDX-License-Identifier: AGPL-3.0-only
"""The directory comes to show the communities as they are, and the owners to read so,
whatever went on meanwhile: changes while others are submitted, a directory that is down,
busy or slow, answers that get lost. Walks at random against a directory that does what
ours does; ``USIR_WALKS`` makes it take more of them than usual."""

from __future__ import annotations

import os
import random
from dataclasses import dataclass

import pytest
from wp10_directory_fakes import Answer, DirectoryRequest, Server, listing, said

from usir_synapse.common.testing import resolve
from usir_synapse.directory.listing import LISTING, NAME
from usir_synapse.directory.submitter import (
    BACKOFF_MIN_MS,
    DEBOUNCE_MS,
    RESUBMIT_JITTER_MS,
    RESUBMIT_MS,
)

SECOND_MS = 1000
MINUTE_MS = 60 * SECOND_MS
HOUR_MS = 60 * MINUTE_MS
DAY_MS = 24 * HOUR_MS

#: A change is submitted, and asked about once more: the directory had yet to pull.
SOON_MS = DEBOUNCE_MS + 2 * BACKOFF_MIN_MS + 2 * MINUTE_MS

#: What can be wrong with the directory for a while. "lost": it heard, and its answer does
#: not arrive. "later": it has yet to pull when it answers.
FAULTS = ["down", "busy", "error", "unreachable", "later", "lost", "lost"]


@dataclass
class Community:
    name: str
    listed: bool = False
    frozen: bool = False
    #: The directory's operators took it off.
    removed: bool = False
    #: It was open to the directory at some time; of the others the directory hears nothing.
    ever: bool = False

    @property
    def open(self) -> bool:
        return self.listed and not self.frozen


class Walk:
    def __init__(self, seed: int, *, calm: bool) -> None:
        """``calm``: the directory works all the time and takes nobody off. At most it has
        yet to pull when it answers, and has done so when it is asked again."""
        self.random = random.Random(seed)  # noqa: S311 - dice, not secrets
        self.calm = calm
        self.server = Server()
        self.submitter = self.server.directory.submitter
        assert self.submitter is not None
        self.submitter._jitter = random.Random(seed).randrange  # noqa: S311
        self.server.directory_service.answer("/v1/submit", self.submitted)
        self.server.directory_service.on_submit = self.meanwhile
        self.communities = {
            self.server.community(number, listed=False): Community(f"桌游俱乐部 {number}")
            for number in range(6)
        }
        self.renamed = 0
        self.fault: str | None = None
        #: How often something changes while a submission is on its way.
        self.restless = 0.0
        #: The directory: the names that it shows, whom it has yet to ask, and whose
        #: submission it answered before it did.
        self.shown: dict[str, str] = {}
        self.to_pull: list[str] = []
        self.put_off: set[str] = set()

    # -- the directory -----------------------------------------------------------------

    def pull(self, sid: str) -> None:
        community = self.communities[sid]
        if community.open and not community.removed:
            self.shown[sid] = community.name
        else:
            self.shown.pop(sid, None)

    def submitted(self, request: DirectoryRequest) -> Answer:
        sid = request.body["space_id"]
        community = self.communities[sid]
        assert community.ever, "the directory hears of a community that was never listed"
        fault = self.fault if self.random.random() < 0.8 else None
        if fault == "down":
            return ConnectionResetError()
        if fault == "busy":
            wait_ms = self.random.choice([SECOND_MS, 2 * MINUTE_MS, HOUR_MS])
            return 429, {"errcode": "M_LIMIT_EXCEEDED", "retry_after_ms": wait_ms}
        if fault == "error":
            return 500, {"errcode": "M_UNKNOWN"}
        if community.removed:
            return 403, {"errcode": "USIR_DIRECTORY_REJECTED", "reason": "removed"}
        if fault == "unreachable":
            return said("unreachable")
        if fault == "later" and not (self.calm and sid in self.put_off):
            self.to_pull.append(sid)
            self.put_off.add(sid)
            return 202, {"v": 1}
        self.put_off.discard(sid)
        self.pull(sid)
        if fault == "lost":
            return ConnectionResetError()
        return said("taken" if community.open else "not_listed")

    # -- what happens ------------------------------------------------------------------

    def change(self) -> None:
        sid, community = self.random.choice(list(self.communities.items()))
        what = self.random.choice(["list", "name", "name", "freeze", *["remove"] * (not self.calm)])
        if what == "name":
            self.renamed += 1
            community.name = f"改名 {self.renamed}"
            self.server.set_state(sid, NAME, {"name": community.name})
        elif what == "remove":
            row = self.server.submission(sid)
            if row is None or not row.listed:
                return  # the directory does not know it
            community.removed = not community.removed
            self.shown.pop(sid, None)
            if not community.removed:  # back: the directory asks by itself
                self.to_pull.append(sid)
        else:
            if what == "list":
                community.listed = not community.listed
            else:
                community.frozen = not community.frozen
            community.ever |= community.open
            if what == "list":
                self.server.set_state(sid, LISTING, listing(community.listed))
            else:
                self.server.freeze(sid, community.frozen)

    def meanwhile(self) -> None:
        if self.random.random() < self.restless:
            self.change()

    def wait(self, ms: int) -> None:
        """The time passes, with the minute's round whenever something is due."""
        clock, end = self.server.api.clock, self.server.api.clock.now_ms + ms
        for _ in range(3000):
            rows = [self.server.submission(sid) for sid in self.communities]
            due = [row.due_ts for row in rows if row is not None and row.due_ts is not None]
            calls = [call.due_ms for call in self.server.api.delayed_calls if call.active()]
            if due:
                round_ts = max(min(due), self.submitter._paused_until)
                calls.append(round_ts + MINUTE_MS // 2 if round_ts > clock.now_ms else 0)
            until = min([end, *(max(call, clock.now_ms + 1) for call in calls)])
            self.server.api.advance(until - clock.now_ms)
            if until < end:
                self.server.tick()
            for sid in self.to_pull:
                self.pull(sid)
            self.to_pull.clear()
            if until == end:
                return
        raise AssertionError("it goes round and round")

    def step(self) -> None:
        self.fault = self.random.choice([None, "later"] if self.calm else [None] * 3 + FAULTS)
        self.restless = self.random.choice([0.0, 0.3, 0.9])
        if self.random.random() < 0.3:  # the server was off for a day: all are due at once
            self.server.api.clock.advance(RESUBMIT_MS + RESUBMIT_JITTER_MS)
        for _ in range(self.random.choice([0, 1, 1, 2, 5])):
            self.change()
            self.wait(self.random.choice([0, 0, SECOND_MS, 5 * SECOND_MS, 30 * SECOND_MS]))
        self.wait(
            self.random.choice([SECOND_MS, MINUTE_MS, HOUR_MS, *[9 * DAY_MS] * (not self.calm)])
        )
        if self.random.random() < 0.3:  # somebody looks at the page of a community
            row = self.server.submission(self.random.choice(list(self.communities)))
            if row is not None:
                resolve(self.submitter.renew(row))

    # -- what has to be so -------------------------------------------------------------

    def look(self) -> None:
        """Once nothing changes and the directory answers, it knows all there is to know:
        soon if it worked all the time, otherwise when each has been submitted again."""
        self.fault, self.restless = None, 0.0
        self.wait(SOON_MS if self.calm else 2 * (RESUBMIT_MS + RESUBMIT_JITTER_MS))
        for sid, community in self.communities.items():
            row = self.server.submission(sid)
            if not community.open:
                assert (row, self.shown.get(sid)) == (None, None)
            elif community.removed:
                assert (row.answer, row.rejected_reason) == ("refused", "removed")
                assert row.changed_ts is None
            else:
                assert self.shown[sid] == community.name
                assert (row.answer, row.failures, row.changed_ts) == ("taken", 0, None)


@pytest.mark.parametrize("calm", [True, False])
@pytest.mark.parametrize("seed", range(int(os.environ.get("USIR_WALKS", "20"))))
def test_the_directory_comes_to_show_what_there_is(seed: int, calm: bool) -> None:
    walk = Walk(seed, calm=calm)
    for _ in range(10):
        for _ in range(walk.random.randrange(1, 3 if calm else 5)):
            walk.step()
        walk.look()
