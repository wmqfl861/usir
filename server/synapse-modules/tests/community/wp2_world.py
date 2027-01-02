# SPDX-License-Identifier: AGPL-3.0-only
"""What people decided about a community, and what a real server made of it.

- ``Server``: a Synapse (``wp2_synapse``) that can be killed and starts again where it was.
- ``Community``: what people decided, as far as the server said that it is done.
- ``differences``: where the server does not have it so, once the reconciler rests.
- ``Phone``: what an app makes of its syncs.

``wp2_people`` has people decide things at random.
"""

from __future__ import annotations

import json
import resource
import signal
import sqlite3
import subprocess
import time
from collections.abc import Iterable, Iterator
from contextlib import contextmanager
from copy import deepcopy
from pathlib import Path
from typing import Any

from wp2_synapse import NS, SERVICE, Synapse, User, free_port, q, start, write_config

MEMBER = "m.room.member"
POWER = "m.room.power_levels"
DAY_MS = 86_400_000
#: More often than anybody here does anything.
OFTEN = {"per_second": 10_000, "burst_count": 10_000}


class Wrong(Exception):
    """Something is not as people decided it."""


class Server:
    """The database is read directly: what a user is shown can be behind."""

    def __init__(self, directory: Path, tunables: dict[str, Any]) -> None:
        self._directory, port = directory, free_port()
        probes = ("closings.Closings", "deactivations.Deactivations", "short_waits.ShortWaits")
        self._config = write_config(directory, port, tunables=tunables, probes=probes)
        config = json.loads(self._config.read_text())
        config["rc_joins"] = {"local": OFTEN, "remote": OFTEN}
        config["rc_invites"] = dict.fromkeys(("per_room", "per_user", "per_issuer"), OFTEN)
        self._config.write_text(json.dumps(config))
        self.api = Synapse(f"http://127.0.0.1:{port}", directory / "homeserver.log")
        self._process: subprocess.Popen[bytes] | None = None
        #: How often the reconciler had looked at every community before the last start.
        self._looks = 0
        self.start()

    def start(self) -> None:
        self._process = start(self._directory, self._config, self.api)
        while self.api.request("GET", "/_usir/client/v1/server_info")[0] != 200:
            time.sleep(0.05)  # the module is not ready yet

    def stop(self, how: signal.Signals = signal.SIGTERM) -> None:
        if self._process is not None:
            self._process.send_signal(how)
            self._process.wait(timeout=60)
            self._looks = self._full_passes()

    @contextmanager
    def without_room(self) -> Iterator[None]:
        """Meanwhile the server can write nothing at all, as when its disk is full."""
        assert self._process is not None
        pid, limit = self._process.pid, resource.RLIMIT_FSIZE
        before = resource.prlimit(pid, limit)
        resource.prlimit(pid, limit, (0, before[1]))
        try:
            yield
        finally:
            resource.prlimit(pid, limit, before)

    def _full_passes(self) -> int:
        return self.api.log.read_text(encoding="utf-8").count(" full reconciler pass of ")

    def has_looked(self) -> bool:
        """Whether the reconciler has looked at every community since the last start."""
        return self._full_passes() > self._looks

    def rows(self, sql: str, *params: Any) -> list[tuple[Any, ...]]:
        db = sqlite3.connect(f"file:{self.api.database}?mode=ro", uri=True, timeout=30)
        try:
            return db.execute(sql, params).fetchall()
        finally:
            db.close()

    def state(self, room_id: str) -> dict[tuple[str, str], dict[str, Any]]:
        """The content of the current state."""
        events = self.rows(
            "SELECT s.type, s.state_key, j.json FROM current_state_events s"
            " JOIN event_json j USING (event_id) WHERE s.room_id = ?",
            room_id,
        )
        return {(kind, key): json.loads(event)["content"] for kind, key, event in events}

    def membership(self, room_id: str, user_id: str) -> str | None:
        """What somebody is in a room."""
        found = self.rows(
            "SELECT membership FROM current_state_events"
            " WHERE type = ? AND room_id = ? AND state_key = ?",
            *(MEMBER, room_id, user_id),
        )
        return found[0][0] if found else None


