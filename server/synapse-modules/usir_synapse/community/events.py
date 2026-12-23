# SPDX-License-Identifier: AGPL-3.0-only
"""The community events of C4 (contracts/events/community/): types and strict parsing.

Every ``parse_*`` function takes an event's ``content`` and returns a frozen value, or
raises ``InvalidContent``. They check exactly what the JSON Schemas say; a test holds
them to every schema's examples and to counter-examples. Fields a parser does not know
are ignored, and so are higher versions of ``v``: receivers must read newer payloads
(contracts/events/README.md). ``*.content()`` writes only the fields of version 1.
"""

from __future__ import annotations

import re
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any, TypeGuard

from usir_synapse.common.constants import NAMESPACE

SETTINGS = f"{NAMESPACE}.community"
ROLES = f"{NAMESPACE}.community.roles"
CHANNELS = f"{NAMESPACE}.community.channels"
LISTING = f"{NAMESPACE}.community.listing"
JOIN_QUESTION = f"{NAMESPACE}.community.join_question"
MUTE = f"{NAMESPACE}.community.mute"
MUTE_ALL = f"{NAMESPACE}.community.mute_all"
DISSOLVED = f"{NAMESPACE}.community.dissolved"
FROZEN = f"{NAMESPACE}.community.frozen"
STATUS = f"{NAMESPACE}.community.status"
CHANNEL = f"{NAMESPACE}.channel"
#: To-device message from the service account to an applicant (``applications``).
APPLICATION_CLOSED = f"{NAMESPACE}.community.application_closed"
#: Extra field on membership and power-level events of the service account.
CAUSE_FIELD = f"{NAMESPACE}.cause"
#: Extra field on file messages in a files channel.
FILE_FIELD = f"{NAMESPACE}.file"
#: Extra field in the creation event of a space or a channel.
ORIGIN_FIELD = f"{NAMESPACE}.origin"
RETENTION = "m.room.retention"

#: Desired-state events and the role their writer needs (``x-usir.writer``).
OWNER_TYPES = frozenset({SETTINGS, ROLES, CHANNELS, LISTING, JOIN_QUESTION, DISSOLVED})
ADMIN_TYPES = frozenset({MUTE, MUTE_ALL})
#: What nobody but the service account decides, on behalf of the server's operator.
SERVICE_TYPES = frozenset({FROZEN})
DESIRED_TYPES = OWNER_TYPES | ADMIN_TYPES | SERVICE_TYPES

JOIN_MODES = ("open", "approval", "invite")
#: Join modes whose channels are end-to-end encrypted. Once a community used one of
#: them it stays encrypted: switching back to open is refused.
ENCRYPTED_JOIN_MODES = frozenset({"approval", "invite"})
CHANNEL_KINDS = ("chat", "announcement", "files")
#: Kinds of which a community has exactly one channel, created with it, never removed.
FIXED_KINDS = frozenset({"announcement", "files"})
FILE_UPLOADERS = ("admins", "members")
REJECT_REASONS = (
    "invalid_format",
    "insufficient_power",
    "invalid_mute_target",
    "limit_exceeded",
    "unsupported_change",
)
DAY_MS = 86_400_000
MAX_SAFE_INTEGER = 9_007_199_254_740_991

#: In lower case, like every server name of the contracts: no server with a name in upper
#: case takes part (``ctx.policy``).
_HOST = r"(?:[a-z0-9.-]+|\[[0-9a-f:.]+\])(?::[0-9]{1,5})?"
_LOCALPART = r"[a-z0-9._=/+-]+"
_SERVER_NAME_RE = re.compile(_HOST)
_USER_ID_RE = re.compile(rf"@{_LOCALPART}:{_HOST}")
_ROOM_ID_RE = re.compile(r"![A-Za-z0-9._~+/=:-]+")
_EVENT_ID_RE = re.compile(r"\$[A-Za-z0-9._~+/=:-]+")
_CHANNEL_KEY_RE = re.compile(r"[a-z0-9][a-z0-9_-]{0,31}")
_LANG_RE = re.compile(r"[A-Za-z]{2,3}(?:-[A-Za-z0-9]{2,8})*")
_CATEGORY_RE = re.compile(r"[a-z][a-z0-9_]{0,31}")


class InvalidContent(ValueError):
    """The content does not match the event's schema."""


# ---------------------------------------------------------------------------
# Field checks shared by the parsers. Patterns are matched in full: Python's ``$``
# would also accept a trailing newline, ECMA's does not.


