# SPDX-License-Identifier: AGPL-3.0-only
"""What every room of a community should look like. Pure functions, no I/O.

The reconciler reads the rooms' current state, asks this module for the target and
executes the difference as the service account. Every target is computed from the
accepted desired state and the space's membership alone, never from a record of what
was done before, so a pass that stopped half-way (an error, a restart) is completed by
the next one.

Power levels (the service account is the rooms' creator, with unlimited power in room
version 12, and never appears in ``users``):

- space: owner 90, admins 50; owner-level settings 90, mutes 50, everything else only
  the service account. Members are invited, kicked and banned in the space with the
  Matrix rules (50; kicking needs a higher level, so admins cannot touch each other).
- channels: owner 90, admins 50, muted members -1; sending needs 0 in chat channels,
  50 in announcements, 0 or 50 in group files (``file_uploaders``) and 50 everywhere
  while everyone is muted. Inviting needs 50 (approvers hand over encrypted history
  with the invitation); kicking, banning and every setting only the service account.
- while the community is frozen everybody keeps their level, but all there is to do with
  it is dissolving the community, for the owner, and deleting one's own messages.
"""

from __future__ import annotations

import enum
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any

from usir_synapse.community import events as ev
from usir_synapse.community.rules import Desired, Role

SERVICE_ONLY = 100
#: Upgrading a room needs more than any user can have: only the creator.
TOMBSTONE_LEVEL = 150
ENCRYPTION = {"algorithm": "m.megolm.v1.aes-sha2"}
SPACE_JOIN_RULES = {"open": "public", "approval": "knock", "invite": "invite"}
PL = "m.room.power_levels"
JOIN_RULES = "m.room.join_rules"
HISTORY = "m.room.history_visibility"
NAME = "m.room.name"
GUEST_ACCESS = "m.room.guest_access"
ENCRYPTION_TYPE = "m.room.encryption"
SPACE_CHILD = "m.space.child"
SPACE_PARENT = "m.space.parent"
MEMBER = "m.room.member"
REDACTION = "m.room.redaction"

_SERVICE_ONLY_TYPES = (
    PL,
    JOIN_RULES,
    HISTORY,
    ENCRYPTION_TYPE,
    GUEST_ACCESS,
    "m.room.server_acl",
    "m.room.canonical_alias",
)

#: The power levels of a channel that is over: only the service account, which created the
#: room, can still do anything in it, on every server.
SILENCE = {
    "users": {},
    "users_default": 0,
    "events": {},
    "events_default": SERVICE_ONLY,
    "state_default": SERVICE_ONLY,
    "invite": SERVICE_ONLY,
    "kick": SERVICE_ONLY,
    "ban": SERVICE_ONLY,
    "redact": SERVICE_ONLY,
}

StateKey = tuple[str, str]


def _frozen(users: Mapping[str, int], events: Mapping[str, int]) -> dict[str, Any]:
    """Only ``events`` can be sent, by whoever has the level for them, and otherwise only the
    service account can do anything in the room. ``users`` are the same as ever, so that
    everything is as it was if the operator takes the closing of the community back."""
    return {
        **SILENCE,
        "users": dict(users),
        "events": {"m.room.tombstone": TOMBSTONE_LEVEL, **events},
        "notifications": {"room": SERVICE_ONLY},
    }


def space_power_levels(desired: Desired) -> dict[str, Any]:
    users = {desired.owner: int(Role.OWNER)}
    users.update({admin: int(Role.ADMIN) for admin in sorted(desired.admins)})
    if desired.is_frozen:
        return _frozen(users, {ev.DISSOLVED: int(Role.OWNER)})
    events: dict[str, int] = dict.fromkeys(_SERVICE_ONLY_TYPES, SERVICE_ONLY)
    events.update(
        {
            "m.room.tombstone": TOMBSTONE_LEVEL,
            "m.room.pinned_events": SERVICE_ONLY,
            SPACE_CHILD: SERVICE_ONLY,
            ev.STATUS: SERVICE_ONLY,
            "m.room.name": int(Role.OWNER),
            "m.room.avatar": int(Role.OWNER),
            "m.room.topic": int(Role.OWNER),
        }
    )
    events.update(dict.fromkeys(sorted(ev.OWNER_TYPES), int(Role.OWNER)))
    events.update(dict.fromkeys(sorted(ev.ADMIN_TYPES), int(Role.ADMIN)))
    return {
        "users": users,
        "users_default": 0,
        "events": events,
        "events_default": SERVICE_ONLY,
        "state_default": SERVICE_ONLY,
        "invite": int(Role.ADMIN),
        "kick": int(Role.ADMIN),
        "ban": int(Role.ADMIN),
        "redact": SERVICE_ONLY,
        "notifications": {"room": SERVICE_ONLY},
    }


