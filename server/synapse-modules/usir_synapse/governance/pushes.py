# SPDX-License-Identifier: AGPL-3.0-only
"""Whether the phones still hear of new messages (R10-11).

For a phone that is asleep, Synapse asks the push gateway of the app to wake it
(docs/adr/0012-push-gateway.md), and the gateway asks Apple, Google or whichever push service
the phone has chosen. Once this server does not get through to the gateway, or the gateway not
to one of those, everybody with that kind of phone finds new messages only on opening the app,
and all else works as ever.

Synapse tries again what did not go out for a day, at least once an hour, and keeps for each
phone since when it has failed and when something last went out: its table ``pushers``. That is
where this looks, by kind of phone, for counts and times alone. What tells a phone whose own
push service has gone from a kind that nobody can reach any more is that nothing has gone out
to anybody since. Which of the two it is that does not get through, a signal shows that wakes
nobody: the self-check sends the same (server/deploy/selfcheck.py).

The gateway says so as well when a push service does not take a signal, for Android because of
server/deploy/push/usir_push_urgency.py. What no server can see is whether the phone then showed
anything.
"""

from __future__ import annotations

import json
import logging
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, Final
from urllib.parse import urlsplit

from usir_synapse.common.constants import APP_ID, PUSH_GATEWAY_URL
from usir_synapse.common.http import TimedHttpSender

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

logger = logging.getLogger(__name__)

HOUR_MS = 60 * 60 * 1000
#: The kinds of phones, by the name under which the app registers (contracts/events/push).
KINDS: Final[Mapping[str, str]] = {
    f"{APP_ID}.ios": "ios",
    f"{APP_ID}.android": "android",
    f"{APP_ID}.unifiedpush": "unifiedpush",
}
GATEWAY: Final = urlsplit(PUSH_GATEWAY_URL).hostname or ""
#: So many people without reminders are no accident, or all of them where there are fewer.
MANY = 3
#: How long it has to go on before the operator has to do something: where the gateway is
#: theirs, and where it is not. The app has one gateway for all servers, and whoever runs it
#: is told first.
OURS_MS = HOUR_MS
THEIRS_MS = 24 * HOUR_MS
#: The gateway is not asked more often than this: whoever waits for it to work reloads.
ASK_AGAIN_MS = 60 * 1000
ASK_TIMEOUT_MS = 5 * 1000
MAX_ANSWER_BYTES = 16 * 1024
#: The push key in its signals, which no phone has.
PUSHKEY = "usir-server"

#: What the gateway says to a signal of this server's own. No answer at all.
SILENT = "silent"
#: An answer of somebody else's, such as a network that wants a login first: ``detail`` has
#: the status.
NOT_GATEWAY = "not_gateway"
#: It has a fault of its own: ``detail`` has the status.
BROKEN = "broken"
#: It does not know the app.
UNKNOWN_APP = "unknown_app"
#: It takes it. So what does not work is behind it.
TAKEN = "taken"


@dataclass(frozen=True)
class Answer:
    said: str
    #: The type of the exception or the status, where there is no more to say than that.
    detail: str | None = None


Ask = Callable[[str], Awaitable[Answer]]


@dataclass(frozen=True)
class Reminders:
    """How those go that one kind of phones gets."""

    #: How many on this server have such a phone.
    people: int
    #: When one last went out to any of them.
    worked_ts: int | None = None
    #: Since when none has, how many people wait for one, and what the gateway says. None and
    #: 0 while they go out, or nobody knows better.
    since_ts: int | None = None
    waiting: int = 0
    answer: Answer | None = None

    def due_ts(self, *, ours: bool) -> int | None:
        """From when on the operator has to do something about it, if it goes on for so long."""
        if self.since_ts is None:
            return None
        return self.since_ts + (OURS_MS if ours else THEIRS_MS)