def _object(content: Any) -> Mapping[str, Any]:
    if not isinstance(content, Mapping):
        raise InvalidContent("content must be an object")
    return content


def _has(content: Mapping[str, Any], *names: str) -> None:
    missing = [name for name in names if name not in content]
    if missing:
        raise InvalidContent(f"missing {missing}")


def _int(value: Any, name: str, *, minimum: int = 0, maximum: int | None = None) -> int:
    # JSON has one number type: 90.0 is an integer for JSON Schema, True is not.
    if isinstance(value, float) and value.is_integer():
        value = int(value)
    if not isinstance(value, int) or isinstance(value, bool):
        raise InvalidContent(f"{name} must be an integer")
    if value < minimum or (maximum is not None and value > maximum):
        raise InvalidContent(f"{name} out of range")
    return value


def _ts(value: Any, name: str) -> int:
    """A ``ts_ms`` of defs.schema.json."""
    return _int(value, name, maximum=MAX_SAFE_INTEGER)


def _version(content: Mapping[str, Any]) -> int:
    return _int(content.get("v"), "v", minimum=1)


def _str(value: Any, name: str, *, min_len: int = 0, max_len: int | None = None) -> str:
    if not isinstance(value, str):
        raise InvalidContent(f"{name} must be a string")
    # JSON Schema counts code points, like Python's len.
    if len(value) < min_len or (max_len is not None and len(value) > max_len):
        raise InvalidContent(f"{name} has the wrong length")
    return value


def _match(value: Any, name: str, pattern: re.Pattern[str], max_len: int | None = None) -> str:
    text = _str(value, name, max_len=max_len)
    if not pattern.fullmatch(text):
        raise InvalidContent(f"{name} is malformed")
    return text


def _bool(value: Any, name: str) -> bool:
    if not isinstance(value, bool):
        raise InvalidContent(f"{name} must be a boolean")
    return value


def _enum(value: Any, name: str, choices: tuple[str, ...]) -> str:
    if not isinstance(value, str) or value not in choices:
        raise InvalidContent(f"{name} must be one of {list(choices)}")
    return value


def is_server_name(value: Any) -> TypeGuard[str]:
    return isinstance(value, str) and len(value) <= 255 and bool(_SERVER_NAME_RE.fullmatch(value))


def is_user_id(value: Any) -> bool:
    return isinstance(value, str) and len(value) <= 255 and bool(_USER_ID_RE.fullmatch(value))


def is_room_id(value: Any) -> bool:
    return isinstance(value, str) and len(value) <= 255 and bool(_ROOM_ID_RE.fullmatch(value))


def is_event_id(value: Any) -> bool:
    return isinstance(value, str) and len(value) <= 255 and bool(_EVENT_ID_RE.fullmatch(value))


def is_channel_key(value: Any) -> bool:
    return isinstance(value, str) and bool(_CHANNEL_KEY_RE.fullmatch(value))


def user_server(user_id: str) -> str:
    return user_id.split(":", 1)[1]


def _user_id(value: Any, name: str) -> str:
    if not is_user_id(value):
        raise InvalidContent(f"{name} must be a user ID")
    return str(value)


# ---------------------------------------------------------------------------
# org.usir.community


@dataclass(frozen=True)
class Settings:
    owner: str
    join_mode: str
    retention_days: int
    history_visible: bool
    file_uploaders: str

    @property
    def encrypted(self) -> bool:
        return self.join_mode in ENCRYPTED_JOIN_MODES

    def content(self) -> dict[str, Any]:
        return {
            "v": 1,
            "owner": self.owner,
            "join_mode": self.join_mode,
            "retention_days": self.retention_days,
            "history_visible": self.history_visible,
            "file_uploaders": self.file_uploaders,
        }


def parse_settings(content: Any) -> Settings:
    c = _object(content)
    _has(c, "v", "owner", "join_mode", "retention_days", "history_visible", "file_uploaders")
    _version(c)
    return Settings(
        owner=_user_id(c["owner"], "owner"),
        join_mode=_enum(c["join_mode"], "join_mode", JOIN_MODES),
        retention_days=_int(c["retention_days"], "retention_days", minimum=1),
        history_visible=_bool(c["history_visible"], "history_visible"),
        file_uploaders=_enum(c["file_uploaders"], "file_uploaders", FILE_UPLOADERS),
    )


# ---------------------------------------------------------------------------
# org.usir.community.roles


@dataclass(frozen=True)
class Roles:
    admins: tuple[str, ...] = ()

    def content(self) -> dict[str, Any]:
        return {"v": 1, "admins": list(self.admins)}