def send_level(desired: Desired, kind: str) -> int:
    if kind == "announcement":
        level = int(Role.ADMIN)
    elif kind == "files":
        level = int(Role.ADMIN) if desired.settings.file_uploaders == "admins" else 0
    else:
        level = 0
    if desired.mute_all.enabled:
        level = max(level, int(Role.ADMIN))
    return level


def channel_power_levels(desired: Desired, kind: str, now_ms: int) -> dict[str, Any]:
    users = desired.levels(now_ms)
    if desired.is_frozen:
        return _frozen(users, {REDACTION: 0})
    events: dict[str, int] = dict.fromkeys(_SERVICE_ONLY_TYPES, SERVICE_ONLY)
    events.update(
        {
            "m.room.tombstone": TOMBSTONE_LEVEL,
            "m.room.name": SERVICE_ONLY,
            "m.room.avatar": SERVICE_ONLY,
            "m.room.topic": SERVICE_ONLY,
            "m.room.pinned_events": int(Role.ADMIN),
            SPACE_PARENT: SERVICE_ONLY,
            ev.CHANNEL: SERVICE_ONLY,
            ev.RETENTION: SERVICE_ONLY,
        }
    )
    return {
        "users": users,
        "users_default": 0,
        "events": events,
        "events_default": send_level(desired, kind),
        "state_default": SERVICE_ONLY,
        "invite": int(Role.ADMIN),
        "kick": SERVICE_ONLY,
        "ban": SERVICE_ONLY,
        "redact": int(Role.ADMIN),
        "notifications": {"room": int(Role.ADMIN)},
    }


def channel_join_rules(space_id: str) -> dict[str, Any]:
    allow = [{"type": "m.room_membership", "room_id": space_id}]
    return {"join_rule": "restricted", "allow": allow}


def channel_history(desired: Desired, kind: str) -> str:
    if kind == "chat" and not desired.settings.history_visible:
        return "joined"
    return "shared"


def child_order(order: int) -> str:
    """``order`` of ``m.space.child``: sorts like the integer (at most 50 characters)."""
    return f"{order:016d}"


def channel_target(
    desired: Desired, space_id: str, spec: ev.ChannelSpec, server_name: str, now_ms: int
) -> dict[StateKey, dict[str, Any]]:
    """Every state event of a channel the service account keeps in line."""
    target: dict[StateKey, dict[str, Any]] = {
        (PL, ""): channel_power_levels(desired, spec.kind, now_ms),
        (JOIN_RULES, ""): channel_join_rules(space_id),
        (HISTORY, ""): {"history_visibility": channel_history(desired, spec.kind)},
        (NAME, ""): {"name": spec.name},
        (GUEST_ACCESS, ""): {"guest_access": "forbidden"},
        (ev.CHANNEL, ""): ev.ChannelMarker(space_id, spec.key, spec.kind).content(),
        (SPACE_PARENT, space_id): {"via": [server_name], "canonical": True},
    }
    if spec.kind == "chat":
        target[(ev.RETENTION, "")] = ev.retention_content(desired.settings.retention_days)
    if desired.encrypted:
        target[(ENCRYPTION_TYPE, "")] = dict(ENCRYPTION)
    return target


