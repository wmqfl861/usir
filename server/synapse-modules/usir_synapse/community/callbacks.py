# SPDX-License-Identifier: AGPL-3.0-only
"""The Synapse callbacks of communities.

- ``check_event_allowed`` is layer 1: it refuses the invalid desired-state events and
  membership changes this server's users send, joins beyond a limit among them
  (``joins``), with the USIR_ codes of contracts/errors/community.yaml. Synapse calls it
  for local events only (and remote knocks), before its own authorization. It also
  records the room of a channel or space while the service account creates it, so that a
  restart in the middle of a creation finds the room again.
- ``on_new_event`` wakes the reconciler when a room of a local community changed, by the
  event itself or by a merge that came with it (``merges``), passes the member events of
  local spaces to ``applications``, which tells refused applicants, and those of spaces
  here and elsewhere to ``joins``, which undoes joins beyond a limit that layer 1 did not
  get to see, and to ``knocks``, which erases what applicants answered. It also tells
  ``crossings`` about joins, and has the devices of a member from another server asked for
  anew (``common.devices``). Synapse calls it for every event once stored, local or not.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable, Iterable, Mapping
from dataclasses import replace
from typing import Any

from usir_synapse.common.room_state import RoomState, state_of
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.community import events as ev
from usir_synapse.community import plan, rules
from usir_synapse.community.applications import ApplicationNotices
from usir_synapse.community.joins import JoinLimits
from usir_synapse.community.knocks import Knocks
from usir_synapse.community.matrix import plain
from usir_synapse.community.reconciler import Reconciler, Scope
from usir_synapse.community.rules import Limits, Rejection, Writer
from usir_synapse.community.store import Store

logger = logging.getLogger(__name__)

CREATE = "m.room.create"
#: Event types the callbacks look at; everything else (messages) passes at once.
_WATCHED = frozenset(
    {
        *ev.DESIRED_TYPES,
        ev.STATUS,
        ev.CHANNEL,
        ev.RETENTION,
        plan.MEMBER,
        plan.PL,
        plan.JOIN_RULES,
        plan.HISTORY,
        plan.NAME,
        plan.GUEST_ACCESS,
        plan.ENCRYPTION_TYPE,
        plan.SPACE_CHILD,
        plan.SPACE_PARENT,
    }
)
#: Limits layer 1 applies to communities of other servers, which have their own.
_NO_LIMITS = Limits(
    max_channels=10**6, max_muted=10**6, min_retention_days=1, max_retention_days=10**6
)

#: What a community's space says about it, and who made the room.
_DESIRED_STATE = [*((t, None) for t in sorted(ev.DESIRED_TYPES)), (CREATE, "")]
#: Whether the service account is creating a space or a channel.
_CREATION_STATE = [(CREATE, ""), (ev.CHANNEL, ""), (ev.SETTINGS, "")]


class Callbacks:
    def __init__(
        self,
        reconciler: Reconciler,
        store: Store,
        applications: ApplicationNotices,
        knocks: Knocks,
        joins: JoinLimits,
        *,
        service_user_id: str,
        server_name: str,
        is_mine: Callable[[str], bool],
        limits: Callable[[], Limits],
        clock_ms: Callable[[], int],
        creating: Mapping[str, str | None],
        classify: Callable[[str], Awaitable[RoomClass | None]],
        recheck_devices: Callable[[Iterable[str]], Awaitable[None]],
        check_other_servers: Callable[[], bool] = lambda: True,
        joined: Callable[[str, str, str], None] = lambda room_id, user_id, event_id: None,
    ) -> None:
        """``creating``: the accounts with a community being created, and the number of the
        request. ``classify``: what a room of a community on another server is (``remote``).
        ``joined(room_id, user_id, event_id)``: a join of a room of a local community is here."""
        self._reconciler = reconciler
        self._applications = applications
        self._knocks = knocks
        self._joins = joins
        self._store = store
        self._service = service_user_id
        self._server_name = server_name
        self._is_mine = is_mine
        self._limits = limits
        self._clock_ms = clock_ms
        self._creating = creating
        self._classify = classify
        self._recheck_devices = recheck_devices
        self._check_other_servers = check_other_servers
        self._joined = joined

    # -- layer 1 --------------------------------------------------------------

    async def check_event_allowed(
        self, event: Any, state_events: RoomState
    ) -> tuple[bool, dict[str, Any] | None]:
        if event.type not in _WATCHED or not event.is_state():
            return True, None
        if event.sender == self._service:
            await self._record_creation(event, state_events)
            return True, None
        if not self._is_mine(event.sender):
            return True, None
        if event.type in ev.DESIRED_TYPES:
            await self._check_desired(event, state_events)
        elif event.type == plan.MEMBER:
            return await self._check_membership(event, state_events), None
        return True, None

    async def _check_desired(self, event: Any, state_events: RoomState) -> None:
        """Check against the space's current state, which may include desired-state
        events the reconciler has not processed yet: this server's users wrote them,
        so they passed this check (an owner's next step need not wait for the pass)."""
        space_id = event.room_id
        state = await state_of(state_events, _DESIRED_STATE)
        desired = rules.desired_from_state(state)
        if desired is None:
            return  # not a community: the event means nothing to anyone
        if space_id in self._reconciler.spaces:
            row = await self._store.space(space_id)
            if row is not None and row.encrypted and not desired.encrypted:
                desired = replace(desired, encrypted=True)
            server_name, limits = self._server_name, self._limits()
        else:
            if not self._check_other_servers():
                return
            create = state.get((CREATE, ""))
            if create is None or not _by_a_service(create, self._service):
                return
            server_name, limits = ev.user_server(create.sender), _NO_LIMITS

        async def membership(user_id: str) -> str | None:
            key = (plan.MEMBER, user_id)
            member = (await state_of(state_events, [key])).get(key)
            return member.content.get("membership") if member is not None else None

        try:
            await rules.check(
                desired,
                event.type,
                event.get_state_key() or "",
                plain(event.content),
                Writer(event.sender),
                server_name=server_name,
                service_user_id=self._service,
                limits=limits,
                membership=membership,
                now_ms=self._clock_ms(),
            )
        except Rejection as rejection:
            logger.info("refused %s from a local user: %s", event.type, rejection.reason)
            raise rejection.error(event.type) from None

    async def _check_membership(self, event: Any, state_events: RoomState) -> bool:
        room_id = event.room_id
        target = event.get_state_key() or ""
        membership = event.content.get("membership")
        if room_id in self._reconciler.spaces:
            if membership in ("leave", "ban") and target == event.sender:
                desired = rules.desired_from_state(await state_of(state_events, _DESIRED_STATE))
                if desired is not None and desired.owner == target and desired.dissolved is None:
                    # The owner transfers or dissolves the community instead.
                    raise Rejection(
                        rules.Reason.UNSUPPORTED_CHANGE, "the owner cannot leave"
                    ).error(plan.MEMBER)
            elif membership == "join":
                await self._joins.check_join(target, room_id, state_events, here=True)
            elif membership == "invite":
                await self._joins.check_room(room_id)
            return True
        space_id = self._reconciler.channel_spaces.get(room_id)
        if space_id is None:
            if membership == "join":
                await self._joins.check_join(target, room_id, state_events, here=False)
        elif membership == "invite":
            # Channel invitations go only to people the space invited or has.
            found = await self._reconciler.space_membership(space_id, target)
            if found not in ("invite", "join"):
                logger.info("refused a channel invitation for a non-member")
                return False
        return True

    async def _record_creation(self, event: Any, state_events: RoomState) -> None:
        """Remember the room of a space or channel the service account is creating."""
        if event.type not in (ev.CHANNEL, ev.SETTINGS):
            return
        state = await state_of(state_events, _CREATION_STATE)
        create = state.get((CREATE, ""))
        if create is None or create.sender != self._service:
            return
        room_id = event.room_id
        if event.type == ev.CHANNEL and (ev.CHANNEL, "") not in state:
            try:
                marker = ev.parse_channel_marker(event.content)
            except ev.InvalidContent:
                return
            if await self._store.claim_channel_room(marker.space_id, marker.key, room_id):
                self._reconciler.channel_spaces[room_id] = marker.space_id
        elif (
            event.type == ev.SETTINGS
            and (ev.SETTINGS, "") not in state
            and create.content.get("type") == "m.space"
        ):
            try:
                settings = ev.parse_settings(event.content)
            except ev.InvalidContent:
                return
            owner, now = settings.owner, self._clock_ms()
            request_id = self._creating.get(owner)
            await self._store.add_space(room_id, owner, settings.encrypted, now, request_id)
            self._reconciler.spaces.add(room_id)

    # -- triggers -------------------------------------------------------------

    async def on_new_event(self, event: Any, state_events: RoomState) -> None:
        space_id = self._reconciler.space_of(event.room_id)
        if space_id is not None and not self._is_mine(event.sender):
            # What this server's users write follows the latest that it has.
            try:
                await self._reconciler.follow_merge(space_id, event)
            except Exception as e:  # the next pass looks at the space all the same
                logger.warning("cannot tell what a merge changed: %s", type(e).__name__)
        if event.type == plan.REDACTION and _by_a_service(event, self._service):
            await self._knocks.redacted(event)
        if event.type not in _WATCHED or not event.is_state():
            return
        if event.type == plan.MEMBER and space_id in (None, event.room_id):
            self._joins.member_event(event, here=space_id is not None)
            await self._meet(event, here=space_id is not None)
        if space_id is None:
            if event.type == plan.MEMBER:
                await self._knocks.moved_elsewhere(event)
            return
        made_here = False
        if event.type == plan.MEMBER and event.content.get("membership") == "join":
            user_id = event.get_state_key() or ""
            self._joined(event.room_id, user_id, event.event_id)
            made_here = self._reconciler.made_join(event.room_id, user_id)
        if event.type == plan.MEMBER and event.room_id == space_id:
            self._applications.member_event(event)
            await self._knocks.came(event)
        if made_here or (event.sender == self._service and event.type not in ev.DESIRED_TYPES):
            return  # the reconciler's own work
        if event.type == plan.MEMBER:
            scope = Scope(members={event.get_state_key() or ""})
        else:
            scope = Scope(settings=True)
        self._reconciler.schedule(space_id, scope)

    async def _meet(self, event: Any, *, here: bool) -> None:
        """Whoever comes from another server into the space of a community, here or elsewhere,
        may have a phone that this server was not told of (``common.devices``). Synapse shows
        the join to the apps after this, and they ask for the devices then."""
        user_id = event.get_state_key() or ""
        if event.content.get("membership") != "join" or self._is_mine(user_id):
            return
        try:
            room = None if here else await self._classify(event.room_id)
            if here or (room is not None and room.kind is RoomKind.SPACE):
                await self._recheck_devices([user_id])
        except Exception as e:  # they are in all the same
            logger.warning(
                "the devices of a new member are not asked for anew: %s", type(e).__name__
            )


def _by_a_service(event: Any, service_user_id: str) -> bool:
    """Whether an event is from the service account of its sender's server.

    Every U社 server names its service account alike (``service_localpart``)."""
    localpart = service_user_id[1:].split(":", 1)[0]
    return str(event.sender).startswith(f"@{localpart}:")