class Phone:
    """An app that makes its rooms only from what its syncs say. Like ours it keeps what it knew
    of a room when its user leaves, with what changed until then, and goes on from there when they
    come back."""

    def __init__(self, user: User) -> None:
        self._user = user
        self._since: str | None = None
        #: The event IDs of the state of each room that the user is in.
        self.rooms: dict[str, dict[tuple[str, str], str]] = {}
        #: The same of those that they have left.
        self._left: dict[str, dict[tuple[str, str], str]] = {}
        #: Where they are invited or applied.
        self.waits: dict[str, str] = {}

    def catch_up(self) -> None:
        for _ in range(20):
            if not self._sync():
                return

    def _sync(self) -> bool:
        """Whether there was anything new."""
        path = "/_matrix/client/v3/sync?timeout=0&use_state_after=true"
        since = self._since
        status, body = self._user.call("GET", path + (f"&since={q(since)}" if since else ""))
        if status != 200:
            raise Wrong(f"a sync was answered with {status} {body}")
        self._since = body["next_batch"]
        rooms = body.get("rooms", {})
        for part in ("leave", "invite", "knock"):
            for room_id, news in rooms.get(part, {}).items():
                if room_id in self.rooms:
                    self._left[room_id] = self.rooms.pop(room_id)
                self.waits.pop(room_id, None)
                if part == "leave":
                    self._learn(self._left.setdefault(room_id, {}), news)
                else:
                    self.waits[room_id] = part
        for room_id, news in rooms.get("join", {}).items():
            self.waits.pop(room_id, None)
            self._learn(self.rooms.setdefault(room_id, self._left.pop(room_id, {})), news)
        return self._since != since

    @staticmethod
    def _learn(known: dict[tuple[str, str], str], news: dict[str, Any]) -> None:
        for event in news["state_after"]["events"]:
            known[(event["type"], event["state_key"])] = event["event_id"]

    def differences(self, server: Server) -> list[str]:
        ours = "SELECT room_id, membership FROM current_state_events WHERE type = ?"
        ours += " AND state_key = ?"
        is_ = dict(server.rows(ours, MEMBER, self._user.user_id))
        waits = {room_id: is_[room_id] for room_id in is_ if is_[room_id] in ("invite", "knock")}
        # An invitation is void whose author just then lost the right to invite, and so is a join
        # with it in the same moment. Nobody tells the app of whoever was invited.
        newest = "SELECT room_id, membership, MAX(event_stream_ordering) FROM room_memberships"
        newest += " WHERE user_id = ? GROUP BY room_id"
        for room_id, membership, _ in server.rows(newest, self._user.user_id):
            void = membership in ("invite", "join") and is_.get(room_id) != membership
            if void and self.waits.get(room_id) == "invite":
                waits[room_id] = "invite"
        joined = {room_id for room_id in is_ if is_[room_id] == "join"}
        found = [] if self.waits == waits else [f"it shows {self.waits}, not {waits}"]
        found += [f"it shows {room_id}" for room_id in self.rooms.keys() - joined]
        found += [f"it does not show {room_id}" for room_id in joined - self.rooms.keys()]
        of_room = "SELECT type, state_key, event_id FROM current_state_events WHERE room_id = ?"
        for room_id in joined & self.rooms.keys():
            state = {(kind, key): event_id for kind, key, event_id in server.rows(of_room, room_id)}
            known = self.rooms[room_id]
            differ = {key for key in known.keys() | state if known.get(key) != state.get(key)}
            if differ:
                found.append(f"it does not know the state of {room_id}: {sorted(differ)[:6]}")
        return found


#: What is decided by itself: a kind, and for whom or which channel.
Key = tuple[str, ...]