class Pushes:
    def __init__(self, db: Any, clock_ms: Callable[[], int], ask: Ask) -> None:
        self._db = db
        self._clock_ms = clock_ms
        self._ask = ask
        #: Since when nothing has gone out, by kind: Synapse gives up on a message after a
        #: day, and counts anew from the next.
        self._since: dict[str, int] = {}
        self._asked: dict[str, tuple[int, Answer]] = {}

    async def look(self) -> dict[str, Reminders]:
        """By kind; none for a kind of phone that nobody here has."""
        try:
            rows = await self._db.run_db_interaction("usir_governance_pushes", _count_txn)
        except Exception as e:
            logger.warning("cannot tell how the reminders go: %s", type(e).__name__)
            return {}
        found = {}
        for app, people, worked_ts, waiting, since_ts in rows:
            since = self._since.get(app)
            if since is not None and worked_ts is not None and worked_ts >= since:
                del self._since[app]
                since = None
            if waiting < min(MANY, people):
                found[KINDS[app]] = Reminders(people, worked_ts)
                continue
            since = self._since[app] = min(since_ts, since or since_ts)
            answer = await self._answer(app)
            found[KINDS[app]] = Reminders(people, worked_ts, since, waiting, answer)
        return {kind: found[kind] for kind in KINDS.values() if kind in found}

    async def _answer(self, app: str) -> Answer:
        now, before = self._clock_ms(), self._asked.get(app)
        if before is not None and 0 <= now - before[0] < ASK_AGAIN_MS:
            return before[1]
        answer = await self._ask(app)
        self._asked[app] = (now, answer)
        return answer


def _count_txn(txn: Any) -> list[tuple[str, int, int | None, int, int | None]]:
    """The app, how many people have it, when something last went out to any of them, and how
    many have been without since, from when on. Only of phones that this gateway wakes, as the
    app has them all woken: whatever else somebody registers under its name says nothing."""
    txn.execute(
        "WITH phones AS ("
        " SELECT app_id, user_name, last_success, failing_since FROM pushers"
        " WHERE kind = 'http' AND COALESCE(enabled, TRUE) AND data LIKE ?"
        " AND app_id IN (?, ?, ?)"
        "), kinds AS ("
        " SELECT app_id, COUNT(DISTINCT user_name) AS people, MAX(last_success) AS worked_ts"
        " FROM phones GROUP BY app_id"
        ") SELECT kinds.app_id, kinds.people, kinds.worked_ts,"
        " COUNT(DISTINCT phones.user_name), MIN(phones.failing_since)"
        " FROM kinds LEFT JOIN phones ON phones.app_id = kinds.app_id"
        " AND phones.failing_since > COALESCE(kinds.worked_ts, 0)"
        " GROUP BY kinds.app_id, kinds.people, kinds.worked_ts",
        (f'%"url":"{PUSH_GATEWAY_URL}"%', *KINDS),  # the JSON that Synapse writes
    )
    return [tuple(row) for row in txn.fetchall()]


class _Outside:
    """The client with which Synapse itself posts to the gateway: through the proxy, if there
    is one, and to no private address."""

    def __init__(self, api: ModuleApi) -> None:
        self._hs = api._hs
        self.delayed_background_call = api.delayed_background_call

    @property
    def http_client(self) -> Any:
        return self._hs.get_proxied_blocklisted_http_client()


def asks(api: ModuleApi) -> Ask:
    """Sends the gateway a signal without a message, as Synapse does when somebody has read
    theirs. It takes one for each app that it knows, and wakes nobody."""
    sender = TimedHttpSender(_Outside(api), timeout_ms=ASK_TIMEOUT_MS, max_bytes=MAX_ANSWER_BYTES)

    async def ask(app: str) -> Answer:
        device = {"app_id": app, "pushkey": PUSHKEY, "data": {"events_only": True}}
        signal = {"id": "", "type": None, "sender": "", "counts": {"unread": 1}}
        body = json.dumps({"notification": {**signal, "devices": [device]}}).encode()
        try:
            response = await sender.send(
                "POST", PUSH_GATEWAY_URL, {"Content-Type": "application/json"}, body
            )
        except Exception as e:  # its text could carry an address: the type only
            return Answer(SILENT, type(e).__name__)
        status = f"HTTP {response.code}"
        if response.code >= 500:
            return Answer(BROKEN, status)
        try:
            rejected = json.loads(response.body)["rejected"]
        except (ValueError, TypeError, KeyError):
            return Answer(NOT_GATEWAY, status)
        return Answer(UNKNOWN_APP if rejected else TAKEN)

    return ask
