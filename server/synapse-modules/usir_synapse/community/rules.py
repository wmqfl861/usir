# SPDX-License-Identifier: AGPL-3.0-only
"""Which desired-state events take effect: the checks both layers share.

Layer 1 (``callbacks``) runs ``check`` in ``check_event_allowed`` on the events this
server's users send and refuses the event with a USIR_ code. Layer 2 (``reconciler``)
runs it again on every desired-state event in the space, including those other
servers' admins wrote, against the state that was accepted before; a rejected event
has no effect, its reason goes into ``org.usir.community.status`` and the reconciler
writes the accepted content back over it, so the space's state shows what is in effect.
"""

from __future__ import annotations

import enum
from collections.abc import Awaitable, Callable, Iterable, Mapping
from dataclasses import dataclass, field, replace
from typing import Any

from usir_synapse.common.error_codes import (
    USIR_COMMUNITY_INVALID_MUTE_TARGET,
    USIR_COMMUNITY_INVALID_STATE,
    USIR_COMMUNITY_LIMIT_EXCEEDED,
    USIR_COMMUNITY_UNSUPPORTED_CHANGE,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.community import events as ev


class Role(enum.IntEnum):
    MEMBER = 0
    ADMIN = 50
    OWNER = 90


class Reason(enum.StrEnum):
    """``reason`` of a rejected event in ``org.usir.community.status``."""

    INVALID_FORMAT = "invalid_format"
    INSUFFICIENT_POWER = "insufficient_power"
    INVALID_MUTE_TARGET = "invalid_mute_target"
    LIMIT_EXCEEDED = "limit_exceeded"
    UNSUPPORTED_CHANGE = "unsupported_change"


class Rejection(Exception):
    def __init__(self, reason: Reason, detail: str, params: Mapping[str, Any] | None = None):
        super().__init__(detail)
        self.reason = reason
        #: For developers and logs only; never personal data.
        self.detail = detail
        #: ``limit`` and ``max`` of USIR_COMMUNITY_LIMIT_EXCEEDED.
        self.params = dict(params or {})

    def error(self, event_type: str) -> UsirError:
        """The error that refuses the event in layer 1."""
        if self.reason is Reason.INVALID_MUTE_TARGET:
            return UsirError(USIR_COMMUNITY_INVALID_MUTE_TARGET, self.detail)
        if self.reason is Reason.LIMIT_EXCEEDED:
            return UsirError(USIR_COMMUNITY_LIMIT_EXCEEDED, self.detail, **self.params)
        if self.reason is Reason.UNSUPPORTED_CHANGE:
            return UsirError(USIR_COMMUNITY_UNSUPPORTED_CHANGE, self.detail)
        return UsirError(USIR_COMMUNITY_INVALID_STATE, self.detail, event_type=event_type)


#: How much of the power levels of a channel may go to people, in bytes: the owner, the
#: admins and whoever is muted are listed there one by one. Matrix allows an event 64 KiB; all
#: the rest of this one takes less than 4.
LEVELS_BYTES = 60_000


@dataclass(frozen=True)
class Limits:
    max_channels: int = 30
    max_muted: int = 200
    min_retention_days: int = 7
    max_retention_days: int = 365


#: What is in effect of accepted events that a later one made void, by type and state key.
type Leftovers = dict[tuple[str, str], dict[str, Any]]


@dataclass(frozen=True)
class Desired:
    """The accepted desired state of one community."""

    settings: ev.Settings
    roles: ev.Roles = ev.NO_ADMINS
    channels: ev.Channels = ev.NO_CHANNELS
    listing: ev.Listing | None = None
    join_question: ev.JoinQuestion | None = None
    #: Muted users (by user ID) with their mute; lifted mutes are not kept.
    mutes: Mapping[str, ev.Mute] = field(default_factory=dict)
    mute_all: ev.MuteAll = ev.NOT_MUTED_ALL
    dissolved: ev.Dissolved | None = None
    frozen: ev.Frozen = ev.NOT_FROZEN
    #: Sticky: the community used an encrypted join mode at some point.
    encrypted: bool = False

    @property
    def owner(self) -> str:
        return self.settings.owner

    @property
    def admins(self) -> frozenset[str]:
        return frozenset(self.roles.admins) - {self.settings.owner}

    @property
    def is_frozen(self) -> bool:
        """The operator is closing the community: nobody changes anything in it, except
        that the owner may still dissolve it."""
        return self.frozen.dissolves_ts is not None

    def role(self, user_id: str) -> Role:
        if user_id == self.settings.owner:
            return Role.OWNER
        if user_id in self.admins:
            return Role.ADMIN
        return Role.MEMBER

    def active_mutes(self, now_ms: int) -> dict[str, int]:
        """Muted ordinary members and when each mute ends."""
        return {
            user: mute.until_ts
            for user, mute in self.mutes.items()
            if mute.until_ts is not None and mute.active(now_ms) and self.role(user) is Role.MEMBER
        }

    def levels(self, now_ms: int) -> dict[str, int]:
        """Everyone whose level in the channels is not 0. Who owns and runs the community comes
        first, whoever is muted has what they leave of the event (``check``)."""
        levels = {self.owner: int(Role.OWNER)}
        levels.update({admin: int(Role.ADMIN) for admin in sorted(self.admins)})
        muted = sorted(self.active_mutes(now_ms))
        levels.update(dict.fromkeys(muted[: _fitting(muted, besides=levels)], -1))
        return levels

    def apply(self, event_type: str, state_key: str, value: Any) -> tuple[Desired, Leftovers]:
        """The state with one accepted event applied, and what that leaves of others.

        A mute whose target becomes the owner or an admin is void, and an admin who becomes
        the owner leaves the list of admins. Both for good, so the reconciler writes what is
        left over those events: a later demotion does not bring the mute back, and an owner
        who hands the community on keeps no rights (R06-20). A community that was listed and
        became invite-only at the same moment is not listed.
        """
        if event_type == ev.SETTINGS:
            new = replace(self, settings=value, encrypted=self.encrypted or value.encrypted)
        elif event_type == ev.ROLES:
            new = replace(self, roles=value)
        elif event_type == ev.CHANNELS:
            new = replace(self, channels=value)
        elif event_type == ev.LISTING:
            new = replace(self, listing=value)
        elif event_type == ev.JOIN_QUESTION:
            new = replace(self, join_question=value)
        elif event_type == ev.MUTE:
            mutes = dict(self.mutes)
            target = ev.mute_target(state_key)
            if value.until_ts is None:
                mutes.pop(target, None)
            else:
                mutes[target] = value
            new = replace(self, mutes=mutes)
        elif event_type == ev.MUTE_ALL:
            new = replace(self, mute_all=value)
        elif event_type == ev.DISSOLVED:
            new = replace(self, dissolved=value)
        elif event_type == ev.FROZEN:
            new = replace(self, frozen=value)
        else:
            raise ValueError(f"{event_type} is not a desired-state event")
        left: Leftovers = {}
        if new.owner in new.roles.admins:
            new = replace(new, roles=ev.Roles(tuple(a for a in new.roles.admins if a != new.owner)))
            left[(ev.ROLES, "")] = new.roles.content()
        voided = sorted(user for user in new.mutes if new.role(user) is not Role.MEMBER)
        if voided:
            new = replace(new, mutes={u: m for u, m in new.mutes.items() if u not in voided})
            left.update(((ev.MUTE, ev.mute_state_key(u)), ev.NO_MUTE.content()) for u in voided)
        if new.listing is not None and new.listing.listed and new.settings.join_mode == "invite":
            new = replace(new, listing=replace(new.listing, listed=False))
            left[(ev.LISTING, "")] = new.listing.content()
        return new, left


def _fitting(users: Iterable[str], *, besides: Iterable[str]) -> int:
    """How many of the users, from the first on, the power levels of a channel can list, with
    all of ``besides`` in there."""
    room = LEVELS_BYTES - sum(map(_listed_bytes, besides))
    fitting = 0
    for user in users:
        room -= _listed_bytes(user)
        if room < 0:
            break
        fitting += 1
    return fitting


def _listed_bytes(user_id: str) -> int:
    """A user ID is ASCII without a quote or a backslash (``events``)."""
    return len(f'"{user_id}":90,')


#: Space membership of a user (join, invite, leave, ban, knock) or None.
MembershipLookup = Callable[[str], Awaitable[str | None]]


@dataclass(frozen=True)
class Writer:
    user_id: str
    #: The service account, or someone whose event was checked before.
    is_trusted: bool = False
    #: Their power was enough when they wrote it, whatever they are now.
    had_power: bool = False


async def check(
    desired: Desired,
    event_type: str,
    state_key: str,
    content: Any,
    writer: Writer,
    *,
    server_name: str,
    service_user_id: str,
    limits: Limits,
    membership: MembershipLookup,
    now_ms: int,
) -> Any:
    """The parsed value if the event may take effect; raises ``Rejection`` otherwise.

    ``desired`` is the state before the event; ``server_name`` the community's server.
    The service account may write anything that parses.
    """
    parser = ev.PARSERS[event_type]
    if event_type == ev.MUTE:
        try:
            target = ev.mute_target(state_key)
        except ev.InvalidContent:
            raise Rejection(Reason.INVALID_FORMAT, "mute state key is not a user ID") from None
    elif state_key != "":
        raise Rejection(Reason.INVALID_FORMAT, f"{event_type} has the empty state key")
    try:
        value = parser(content)
    except ev.InvalidContent as e:
        raise Rejection(Reason.INVALID_FORMAT, f"{event_type}: {e}") from None
    if writer.is_trusted:
        return value
    if desired.dissolved is not None:
        raise Rejection(Reason.UNSUPPORTED_CHANGE, "the community is dissolved")
    if event_type in ev.SERVICE_TYPES:
        raise Rejection(Reason.INSUFFICIENT_POWER, f"{event_type} is the service account's")
    needed = Role.OWNER if event_type in ev.OWNER_TYPES else Role.ADMIN
    if desired.role(writer.user_id) < needed and not writer.had_power:
        raise Rejection(Reason.INSUFFICIENT_POWER, f"{event_type} needs {needed.name.lower()}")
    if desired.is_frozen and event_type != ev.DISSOLVED and not writer.had_power:
        raise Rejection(Reason.UNSUPPORTED_CHANGE, "the community is frozen")

    if event_type == ev.SETTINGS:
        await _check_settings(desired, value, server_name, service_user_id, limits, membership)
    elif event_type == ev.ROLES:
        await _check_roles(desired, value, service_user_id, membership)
    elif event_type == ev.CHANNELS:
        _check_channels(desired, value, limits)
    elif event_type == ev.LISTING:
        if value.listed and desired.settings.join_mode == "invite":
            raise Rejection(Reason.UNSUPPORTED_CHANGE, "invite-only communities are not listed")
    elif event_type == ev.MUTE and value.until_ts is not None:
        if desired.role(target) is not Role.MEMBER or target == service_user_id:
            raise Rejection(Reason.INVALID_MUTE_TARGET, "only ordinary members can be muted")
        if value.active(now_ms):
            _check_muted(desired, target, limits, now_ms)
    return value


async def _check_settings(
    desired: Desired,
    new: ev.Settings,
    server_name: str,
    service_user_id: str,
    limits: Limits,
    membership: MembershipLookup,
) -> None:
    old = desired.settings
    if new.owner != old.owner:
        # The community follows its owner's server, so the owner stays on it.
        if new.owner == service_user_id:
            raise Rejection(Reason.UNSUPPORTED_CHANGE, "the service account owns nothing")
        if ev.user_server(new.owner) != server_name:
            raise Rejection(Reason.UNSUPPORTED_CHANGE, "the new owner is on another server")
        if await membership(new.owner) != "join":
            raise Rejection(Reason.UNSUPPORTED_CHANGE, "the new owner is not a member")
    if desired.encrypted and not new.encrypted:
        raise Rejection(Reason.UNSUPPORTED_CHANGE, "an encrypted community cannot become open")
    if new.join_mode == "invite" and desired.listing is not None and desired.listing.listed:
        raise Rejection(Reason.UNSUPPORTED_CHANGE, "delist the community before invite-only")
    if not limits.min_retention_days <= new.retention_days <= limits.max_retention_days:
        raise Rejection(
            Reason.LIMIT_EXCEEDED,
            "retention_days outside the server's range",
            {"limit": "retention_days", "max": limits.max_retention_days},
        )


async def _check_roles(
    desired: Desired, new: ev.Roles, service_user_id: str, membership: MembershipLookup
) -> None:
    if desired.owner in new.admins or service_user_id in new.admins:
        raise Rejection(Reason.UNSUPPORTED_CHANGE, "neither the owner nor the service is an admin")
    appointed = sorted(set(new.admins) - desired.admins)
    most = _fitting(new.admins, besides=[desired.owner])
    if appointed and most < len(new.admins):
        raise Rejection(Reason.LIMIT_EXCEEDED, "too many admins", {"limit": "admins", "max": most})
    for user in appointed:
        if await membership(user) != "join":
            raise Rejection(Reason.UNSUPPORTED_CHANGE, "a new admin is not a member")


def _check_muted(desired: Desired, target: str, limits: Limits, now_ms: int) -> None:
    """Whether one more can be muted, if ``target`` is not yet."""
    muted = desired.active_mutes(now_ms)
    if target in muted:
        return
    most = min(
        limits.max_muted, _fitting([*muted, target], besides=[desired.owner, *desired.admins])
    )
    if len(muted) >= most:
        raise Rejection(
            Reason.LIMIT_EXCEEDED,
            "too many muted members",
            {"limit": "muted_members", "max": most},
        )


def _check_channels(desired: Desired, new: ev.Channels, limits: Limits) -> None:
    keys = [ch.key for ch in new.channels]
    if len(set(keys)) != len(keys):
        raise Rejection(Reason.INVALID_FORMAT, "channel keys are not unique")
    if len(keys) > limits.max_channels:
        raise Rejection(
            Reason.LIMIT_EXCEEDED,
            "too many channels",
            {"limit": "channels", "max": limits.max_channels},
        )
    old = desired.channels.by_key()
    for ch in new.channels:
        if ch.key in old and old[ch.key].kind != ch.kind:
            raise Rejection(Reason.UNSUPPORTED_CHANGE, "a channel's kind cannot change")
    for kind in sorted(ev.FIXED_KINDS):
        before = {ch.key for ch in desired.channels.channels if ch.kind == kind}
        after = {ch.key for ch in new.channels if ch.kind == kind}
        if before != after:
            raise Rejection(Reason.UNSUPPORTED_CHANGE, f"the {kind} channel stays as it is")


def neutral_content(event_type: str) -> dict[str, Any] | None:
    """What the reconciler writes over a rejected event when nothing was accepted before."""
    if event_type == ev.MUTE:
        return ev.NO_MUTE.content()
    if event_type == ev.MUTE_ALL:
        return ev.MuteAll(False).content()
    if event_type == ev.LISTING:
        return ev.Listing(False).content()
    if event_type == ev.JOIN_QUESTION:
        return ev.NO_QUESTION.content()
    if event_type == ev.FROZEN:
        return ev.NOT_FROZEN.content()
    return None


def desired_from_state(state: Mapping[tuple[str, str], Any]) -> Desired | None:
    """The desired state as a space's current state shows it, for communities of other
    servers. ``state`` maps ``(type, state_key)`` to events with a ``content``.
    Unparseable events are skipped; None if the settings are missing or invalid."""

    def parsed(event_type: str, parser: Callable[[Any], Any]) -> Any:
        event = state.get((event_type, ""))
        if event is None:
            return None
        try:
            return parser(event.content)
        except ev.InvalidContent:
            return None

    settings = parsed(ev.SETTINGS, ev.parse_settings)
    if settings is None:
        return None
    mutes = {}
    for (event_type, state_key), event in state.items():
        if event_type != ev.MUTE:
            continue
        try:
            mute = ev.parse_mute(event.content)
            target = ev.mute_target(state_key)
        except ev.InvalidContent:
            continue
        if mute.until_ts is not None:
            mutes[target] = mute
    desired = Desired(
        settings=settings,
        roles=parsed(ev.ROLES, ev.parse_roles) or ev.Roles(),
        channels=parsed(ev.CHANNELS, ev.parse_channels) or ev.Channels(()),
        listing=parsed(ev.LISTING, ev.parse_listing),
        join_question=parsed(ev.JOIN_QUESTION, ev.parse_join_question),
        mutes=mutes,
        mute_all=parsed(ev.MUTE_ALL, ev.parse_mute_all) or ev.MuteAll(),
        dissolved=parsed(ev.DISSOLVED, ev.parse_dissolved),
        frozen=parsed(ev.FROZEN, ev.parse_frozen) or ev.NOT_FROZEN,
        encrypted=settings.encrypted,
    )
    return desired
