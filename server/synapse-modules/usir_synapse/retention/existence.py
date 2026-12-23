# SPDX-License-Identifier: AGPL-3.0-only
"""Asks the servers of the communities whose copies are here whether they were dissolved.

A dissolution usually reaches this server as the community's marker (``copies``). There
are two times when it does not, and this server would keep the copies, and the files its
users posted there, for good:

- This server was offline for an hour, or the community's server restarted while it was.
  That server then sends only the last event of each room, and refuses to tell a server
  whose users are all out of the room what came before. The marker and the removals never
  arrive: the users of this server stay members of its copies.
- Every user of this server had left the community before. Synapse sends the events of a
  room only to servers with someone in it.

So the community's server is asked for its ``join_info`` (contracts/http/
public-community.yaml), which answers 410 ``USIR_COMMUNITY_DISSOLVED`` for a dissolved
community for as long as that server exists: once a day for each community, and soon after
this server started, since what is asked is only kept in memory and a start often ends an
outage. The next purge round then deletes the copies (``purger``).

No other answer deletes anything. A community that its server does not know, or whose
server does not answer, was not dissolved: its members on other servers can still be
talking to each other there. Servers that this one does not deal with are not asked.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Mapping
from typing import Any
from urllib.parse import quote

from synapse.api.errors import HttpResponseException

# Not part of the stable module API: pinned together with Synapse (requirements-dev.txt).
from synapse.http.matrixfederationclient import JsonParser

from usir_synapse.common.error_codes import USIR_COMMUNITY_DISSOLVED
from usir_synapse.retention.store import Store

logger = logging.getLogger(__name__)

JOIN_INFO_PATH = "/_usir/public/v1/join_info/"
FETCH_TIMEOUT_MS = 10_000
#: Communities asked about in one run, one after another.
BATCH = 20

#: (server_name, space_id) -> the error code that server answers ``join_info`` with, None
#: when it answers with a preview. Raises when it does not answer.
JoinInfoError = Callable[[str, str], Awaitable[str | None]]


class _SmallObject(JsonParser):
    """Reads no more of an answer than a preview can have. Synapse would take up to 100 MiB
    and parse it in one go; a longer answer now counts as none (``RequestSendFailed``)."""

    MAX_RESPONSE_SIZE = 256 * 1024


class Existence:
    def __init__(
        self,
        join_info_error: JoinInfoError,
        store: Store,
        *,
        communities: Callable[[], Mapping[str, str]],
        server_allowed: Callable[[str], bool],
        every_ms: Callable[[], int],
        clock_ms: Callable[[], int],
    ) -> None:
        self.join_info_error = join_info_error
        self._store = store
        self._communities = communities
        self._server_allowed = server_allowed
        self._every_ms = every_ms
        self._clock_ms = clock_ms
        #: Space ID -> when its server was last asked, since this server started.
        self._asked: dict[str, int] = {}

    async def run(self) -> int:
        """Ask about the communities that are due; returns how many were dissolved."""
        communities = self._communities()
        self._asked = {space: at for space, at in self._asked.items() if space in communities}
        since = self._clock_ms() - self._every_ms()
        due = [space for space in communities if self._asked.get(space, since) <= since]
        due.sort(key=lambda space: self._asked.get(space, 0))  # the longest waiting first
        silent: set[str] = set()
        dissolved = 0
        for space_id in due[:BATCH]:
            server_name = communities[space_id]
            self._asked[space_id] = self._clock_ms()
            if server_name in silent or not self._server_allowed(server_name):
                continue
            try:
                errcode = await self.join_info_error(server_name, space_id)
            except Exception:  # the network: any failure is no answer
                silent.add(server_name)
                continue
            if errcode == USIR_COMMUNITY_DISSOLVED:
                await self._store.add_dissolved(space_id, self._clock_ms())
                dissolved += 1
        if dissolved:
            logger.info("%d communities of other servers turned out to be dissolved", dissolved)
        return dissolved


def federation_join_info(api: Any) -> JoinInfoError:
    """The question through Synapse's federation client, as the community preview asks it:
    Synapse's server discovery, certificate checks and ``ip_range_blocklist``. Not part of
    the module API: pinned together with Synapse (requirements-dev.txt).

    Synapse raises ``HttpResponseException`` for an error answer, and
    ``RequestSendFailed`` for 429, 5xx and no answer at all (after its retries)."""

    async def join_info_error(server_name: str, space_id: str) -> str | None:
        client = api._hs.get_federation_http_client()
        path = JOIN_INFO_PATH + quote(space_id, safe="")
        try:
            await client.get_json(
                server_name,
                path,
                timeout=FETCH_TIMEOUT_MS,
                ignore_backoff=True,
                parser=_SmallObject(),
            )
        except HttpResponseException as e:
            errcode: str = e.to_synapse_error().errcode
            return errcode
        return None

    return join_info_error