NO_ADMINS = Roles()


def parse_roles(content: Any) -> Roles:
    c = _object(content)
    _has(c, "v", "admins")
    _version(c)
    admins = c["admins"]
    if not isinstance(admins, list):
        raise InvalidContent("admins must be an array")
    checked = tuple(_user_id(a, "admins[]") for a in admins)
    if len(set(checked)) != len(checked):
        raise InvalidContent("admins must be unique")
    return Roles(checked)


# ---------------------------------------------------------------------------
# org.usir.community.channels


@dataclass(frozen=True)
class ChannelSpec:
    key: str
    name: str
    kind: str
    order: int

    def content(self) -> dict[str, Any]:
        return {"key": self.key, "name": self.name, "kind": self.kind, "order": self.order}


@dataclass(frozen=True)
class Channels:
    channels: tuple[ChannelSpec, ...]

    def content(self) -> dict[str, Any]:
        return {"v": 1, "channels": [ch.content() for ch in self.channels]}

    def by_key(self) -> dict[str, ChannelSpec]:
        return {ch.key: ch for ch in self.channels}


NO_CHANNELS = Channels(())


def parse_channels(content: Any) -> Channels:
    c = _object(content)
    _has(c, "v", "channels")
    _version(c)
    items = c["channels"]
    if not isinstance(items, list):
        raise InvalidContent("channels must be an array")
    specs = []
    for item in items:
        entry = _object(item)
        _has(entry, "key", "name", "kind", "order")
        specs.append(
            ChannelSpec(
                key=_match(entry["key"], "key", _CHANNEL_KEY_RE),
                name=_str(entry["name"], "name", min_len=1, max_len=64),
                kind=_enum(entry["kind"], "kind", CHANNEL_KINDS),
                order=_int(entry["order"], "order"),
            )
        )
    return Channels(tuple(specs))


# ---------------------------------------------------------------------------
# org.usir.community.listing


@dataclass(frozen=True)
class Listing:
    listed: bool
    category: str | None = None
    tags: tuple[str, ...] | None = None
    lang: str | None = None

    def content(self) -> dict[str, Any]:
        out: dict[str, Any] = {"v": 1, "listed": self.listed}
        if self.category is not None:
            out["category"] = self.category
        if self.tags is not None:
            out["tags"] = list(self.tags)
        if self.lang is not None:
            out["lang"] = self.lang
        return out


def parse_listing(content: Any) -> Listing:
    c = _object(content)
    _has(c, "v", "listed")
    _version(c)
    listed = _bool(c["listed"], "listed")
    if listed:
        _has(c, "category", "tags", "lang")
    category = (
        _match(c["category"], "category", _CATEGORY_RE, max_len=32) if "category" in c else None
    )
    tags = None
    if "tags" in c:
        raw = c["tags"]
        if not isinstance(raw, list) or not 1 <= len(raw) <= 5:
            raise InvalidContent("tags must be an array of 1 to 5 strings")
        tags = tuple(_str(t, "tags[]", min_len=1, max_len=32) for t in raw)
        if len(set(tags)) != len(tags):
            raise InvalidContent("tags must be unique")
    lang = _match(c["lang"], "lang", _LANG_RE, max_len=35) if "lang" in c else None
    return Listing(listed, category, tags, lang)


# ---------------------------------------------------------------------------
# org.usir.community.join_question


@dataclass(frozen=True)
class JoinQuestion:
    #: None: no question (the empty content that removes one).
    question: str | None = None

    def content(self) -> dict[str, Any]:
        return {} if self.question is None else {"v": 1, "question": self.question}


NO_QUESTION = JoinQuestion()


def parse_join_question(content: Any) -> JoinQuestion:
    c = _object(content)
    if not c:
        return NO_QUESTION
    _has(c, "v", "question")
    _version(c)
    return JoinQuestion(_str(c["question"], "question", min_len=1, max_len=500))


# ---------------------------------------------------------------------------
# org.usir.community.mute (state key: the muted user's ID without the leading @)


@dataclass(frozen=True)
class Mute:
    #: None: no mute (the empty content that lifts one).
    until_ts: int | None = None

    def active(self, now_ms: int) -> bool:
        return self.until_ts is not None and self.until_ts > now_ms

    def content(self) -> dict[str, Any]:
        return {} if self.until_ts is None else {"v": 1, "until_ts": self.until_ts}


NO_MUTE = Mute()


def parse_mute(content: Any) -> Mute:
    c = _object(content)
    if not c:
        return NO_MUTE
    _has(c, "v", "until_ts")
    _version(c)
    return Mute(_ts(c["until_ts"], "until_ts"))


