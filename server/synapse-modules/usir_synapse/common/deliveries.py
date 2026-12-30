# SPDX-License-Identifier: AGPL-3.0-only
"""Whether people can log in, find communities and get a private chat through: how the last
emails and SMS of this server went, whether it gets the signing keys of Google and Apple, and
whether the community directory and its relay answer it.

Without a code nobody logs in by email or phone, and those who cannot log in have no way to
say so on the server. So ``auth``, which sends the codes, notes here what became of each try,
and ``governance`` shows it on the overview of the back end and tells the operator
(governance/condition.py). The same goes for those who log in with an account of Google or
Apple, once this server cannot fetch the keys there with which it checks what they bring.
``directory`` and ``relay`` do so for what they ask, and can be made to ask again: once nobody
tries any more, nobody would find out that it works.

What counts against a server is what its operator can put right: the mail server or the SMS
gateway cannot be reached, does not let this server log in, or takes nothing from it. A
recipient that is refused is most often mistyped, and anybody can make up three addresses
that do not exist, so those are counted apart and need nobody.

The rules of the log hold here, too: no address, number or code, and nothing of what the
other server said, which often repeats the address. Only at which step a try failed, with the
type of the exception or the status. All of it is in memory: after a restart the next tries
show it again.
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass, replace

#: The steps at which a try fails, in their order. ``CONNECT``: nobody there, no encryption,
#: no answer in time, or nobody who answers as a mail server does.
CONNECT = "connect"
#: The user name and the password are refused.
LOGIN = "login"
#: This server may not write as the sender that it is set up with.
SENDER = "sender"
#: The email or the SMS itself is not taken; what came instead of the keys is none.
MESSAGE = "message"
#: The relay answers, but its reports of what it relays do not come (relay/watch.py).
REPORTS = "reports"


@dataclass(frozen=True)
class Failure:
    """The tries that failed one after another, with none in between that did not."""

    #: Of the last one.
    step: str
    #: Of the last one: ``TimeoutError``, ``SMTP 535``, ``HTTP 402``.
    detail: str
    since_ts: int
    last_ts: int
    count: int


@dataclass(frozen=True)
class Sending:
    """How sending goes by one of the two ways."""

    #: When it last worked: a message was taken, or the mail server let this server log in.
    worked_ts: int | None = None
    failure: Failure | None = None
    #: How many recipients were refused, one after another, since a message was taken.
    refused: int = 0


class Outbox:
    """What became of each email, or of each SMS."""

    def __init__(self, clock_ms: Callable[[], int]) -> None:
        self._clock_ms = clock_ms
        self.now = Sending()

    def taken(self) -> None:
        self.now = Sending(worked_ts=self._clock_ms())

    def logged_in(self) -> None:
        """The mail server let this server in. Whether it takes its emails is not known."""
        self._got_past(CONNECT, LOGIN)
        self.now = replace(self.now, worked_ts=self._clock_ms())

    def refused(self) -> None:
        """Not this recipient. Whether it takes any other message is not known."""
        self._got_past(CONNECT, LOGIN, SENDER)
        self.now = replace(self.now, refused=self.now.refused + 1)

    def failed(self, step: str, detail: str) -> None:
        now, before = self._clock_ms(), self.now.failure
        since_ts, count = (before.since_ts, before.count) if before is not None else (now, 0)
        self.now = replace(self.now, failure=Failure(step, detail, since_ts, now, count + 1))

    def _got_past(self, *steps: str) -> None:
        if self.now.failure is not None and self.now.failure.step in steps:
            self.now = replace(self.now, failure=None)


@dataclass(frozen=True)
class SmsDay:
    """The SMS of the current day (UTC), each of which costs the operator money."""

    #: Tries that failed count as well: the gateway may have sent those all the same.
    used: int
    #: At most so many a day (the tunable ``auth.sms_daily_budget``); 0: none at all.
    budget: int
    #: When somebody last got none because the day's were used up. None if nobody did, or
    #: the operator has allowed more since.
    spent_ts: int | None = None


@dataclass(frozen=True)
class SigningKeys:
    """How fetching the signing keys of Google or of Apple goes."""

    #: Where they are published.
    host: str
    #: When those at hand were fetched, and until when they serve if no others come. None:
    #: there are none, and nobody can log in with an account there.
    fetched_ts: int | None = None
    serve_until_ts: int | None = None
    failure: Failure | None = None


@dataclass(frozen=True)
class Service:
    """Something that this server asks."""

    #: How asking it goes; nobody is refused here.
    asked: Outbox
    #: Asks it once more, to know. What becomes of that is in ``asked`` as well.
    ask: Callable[[], Awaitable[None]]


@dataclass
class Deliveries:
    """Filled in by ``auth``, ``directory`` and ``relay`` during their set-up. None: this
    server sends no such codes, has no logins with an account elsewhere, no directory, or no
    relay that it can ask."""

    mail: Outbox | None = None
    sms: Outbox | None = None
    sms_day: Callable[[], SmsDay] | None = None
    #: By the name of the provider: ``google``, ``apple``.
    oidc: Callable[[], Mapping[str, SigningKeys]] | None = None
    directory: Service | None = None
    relay: Service | None = None
