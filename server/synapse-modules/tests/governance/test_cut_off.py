# SPDX-License-Identifier: AGPL-3.0-only
"""What broke off half-way is finished when the operator does it again.

Every operation that changes something is cut off at every step that it takes outside of its
own code: a transaction, a request to Synapse, an event sent, another sub-package told. The
step fails, or it is done and nobody hears of it, or the process ends there and starts again.
Then the operator does the same once more, and everything has to be as on a server on which
nothing went wrong."""

from __future__ import annotations

import re
from collections.abc import Awaitable, Callable
from pathlib import Path
from typing import Any

import pytest
from test_logged_changes import OPERATIONS, Request, Server
from wp10_report_fakes import ALICE, BOB

FAILS, UNHEARD, ENDS = "fails", "is done and not heard of", "is done, and the process ends"

Step = Callable[..., Awaitable[Any]]

#: What differs from one server to the next: times, and what is made at random.
VARIES = re.compile(
    r"\b1[789][0-9]{11}\b"  # milliseconds
    r"|(?<![\w-])(r_)?[\w-]{22}(?![\w-])"  # the names of reports and announcements
    r"|\b[0-9a-f]{64}\b"  # the hash of a token
    r"|[\w+/-]{100,}"  # sealed evidence
    r"|stream_ordering=[0-9]+"
)


class CutOff(Exception):
    """A step was not taken, or nobody hears what came of it."""


class Fragile(Server):
    """A server on which one of the steps goes wrong."""

    def __init__(self, files: Path) -> None:
        #: At which step from now on, and how; None while nothing is counted.
        self.cut: tuple[int, str] | None = None
        self.steps: list[str] = []
        self.ended = False
        super().__init__(files)
        for thing, name in (
            (self.api, "run_db_interaction"),
            (self.api, "get_userinfo_by_id"),
            (self.api, "get_room_state"),
            (self.api, "create_and_send_event_into_room"),
            (self.http, "send"),
        ):
            setattr(thing, name, self._step(name, getattr(thing, name)))

    def _step(self, name: str, do: Step) -> Step:
        async def step(*args: Any, **kwargs: Any) -> Any:
            if self.cut is None:
                return await do(*args, **kwargs)
            if self.ended:
                raise CutOff
            self.steps.append(f"{name} {args[0] if args else ''}")
            at, how = self.cut
            here = len(self.steps) == at
            if here and how == FAILS:
                raise CutOff
            result = await do(*args, **kwargs)
            if here:
                self.ended = how == ENDS
                raise CutOff
            return result

        return step

    def _listener(self, name: str) -> Step:
        return self._step(name, super()._listener(name))

    async def _freeze(self, *args: Any) -> None:
        await self._step("freeze", super()._freeze)(*args)

    async def _unfreeze(self, *args: Any) -> None:
        await self._step("unfreeze", super()._unfreeze)(*args)

    def attempt(self, request: Request, cut: tuple[int, str] | None = None) -> int:
        """The operator does it, and then there is time for what goes on afterwards. Returns
        the status of the answer, 0 if there was none."""
        self.cut = cut
        try:
            status = self.admin(*request)[0]
        except CutOff:
            status = 0
        self.cut = None
        if self.ended:
            self.restart()
        for _ in range(3):
            self.api.advance(0)
        for call in list(self.api.looping_calls):
            if call.desc and ("closures" in call.desc or "sweep" in call.desc):
                self.api.run_looping_call(call.desc)
        return status

    def result(self) -> dict[str, Any]:
        """What has come of it. Not the log: a row too many does no harm."""
        _, _, media, state, sent, told = self.everything()
        found: dict[str, Any] = {"media": media, "state": state, "sent": sent}
        # In orders that do not come from the names made at random.
        found["told"] = sorted(VARIES.sub("…", one) for one in set(map(repr, told)))
        for user_id in (ALICE, BOB):
            found[user_id] = self.api.users[user_id]
        for table in self.api.db.tables():
            if table != "usir_governance_actions":
                rows = self.api.db.query(f"SELECT * FROM {table}")  # noqa: S608
                found[table] = sorted(VARIES.sub("…", repr(row)) for row in rows)
        return {name: VARIES.sub("…", repr(what)) for name, what in found.items()}


@pytest.mark.parametrize("operation", OPERATIONS)
def test_what_broke_off_is_finished_when_it_is_done_again(operation: str, tmp_path: Path) -> None:
    prepare, logged = OPERATIONS[operation]

    def server() -> tuple[Fragile, Request]:
        made = Fragile(tmp_path)
        request = prepare(made)
        return made, request

    whole, request = server()
    assert whole.attempt(request, (0, "")) == 200
    expected = whole.result()
    assert whole.steps
    for at, name in enumerate(whole.steps, 1):
        for how in (FAILS, UNHEARD, ENDS):
            broken, request = server()
            before = len(broken.names())
            broken.attempt(request, (at, how))
            # Done already, some answer that there is nothing left to do.
            assert broken.attempt(request) in (200, 404, 409), (at, name, how)
            assert broken.result() == expected, (at, name, how)
            assert set(logged) <= set(broken.names()[before:]), (at, name, how)