def mute_target(state_key: str) -> str:
    """The user a mute's state key names; ``InvalidContent`` when it names nobody."""
    return _user_id("@" + state_key, "state_key")


def mute_state_key(user_id: str) -> str:
    return user_id.removeprefix("@")


# ---------------------------------------------------------------------------
# org.usir.community.mute_all


@dataclass(frozen=True)
class MuteAll:
    enabled: bool = False

    def content(self) -> dict[str, Any]:
        return {"v": 1, "enabled": self.enabled}


NOT_MUTED_ALL = MuteAll()


def parse_mute_all(content: Any) -> MuteAll:
    c = _object(content)
    _has(c, "v", "enabled")
    _version(c)
    return MuteAll(_bool(c["enabled"], "enabled"))


# ---------------------------------------------------------------------------
# org.usir.community.dissolved


@dataclass(frozen=True)
class Dissolved:
    dissolved_ts: int

    def content(self) -> dict[str, Any]:
        return {"v": 1, "dissolved_ts": self.dissolved_ts}


def parse_dissolved(content: Any) -> Dissolved:
    c = _object(content)
    _has(c, "v", "dissolved_ts")
    _version(c)
    return Dissolved(_ts(c["dissolved_ts"], "dissolved_ts"))


# ---------------------------------------------------------------------------
# org.usir.community.frozen


@dataclass(frozen=True)
class Frozen:
    #: When the operator's closing of the community takes effect. None: it is not frozen.
    dissolves_ts: int | None = None

    def content(self) -> dict[str, Any]:
        if self.dissolves_ts is None:
            return {"v": 1, "frozen": False}
        return {"v": 1, "frozen": True, "dissolves_ts": self.dissolves_ts}


NOT_FROZEN = Frozen()


def parse_frozen(content: Any) -> Frozen:
    c = _object(content)
    _has(c, "v", "frozen")
    _version(c)
    frozen = _bool(c["frozen"], "frozen")
    if frozen:
        _has(c, "dissolves_ts")
    dissolves_ts = _ts(c["dissolves_ts"], "dissolves_ts") if "dissolves_ts" in c else None
    return Frozen(dissolves_ts) if frozen else NOT_FROZEN


# ---------------------------------------------------------------------------
# org.usir.community.application_closed (written only, by the service account)

#: Outcomes of an application that ends without the applicant getting in.
APPLICATION_OUTCOMES = ("refused", "banned", "dissolved")
#: Longest reason passed on, in characters, like the answer to the join question.
MAX_REASON = 500


@dataclass(frozen=True)
class ApplicationClosed:
    server_name: str
    space_id: str
    outcome: str
    #: The leave or ban event in the space that ended the application, and its time.
    event_id: str
    ts: int
    reason: str | None = None

    def content(self) -> dict[str, Any]:
        out: dict[str, Any] = {
            "v": 1,
            "community": {"server_name": self.server_name, "space_id": self.space_id},
            "outcome": self.outcome,
            "event_id": self.event_id,
            "ts": self.ts,
        }
        if self.reason:
            out["reason"] = self.reason[:MAX_REASON]
        return out


# ---------------------------------------------------------------------------
# org.usir.channel


@dataclass(frozen=True)
class ChannelMarker:
    space_id: str
    key: str
    kind: str

    def content(self) -> dict[str, Any]:
        return {"v": 1, "space_id": self.space_id, "key": self.key, "kind": self.kind}


def parse_channel_marker(content: Any) -> ChannelMarker:
    c = _object(content)
    _has(c, "v", "space_id", "key", "kind")
    _version(c)
    if not is_room_id(c["space_id"]):
        raise InvalidContent("space_id must be a room ID")
    return ChannelMarker(
        space_id=str(c["space_id"]),
        key=_match(c["key"], "key", _CHANNEL_KEY_RE),
        kind=_enum(c["kind"], "kind", CHANNEL_KINDS),
    )


def origin(*, encrypted: bool, channel: ChannelMarker | None = None) -> dict[str, Any]:
    """``org.usir.origin`` for the creation event of a space, or of the channel that
    ``channel`` describes. The room ID is that event's hash, so it holds for good."""
    return {"v": 1, **(channel.content() if channel else {}), "encrypted": encrypted}


# ---------------------------------------------------------------------------
# org.usir.community.status


