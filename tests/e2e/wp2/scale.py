# SPDX-License-Identifier: AGPL-3.0-only
"""Measurements for verification report 04: community-wide operations at the scale of
the verification table, on the two development servers.

    python3 scale.py ops                    # 30 channels: every operation, both servers
    python3 scale.py ops --members 5000     # the same in a community at its upper limit
    python3 scale.py approve                # approving 10 people in a row, 30 channels
    python3 scale.py newchannel --members 5000
    python3 scale.py remote --space … --stamp …   # members of hs2 come into that community
    python3 scale.py many --communities 400 --members 6   # many small communities on hs1

Needs ``tools/dev/env.sh up`` (``USIR_DEV_LIMITS=baseline`` for the rate limits of the
configuration baseline) with the current module code loaded. Every measurement is
printed as one JSON line and appended to ``--out``. The app's part (a member of the
other server joining channels, a reviewer sending channel invitations) is played by
plain Matrix requests that wait out 429 answers the way the app will.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import threading
import time
from collections.abc import Callable, Iterable
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from harness import (
    CHANNELS,
    HS1,
    HS2,
    MUTE,
    MUTE_ALL,
    PL,
    ROLES,
    SETTINGS,
    Homeserver,
    User,
    compose,
    fill,
    q,
    restart,
    sql,
    store_tunables,
    wait_for,
)

CHANNEL_COUNT = 30
TIMEOUT_S = 600
RESULTS: list[dict[str, Any]] = []
#: The owner's own requests count against the owner's rc_message under the baseline.
OWNER_LIMITS: Limited
OUT: Path | None = None
_lock = threading.Lock()


def record(name: str, **values: Any) -> None:
    entry = {"name": name, **values}
    line = json.dumps(entry, ensure_ascii=False)
    print(line, flush=True)
    with _lock:
        RESULTS.append(entry)
        if OUT is not None:
            with OUT.open("a", encoding="utf-8") as fh:
                fh.write(line + "\n")


class Limited:
    """Counts the 429 answers a client had to wait out, and the channel joins refused
    because the community's server had not yet seen the member's join of the space."""

    def __init__(self) -> None:
        self.count = 0
        self.waited_s = 0.0
        self.too_early = 0
        self.timeouts = 0
        self._lock = threading.Lock()

    def call(self, user: User, method: str, path: str, body: Any = None) -> Any:
        early = 0
        timeouts = 0
        while True:
            try:
                status, answer = user.call(method, path, body)
            except TimeoutError:
                # A join of a big room can outlast the client's timeout; joins and state
                # writes are idempotent, so the app sends the request again.
                timeouts += 1
                with self._lock:
                    self.timeouts += 1
                if timeouts > 5:
                    raise
                continue
            if status == 200:
                return answer
            if status == 403 and "required rooms" in str(answer.get("error")) and early < 20:
                # A restricted join checked by a server that has not received the
                # space join yet: the app tries again shortly.
                early += 1
                with self._lock:
                    self.too_early += 1
                time.sleep(0.5)
                continue
            if status != 429:
                raise AssertionError(f"{method} {path.split('?')[0]}: {status} {answer}")
            wait = max(int(answer.get("retry_after_ms", 1000)), 50) / 1000
            with self._lock:
                self.count += 1
                self.waited_s += wait
            time.sleep(wait)


OWNER_LIMITS = Limited()


def seconds(probe: Callable[[], bool], what: str, timeout_s: float = TIMEOUT_S) -> float:
    start = time.monotonic()
    wait_for(what, lambda: probe() or None, timeout_s)
    return round(time.monotonic() - start, 2)


def in_list(rooms: Iterable[str]) -> str:
    return ", ".join(f"'{r}'" for r in rooms)


def memberships(server: Homeserver, rooms: Iterable[str], user_id: str) -> dict[str, str]:
    rows = sql(
        server,
        "SELECT room_id, membership FROM current_state_events WHERE type = 'm.room.member'"
        f" AND state_key = '{user_id}' AND room_id IN ({in_list(rooms)})",
    )
    return dict(line.split("|", 1) for line in rows.splitlines() if line)


def power(server: Homeserver, rooms: Iterable[str]) -> dict[str, dict[str, Any]]:
    rows = sql(
        server,
        "SELECT c.room_id, j.json FROM current_state_events c JOIN event_json j"
        f" USING (event_id) WHERE c.type = '{PL}' AND c.room_id IN ({in_list(rooms)})",
    )
    found = {}
    for line in rows.splitlines():
        room_id, raw = line.split("|", 1)
        found[room_id] = json.loads(raw)["content"]
    return found


def state_count(server: Homeserver, rooms: Iterable[str], event_type: str) -> int:
    return int(
        sql(
            server,
            "SELECT count(*) FROM current_state_events WHERE"
            f" type = '{event_type}' AND room_id IN ({in_list(rooms)})",
        )
    )


def joined_count(server: Homeserver, room_id: str) -> int:
    return int(
        sql(
            server,
            "SELECT count(*) FROM current_state_events WHERE type = 'm.room.member'"
            f" AND room_id = '{room_id}' AND membership = 'join'",
        )
    )


def communities(server: Homeserver) -> int:
    return int(sql(server, "SELECT count(*) FROM usir_community_spaces WHERE state <> 'dissolved'"))


def peak_memory(server: Homeserver) -> int:
    """MiB the Synapse process had in memory at most since it started."""
    status = compose("exec", "-T", server.service, "cat", "/proc/1/status").stdout
    line = next(line for line in status.splitlines() if line.startswith("VmHWM:"))
    return int(line.split()[1]) // 1024


def limits() -> str:
    """loose or baseline: the limits file hs1 was started with."""
    cmdline = compose("exec", "-T", "hs1", "cat", "/proc/1/cmdline").stdout
    for arg in cmdline.split("\0"):
        if arg.startswith("/config/limits-"):
            return arg.removeprefix("/config/limits-").removesuffix(".yaml")
    return "unknown"


# ---------------------------------------------------------------------------
# A community with 30 channels


def thirty_channels(owner: User, space_id: str, **settings: Any) -> dict[str, str]:
    listing = owner.content(space_id, CHANNELS)
    extra = [
        {"key": f"c{i:02d}", "name": f"频道{i:02d}", "kind": "chat", "order": 3 + i}
        for i in range(CHANNEL_COUNT - len(listing["channels"]))
    ]
    OWNER_LIMITS.call(
        owner,
        "PUT",
        f"/_matrix/client/v3/rooms/{q(space_id)}/state/{q(CHANNELS)}/",
        {**listing, "channels": [*listing["channels"], *extra]},
    )
    return owner.channels(space_id, count=CHANNEL_COUNT, timeout_s=TIMEOUT_S)


def join_channels(user: User, rooms: Iterable[str], via: str | None, limited: Limited) -> None:
    """The app of a member joining the channels one after another."""
    suffix = f"?via={q(via)}" if via else ""
    for room_id in rooms:
        limited.call(user, "POST", f"/_matrix/client/v3/join/{q(room_id)}{suffix}", {})


def fill_community(rooms: list[str], prefix: str, count: int) -> None:
    """Put ``count`` members of hs1 into the space and every channel, and wait until hs1
    is done with what that leaves to do at its next start."""
    began = time.monotonic()
    fill(HS1, prefix, count, rooms)
    record("ops.filled", members=count, seconds=round(time.monotonic() - began, 1))
    latest = "SELECT max(stream_id) FROM current_state_delta_stream"
    seconds(
        lambda: sql(HS1, f"SELECT stream_id >= ({latest}) FROM stats_incremental_position") == "t",
        "the room statistics of hs1",
        1800,
    )


def ops(stamp: str, members: int, space_id: str | None = None, *, keep: bool = False) -> None:
    """``space_id``: the community of an earlier run, already filled. ``keep``: leave out
    what cannot be undone, so that the community can be measured again."""
    owner = HS1.login(f"scaleowner{stamp}")
    if space_id is None:
        space_id = owner.create_community()
        start = time.monotonic()
        rooms = list(thirty_channels(owner, space_id).values())
        record("ops.channels_created", seconds=round(time.monotonic() - start, 2))
        if members > 3:  # the owner and the two members the operations are about
            fill_community([space_id, *rooms], f"scale{stamp}x", members - 3)
    channels = owner.channels(space_id, count=CHANNEL_COUNT)
    rooms = list(channels.values())
    chats = [r for k, r in channels.items() if k not in ("announcements", "files")]

    local = HS1.login(f"scalelocal{stamp}")
    local.ok("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    record(
        "ops.local_member_joined_30_channels",
        seconds=seconds(
            lambda: (
                set(memberships(HS1, rooms, local.user_id).values()) == {"join"}
                and len(memberships(HS1, rooms, local.user_id)) == CHANNEL_COUNT
            ),
            "the local member in every channel",
        ),
    )

    remote = HS2.login(f"scaleremote{stamp}")
    limited = Limited()
    begin = time.monotonic()
    limited.call(remote, "POST", f"/_matrix/client/v3/join/{q(space_id)}?via={HS1.name}", {})
    join_channels(remote, rooms, HS1.name, limited)
    record(
        "ops.remote_member_joined_30_channels_by_app",
        seconds=round(time.monotonic() - begin, 2),
        rate_limited=limited.count,
        waited_s=round(limited.waited_s, 1),
        joins_before_the_space_join_arrived=limited.too_early,
    )

    for target, server_label in ((local, "local"), (remote, "remote")):
        operations(owner, space_id, rooms, chats, target, server_label)
    record(
        "ops.memory",
        hs1_peak_mib=peak_memory(HS1),
        hs2_peak_mib=peak_memory(HS2),
        space=space_id,
        general=channels["general"],
        owner=owner.user_id,
        member=f"@scale{stamp}x0:{HS1.name}" if members > 3 else None,
    )

    if keep:
        return
    # Last, because it cannot be undone: open -> approval encrypts all 30 channels.
    settings = owner.content(space_id, SETTINGS)
    OWNER_LIMITS.call(
        owner,
        "PUT",
        f"/_matrix/client/v3/rooms/{q(space_id)}/state/{q(SETTINGS)}/",
        {**settings, "join_mode": "approval"},
    )
    record(
        "ops.join_mode_approval_30_channels",
        seconds=seconds(
            lambda: state_count(HS1, rooms, "m.room.encryption") == CHANNEL_COUNT,
            "every channel encrypted",
        ),
    )


def operations(
    owner: User,
    space_id: str,
    rooms: list[str],
    chats: list[str],
    target: User,
    label: str,
) -> None:
    user_id = target.user_id
    # The admin's own requests count against the admin's rc_message: waited out
    # before the clock of each measurement starts.
    admin = Limited()

    def put(event_type: str, state_key: str, content: dict[str, Any]) -> None:
        admin.call(
            owner,
            "PUT",
            f"/_matrix/client/v3/rooms/{q(space_id)}/state/{q(event_type)}/{q(state_key)}",
            content,
        )

    def act(action: str) -> None:
        admin.call(
            owner,
            "POST",
            f"/_matrix/client/v3/rooms/{q(space_id)}/{action}",
            {"user_id": user_id},
        )

    def levels(value: int | None) -> bool:
        found = power(HS1, rooms)
        return len(found) == CHANNEL_COUNT and all(
            pl.get("users", {}).get(user_id) == value for pl in found.values()
        )

    def everywhere(membership: str) -> bool:
        found = memberships(HS1, rooms, user_id)
        return len(found) == CHANNEL_COUNT and set(found.values()) == {membership}

    def measure(name: str, probe: Callable[[], bool]) -> None:
        record(f"ops.{label}.{name}", seconds=seconds(probe, f"{name} of the {label} member"))

    until = int(time.time() * 1000) + 3_600_000
    put(MUTE, target.state_key, {"v": 1, "until_ts": until})
    measure("mute", lambda: levels(-1))
    put(MUTE, target.state_key, {})
    measure("unmute", lambda: levels(None))
    put(ROLES, "", {"v": 1, "admins": [user_id]})
    measure("appoint_admin", lambda: levels(50))
    put(ROLES, "", {"v": 1, "admins": []})
    measure("dismiss_admin", lambda: levels(None))
    act("kick")
    measure("kick", lambda: everywhere("leave"))
    act("ban")
    measure("ban", lambda: everywhere("ban"))
    act("unban")
    measure("unban", lambda: everywhere("leave"))
    record(f"ops.{label}.admin_rate_limited", count=admin.count, waited_s=round(admin.waited_s, 1))
    if label == "local":
        # Everyone muted: the send level of the chat channels goes up.
        put(MUTE_ALL, "", {"v": 1, "enabled": True})
        record(
            "ops.mute_all",
            seconds=seconds(
                lambda: all(pl.get("events_default") == 50 for pl in power(HS1, chats).values()),
                "everyone muted",
            ),
        )
        put(MUTE_ALL, "", {"v": 1, "enabled": False})
        record(
            "ops.unmute_all",
            seconds=seconds(
                lambda: all(pl.get("events_default") == 0 for pl in power(HS1, chats).values()),
                "everyone unmuted",
            ),
        )


# ---------------------------------------------------------------------------
# Members of the other server


def remote(stamp: str, space_id: str) -> None:
    """Members of hs2 come into the community of an earlier ``ops`` run and go. The first
    is the slowest: hs2 fetches every room with all its members. Only a community that hs2
    never had a user in shows that, so the run is worth something once."""
    owner = HS1.login(f"scaleowner{stamp}")
    rooms = list(owner.channels(space_id, count=CHANNEL_COUNT).values())
    comes("first", HS2.login(f"remotea{stamp}"), space_id, rooms)
    comes("right_after_the_first", HS2.login(f"remoteb{stamp}"), space_id, rooms)
    record(
        "remote.hs2_completed_its_copies",
        seconds=seconds(
            lambda: sql(HS2, "SELECT count(*) FROM partial_state_rooms") == "0",
            "hs2's copies of the rooms",
        ),
    )
    time.sleep(5)  # and hs2 is idle
    later = HS2.login(f"remotec{stamp}")
    comes("later", later, space_id, rooms)
    comes("later_at_once", HS2.login(f"remoted{stamp}"), space_id, rooms, waits=False)
    later.leave(space_id)
    record(
        "remote.left_every_channel",
        seconds=seconds(
            lambda: set(memberships(HS1, rooms, later.user_id).values()) == {"leave"},
            "the member out of every channel",
        ),
    )


def comes(label: str, user: User, space_id: str, rooms: list[str], *, waits: bool = True) -> None:
    """``user`` joins the space and then the channels one after another: each once hs2 has
    the invitation to it (``waits``), or without looking for one."""
    limited = Limited()

    def invited() -> list[str] | None:
        found = sql(
            HS2,
            "SELECT room_id FROM local_current_membership WHERE membership = 'invite'"
            f" AND user_id = '{user.user_id}' AND room_id IN ({in_list(rooms)})",
        )
        return found.splitlines() or None

    start_ms = time.time() * 1000
    begin = time.monotonic()
    limited.call(user, "POST", f"/_matrix/client/v3/join/{q(space_id)}?via={HS1.name}", {})
    in_space = round(time.monotonic() - begin, 1)
    waiting = list(rooms)
    each = []
    while waiting:
        ready = waiting
        if waits:
            ready = wait_for("an invitation", invited, TIMEOUT_S)
        started = time.monotonic()
        join_channels(user, ready[:1], HS1.name, limited)
        each.append(round(time.monotonic() - started, 1))
        waiting.remove(ready[0])
    took = round(time.monotonic() - begin, 1)
    arrivals = sql(
        HS2,
        "SELECT received_ts FROM events WHERE type = 'm.room.member' AND sender <> state_key"
        f" AND state_key = '{user.user_id}' AND received_ts >= {start_ms:.0f}"
        f" AND room_id IN ({in_list(rooms)})",
    )
    invitations = sorted(round((int(ts) - start_ms) / 1000, 1) for ts in arrivals.splitlines())
    record(
        f"remote.{label}",
        seconds=took,
        space_s=in_space,
        refused=limited.too_early,
        rate_limited=limited.count,
        invitations=len(invitations),
        first_invitation_s=invitations[0] if invitations else None,
        last_invitation_s=invitations[-1] if invitations else None,
        channel_median_s=sorted(each)[len(each) // 2],
        channel_slowest_s=max(each),
        channels_s=each,
    )


# ---------------------------------------------------------------------------
# Approving 10 people in a row


def approve(stamp: str, count: int = 10) -> None:
    owner = HS1.login(f"reviewer{stamp}")
    space_id = owner.create_community()
    channels = thirty_channels(owner, space_id)
    rooms = list(channels.values())
    settings = owner.content(space_id, SETTINGS)
    OWNER_LIMITS.call(
        owner,
        "PUT",
        f"/_matrix/client/v3/rooms/{q(space_id)}/state/{q(SETTINGS)}/",
        {**settings, "join_mode": "approval"},
    )
    seconds(
        lambda: state_count(HS1, rooms, "m.room.encryption") == CHANNEL_COUNT,
        "every channel encrypted",
    )
    applicants = [(HS1 if i % 2 == 0 else HS2).login(f"applicant{i}x{stamp}") for i in range(count)]
    for person in applicants:
        person.ok("POST", f"/_matrix/client/v3/knock/{q(space_id)}?via={HS1.name}", {"reason": ""})
    seconds(
        lambda: all(
            memberships(HS1, [space_id], p.user_id).get(space_id) == "knock" for p in applicants
        ),
        "every knock on hs1",
    )

    reviewer = Limited()
    begin = time.monotonic()
    per_person = []
    for person in applicants:
        started = time.monotonic()
        for room_id in [space_id, *rooms]:
            reviewer.call(
                owner,
                "POST",
                f"/_matrix/client/v3/rooms/{q(room_id)}/invite",
                {"user_id": person.user_id},
            )
        per_person.append(round(time.monotonic() - started, 2))
    record(
        "approve.reviewer_sent_all_invitations",
        people=count,
        invitations=count * (CHANNEL_COUNT + 1),
        seconds=round(time.monotonic() - begin, 2),
        per_person_s=per_person,
        rate_limited=reviewer.count,
        waited_s=round(reviewer.waited_s, 1),
    )

    joiner = Limited()
    begin = time.monotonic()

    def accept(person: User) -> None:
        via = None if person.server is HS1 else HS1.name
        suffix = f"?via={q(via)}" if via else ""
        joiner.call(person, "POST", f"/_matrix/client/v3/join/{q(space_id)}{suffix}", {})
        join_channels(person, rooms, via, joiner)

    with ThreadPoolExecutor(max_workers=count) as pool:
        list(pool.map(accept, applicants))
    record(
        "approve.applicants_joined_everything",
        seconds=round(time.monotonic() - begin, 2),
        rate_limited=joiner.count,
        waited_s=round(joiner.waited_s, 1),
        joins_before_the_space_join_arrived=joiner.too_early,
    )
    record(
        "approve.nothing_pending",
        seconds=seconds(
            lambda: not (owner.status(space_id) or {}).get("pending_invites"),
            "an empty waiting list",
        ),
    )


# ---------------------------------------------------------------------------
# A new channel in a large community


def logins(server: Homeserver, localparts: list[str], workers: int = 8) -> list[User]:
    with ThreadPoolExecutor(max_workers=workers) as pool:
        return list(pool.map(server.login, localparts))


def joined_members(server: Homeserver, room_id: str) -> set[str]:
    rows = sql(
        server,
        "SELECT state_key FROM current_state_events WHERE type = 'm.room.member'"
        f" AND room_id = '{room_id}' AND membership = 'join'",
    )
    return set(rows.splitlines())


def newchannel(
    stamp: str,
    members: int,
    remote: int,
    space_id: str | None = None,
    key: str = "new",
    *,
    filled: bool = False,
) -> None:
    """``space_id``: carry on with the community of an earlier run; ``key``: the new channel;
    ``filled``: hs1's members are put in at once instead of joining."""
    owner = HS1.login(f"bigowner{stamp}")
    if space_id is None:
        space_id = owner.create_community()
        if filled:
            rooms = [space_id, *owner.channels(space_id).values()]
            fill_community(rooms, f"big{stamp}x", members - 1 - remote)
    channels = owner.channels(space_id)
    already = joined_members(HS1, space_id)
    everywhere = already.intersection(*(joined_members(HS1, r) for r in channels.values()))
    local = [f"big{stamp}x{i}" for i in range(members - 1 - remote)]
    far = [f"bigr{stamp}x{i}" for i in range(remote)]
    begin = time.monotonic()
    # A carried-on run logs in only the members still to join (and one member for
    # the latency test): every login adds a device, which the other server fetches.
    people = logins(
        HS1, [lp for i, lp in enumerate(local) if i == 0 or f"@{lp}:{HS1.name}" not in already]
    )
    others = logins(HS2, [lp for lp in far if f"@{lp}:{HS2.name}" not in everywhere])
    record(
        "newchannel.logins",
        members=len(people) + len(others),
        seconds=round(time.monotonic() - begin, 2),
    )

    limited = Limited()
    begin = time.monotonic()

    def join(user: User) -> None:
        via = HS1.name if user.server is HS2 else None
        suffix = f"?via={q(via)}" if via else ""
        if user.user_id not in already:
            limited.call(user, "POST", f"/_matrix/client/v3/join/{q(space_id)}{suffix}", {})
        if via:
            join_channels(user, channels.values(), via, limited)

    with ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(join, [*people, *others]))
    record(
        "newchannel.space_joins",
        members=members,
        joined_before=len(already),
        seconds=round(time.monotonic() - begin, 2),
        rate_limited=limited.count,
        joins_before_the_space_join_arrived=limited.too_early,
        timed_out=limited.timeouts,
    )
    general = channels["general"]
    record(
        "newchannel.reconciler_caught_up_with_the_joins",
        members=members,
        seconds=seconds(lambda: joined_count(HS1, general) >= members, "everyone in general", 7200),
    )

    listing = owner.content(space_id, CHANNELS)
    order = max(channel["order"] for channel in listing["channels"]) + 1
    added = {"key": key, "name": f"新频道 {key}", "kind": "chat", "order": order}
    wanted = len(listing["channels"]) + 1
    OWNER_LIMITS.call(
        owner,
        "PUT",
        f"/_matrix/client/v3/rooms/{q(space_id)}/state/{q(CHANNELS)}/",
        {**listing, "channels": [*listing["channels"], added]},
    )
    begin = time.monotonic()

    def new_room() -> str | None:
        # The reconciler's own table: the room exists before its members are added
        # (the status is written at the end of the pass).
        found = sql(
            HS1,
            "SELECT room_id FROM usir_community_channels WHERE space_id ="
            f" '{space_id}' AND channel_key = '{key}' AND room_id IS NOT NULL",
        )
        return found or None

    new = wait_for("the new channel's room", new_room, TIMEOUT_S)
    created = round(time.monotonic() - begin, 2)
    progress: list[tuple[int, float]] = []
    local_members = members - remote
    while True:
        joined = joined_count(HS1, new)
        progress.append((joined, round(time.monotonic() - begin, 1)))
        if joined >= local_members + 1:  # and the service account
            break
        if time.monotonic() - begin > 7200:
            raise AssertionError(f"only {joined} of {local_members} joined in two hours")
        time.sleep(2)
    invited = 0
    if remote:
        invited_at = seconds(
            lambda: (
                int(
                    sql(
                        HS1,
                        "SELECT count(*) FROM current_state_events WHERE type = 'm.room.member'"
                        f" AND room_id = '{new}' AND membership = 'invite'",
                    )
                )
                >= remote
            ),
            "every remote member invited",
            7200,
        )
        invited = remote
    else:
        invited_at = 0.0
    record(
        "newchannel.everyone_in_the_new_channel",
        members=members,
        remote=remote,
        room_created_s=created,
        local_joined_s=progress[-1][1],
        remote_invited_after_s=invited_at,
        invited=invited,
        status_written_s=seconds(
            lambda: len((owner.status(space_id) or {}).get("channels", {})) == wanted,
            "the new channel in the status",
        ),
        progress=progress[:: max(1, len(progress) // 40)],
    )
    record(
        "newchannel.rooms",
        owner=owner.user_id,
        member=people[0].user_id,
        big=new,
        general=general,
    )
    latency(owner, people[0], new)


SYNC_FILTER = json.dumps(
    {
        "presence": {"types": []},
        "account_data": {"types": []},
        "room": {
            "state": {"types": []},
            "ephemeral": {"types": []},
            "account_data": {"types": []},
            "timeline": {"limit": 20, "types": ["m.room.message"]},
        },
    }
)


def delivery(sender: User, receiver: User, room_id: str, samples: int) -> dict[str, float]:
    """Milliseconds to send a message, and from sending it to the receiver's sync."""
    path = f"/_matrix/client/v3/sync?filter={q(SYNC_FILTER)}"
    since = [receiver.ok("GET", path + "&timeout=0")["next_batch"]]

    def listen(stop: threading.Event, arrived: dict[str, float], wanted: list[str]) -> None:
        while not stop.is_set():
            body = receiver.ok("GET", f"{path}&timeout=10000&since={q(since[0])}")
            since[0] = body["next_batch"]
            room = body.get("rooms", {}).get("join", {}).get(room_id, {})
            for event in room.get("timeline", {}).get("events", []):
                arrived.setdefault(event["event_id"], time.monotonic())
            if wanted and wanted[0] in arrived:
                return

    sends, deliveries = [], []
    for i in range(samples):
        arrived: dict[str, float] = {}
        wanted: list[str] = []
        stop = threading.Event()
        listener = threading.Thread(target=listen, args=(stop, arrived, wanted))
        listener.start()
        time.sleep(0.3)  # the long poll is waiting
        while True:  # only the attempt that got through is timed
            began = time.monotonic()
            status, body = sender.send_text(room_id, f"测量 {i}")
            if status != 429:
                break
            time.sleep(max(int(body.get("retry_after_ms", 1000)), 50) / 1000)
        assert status == 200, body
        sends.append(time.monotonic() - began)
        wanted.append(body["event_id"])
        listener.join(timeout=30)
        stop.set()
        if body["event_id"] in arrived:
            deliveries.append(arrived[body["event_id"]] - began)
        listener.join()

    def ms(values: list[float], share: float) -> float:
        ordered = sorted(values)
        return round(ordered[min(int(len(ordered) * share), len(ordered) - 1)] * 1000, 1)

    return {
        "send_median_ms": ms(sends, 0.5),
        "send_p90_ms": ms(sends, 0.9),
        "delivered": len(deliveries),
        "delivery_median_ms": ms(deliveries, 0.5) if deliveries else -1,
        "delivery_p90_ms": ms(deliveries, 0.9) if deliveries else -1,
    }


def latency(owner: User, member: User, big: str, label: str = "", samples: int = 20) -> None:
    """Messages in the big room and in a two-member room: the cost of the callbacks."""
    small_owner = HS1.login(f"smallowner{label}{int(time.time())}")
    small_space = small_owner.create_community()
    small = small_owner.channels(small_space)["general"]
    small_member = HS1.login(f"smallmember{label}{int(time.time())}")
    small_member.ok("POST", f"/_matrix/client/v3/join/{q(small_space)}", {})
    # Joins the channel itself, as an app would: with the callbacks switched off for a
    # comparison, the reconciler does not see the space join.
    OWNER_LIMITS.call(small_member, "POST", f"/_matrix/client/v3/join/{q(small)}", {})
    for size, sender, receiver, room_id in (
        ("big", owner, member, big),
        ("small", small_owner, small_member, small),
    ):
        record(
            f"latency{label}.{size}_room",
            members=joined_count(HS1, room_id),
            **delivery(sender, receiver, room_id, samples),
        )


# ---------------------------------------------------------------------------
# Many small communities on one server


#: An account may be in 200 communities.
PER_ACCOUNT = 150
#: What hs1 logs after a look at every community (``Community.full_passes``).
LOOK = re.compile(
    r"full reconciler pass of (\d+) communities .* took (\d+) ms, the slowest (\d+) ms,"
    r" with pauses of (\d+) ms"
)


def cpu_s(server: Homeserver) -> float:
    """Seconds of processor time that the Synapse process used since it started."""
    fields = compose("exec", "-T", server.service, "cat", "/proc/1/stat").stdout.rsplit(")", 1)[1]
    return sum(int(field) for field in fields.split()[11:13]) / 100


def many(stamp: str, count: int, members: int) -> None:
    """hs1 looks at every community after a start, and then regularly. With many small ones
    there: how long that takes, and how long a message takes meanwhile. And otherwise, which
    is measured first: hs1 has to be up for some minutes by then."""
    lacking = max(0, count - communities(HS1))
    owners = logins(HS1, [f"many{stamp}o{i}" for i in range(lacking)])
    people = [
        logins(HS1, [f"many{stamp}m{i}x{n}" for n in range(1, members)])
        for i in range(0, lacking, PER_ACCOUNT)
    ]

    def create(i: int) -> None:
        space_id = owners[i].create_community()
        for person in people[i // PER_ACCOUNT]:
            OWNER_LIMITS.call(person, "POST", f"/_matrix/client/v3/join/{q(space_id)}", {})

    with ThreadPoolExecutor(max_workers=6) as pool:
        list(pool.map(create, range(lacking)))
    sender, receiver = logins(HS1, [f"many{stamp}sender", f"many{stamp}receiver"])
    space_id = sender.create_community()
    receiver.ok("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    room_id = sender.channels(space_id)["general"]
    receiver.ok("POST", f"/_matrix/client/v3/join/{q(room_id)}", {})

    def messages() -> dict[str, float]:
        cpu, began = cpu_s(HS1), time.monotonic()
        values = delivery(sender, receiver, room_id, 30)
        busy = (cpu_s(HS1) - cpu) / (time.monotonic() - began)
        return {"synapse_cpu_percent": round(100 * busy), **values}

    def logged() -> list[tuple[str, ...]]:
        log = compose("logs", "--no-log-prefix", "--since", since, HS1.service).stdout
        return LOOK.findall(log)

    def look(number: int) -> dict[str, int | bool]:
        """Messages while hs1 looks at every community for the first or second time."""
        values = messages()
        still = len(logged()) < number
        wait_for("a look at every community", lambda: len(logged()) >= number, TIMEOUT_S)
        names = ("communities", "took_ms", "slowest_ms", "pauses_ms")
        found = dict(zip(names, map(int, logged()[number - 1]), strict=True))
        return {**found, "messages_all_meanwhile": still, **values}

    record("many.otherwise", **messages())
    store_tunables(HS1, {"community.full_pass_interval_s": 60})
    since = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    restart(HS1)
    record("many.after_a_start", **look(1))
    time.sleep(60)  # hs1 asks every minute whether it is time to look again
    record("many.regular", **look(2))
    store_tunables(HS1, {"community.full_pass_interval_s": None})
    restart(HS1)


def main() -> None:
    global OUT
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "scenario", choices=["ops", "remote", "approve", "newchannel", "latency", "many"]
    )
    parser.add_argument("--room", help="latency: the big room of an earlier newchannel run")
    parser.add_argument("--owner", help="latency: its owner's localpart")
    parser.add_argument("--member", help="latency: a member's localpart")
    parser.add_argument("--label", default="", help="latency: a suffix for the record names")
    parser.add_argument("--space", help="ops, remote, newchannel: carry on with this community")
    parser.add_argument(
        "--stamp", help="ops, remote, newchannel: the stamp of the run that made it"
    )
    parser.add_argument("--key", default="new", help="newchannel: key of the channel to add")
    parser.add_argument(
        "--members", type=int, help="newchannel: 5000; ops: the three needed; many: of each"
    )
    parser.add_argument("--communities", type=int, default=400, help="many: how many on hs1")
    parser.add_argument("--keep", action="store_true", help="ops: change nothing for good")
    parser.add_argument("--fill", action="store_true", help="newchannel: do not measure joins")
    parser.add_argument("--remote", type=int, default=0, help="members on hs2 (newchannel)")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    OUT = args.out
    stamp = args.stamp or f"{time.time_ns() // 1_000_000 % 10**10}"
    record(
        "environment",
        scenario=args.scenario,
        limits=limits(),
        communities_on_hs1=communities(HS1),
        started=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    )
    if args.scenario == "ops":
        ops(stamp, args.members or 3, args.space, keep=args.keep)
    elif args.scenario == "remote":
        remote(stamp, args.space)
    elif args.scenario == "approve":
        approve(stamp)
    elif args.scenario == "latency":
        latency(HS1.login(args.owner), HS1.login(args.member), args.room, args.label)
    elif args.scenario == "many":
        many(stamp, args.communities, args.members or 6)
    else:
        members = args.members or 5000
        newchannel(stamp, members, args.remote, args.space, args.key, filled=args.fill)


if __name__ == "__main__":
    sys.exit(main())