class Community:
    """What people decided. ``c["settings"]`` or ``c["member", user_id]`` is what holds, None
    is nothing. The kinds:

    - ``settings``, ``admins``, ``channels``, ``name``, ``topic``, ``question``, ``listed``;
    - ``mute_all``, ``frozen``, and ``mute`` of somebody: until when;
    - ``member``: what somebody is in the space;
    - ``out`` of somebody and a channel: they left it by themselves since they came;
    - ``pins`` of a channel.
    """

    def __init__(self, space_id: str, seats: int, holds: dict[Key, Any]) -> None:
        self.space_id = space_id
        #: How many members it takes.
        self.seats = seats
        self._holds = holds
        #: Who decides what comes next.
        self.by = str(holds["settings",]["owner"])
        #: Whether it was ever for more than whoever comes; that cannot be taken back.
        self.encrypted = False
        self.dissolved = False
        #: The room of each channel, and the messages that people wrote there.
        self.rooms: dict[str, str] = {}
        self.messages: list[tuple[str, str, str]] = []
        #: The channels that were added so far.
        self.named = 0
        self.seen_rejected: set[str] = set()
        #: What the server let one of several people do who may not, by all that they know. None:
        #: nobody else does something in the same moment.
        self.not_theirs: list[str] | None = None
        self.at_rest()

    def at_rest(self) -> None:
        """The reconciler has nothing left to do, and all is as decided."""
        #: Whether nothing was decided since: then it is certain what who may do.
        self.rests = True
        #: What each thing was since then, in order, and who changed it.
        self.since: dict[Key, list[Any]] = {}
        self.wrote: dict[Key, set[str]] = {}
        #: Who lost a right, or a place where they had one; None is everybody. What they still
        #: do before the reconciler has taken it from them can be undone.
        self.taken: set[str | None] = set()
        #: Those of which every value since then can hold.
        self.unsure: set[Key] = set()
        #: What several people did in the same moment: each of these can hold.
        self.together: dict[Key, list[Any]] = {}
        #: Whether more came in that moment than there was room for. Then some of them are out
        #: again, even if others left.
        self.crowded = False
        #: Whether an admin removed the one to whom the owner had just handed it. Until the
        #: reconciler looks they have no more rights than before; then the owner stays.
        self.not_handed_on = False
        #: Whether one of them perhaps made it encrypted, or dissolved it.
        self.perhaps_encrypted = self.perhaps_dissolved = False
        #: Whether the server was killed before it answered.
        self.unanswered = False

    def __getitem__(self, key: str | Key) -> Any:
        return self._holds.get((key,) if isinstance(key, str) else key)

    def __setitem__(self, key: str | Key, value: Any) -> None:
        key = (key,) if isinstance(key, str) else key
        self.since.setdefault(key, [self[key]]).append(value)
        self.wrote.setdefault(key, set()).add(self.by)
        if self.taken & {self.by, None}:
            self.unsure.add(key)
        else:
            self.unsure.discard(key)
        self._put(key, value)

    def _put(self, key: Key, value: Any) -> None:
        if value is None:
            self._holds.pop(key, None)
        else:
            self._holds[key] = value

    def of(self, kind: str) -> dict[str, Any]:
        """All of a kind, by whom or what it is about."""
        return {key[1]: value for key, value in self._holds.items() if key[0] == kind}

    @property
    def owner(self) -> str:
        return str(self["settings"]["owner"])

    def level(self, user_id: str) -> int:
        return 90 if user_id == self.owner else 50 if user_id in self["admins"] else 0

    def members(self, *memberships: str) -> list[str]:
        return [u for u, m in self.of("member").items() if m in (memberships or ("join",))]

    def needed(self, channel: dict[str, Any]) -> int:
        """The level that it takes to write in a channel."""
        kind, uploaders = channel["kind"], self["settings"]["file_uploaders"]
        for_admins = kind == "announcement" or (kind == "files" and uploaders == "admins")
        return 50 if self["mute_all"] or for_admins else 0

    def _drop(self, key: Key) -> None:
        """It goes with something else; not if that comes back before the reconciler looks."""
        self[key] = None
        self.unsure.add(key)

    def void_mutes(self) -> None:
        """Whoever has a role is not muted."""
        for user_id in [u for u in self.of("mute") if self.level(u)]:
            self._drop(("mute", user_id))

    def drop_channel(self, channel: str) -> None:
        for key in [k for k in self._holds if k[0] in ("out", "pins") and k[-1] == channel]:
            self._drop(key)

    def becomes(self, user_id: str, membership: str) -> None:
        """Whoever comes into the space comes into every channel."""
        self["member", user_id] = membership
        if membership != "join":
            self.not_handed_on |= user_id == self.owner
            self.is_out(user_id)
        for key in [key for key in self._holds if key[:2] == ("out", user_id)]:
            self[key] = None

    def is_out(self, user_id: str) -> None:
        """Of the space, or of a channel."""
        if self.level(user_id):
            self.taken.add(user_id)

    def hand(self) -> Community:
        """What one of several people who act in the same moment knows."""
        hand = deepcopy(self)
        hand.at_rest()
        hand.rests, hand.not_theirs = False, []
        return hand

    def join_hands(self, hands: list[Community]) -> None:
        """They are done; which of them was last only the server knows."""
        self.rests = False
        self.taken = {user_id for hand in hands for user_id in hand.taken}
        for hand in hands:
            self.unsure |= hand.unsure
            self.dissolved |= hand.dissolved and not (hand.unanswered or self.taken)
            self.perhaps_dissolved |= hand.dissolved
            self.perhaps_encrypted |= hand.encrypted
            self.messages += [m for m in hand.messages if m not in self.messages]
            self.named = max(self.named, hand.named)
        for key in {key for hand in hands for key in hand.since}:
            wrote = [hand for hand in hands if key in hand.since]
            can_hold = [value for hand in wrote for value in hand.since[key][1:]]
            by = {user_id for hand in wrote for user_id in hand.wrote[key]}
            undone = key in self.unsure or self.taken & {None, *by}
            if undone or all(hand.unanswered for hand in wrote):
                can_hold.append(self[key])
            self.together[key] = can_hold
        came = {key[1] for key, can_be in self.together.items() if "join" in can_be}
        self.crowded = len({*self.members(), *came}) > self.seats

    def _had_roles(self) -> list[list[str]]:
        """Who had one for a moment, by what several people did at once."""
        owners = [settings["owner"] for settings in self.together.get(("settings",), ())]
        return [owners, *self.together.get(("admins",), ())]

    def _can_hold(self, key: Key) -> list[Any]:
        kind = key[0]
        if kind in ("out", "pins") and key[-1] not in {ch["key"] for ch in self["channels"]}:
            return [None]
        if kind == "out" and self["member", key[1]] != "join":
            return [None]
        if kind == "out" and ("member", key[1]) in self.together:
            return [None, True]
        if kind == "mute" and self.together and self.level(key[1]):
            return [None]  # who got a role in the same moment
        if key in self.together:
            can_hold = self.together[key]
        elif key in self.unsure:
            can_hold = self.since.get(key, [self[key]])
        else:
            can_hold = [self[key]]
        if kind == "admins":  # an admin who became the owner is no admin any more
            return [[user for user in admins if user != self.owner] for admins in can_hold]
        if kind == "listed" and self.together and self["settings"]["join_mode"] == "invite":
            return [*can_hold, None]
        if kind == "mute" and any(key[1] in who for who in self._had_roles()):
            return [*can_hold, None]
        if kind == "member" and self.crowded and key in self.together:
            return [*can_hold, "leave"]  # there was no room for them
        if kind == "member" and key in self.unsure:
            return [*can_hold, None]  # undone, and what it was before as well
        return can_hold

    def compare(self, said: dict[Key, Any]) -> list[str]:
        """Where the server has something that nobody decided. Of what can hold, it takes what
        the server has."""
        found = []
        # Everything else depends on the settings.
        for key in sorted(
            self._holds.keys() | said.keys() | self.together.keys(),
            key=lambda k: (k[0] != "settings", k),
        ):
            now, can_hold = said.get(key), self._can_hold(key)
            if now in can_hold:
                self._put(key, now)
            else:
                found.append(f"{' '.join(key)} is {now}, but people decided {can_hold}")
        return found


