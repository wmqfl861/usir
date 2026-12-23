# SPDX-License-Identifier: AGPL-3.0-only
"""The server's DM rules, in Synapse's callbacks. The template is ``template``'s.

Rooms (the ``rooms`` rule):

- ``user_may_create_room``: an ordinary account creates DM-template rooms only
  (``USIR_DM_TEMPLATE_REQUIRED``). Synapse does not ask for admins, and the service
  account creates the communities' rooms. Upgrading a room also asks, with no
  invite in the request: ordinary accounts cannot upgrade a room, a DM included.
- Joins: this server's users join DMs and communities' rooms only
  (``USIR_ROOM_NOT_ALLOWED``), by the room kinds of ``common.rooms`` (the creator and
  the reconciler's records for this server's communities). Synapse asks before a
  join only, and this server knows nothing of another server's room before one of its
  users is in it: such a join goes through, and the room is checked right after it.
  The user leaves when it is no DM or community room, checked again ``RECHECK_MS``
  later first, for the state of a new join can arrive late, and WP2 keeps "not a
  community room" in memory for 30 s.
- ``federated_user_may_invite``: another server invites this server's users only to
  DMs and community rooms, judged by the state it sends with the invite. Nobody has
  checked that yet; the join is checked again anyway.
- ``check_event_allowed``: this server's users do not write state into a DM that
  breaks the template (another encryption, a join rule other than invite, readable
  history, ``org.usir.dm`` other than the creator's, markers of spaces and communities).

Two accounts (the ``two_person`` rule): a DM has at most two accounts with any
membership, those who left included. This server's users cannot invite a third one
(``USIR_DM_THIRD_ACCOUNT``) or join as one; when the room was unknown before the join,
the user leaves again. A room that has more than two accounts all the same (put
there by an operator) takes no more invites or joins from this server's users, from
the first two accounts neither: which two they were, the state does not say. Invites
from other servers are refused the same way when this server knows the room. Both
rules hold against modified apps, not against an operator, who controls the server:
the app keeps to the two accounts on its own (R07-33).

Rates (always): creating a DM and inviting the other account again are DM requests
(``dm.request``), a nudge (``org.usir.dm.nudge``, only into DMs) is ``dm.nudge`` towards
the other account. WP10's usage check counts them; over the limit the answer is
``USIR_DM_REQUEST_LIMIT_EXCEEDED`` or ``USIR_DM_NUDGE_LIMIT_EXCEEDED`` with
``retry_in_ms``: from the check, or else the whole window, after which the count has
started again for sure. A suspended account gets ``M_USER_SUSPENDED`` from the check.

Devices (always): when the two of a DM meet, by the invite or by a join, this server
checks what it remembers of the devices of the one from another server
(``common.devices``).

The service account is never limited. A development server can turn either rule off
(``usir_synapse_dev``, ``registry.DM_RULES``), for tests that play a malicious operator
or that need rooms of any kind; a release server has no such switch. Logs carry no
account, room or content.
"""

from __future__ import annotations

import logging
from collections import OrderedDict
from collections.abc import Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from usir_synapse.common import registry
from usir_synapse.common.devices import recheck_devices
from usir_synapse.common.error_codes import (
    USIR_DM_NUDGE_LIMIT_EXCEEDED,
    USIR_DM_REQUEST_LIMIT_EXCEEDED,
    USIR_DM_TEMPLATE_REQUIRED,
    USIR_DM_THIRD_ACCOUNT,
    USIR_GOVERNANCE_SERVER_BLOCKED,
    USIR_ROOM_NOT_ALLOWED,
)
from usir_synapse.common.errors import UsirError, callback_rejection
from usir_synapse.common.policy import server_of
from usir_synapse.common.room_state import RoomState, state_of
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.usage import UsageLimitExceeded
from usir_synapse.dm import template
from usir_synapse.dm.template import CREATE, DM_MARKER, KIND_STATE, MEMBER, NUDGE

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

