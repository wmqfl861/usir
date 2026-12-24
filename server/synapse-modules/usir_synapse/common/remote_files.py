# SPDX-License-Identifier: AGPL-3.0-only
"""Files between servers: whose allowance counts, how long one may take, room on the disk, and
what a file that is being sent holds up.

When somebody here opens a file that lies on another server, Synapse fetches all of it,
keeps the copy for some days (``media_retention`` in baseline.yaml) and then answers. Two of
its limits do not fit a server of ours, and no setting makes them fit (issue #1205):

- What has been fetched counts by the client's address, and so do the six files that are read
  at a time. The ingress proxy tells Synapse no address, so everybody here was one. Now they
  count by account; how much one may fetch stays a setting of Synapse's
  (``remote_media_download_*``).
- A file had to arrive whole within the minute that another server has for any answer
  (``federation.client_timeout``): 100 MB at 10 Mbit/s never did. Now the minute starts anew
  with every piece that arrives, for up to ``READ_S``. A connection that went dead is still
  noticed after a minute, and nothing changes for any other request.

Slow files do not hold up the others of an account, which are often the pictures of a channel:
nobody waits longer than a minute for a turn to end, as before. A file that takes longer goes
on beside them, up to six such files; one more is given up when its minute is over.

With an allowance each, the accounts together could fill the disk, and the database is on the
same one. So no file is fetched while less than ``ROOM`` is left there, and one that is on its
way is given up. The answer is the 429 of an allowance that is used up: later there may be
room.

And the largest file that may be uploaded can be fetched: Synapse held what the other server
sends around a file against ``max_upload_size`` too.

The operators have no account here: they keep the one allowance that ``governance/files.py``
names for them.

The server that sends has a limit of its own. Synapse works on three requests of another server
at a time (``rc_federation``), and a file counts until all of it is sent. So three large files
held up whatever else the people there needed from here, for as long as they took: to join, the
keys of those they write to, other pictures. Now files wait in a queue of their own.

Not part of the module API: it goes around the two methods of Synapse's federation client that
fetch files, and hands Synapse the queue for the requests of other servers. Pinned together with
Synapse 1.167.1 (requirements-dev.txt); ``tests/common/test_remote_files.py`` runs Synapse's own
methods, so it fails when an upgrade changes what this relies on.
"""

from __future__ import annotations

import logging
import shutil
from collections import Counter
from collections.abc import Awaitable, Callable
from dataclasses import dataclass, field
from functools import partial
from typing import TYPE_CHECKING, Any

import attr
from synapse.logging.context import (
    current_context,
    make_deferred_yieldable,
    run_in_background,
)
from synapse.module_api.errors import Codes, SynapseError
from synapse.util.async_helpers import DeferredEvent, Linearizer
from synapse.util.ratelimitutils import FederationRateLimiter

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

MB = 1024 * 1024
#: The longest a file may take in all: 100 MB at half a megabit a second.
READ_S = 1800
#: Files fetched at a time for one account, Synapse's own number for one address; and as many
#: again that take longer than a minute.
AT_ONCE = 6
#: What stays free on the disk of the media store.
ROOM = 2048 * MB
#: The disk is looked at again each time so much of a file has arrived.
LOOK_EVERY = 4 * MB
#: More than the federation endpoint sends around a file: its name and type.
AROUND = 4096
#: From a server that has the federation endpoint for files, and from one that does not.
METHODS = ("federation_get_file", "get_file")
#: Files sent to one other server at a time.
SENT_AT_ONCE = 50
#: Where other servers fetch them.
SENT_FROM = "/_matrix/federation/v1/media/"


@dataclass(frozen=True)
class Fetcher:
    """The account a file is fetched for. Synapse may write into its log what it counts by,
    so this does not say who it is."""

    user_id: str = field(repr=False)


class _Reading:
    """One file on its way here: what Synapse writes it to, and the clock that ends it."""

    def __init__(self, stream: Any, reactor: Any, look: Callable[[], None]) -> None:
        self._stream = stream
        self._reactor = reactor
        self._look = look
        self._latest = reactor.seconds() + READ_S
        self._pause = 0.0
        self._end: Any = None
        self._unlooked = 0

    def callLater(self, delay: float, func: Callable[..., Any], *args: Any) -> Any:
        """Synapse limits the time as it starts to read (``Deferred.addTimeout``)."""
        self._pause = delay
        self._end = self._reactor.callLater(self._left(), func, *args)
        return self._end

    def write(self, data: bytes) -> int:
        self._wind()
        self._unlooked += len(data)
        if self._unlooked >= LOOK_EVERY:
            self._unlooked = 0
            self._look()
        written: int = self._stream.write(data)
        return written

    def give_up(self) -> None:
        """Ends it as if nothing had come for a minute."""
        self._latest = 0.0
        self._wind()

    def _left(self) -> float:
        return max(0.0, min(self._pause, self._latest - self._reactor.seconds()))

    def _wind(self) -> None:
        if self._end is not None and self._end.active():
            self._end.reset(self._left())