def _state_of(server: Server, c: Community) -> str | None:
    """None: the server does not know it any more."""
    sql = "SELECT state FROM usir_community_spaces WHERE space_id = ?"
    rows = server.rows(sql, c.space_id)
    return rows[0][0] if rows else None


def settled(server: Server, c: Community, since: float = 0) -> bool:
    """Whether the reconciler has nothing left to do, nor Synapse with new names and with those
    who deleted their accounts. Both may have been unable to note that something was done that
    they began before ``since``. A server that was killed may not have noted yet that there is
    something to do: it finds out as it looks at every community after the start."""
    names = "SELECT 1 FROM scheduled_tasks WHERE action = 'update_join_states'"
    names += " AND status IN ('scheduled', 'active') AND timestamp > ?"
    left = "SELECT 1 FROM usir_community_spaces WHERE space_id = ? AND pending_since > ?"
    left += " AND state <> 'dissolved'"  # as for the server, which looks at no other after a start
    since_ms = since * 1000
    busy = server.rows(names, since_ms) or server.rows(left, c.space_id, since_ms)
    busy = busy or server.rows("SELECT 1 FROM users_pending_deactivation")
    return not busy and _state_of(server, c) != "creating" and server.has_looked()


def differences(server: Server, c: Community) -> list[str]:
    """What is not as people decided. ``c.rooms`` are the rooms of its channels afterwards."""
    space = server.state(c.space_id)
    if c.perhaps_dissolved and _state_of(server, c) == "dissolved":
        c.dissolved = True
    if c.dissolved:
        return list(_not_dissolved(server, c, space))
    status = space.get((f"{NS}.community.status", ""), {})
    rooms = dict(status.get("channels", {}))
    channels = {key: server.state(room_id) for key, room_id in rooms.items()}
    waits = {one["user_id"]: set(one["channels"]) for one in status.get("pending_invites", [])}
    found = c.compare(_said(space, channels, waits))
    if found:
        return found  # the rest follows from it
    c.rooms = rooms
    some = any(("m.room.encryption", "") in state for state in channels.values())
    c.encrypted |= c["settings"]["join_mode"] != "open" or (c.perhaps_encrypted and some)
    return [
        *_in_the_space(server, c, space, rooms),
        *(line for channel in c["channels"] for line in _in_a_channel(c, channel, channels, space)),
        *_who_is_where(c, channels, waits),
        *_for_everybody(server, c),
    ]