OWNER = "wp1"
NOT_SPAM = "NOT_SPAM"
DM_CLASS = RoomClass(RoomKind.DM)
REQUEST = "dm.request"
NUDGE_ACTION = "dm.nudge"
#: WP10 counts DM requests per day and nudges per hour (docs/adr/0005-usage-limits.md):
#: the retry time when the check does not give one.
REQUEST_WINDOW_MS = 24 * 60 * 60 * 1000
NUDGE_WINDOW_MS = 60 * 60 * 1000
#: How long the kind of a room is kept in memory; changes of its state clear it.
KNOWN_MS = 600_000
UNKNOWN_MS = 30_000
CACHE_SIZE = 50_000
#: Second look at a room that was no DM or community room right after the join.
RECHECK_MS = 35_000
#: Joins waiting for their check after the event, at most.
PENDING_JOINS = 10_000
CHECK_TASK = "dm_join_checks"
RECHECK_TASK = "dm_join_rechecks"


@dataclass(frozen=True)
class AllRules:
    """A release server: no switch, every rule applies."""

    rooms: bool = True
    two_person: bool = True


ALL_RULES = AllRules()


class DmRules:
    def __init__(self, ctx: ModuleContext) -> None:
        self._ctx = ctx
        self._api = ctx.api
        self._service_localpart = ctx.config.service_localpart
        #: Room ID -> (valid until, a DM or not).
        self._kinds: OrderedDict[str, tuple[int, bool]] = OrderedDict()
        #: (user, room) joins this server could not check beforehand, as an ordered set.
        self._unchecked: OrderedDict[tuple[str, str], None] = OrderedDict()
        self._to_check: set[tuple[str, str]] = set()
        self._to_recheck: set[tuple[str, str]] = set()
        self._recheck_due = False

    def register(self) -> None:
        self._api.register_spam_checker_callbacks(
            user_may_create_room=self.user_may_create_room,
            user_may_invite=self.user_may_invite,
            federated_user_may_invite=self.federated_user_may_invite,
            user_may_join_room=self.user_may_join_room,
        )
        self._api.register_third_party_rules_callbacks(
            check_event_allowed=self.check_event_allowed, on_new_event=self.on_new_event
        )
        self._ctx.rooms.register(OWNER, self.classify)

    def rules(self) -> Any:
        switch = registry.lookup(self._api, registry.DM_RULES)
        return switch if switch is not None else ALL_RULES

    def _exempt(self, user_id: str) -> bool:
        return bool(self._ctx.service.is_service(user_id))

    # -- the kind ---------------------------------------------------------------

    async def classify(self, room_id: str) -> RoomClass | None:
        """``common.rooms``: DMs, wherever they were created; None for other rooms."""
        now = self._ctx.clock_ms()
        cached = self._kinds.get(room_id)
        if cached is not None and cached[0] > now:
            return DM_CLASS if cached[1] else None
        state = await self._api.get_room_state(room_id, list(KIND_STATE))
        if not state:
            return None  # unknown here, which the next join can change at any moment
        dm = template.is_dm(template.entries(state), self._service_localpart)
        self._kinds[room_id] = (now + (KNOWN_MS if dm else UNKNOWN_MS), dm)
        self._kinds.move_to_end(room_id)
        while len(self._kinds) > CACHE_SIZE:
            self._kinds.popitem(last=False)
        return DM_CLASS if dm else None

    async def _accounts(self, room_id: str) -> set[str]:
        return template.accounts(await self._api.get_room_state(room_id, [(MEMBER, None)]))

    # -- rates ------------------------------------------------------------------

    async def _limited(
        self, user_id: str, action: str, window_ms: int, **params: Any
    ) -> int | None:
        """None when the usage check lets the action through, else the retry time."""
        try:
            await self._ctx.usage.check(user_id, action, **params)
        except UsageLimitExceeded as refusal:
            return refusal.retry_in_ms if refusal.retry_in_ms is not None else window_ms
        return None

    async def _request_refusal(self, user_id: str) -> Any:
        retry = await self._limited(user_id, REQUEST, REQUEST_WINDOW_MS)
        if retry is None:
            return None
        return callback_rejection(USIR_DM_REQUEST_LIMIT_EXCEEDED, retry_in_ms=retry)

    # -- Synapse's callbacks ----------------------------------------------------

    async def user_may_create_room(self, user_id: str, config: Mapping[str, Any]) -> Any:
        if self._exempt(user_id):
            return NOT_SPAM
        if template.request_problem(config, user_id) is not None:
            if not self.rules().rooms or await self._api.is_user_admin(user_id):
                return NOT_SPAM  # admins reach this only by upgrading a room
            return callback_rejection(USIR_DM_TEMPLATE_REQUIRED)
        # Before the room exists: refused at the invite, it would stay behind.
        other = server_of(config["invite"][0])
        if not self._ctx.policy.server_allowed(other):
            return callback_rejection(USIR_GOVERNANCE_SERVER_BLOCKED)
        if refusal := await self._request_refusal(user_id):
            return refusal
        # A server met for the first time is asked what it is. The invite would ask it
        # anyway. How often an account can make this server ask others is bounded by
        # Synapse's own limit on creating rooms (rc_room_creation), which comes first.
        if not await self._ctx.policy.server_allowed_now(other):
            return callback_rejection(USIR_GOVERNANCE_SERVER_BLOCKED)
        return NOT_SPAM

    async def user_may_invite(self, inviter: str, invitee: str, room_id: str) -> Any:
        if self._exempt(inviter) or await self.classify(room_id) is None:
            return NOT_SPAM
        present = await self._accounts(room_id)
        if len(present | {invitee}) > 2 and self.rules().two_person:
            return callback_rejection(USIR_DM_THIRD_ACCOUNT)
        # The invite of the creation request was counted there, one that asks again counts.
        if invitee in present and (refusal := await self._request_refusal(inviter)):
            return refusal
        # The app asks for the devices once its request is answered, which can be before
        # on_new_event has run: Synapse does not wait for that with its own events.
        try:
            await recheck_devices(self._api, [invitee])
        except Exception as e:  # the invite goes out all the same
            _log_failed_recheck(e)
        return NOT_SPAM

    async def user_may_join_room(self, user_id: str, room_id: str, is_invited: bool) -> Any:
        if self._exempt(user_id):
            return NOT_SPAM
        if not await self._known(room_id):
            self._unchecked[(user_id, room_id)] = None
            while len(self._unchecked) > PENDING_JOINS:
                self._unchecked.popitem(last=False)
            return NOT_SPAM
        return await self._refusal(user_id, room_id) or NOT_SPAM

    async def federated_user_may_invite(self, event: Any) -> Any:
        invitee = str(event.state_key)
        if self._exempt(invitee):
            return NOT_SPAM
        room_id = str(event.room_id)
        if await self._known(room_id):
            return await self._refusal(invitee, room_id) or NOT_SPAM
        if not self.rules().rooms:
            return NOT_SPAM
        state = template.stripped_entries(template.invite_state(event))
        if template.is_dm(state, self._service_localpart) or template.is_community(state):
            return NOT_SPAM
        return callback_rejection(USIR_ROOM_NOT_ALLOWED)

    async def check_event_allowed(self, event: Any, state_events: RoomState) -> tuple[bool, None]:
        """Nudges, and state that breaks a DM, from this server's users."""
        event_type = event.type
        is_state = event.is_state()
        if event_type != NUDGE and not (is_state and self._guarded(event_type, event.state_key)):
            return True, None
        sender = str(event.sender)
        if not self._api.is_mine(sender) or self._exempt(sender):
            return True, None
        state = template.entries(await state_of(state_events, KIND_STATE))
        if not template.is_dm(state, self._service_localpart):
            return (is_state or event_type != NUDGE), None  # nudges go into DMs only
        if is_state:
            if self.rules().rooms and self._breaks(event, state):
                raise UsirError(USIR_DM_TEMPLATE_REQUIRED, "this state does not fit a DM")
            return True, None
        members = await state_of(state_events, [(MEMBER, None)])
        others = sorted(template.accounts(members) - {sender})
        if not others:
            return False, None
        retry = await self._limited(sender, NUDGE_ACTION, NUDGE_WINDOW_MS, target=others[0])
        if retry is not None:
            raise UsirError(USIR_DM_NUDGE_LIMIT_EXCEEDED, "too many nudges", retry_in_ms=retry)
        return True, None

    @staticmethod
    def _guarded(event_type: str, state_key: Any) -> bool:
        if template.ties(event_type):
            return True
        return state_key == "" and event_type in template.GUARDED

    @staticmethod
    def _breaks(event: Any, state: Mapping[tuple[str, str], template.Entry]) -> bool:
        if template.ties(event.type):
            return True
        if event.type == DM_MARKER and event.sender != state[(CREATE, "")].sender:
            return True
        content = event.content if isinstance(event.content, Mapping) else {}
        return template.breaks(event.type, content)

    async def on_new_event(self, event: Any, *args: Any) -> None:
        room_id = str(event.room_id)
        if event.is_state() and (event.type, event.state_key) in KIND_STATE:
            self._kinds.pop(room_id, None)
        membership = event.content.get("membership") if event.type == MEMBER else None
        if membership not in ("invite", "join"):
            return
        # Synapse shows an event of another server to the apps after this; they then ask
        # for the devices.
        try:
            await recheck_devices(self._api, await self._who_meets(event, room_id))
        except Exception as e:  # a join is checked all the same
            _log_failed_recheck(e)
        key = (str(event.state_key), room_id)
        if membership != "join" or key not in self._unchecked:
            return
        del self._unchecked[key]
        self._kinds.pop(room_id, None)
        self._to_check.add(key)
        # One task for all joins: task names end up in Synapse's metrics labels.
        self._ctx.tasks.later(CHECK_TASK, 0, self._check_joins)

    async def _who_meets(self, event: Any, room_id: str) -> set[str]:
        """The accounts that an invite or a join brings together in a DM; none elsewhere."""
        sender = str(event.sender)
        people = {sender}
        # Not whom another server's account invites: that one's server has not signed
        # anything, and invites of strangers would have this server ask theirs.
        if self._api.is_mine(sender):
            people.add(str(event.state_key))
        if await self.classify(room_id) is not None:
            state = await self._api.get_room_state(room_id, [(CREATE, "")])
            return people | {entry.sender for entry in template.entries(state).values()}
        invite = template.stripped_entries(template.invite_state(event))
        return people if template.is_dm(invite, self._service_localpart) else set()

    # -- after the join ---------------------------------------------------------

    async def _known(self, room_id: str) -> bool:
        """Whether this server has the room's state (it holds its create event)."""
        return (CREATE, "") in await self._api.get_room_state(room_id, [(CREATE, "")])

    async def _refusal(self, user_id: str, room_id: str) -> Any:
        """Why the user may not be in the room (as a callback's answer), or None."""
        rules = self.rules()
        kind = (await self._ctx.rooms.classify(room_id, remote=True)).kind
        if kind is RoomKind.NONE:
            return callback_rejection(USIR_ROOM_NOT_ALLOWED) if rules.rooms else None
        if (
            kind is RoomKind.DM
            and rules.two_person
            and len(await self._accounts(room_id) | {user_id}) > 2
        ):
            return callback_rejection(USIR_DM_THIRD_ACCOUNT)
        return None

    async def _check_joins(self) -> None:
        while self._to_check:
            user_id, room_id = self._to_check.pop()
            try:
                refusal = await self._refusal(user_id, room_id)
                if refusal is None:
                    continue
                if refusal[1]["errcode"] == USIR_DM_THIRD_ACCOUNT:
                    await self._leave(user_id, room_id)
                    continue
                self._to_recheck.add((user_id, room_id))
                if not self._recheck_due:
                    self._recheck_due = True
                    self._ctx.tasks.later(RECHECK_TASK, RECHECK_MS, self._recheck_joins)
            except Exception as e:  # the next join is checked all the same
                _log_failed_check(e)

    async def _recheck_joins(self) -> None:
        self._recheck_due = False
        due, self._to_recheck = self._to_recheck, set()
        for user_id, room_id in due:
            try:
                self._kinds.pop(room_id, None)
                if await self._refusal(user_id, room_id) is not None:
                    await self._leave(user_id, room_id)
            except Exception as e:
                _log_failed_check(e)

    async def _leave(self, user_id: str, room_id: str) -> None:
        state = await self._api.get_room_state(room_id, [(MEMBER, user_id)])
        member = state.get((MEMBER, user_id))
        if member is None or member.content.get("membership") != "join":
            return
        await self._api.update_room_membership(user_id, user_id, room_id, "leave")
        logger.info("a user of this server left a room that the DM rules do not allow")


# The type of an error only: Synapse's messages and tracebacks name rooms and accounts.


def _log_failed_check(error: Exception) -> None:
    logger.error("could not check a join against the DM rules: %s", type(error).__name__)


def _log_failed_recheck(error: Exception) -> None:
    logger.error("could not recheck the devices of a DM: %s", type(error).__name__)