@dataclass(frozen=True)
class Rejected:
    event_id: str
    type: str
    reason: str
    state_key: str = ""

    def content(self) -> dict[str, Any]:
        out = {"event_id": self.event_id, "type": self.type, "reason": self.reason}
        if self.state_key:
            out["state_key"] = self.state_key
        return out


@dataclass(frozen=True)
class Pending:
    """A member of an encrypted community still waiting for channel invitations."""

    user_id: str
    #: When the member joined the space: the channels have been waiting since then.
    since_ts: int
    channel_keys: tuple[str, ...]

    def content(self) -> dict[str, Any]:
        return {
            "user_id": self.user_id,
            "since_ts": self.since_ts,
            "channels": list(self.channel_keys),
        }


@dataclass(frozen=True)
class Status:
    processed_event_id: str
    channels: Mapping[str, str]
    rejected: tuple[Rejected, ...] = ()
    pending: tuple[Pending, ...] = ()
    #: Members waiting in all; ``pending`` lists at most a fixed number of them.
    pending_total: int = 0

    def content(self) -> dict[str, Any]:
        out: dict[str, Any] = {
            "v": 1,
            "processed_event_id": self.processed_event_id,
            "channels": dict(sorted(self.channels.items())),
            "rejected": [r.content() for r in self.rejected],
        }
        if self.pending_total:
            out["pending_invites"] = [p.content() for p in self.pending]
            out["pending_total"] = self.pending_total
        return out


def parse_status(content: Any) -> Status:
    c = _object(content)
    _has(c, "v", "processed_event_id", "channels", "rejected")
    _version(c)
    if not is_event_id(c["processed_event_id"]):
        raise InvalidContent("processed_event_id must be an event ID")
    channels = _object(c["channels"])
    for key, room_id in channels.items():
        if not is_channel_key(key) or not is_room_id(room_id):
            raise InvalidContent("channels maps channel keys to room IDs")
    rejected = []
    if not isinstance(c["rejected"], list):
        raise InvalidContent("rejected must be an array")
    for item in c["rejected"]:
        entry = _object(item)
        _has(entry, "event_id", "type", "reason")
        if not is_event_id(entry["event_id"]):
            raise InvalidContent("rejected[].event_id must be an event ID")
        state_key = _str(entry["state_key"], "state_key") if "state_key" in entry else ""
        rejected.append(
            Rejected(
                entry["event_id"],
                _str(entry["type"], "type"),
                _enum(entry["reason"], "reason", REJECT_REASONS),
                state_key,
            )
        )
    pending = []
    if ("pending_invites" in c) != ("pending_total" in c):
        raise InvalidContent("pending_invites and pending_total come together")
    raw_pending = c.get("pending_invites", [])
    if not isinstance(raw_pending, list) or len(raw_pending) > 100:
        raise InvalidContent("pending_invites must be an array of at most 100")
    for item in raw_pending:
        entry = _object(item)
        _has(entry, "user_id", "since_ts", "channels")
        keys = entry["channels"]
        if (
            not isinstance(keys, list)
            or not keys
            or not all(is_channel_key(k) for k in keys)
            or len(set(keys)) != len(keys)
        ):
            raise InvalidContent("pending_invites[].channels must be distinct channel keys")
        pending.append(
            Pending(
                _user_id(entry["user_id"], "user_id"),
                _ts(entry["since_ts"], "since_ts"),
                tuple(keys),
            )
        )
    total = _int(c["pending_total"], "pending_total", minimum=1) if "pending_total" in c else 0
    return Status(
        processed_event_id=c["processed_event_id"],
        channels=dict(channels),
        rejected=tuple(rejected),
        pending=tuple(pending),
        pending_total=total,
    )


# ---------------------------------------------------------------------------
# Extra fields


def cause(event_id: str, error: Mapping[str, Any] | None = None) -> dict[str, Any]:
    """The ``org.usir.cause`` value naming the event that caused an action. ``error``: why
    the action undid that event, as this server would have refused it (``joins``)."""
    value: dict[str, Any] = {"v": 1, "event_id": event_id}
    if error is not None:
        value["error"] = dict(error)
    return value


def retention_content(days: int) -> dict[str, Any]:
    return {"max_lifetime": days * DAY_MS}


PARSERS = {
    SETTINGS: parse_settings,
    ROLES: parse_roles,
    CHANNELS: parse_channels,
    LISTING: parse_listing,
    JOIN_QUESTION: parse_join_question,
    MUTE: parse_mute,
    MUTE_ALL: parse_mute_all,
    DISSOLVED: parse_dissolved,
    FROZEN: parse_frozen,
    STATUS: parse_status,
    CHANNEL: parse_channel_marker,
}
