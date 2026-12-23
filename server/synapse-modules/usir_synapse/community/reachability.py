# SPDX-License-Identifier: AGPL-3.0-only
"""Whether this server reached another server recently: ``getServerReachability``
(``GET /_usir/client/v1/servers/{server_name}/reachability``, client-community.yaml).

The app tells the members of a community when the server of its owner cannot be
reached. The answer comes from this server's own probe of the other server's
``GET /_matrix/federation/v1/version``, which every Matrix server answers, through
Synapse's federation client: server discovery, certificate checks and
``ip_range_blocklist`` as for any federation request, so a server name cannot point the
probe at internal addresses. A server is probed at most once a minute
(``FRESH_MS``): requests in between get the last result, and requests during a probe
wait for it. Any answer counts as reachable, an error answer and 429 too; 5xx (an
ingress in front of a stopped Synapse answers 502), no answer within
``PROBE_TIMEOUT_MS`` and no connection count as unreachable. The probe ignores
Synapse's backoff for that server and counts towards it like any federation request: a
success ends it, a failure extends it.

This server is always reachable. A server this server does not deal with
(``ctx.policy``) is not probed: 403 ``USIR_GOVERNANCE_SERVER_BLOCKED``. Rate limited
per account. The results stay in memory, for at most ``MAX_KEPT`` servers, and are
lost on a restart. Nothing is logged with the server's name.
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Any

from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import USIR_GOVERNANCE_SERVER_BLOCKED
from usir_synapse.common.errors import UsirError
from usir_synapse.common.policy import Policy
from usir_synapse.common.ratelimit import AddressRateLimiter, Limit
from usir_synapse.common.router import Call
from usir_synapse.common.shared import SharedCalls
from usir_synapse.community.answers import SmallObject
from usir_synapse.community.events import is_server_name

VERSION_PATH = "/_matrix/federation/v1/version"
PROBE_TIMEOUT_MS = 10_000
#: A result is this old at most before the server is probed again.
FRESH_MS = 60_000
MAX_KEPT = 10_000
#: Per account.
REACHABILITY_LIMIT = Limit(per_second=1.0, burst=30)

#: server_name -> whether it answered.
Probe = Callable[[str], Awaitable[bool]]


@dataclass(frozen=True)
class Seen:
    """What the last probe of a server found, and when each kind of result came last."""

    checked_ts: int
    reachable: bool
    last_success_ts: int | None
    last_failure_ts: int | None

    def answer(self) -> dict[str, Any]:
        body: dict[str, Any] = {"v": 1, "reachable": self.reachable}
        if self.last_success_ts is not None:
            body["last_success_ts"] = self.last_success_ts
        if self.last_failure_ts is not None:
            body["last_failure_ts"] = self.last_failure_ts
        return body


class ReachabilityEndpoint:
    """``GET /_usir/client/v1/servers/{server_name}/reachability``."""

    def __init__(
        self,
        probe: Probe,
        policy: Policy,
        limiter: AddressRateLimiter,
        server_name: str,
        clock_ms: Callable[[], int],
    ) -> None:
        self.probe = probe
        self._policy = policy
        self._limiter = limiter
        self._server_name = server_name
        self._clock_ms = clock_ms
        self._seen: dict[str, Seen] = {}
        self._probes: SharedCalls[str, Seen] = SharedCalls()

    async def __call__(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id = call.user_id
        if user_id is None:  # the router checked the token: Access.USER
            raise SynapseError(401, "not logged in", Codes.MISSING_TOKEN)
        server_name = call.params.get("server_name")
        if not is_server_name(server_name):
            raise SynapseError(400, "server_name must be a Matrix server name", Codes.INVALID_PARAM)
        await self._limiter.check("community.reachability", user_id, REACHABILITY_LIMIT)
        if server_name == self._server_name:
            now = self._clock_ms()
            return 200, Seen(now, True, now, None).answer()
        if not self._policy.server_allowed(server_name):
            raise UsirError(USIR_GOVERNANCE_SERVER_BLOCKED, "this server does not deal with it")
        return 200, (await self._fresh(server_name)).answer()

    async def _fresh(self, server_name: str) -> Seen:
        """The last result if it is fresh; otherwise that of a new probe, or of the one that
        is running."""
        seen = self._seen.get(server_name)
        if seen is not None and self._clock_ms() - seen.checked_ts < FRESH_MS:
            return seen
        return await self._probes.run(server_name, lambda: self._probe_now(server_name))

    async def _probe_now(self, server_name: str) -> Seen:
        reachable = await self.probe(server_name)
        now = self._clock_ms()
        last = self._seen.get(server_name)
        success = last.last_success_ts if last is not None else None
        failure = last.last_failure_ts if last is not None else None
        seen = Seen(now, True, now, failure) if reachable else Seen(now, False, success, now)
        self._remember(server_name, seen)
        return seen

    def _remember(self, server_name: str, seen: Seen) -> None:
        if server_name not in self._seen and len(self._seen) >= MAX_KEPT:
            oldest = min(self._seen, key=lambda name: self._seen[name].checked_ts)
            del self._seen[oldest]
        self._seen[server_name] = seen


def synapse_probe(api: Any) -> Probe:
    """The probe through Synapse's federation client, which is not part of the module
    API: pinned together with Synapse (requirements-dev.txt), like the preview's fetch
    of another server's join_info.

    Synapse raises ``HttpResponseException`` for an error answer, and
    ``RequestSendFailed`` for 429 and 5xx (wrapping the ``HttpResponseException``) and
    for no answer at all; with a timeout given it does not retry."""

    async def probe(server_name: str) -> bool:
        client = api._hs.get_federation_http_client()
        try:
            await client.get_json(
                server_name,
                VERSION_PATH,
                timeout=PROBE_TIMEOUT_MS,
                ignore_backoff=True,
                parser=SmallObject(),
            )
        except HttpResponseException:
            return True  # it answered
        except RequestSendFailed as e:
            inner = e.inner_exception
            return isinstance(inner, HttpResponseException) and inner.code == 429
        except Exception:  # the network: any other failure is no answer
            return False
        return True

    return probe