def _said(
    space: dict[tuple[str, str], Any],
    channels: dict[str, dict[tuple[str, str], Any]],
    waits: dict[str, set[str]],
) -> dict[Key, Any]:
    """What the server has of each thing that people decide."""

    def written(kind: str, name: str) -> Any:
        return space.get((kind, ""), {}).get(name)

    said: dict[Key, Any] = {
        ("settings",): space.get((f"{NS}.community", "")),
        ("admins",): written(f"{NS}.community.roles", "admins") or [],
        ("channels",): written(f"{NS}.community.channels", "channels"),
        ("name",): written("m.room.name", "name"),
        ("topic",): written("m.room.topic", "topic"),
        ("question",): written(f"{NS}.community.join_question", "question"),
        ("listed",): written(f"{NS}.community.listing", "listed") or None,
        ("mute_all",): written(f"{NS}.community.mute_all", "enabled") or None,
        ("frozen",): written(f"{NS}.community.frozen", "frozen") or None,
    }
    for (kind, key), content in space.items():
        if kind == MEMBER and key != SERVICE:
            said["member", key] = content["membership"]
        elif kind == f"{NS}.community.mute" and content:
            said["mute", f"@{key}"] = content["until_ts"]
    for key, state in channels.items():
        said["pins", key] = state.get(("m.room.pinned_events", ""), {}).get("pinned")
        for user_id in [k[1] for k, there in said.items() if k[0] == "member" and there == "join"]:
            there = state.get((MEMBER, user_id), {}).get("membership")
            if there not in ("join", "invite") and key not in waits.get(user_id, ()):
                said["out", user_id, key] = True
    return {key: value for key, value in said.items() if value is not None}


def _in_the_space(
    server: Server, c: Community, space: dict[tuple[str, str], Any], rooms: dict[str, str]
) -> Iterable[str]:
    levels = {c.owner: 90, **dict.fromkeys(c["admins"], 50)}
    if space[(POWER, "")]["users"] != levels:
        yield f"the levels in the space are {space[(POWER, '')]['users']}"
    rule = {"open": "public", "approval": "knock", "invite": "invite"}[c["settings"]["join_mode"]]
    if (is_ := space[("m.room.join_rules", "")]["join_rule"]) != (
        "invite" if c["frozen"] else rule
    ):
        yield f"the join rule of the space is {is_}"
    if (keys := {channel["key"] for channel in c["channels"]}) != rooms.keys():
        yield f"the status names the channels {sorted(rooms)}, not {sorted(keys)}"
    children = {
        key for (kind, key), content in space.items() if kind == "m.space.child" and content
    }
    if children != set(rooms.values()):
        yield "the children of the space are not its channels"
    muted = [user_id for user_id in c.of("mute") if c.level(user_id)]
    if muted:
        yield f"{muted} have a role, and are muted"
    sql = "SELECT user_id FROM usir_community_joined WHERE space_id = ?"
    rows, members = {user_id for (user_id,) in server.rows(sql, c.space_id)}, set(c.members())
    # Whose join was undone in the same moment is looked at again when it matters.
    perhaps = {key[1] for key in c.unsure | c.together.keys() if key[0] == "member"}
    if members - rows or rows - members - perhaps:
        yield f"by the table of the communities of an account, {sorted(rows)} are in it"


