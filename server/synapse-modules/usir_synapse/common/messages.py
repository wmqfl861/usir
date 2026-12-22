# SPDX-License-Identifier: AGPL-3.0-only
"""The message rate limit of the requirements, counted by the module.

Synapse's ``rc_message`` counts every event an account sends: each invite, join and
state event as well as the messages. Approving one member into a community with 30
channels takes 31 invites, so at Synapse's default (0.2 per second, burst 10) a
reviewer approving ten people in a row is refused from the eleventh invite on. The
configuration baseline therefore raises ``rc_message`` far above the default, and the
module counts here what the requirements call sending messages: every event that is
not a state event, sent by an account of this server. That is messages (encrypted or
not), stickers, reactions, redactions and the DM nudge alike, so that no event type
gets around the count. Membership and other state events are not counted; Synapse's
raised limits still apply to them. The service account is not counted, as it is
exempt from Synapse's limits.

One token bucket per account, in memory only (``StateStore``), like Synapse's own
limiter; nothing is logged. ``check_event_allowed`` runs before Synapse creates the
event, so a refused event is never stored and the client may send it again with the
same transaction ID. The answer is 429 ``M_LIMIT_EXCEEDED`` with ``retry_after_ms``,
as from Synapse's own limit, which the Matrix SDKs handle by waiting and sending again.

Tunables: ``common.messages_per_minute`` (0 turns the count off and leaves only
Synapse's ``rc_message``) and ``common.message_burst``. Both are the normal values: the
usage checker (WP10) scales them for each account with ``Usage.scale``, for example
down to a fifth for new key identities.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from usir_synapse.common.ratelimit import RateLimitedError
from usir_synapse.common.room_state import RoomState
from usir_synapse.common.state import StateStore
from usir_synapse.common.tunables import Tunables
from usir_synapse.common.usage import Usage

PER_MINUTE = "common.messages_per_minute"
BURST = "common.message_burst"
#: Synapse's default ``rc_message``: 0.2 per second, burst 10.
DEFAULT_PER_MINUTE = 12
DEFAULT_BURST = 10
MESSAGE = "Too many messages from this account"


class MessageLimiter:
    def __init__(
        self,
        state: StateStore,
        tunables: Tunables,
        usage: Usage,
        clock_ms: Callable[[], int],
        *,
        is_mine: Callable[[str], bool],
        is_exempt: Callable[[str], bool],
    ) -> None:
        self._state = state
        self._tunables = tunables
        self._usage = usage
        self._clock_ms = clock_ms
        self._is_mine = is_mine
        self._is_exempt = is_exempt
        tunables.define(
            PER_MINUTE,
            DEFAULT_PER_MINUTE,
            doc="每个账号每分钟能发的消息数，状态事件和服务账号不计；0 表示模块不计数",
            minimum=0,
            maximum=6000,
        )
        tunables.define(
            BURST,
            DEFAULT_BURST,
            doc="每个账号能连续发出的消息数，之后按每分钟的数值补回",
            minimum=1,
            maximum=1000,
        )

    async def check_event_allowed(self, event: Any, state_events: RoomState) -> tuple[bool, None]:
        """Third-party rules callback: count the event, or raise ``RateLimitedError``."""
        if event.is_state():
            return True, None
        sender = event.sender
        if not self._is_mine(sender) or self._is_exempt(sender):
            return True, None
        per_minute = int(self._tunables.get(PER_MINUTE))
        if per_minute == 0:
            return True, None
        per_minute = await self._usage.scale(sender, per_minute)
        burst = await self._usage.scale(sender, int(self._tunables.get(BURST)))
        wait_ms = await self._state.take(
            f"messages:{sender}",
            rate_per_s=per_minute / 60,
            burst=burst,
            cost=1,
            now_ms=self._clock_ms(),
        )
        if wait_ms:
            raise RateLimitedError(wait_ms, MESSAGE)
        return True, None