def space_target(
    desired: Desired,
    channel_rooms: Mapping[str, str],
    removed_rooms: list[str],
    server_name: str,
) -> dict[StateKey, dict[str, Any]]:
    """The space's state the service account keeps in line. ``channel_rooms`` maps the
    keys of existing channels to their rooms; ``removed_rooms`` are no longer listed."""
    # Whoever has an invitation can still come in while the community is frozen, to read.
    join_rule = "invite" if desired.is_frozen else SPACE_JOIN_RULES[desired.settings.join_mode]
    target: dict[StateKey, dict[str, Any]] = {
        (PL, ""): space_power_levels(desired),
        (JOIN_RULES, ""): {"join_rule": join_rule},
    }
    for spec in desired.channels.channels:
        room_id = channel_rooms.get(spec.key)
        if room_id is not None:
            target[(SPACE_CHILD, room_id)] = {
                "via": [server_name],
                "order": child_order(spec.order),
                "suggested": True,
            }
    for room_id in removed_rooms:
        target[(SPACE_CHILD, room_id)] = {}
    return target


def differs(key: StateKey, current: Mapping[str, Any] | None, target: Mapping[str, Any]) -> bool:
    """Whether the current content must be replaced to reach the target."""
    if current is None:
        return bool(target)
    if key[0] == ENCRYPTION_TYPE:
        # Encryption cannot be switched off; its parameters are the clients' business.
        return current.get("algorithm") != target.get("algorithm")
    seen = {k: v for k, v in current.items() if k != ev.CAUSE_FIELD}
    return seen != dict(target)


# ---------------------------------------------------------------------------
# Membership of channels


class Op(enum.StrEnum):
    #: A user of this server joins: the reconciler joins in the user's name.
    JOIN = "join"
    INVITE = "invite"
    KICK = "kick"
    BAN = "ban"
    UNBAN = "unban"


@dataclass(frozen=True)
class Member:
    """A user's current membership in one room."""

    membership: str
    sender: str
    ts: int
    event_id: str
    displayname: str | None = None
    avatar_url: str | None = None


@dataclass(frozen=True)
class ChannelRoom:
    room_id: str
    key: str
    kind: str
    created_ts: int
    #: The channel-list event that created the channel: the cause of the first invites.
    created_by: str


@dataclass(frozen=True)
class Decision:
    op: Op | None = None
    #: The event the action follows from, for ``org.usir.cause``.
    cause: str | None = None
    #: An encrypted community's member waiting for an approver to invite them here.
    pending: bool = False
    #: Follows from when the user came into the space. The latest join event does not always
    #: tell: a new name or picture is another one (``matrix.Rooms.entered``).
    by_entry: bool = False


NOTHING = Decision()
PENDING = Decision(pending=True, by_entry=True)


def channel_membership(
    user_id: str,
    space: Member | None,
    channel: Member | None,
    room: ChannelRoom,
    *,
    encrypted: bool,
    local: bool,
) -> Decision:
    """What the reconciler does about one user in one channel, ``space`` being the join they
    came in with if they are in the space.

    - Banned from the space: banned here too. Not banned there: not banned here.
    - Joined the space: may stay invited or joined; a channel the user left after
      joining the space stays left. Otherwise this server's users are joined and others
      invited, which spares every one of their joins the way through this server. In an
      encrypted community only the members from before the channel existed: later ones
      wait for an approver's invitation (``pending``), which carries the history keys.
    - Invited to the space: may hold a channel invitation, nothing more.
    - Anything else: removed from the channel.
    """
    in_channel = channel.membership if channel else None
    if space is not None and space.membership == "ban":
        return NOTHING if in_channel == "ban" else Decision(Op.BAN, space.event_id)
    if channel is not None and in_channel == "ban":
        return Decision(Op.UNBAN, space.event_id if space else channel.event_id)
    if space is not None and space.membership == "join":
        if in_channel in ("join", "invite"):
            return NOTHING
        if (
            channel is not None
            and in_channel == "leave"
            and channel.sender == user_id
            and channel.ts >= space.ts
        ):
            return NOTHING
        founder = space.ts < room.created_ts
        if encrypted and not founder:
            return PENDING
        cause = room.created_by if founder else space.event_id
        return Decision(Op.JOIN if local else Op.INVITE, cause, by_entry=not founder)
    if space is not None and space.membership == "invite":
        if in_channel in ("join", "knock"):
            return Decision(Op.KICK, space.event_id)
        return NOTHING
    if channel is not None and in_channel in ("join", "invite", "knock"):
        return Decision(Op.KICK, space.event_id if space else channel.event_id)
    return NOTHING