def _in_a_channel(
    c: Community,
    channel: dict[str, Any],
    channels: dict[str, dict[tuple[str, str], Any]],
    space: dict[tuple[str, str], Any],
) -> Iterable[str]:
    key, chat, settings = channel["key"], channel["kind"] == "chat", c["settings"]
    if key not in channels:
        return
    state = channels[key]
    now = time.time() * 1000
    muted = {user_id: -1 for user_id, until in c.of("mute").items() if until > now}
    power = state[(POWER, "")]
    if power["users"] != {**muted, c.owner: 90, **dict.fromkeys(c["admins"], 50)}:
        yield f"the levels in #{key} are {power['users']}"
    if power["events_default"] != (100 if c["frozen"] else c.needed(channel)):
        yield f"in #{key} it takes {power['events_default']} to write"
    ought: dict[str, Any] = {
        "m.room.name": {"name": channel["name"]},
        "m.room.history_visibility": {
            "history_visibility": "shared" if settings["history_visible"] or not chat else "joined"
        },
    }
    if chat:
        ought["m.room.retention"] = {"max_lifetime": settings["retention_days"] * DAY_MS}
    for kind, content in ought.items():
        if {name: state[(kind, "")].get(name) for name in content} != content:
            yield f"in #{key}, {kind} is {state[(kind, '')]}"
    if (("m.room.encryption", "") in state) != c.encrypted:
        yield f"#{key} is {'not ' if c.encrypted else ''}encrypted"
    orders = [
        content.get("order")
        for (kind, room_id), content in space.items()
        if kind == "m.space.child" and room_id == c.rooms[key]
    ]
    if orders != [f"{channel['order']:016d}"]:
        yield f"#{key} is in the place {orders}"


def _who_is_where(
    c: Community,
    channels: dict[str, dict[tuple[str, str], Any]],
    waits: dict[str, set[str]],
) -> Iterable[str]:
    for key, state in channels.items():
        there = {
            who: content["membership"] for (kind, who), content in state.items() if kind == MEMBER
        }
        for user_id in (c.of("member").keys() | there) - {SERVICE}:
            in_space, is_ = c["member", user_id], there.get(user_id)
            can_be: tuple[str | None, ...]
            if in_space == "ban":
                can_be = ("ban",)
            elif in_space == "invite":
                can_be = (None, "leave", "invite")
            elif in_space != "join" or c["out", user_id, key]:
                can_be = (None, "leave")
            elif not c.encrypted:
                can_be = ("join",)
            else:  # somebody has to let them in, unless it was new when they were there
                can_be = ("join", "invite", *([is_] if key in waits.get(user_id, ()) else []))
            if is_ not in can_be:
                yield f"{user_id} is {is_} in #{key}, and {in_space} in the space"
            if key in waits.get(user_id, ()) and (in_space != "join" or is_ in ("join", "invite")):
                yield f"{user_id} waits for #{key}, but is {is_} there and {in_space} in the space"
    if left := {key for keys in waits.values() for key in keys} - channels.keys():
        yield f"people wait for {left}, which are over"


def _for_everybody(server: Server, c: Community) -> Iterable[str]:
    """What somebody sees who has only the link."""
    status, preview = server.api.request("GET", f"/_usir/public/v1/join_info/{q(c.space_id)}")
    mode = c["settings"]["join_mode"]
    ought = {
        "v": 1,
        "name": c["name"],
        "member_count": len(c.members()),
        "max_members": c.seats,
        "join_mode": mode,
        **({"join_question": c["question"]} if c["question"] and mode == "approval" else {}),
        **({"dissolves_ts": preview.get("dissolves_ts")} if c["frozen"] else {}),
    }
    if status != 200 or preview != ought or (c["frozen"] and not preview["dissolves_ts"]):
        yield f"the preview is {status} {preview}"


def _not_dissolved(
    server: Server, c: Community, space: dict[tuple[str, str], Any]
) -> Iterable[str]:
    if (state := _state_of(server, c)) not in ("dissolved", None):
        yield f"it was dissolved, but is {state}"
    for (kind, user_id), content in space.items():
        if kind == MEMBER and user_id != SERVICE and content["membership"] not in ("leave", "ban"):
            yield f"it was dissolved, but {user_id} is {content['membership']}"
    for key, room_id in c.rooms.items():
        if server.state(room_id).get((POWER, ""), {}).get("users"):
            yield f"it was dissolved, but people can still write in #{key}"