class _Client:
    """Synapse's federation client, as a method of it that fetches one file sees it: the time
    for reading runs on that file's clock, whose turn it is has been settled before, and
    everything else is the client's own."""

    def __init__(self, client: Any, reading: _Reading, clock: Any) -> None:
        self._client = client
        self.reactor = reading
        self.remote_download_linearizer = Linearizer("usir_remote_file", clock)

    def __getattr__(self, name: str) -> Any:
        return getattr(self._client, name)


class _Queues:
    """Synapse's queue for the requests of other servers, and one of their own for files."""

    def __init__(self, requests: FederationRateLimiter, files: FederationRateLimiter) -> None:
        self._requests = requests
        self._files = files

    def ratelimit(self, host: str) -> Any:
        request = current_context().request
        file = request is not None and request.url.startswith(SENT_FROM)
        return (self._files if file else self._requests).ratelimit(host)


class RemoteFiles:
    """Goes around the methods that fetch files, and has files sent beside other requests.
    Installed from ``module.py``, before Synapse sets up what other servers reach."""

    def __init__(self, ctx: ModuleContext) -> None:
        self._hs: Any = getattr(ctx.api, "_hs", None)

    def install(self) -> None:
        if not hasattr(self._hs, "get_federation_http_client"):
            return  # a test double of ModuleApi
        client = self._hs.get_federation_http_client()
        if not all(hasattr(client, name) for name in METHODS):
            return  # a double without them (another package's tests)
        self._clock = self._hs.get_clock()
        self._turns = Linearizer("usir_remote_files", self._clock, max_count=AT_ONCE)
        #: How many files of an account are taking longer than a minute.
        self._slow: Counter[Any] = Counter()
        for name in METHODS:
            setattr(client, name, partial(self._fetch, client, getattr(type(client), name)))
        limits = self._hs.config.ratelimiting.rc_federation
        files = FederationRateLimiter(
            self._hs.hostname, self._clock, attr.evolve(limits, concurrent=SENT_AT_ONCE)
        )
        queues = _Queues(self._hs.get_federation_ratelimiter(), files)
        self._hs.get_federation_ratelimiter = lambda: queues

    async def _fetch(
        self,
        client: Any,
        method: Callable[..., Awaitable[Any]],
        destination: str,
        path: str,
        output_stream: Any,
        *,
        ip_address: Any,
        max_size: int,
        **kwargs: Any,
    ) -> Any:
        request = current_context().request
        who = ip_address
        if request is not None and request.requester is not None:
            who = Fetcher(request.requester)
        # Whoever has to wait asks the other server only when it is their turn.
        async with self._turns.queue(who):
            self._look()
            reading = _Reading(output_stream, client.reactor, self._look)
            over = DeferredEvent(self._clock)

            async def fetch() -> Any:
                try:
                    return await method(
                        _Client(client, reading, self._clock),
                        destination,
                        path,
                        output_stream=reading,
                        ip_address=who,
                        max_size=max_size + AROUND,
                        **kwargs,
                    )
                finally:
                    over.set()

            file = run_in_background(fetch)
            await over.wait(client.default_timeout_seconds)
        if not over.is_set() and self._slow[who] < AT_ONCE:
            # It is the next one's turn now, and this one goes on beside it.
            self._slow[who] += 1
            try:
                return await make_deferred_yieldable(file)
            finally:
                self._slow[who] -= 1
                if not self._slow[who]:
                    del self._slow[who]
        if not over.is_set():
            reading.give_up()
        return await make_deferred_yieldable(file)

    def _look(self) -> None:
        """Refuses when the disk has no room to spare."""
        free = shutil.disk_usage(self._hs.config.media.media_store_path).free
        if free < ROOM:
            logger.warning(
                "no files are fetched from other servers: %d MB are left on the disk of the"
                " media store, and %d MB are to stay free",
                free // MB,
                ROOM // MB,
            )
            message = "this server has no room for another server's file at the moment"
            raise SynapseError(429, message, Codes.LIMIT_EXCEEDED)
