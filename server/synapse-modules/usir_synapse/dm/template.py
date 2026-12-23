# SPDX-License-Identifier: AGPL-3.0-only
"""The DM template, and what makes a room a DM.

An ordinary account (anyone but the service account) creates a DM with one
``/createRoom`` request in this shape:

- ``invite``: exactly one account, not the creator; no ``invite_3pid``.
- ``initial_state``: ``m.room.encryption`` with ``m.megolm.v1.aes-sha2`` and
  ``org.usir.dm`` with a ``v`` of at least 1, both with the state key ``""``. A join
  rule, if any, is ``invite``; the history is not ``world_readable``. Nothing that
  adds accounts or ties the room to a space or a community: ``m.room.member``,
  ``m.room.third_party_invite``, ``m.space.child``, ``m.space.parent``,
  ``org.usir.channel``, ``org.usir.community`` and its ``org.usir.community.*`` types.
  Synapse applies the last entry of a type and state key, and so does the check.
- ``creation_content`` without ``type`` (a DM is no space), and with no
  ``additional_creators`` other than the invited account.
- ``preset`` absent, ``private_chat`` or ``trusted_private_chat``; ``visibility``
  absent or ``private``; no ``room_alias_name``.

Everything else is free: name, topic, power levels, room version, ``is_direct``.

A room is a DM when its state says so: created without a type by an account whose
localpart is not the service account's, ``m.room.encryption`` with megolm, and
``org.usir.dm`` written by the creator with a valid ``v``. Who else is in the room does
not change its kind (the two-account rule is ``rules``'s), nor do markers written into
it later: ``rules`` keeps this server's users from writing them into a DM. Another
server can make up a room that looks like this; what the kind decides here (how long
a DM is kept, where nudges go, who else from this server may join) gives it nothing
it could not get otherwise.
"""

from __future__ import annotations

from collections.abc import Iterable, Mapping, Set
from dataclasses import dataclass
from typing import Any

CREATE = "m.room.create"
MEMBER = "m.room.member"
ENCRYPTION = "m.room.encryption"
JOIN_RULES = "m.room.join_rules"
HISTORY = "m.room.history_visibility"
DM_MARKER = "org.usir.dm"
NUDGE = "org.usir.dm.nudge"
MEGOLM = "m.megolm.v1.aes-sha2"
SPACE_TYPE = "m.space"
COMMUNITY = "org.usir.community"
CHANNEL = "org.usir.channel"
PRESETS = frozenset({"private_chat", "trusted_private_chat"})
#: State that ties a room to a space or a community, or brings in other accounts.
TIES = frozenset(
    {"m.room.third_party_invite", "m.space.child", "m.space.parent", COMMUNITY, CHANNEL}
)
#: The state this module reads to tell a DM (``is_dm``).
KIND_STATE = ((CREATE, ""), (ENCRYPTION, ""), (DM_MARKER, ""))
#: State (with the empty state key) whose content can break a DM (``breaks``).
GUARDED = frozenset({ENCRYPTION, JOIN_RULES, HISTORY, DM_MARKER})

StateKey = tuple[str, str]


@dataclass(frozen=True)
class Entry:
    """One state event, as far as the template is concerned."""

    sender: str
    content: Mapping[str, Any]


def ties(event_type: str) -> bool:
    """State that a DM never has: it ties the room to a space or a community."""
    return event_type in TIES or event_type.startswith(COMMUNITY + ".")


def valid_marker(content: Any) -> bool:
    if not isinstance(content, Mapping):
        return False
    v = content.get("v")
    return isinstance(v, int) and not isinstance(v, bool) and v >= 1


def localpart_of(user_id: str) -> str:
    return user_id[1:].split(":", 1)[0] if user_id.startswith("@") else ""


def initial_state(raw: Any) -> dict[StateKey, Mapping[str, Any]] | None:
    """``initial_state`` as Synapse applies it, the last entry of a type and state key
    winning; None when an entry is malformed."""
    if not isinstance(raw, list):
        return None
    state: dict[StateKey, Mapping[str, Any]] = {}
    for entry in raw:
        if not isinstance(entry, Mapping):
            return None
        event_type = entry.get("type")
        state_key = entry.get("state_key", "")
        content = entry.get("content")
        if (
            not isinstance(event_type, str)
            or not isinstance(state_key, str)
            or not isinstance(content, Mapping)
        ):
            return None
        state[(event_type, state_key)] = content
    return state


def _among(value: Any, texts: Set[str]) -> bool:
    """Whether a value of any type is one of the texts: a list cannot be looked up in a set."""
    return isinstance(value, str) and value in texts


def request_problem(config: Mapping[str, Any], creator: str) -> str | None:
    """What keeps a ``/createRoom`` body from being the DM template, by the name of
    the field; None when it is one. A developer message: never log it with the account."""
    invite = config.get("invite")
    if (
        not isinstance(invite, list)
        or len(invite) != 1
        or not isinstance(invite[0], str)
        or invite[0] == creator
    ):
        return "invite"
    if config.get("invite_3pid"):
        return "invite_3pid"
    if "preset" in config and not _among(config["preset"], PRESETS):
        return "preset"
    if config.get("visibility", "private") != "private":
        return "visibility"
    if "room_alias_name" in config:
        return "room_alias_name"
    creation = config.get("creation_content", {})
    if not isinstance(creation, Mapping) or "type" in creation:
        return "creation_content"
    creators = creation.get("additional_creators")
    if creators is None:
        creators = []
    if not isinstance(creators, list) or not all(_among(c, {*invite}) for c in creators):
        return "creation_content"
    state = initial_state(config.get("initial_state", []))
    if state is None:
        return "initial_state"
    for (event_type, state_key), content in state.items():
        if event_type == MEMBER or ties(event_type):
            return "initial_state"
        if state_key == "" and breaks(event_type, content):
            return "initial_state"
    encryption = state.get((ENCRYPTION, ""))
    if encryption is None or not valid_marker(state.get((DM_MARKER, ""))):
        return "initial_state"
    return None


def breaks(event_type: str, content: Mapping[str, Any]) -> bool:
    """State with the empty state key whose content a DM cannot have. ``org.usir.dm``
    only breaks the DM when its content is invalid; who may write it is ``rules``'s."""
    if event_type == ENCRYPTION:
        return content.get("algorithm") != MEGOLM
    if event_type == JOIN_RULES:
        return content.get("join_rule") != "invite"
    if event_type == HISTORY:
        return content.get("history_visibility") == "world_readable"
    if event_type == DM_MARKER:
        return not valid_marker(content)
    return False


def entries(state: Mapping[StateKey, Any]) -> dict[StateKey, Entry]:
    """Synapse's state events (with ``sender`` and ``content``) as entries."""
    found = {}
    for key, event in state.items():
        content = getattr(event, "content", None)
        sender = getattr(event, "sender", None)
        if isinstance(content, Mapping) and isinstance(sender, str):
            found[key] = Entry(sender, content)
    return found


def invite_state(event: Any) -> Any:
    """The raw ``invite_room_state`` of an invite from another server. Synapse 1.167's
    events keep ``unsigned`` in an object of their own that has ``get`` but is no
    ``Mapping``."""
    get = getattr(getattr(event, "unsigned", None), "get", None)
    return get("invite_room_state") if callable(get) else None


def stripped_entries(stripped: Any) -> dict[StateKey, Entry]:
    """The state another server sends with an invite (``invite_room_state``: stripped
    events, or whole events since MSC4311). Nobody has checked it yet."""
    found: dict[StateKey, Entry] = {}
    if not isinstance(stripped, list | tuple):
        return found
    for item in stripped:
        if not isinstance(item, Mapping):
            continue
        event_type, state_key = item.get("type"), item.get("state_key")
        content, sender = item.get("content"), item.get("sender")
        if (
            isinstance(event_type, str)
            and isinstance(state_key, str)
            and isinstance(content, Mapping)
            and isinstance(sender, str)
        ):
            found[(event_type, state_key)] = Entry(sender, content)
    return found


def is_dm(state: Mapping[StateKey, Entry], service_localpart: str) -> bool:
    create = state.get((CREATE, ""))
    if create is None or "type" in create.content:
        return False
    if localpart_of(create.sender) == service_localpart:
        return False
    encryption = state.get((ENCRYPTION, ""))
    if encryption is None or encryption.content.get("algorithm") != MEGOLM:
        return False
    marker = state.get((DM_MARKER, ""))
    return marker is not None and marker.sender == create.sender and valid_marker(marker.content)


def is_community(state: Mapping[StateKey, Entry]) -> bool:
    """A community's space or channel, by what the community's server writes: as WP2's
    classifier of other servers' rooms (``community.remote``) decides after the join."""
    create = state.get((CREATE, ""))
    if create is None:
        return False
    if create.content.get("type") == SPACE_TYPE:
        return (COMMUNITY, "") in state
    channel = state.get((CHANNEL, ""))
    return channel is not None and channel.sender == create.sender


def accounts(state: Iterable[StateKey]) -> set[str]:
    """Every account with a membership in the room, those who left or were banned too."""
    return {state_key for event_type, state_key in state if event_type == MEMBER}
