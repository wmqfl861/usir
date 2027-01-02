# SPDX-License-Identifier: AGPL-3.0-only
"""People who do things at random in the communities of one real server.

They come and go, invite, remove, ban and mute each other, write, change settings, channels and
roles, hand communities on and dissolve them; one after another, or several of them in the same
moment. The server is stopped or killed now and then, also before it could answer, and for some
moments it cannot write because its disk is full. Whenever the reconciler has nothing left to
do, everything has to be as people decided (``wp2_world``): the space, every channel, the public
preview, and what each phone made of its syncs.

    python tests/community/wp2_people.py --seed 7 --steps 300 --runs 20

has 20 different groups of people do 300 things each, four groups at the same time, in about
ten minutes. When something is not as decided, it shows how it came to that.
``test_synapse_people.py`` is a short run for every pull request.
"""

from __future__ import annotations

import argparse
import copy
import http.client
import json
import random
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from collections import Counter
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from pathlib import Path
from typing import Any

if __name__ == "__main__":
    sys.path[:0] = [str(Path(__file__).resolve().parents[2])]

from wp2_synapse import NS, User, login, module_errors, q
from wp2_world import DAY_MS, Community, Phone, Server, Wrong, differences, settled

V3 = "/_matrix/client/v3"
CHANNELS = [
    {"key": "general", "name": "综合聊天", "kind": "chat", "order": 0},
    {"key": "announcements", "name": "群公告", "kind": "announcement", "order": 1},
    {"key": "files", "name": "群文件", "kind": "files", "order": 2},
]
LISTING = {"v": 1, "listed": True, "category": "games", "tags": ["桌游"], "lang": "zh-Hans"}
#: What happened, line by line, in the directory of a run.
STORY = "story.txt"
#: The reconciler is done long before.
PATIENCE_S = 60
#: How often in a row everything may be wrong although the reconciler rests: it can be about to
#: start again.
LOOKS = 12
#: How often the disk of the server is full for a moment after somebody did something, or while
#: they do; for how long; and when at the latest it has made up for what it could not write.
FULL = 0.05
FULL_S = (0.05, 0.3, 1, 3)
AGAIN_S = 20


class People:
    def __init__(
        self,
        server: Server,
        seed: int,
        seats: int,
        say: Callable[[str], None],
        full: float = FULL,
    ) -> None:
        self.server, self.seats, self.say = server, seats, say
        self.rng = random.Random(seed)  # noqa: S311 - dice, not secrets
        self.phones: dict[str, Phone] = {}
        self.seed, self.people = seed, 7
        self.users = [self.new(number) for number in range(1, 8)]
        #: Those to whom things happen.
        self.near = self.users
        self.operator = User(server.api, "@operator", "")
        self.communities: list[Community] = []
        #: What was asked, by how it was answered.
        self.counts: Counter[str] = Counter()
        #: How often anything was asked.
        self.steps = 0
        #: How often the disk is full, and from when until when it was.
        self.full, self.was_full = full, [(0.0, 0.0)]
        #: Who asked last, what, and the answer.
        self.asker, self.asked, self.answer = "", "", {}
        #: Whether the server may be gone before it answers, and whether it was.
        self.cut = self.unanswered = False

    def new(self, number: int) -> User:
        """Somebody with a phone."""
        user = login(self.server.api, f"p{self.seed}n{number}")
        self.phones[user.user_id] = Phone(user)
        return user

    # -- asking the server ------------------------------------------------------------

    def ask(self, who: User, what: str, method: str, path: str, body: Any = None) -> int:
        """The status of the answer. If there is none, it was perhaps done."""
        self.answer = {}
        try:
            status, self.answer = who.call(method, path, body)
        except (OSError, http.client.HTTPException):
            if not self.cut:
                raise
            status, self.unanswered = 200, True
        if status >= 500 and self.cut:  # its disk is full
            status, self.unanswered = 200, True
        self.asker, self.asked = who.user_id, f"{who.user_id.split(':')[0]} {what}"
        result = "no answer" if self.unanswered else str(status)
        if status != 200:
            result += f" {self.answer.get('errcode')} {self.answer.get('error')}"
        self.say(f"{self.asked} -> {result}")
        self.counts[f"{what.split()[0]} {'-' if self.unanswered else status}"] += 1
        self.steps += 1
        if status == 429 or status >= 500:
            raise Wrong(f"{self.asked} was answered with {result}")
        return status

    def dares(self, may: bool | None) -> bool:
        """Whether somebody tries it: most know what they may not."""
        return may is not False or self.rng.random() < 0.15

    def done(self, c: Community, status: int, may: bool | None, *, at_once: bool = False) -> bool:
        """Whether it was done. ``may``: whether they may do it, None if that is just changing.
        That is certain when the reconciler has nothing left to do. What is ``at_once`` the
        server checks against what was decided a moment ago."""
        if not self.unanswered and may is not None and (status == 200) != may:
            if c.rests:
                raise Wrong(f"{self.asked} was answered with {status}")
            if at_once and not may:
                wrong = f"{self.asked} was answered with {status}"
                if c.not_theirs is None:
                    raise Wrong(wrong)
                c.not_theirs.append(wrong)
        c.by = self.asker
        return status == 200

    def write(self, c: Community, who: User, kind: str, content: Any, key: str = "") -> int:
        path = f"{V3}/rooms/{q(c.space_id)}/state/{q(kind)}/{q(key)}"
        text = json.dumps(content, ensure_ascii=False, sort_keys=True)
        return self.ask(who, f"writes {kind} {key} {text}", "PUT", path, content)

    # -- who does it, to whom ---------------------------------------------------------

    def somebody(self, c: Community, *memberships: str | None) -> User | None:
        found = [u for u in self.near if c["member", u.user_id] in memberships]
        return self.rng.choice(found) if found else None

    def somebody_with(self, c: Community, level: int) -> User | None:
        """Nearly always one who may do that."""
        least = level if self.rng.random() < 0.88 else 0
        ids = [user_id for user_id in c.members() if c.level(user_id) >= least]
        found = [user for user in self.users if user.user_id in ids]
        return self.rng.choice(found) if found else None

    def some_channel(self, c: Community) -> tuple[dict[str, Any], str] | None:
        found = [(ch, c.rooms[ch["key"]]) for ch in c["channels"] if ch["key"] in c.rooms]
        return self.rng.choice(found) if found else None

    def sometimes(self, *what: Any) -> tuple[Any, ...]:
        return what if self.rng.random() < 0.1 else ()

    def a_few(self) -> list[User]:
        """Errors show when much happens to the same people."""
        return self.rng.sample(self.users, self.rng.choice([1, 2, 3, 7]))

    # -- coming and going -------------------------------------------------------------

    def creates(self) -> None:
        owner = self.rng.choice(self.users)
        mode = self.rng.choice(["open", "open", "approval", "invite"])
        body = {"v": 1, "name": "试验", "join_mode": mode}
        if self.ask(owner, f"creates {mode}", "POST", "/_usir/client/v1/communities", body) != 200:
            raise Wrong("nobody can create a community")
        settings = {
            "v": 1,
            "owner": owner.user_id,
            "join_mode": mode,
            "retention_days": 90,
            "history_visible": True,
            "file_uploaders": "members",
        }
        holds = {
            ("settings",): settings,
            ("admins",): [],
            ("channels",): CHANNELS,
            ("name",): "试验",
            ("member", owner.user_id): "join",
        }
        c = Community(self.answer["space_id"], self.seats, holds)
        c.rests, c.encrypted = False, mode != "open"
        self.communities.append(c)

    def comes(self, c: Community) -> None:
        who = self.somebody(c, None, "leave", "invite", *self.sometimes("knock", "ban"))
        if who is None:
            return
        was, frozen, mode = c["member", who.user_id], c["frozen"], c["settings"]["join_mode"]
        room = q(c.space_id)
        if mode == "approval" and was in (None, "leave") and not frozen:
            status = self.ask(who, "applies", "POST", f"{V3}/knock/{room}", {"reason": "你好"})
            if self.done(c, status, True):
                c.becomes(who.user_id, "knock")
            return
        may = was == "invite" or (mode == "open" and was != "ban" and not frozen)
        may = may and len(c.members()) < c.seats
        if not self.dares(may):
            return
        status = self.ask(who, "joins", "POST", f"{V3}/join/{room}", {})
        if self.done(c, status, may):
            c.becomes(who.user_id, "join")

    def goes(self, c: Community) -> None:
        who = self.somebody(c, "join", "invite", "knock")
        if who is None or not self.dares(may := who.user_id != c.owner):
            return
        status = self.ask(who, "leaves", "POST", f"{V3}/rooms/{q(c.space_id)}/leave", {})
        if self.done(c, status, may):
            c.becomes(who.user_id, "leave")

    def leaves_a_channel(self, c: Community) -> None:
        who, channel = self.somebody(c, "join"), self.some_channel(c)
        if who is None or channel is None:
            return
        key, room_id = channel[0]["key"], channel[1]
        was = self.server.membership(room_id, who.user_id)
        path = f"{V3}/rooms/{q(room_id)}/leave"
        status = self.ask(who, f"leaves #{key}, was {was}", "POST", path, {})
        # Whoever has left can leave once more.
        may = None if was == "leave" else was in ("join", "invite")
        if self.done(c, status, may) and not (c.rests and c["out", who.user_id, key]):
            c["out", who.user_id, key] = True
            c.is_out(who.user_id)
            if was == "leave":  # that is nothing, if they were not let in again just then
                c.unsure.add(("out", who.user_id, key))

    def comes_to_a_channel(self, c: Community) -> None:
        who = self.somebody(c, "join", *self.sometimes("leave", "invite"))
        there = self.some_channel(c)
        if who is None or there is None:
            return
        key, room_id = there[0]["key"], there[1]
        invited = self.server.membership(room_id, who.user_id) == "invite"
        status = self.ask(who, f"joins #{key}", "POST", f"{V3}/join/{q(room_id)}", {})
        if self.done(c, status, c["member", who.user_id] == "join" or invited):
            c["out", who.user_id, key] = None

    def lets_people_in(self, c: Community) -> None:
        """The app of an admin invites those who wait for the channels of an encrypted community,
        and theirs accept."""
        by = self.somebody_with(c, 50)
        if by is None or not c.encrypted:
            return
        status = self.server.state(c.space_id).get((f"{NS}.community.status", ""), {})
        users = {user.user_id: user for user in self.users}
        for one in status.get("pending_invites", []):
            who = users.get(one["user_id"])
            for key in one["channels"] if who is not None else ():
                room_id = status["channels"].get(key)
                if room_id is None or self.rng.random() < 0.1:
                    continue
                may = c.level(by.user_id) >= 50 and not c["frozen"]
                may = may and self.server.membership(room_id, by.user_id) == "join"
                if not self.dares(may):
                    return
                path, body = f"{V3}/rooms/{q(room_id)}/invite", {"user_id": who.user_id}
                invited = self.ask(by, f"lets {who.user_id} into #{key}", "POST", path, body)
                if self.done(c, invited, may) and self.rng.random() < 0.8:
                    self.ask(who, f"joins #{key}", "POST", f"{V3}/join/{q(room_id)}", {})

    def decides_on(self, c: Community, what: str, *memberships: str | None) -> None:
        """``what``: invite, kick, ban or unban."""
        by, target = self.somebody_with(c, 50), self.somebody(c, *memberships)
        if by is None or target is None:
            return
        me, them, was = by.user_id, target.user_id, c["member", target.user_id]
        may = c.level(me) >= 50 and not c["frozen"]
        match what:
            case "invite":
                may = may and was not in ("join", "ban") and len(c.members()) < c.seats
            case "kick" if me == them:  # that is leaving
                may = me != c.owner
            case "kick":
                may = may and c.level(me) > c.level(them) and was in ("join", "invite", "knock")
            case "ban":
                may = may and c.level(me) > c.level(them)
            case "unban":
                may = may and c.level(me) > c.level(them) and was == "ban"
        if not self.dares(may):
            return
        path = f"{V3}/rooms/{q(c.space_id)}/{what}"
        status = self.ask(by, f"{what}s {them}, who is {was}", "POST", path, {"user_id": them})
        if self.done(c, status, may):
            c.becomes(them, {"invite": "invite", "ban": "ban"}.get(what, "leave"))

    # -- roles and settings -----------------------------------------------------------

    def appoints(self, c: Community) -> None:
        by, admins = self.somebody_with(c, 90), list(c["admins"])
        if by is None:
            return
        if admins and self.rng.random() < 0.45:
            near = [user.user_id for user in self.near if user.user_id in admins]
            admins.remove(self.rng.choice(near or admins))
        else:
            new = self.somebody(c, "join", *self.sometimes("leave"))
            if new is None or new.user_id in admins:
                return
            admins.append(new.user_id)
        there = all(c["member", user_id] == "join" for user_id in set(admins) - set(c["admins"]))
        may = by.user_id == c.owner and c.owner not in admins and there and not c["frozen"]
        if not self.dares(may):
            return
        status = self.write(c, by, f"{NS}.community.roles", {"v": 1, "admins": admins})
        if self.done(c, status, may, at_once=True):
            c.taken |= set(c["admins"]) - set(admins)
            c["admins"] = admins
            c.void_mutes()

    def hands_on(self, c: Community) -> None:
        by, to = self.somebody_with(c, 90), self.somebody(c, "join")
        if by is None or to is None:
            return
        settings, may = {**c["settings"], "owner": to.user_id}, by.user_id == c.owner
        if not self.dares(may := may and not c["frozen"]):
            return
        status = self.write(c, by, f"{NS}.community", settings)
        if self.done(c, status, may, at_once=True):
            c.taken |= {c.owner} - {to.user_id}
            c["settings"] = settings
            c["admins"] = [user_id for user_id in c["admins"] if user_id != to.user_id]
            c.void_mutes()

    def changes_settings(self, c: Community) -> None:
        by, settings = self.somebody_with(c, 90), dict(c["settings"])
        if by is None:
            return
        name = self.rng.choice(["join_mode", "history_visible", "file_uploaders", "retention_days"])
        settings[name] = {
            "join_mode": self.rng.choice(["open", "approval", "invite"]),
            "history_visible": not settings["history_visible"],
            "file_uploaders": self.rng.choice(["admins", "members"]),
            "retention_days": self.rng.choice([7, 30, 90, 365, 366]),
        }[name]
        mode = settings["join_mode"]
        may = settings["retention_days"] <= 365 and not (mode == "open" and c.encrypted)
        may = may and not (mode == "invite" and c["listed"]) and not c["frozen"]
        if not self.dares(may := may and by.user_id == c.owner):
            return
        status = self.write(c, by, f"{NS}.community", settings)
        if self.done(c, status, may, at_once=True):
            if mode != c["settings"]["join_mode"]:
                c.taken.add(None)  # whoever is just coming
            c["settings"] = settings
            c.encrypted = c.encrypted or mode != "open"

    def changes_channels(self, c: Community) -> None:
        by, channels = self.somebody_with(c, 90), copy.deepcopy(c["channels"])
        if by is None or not self.dares(may := by.user_id == c.owner and not c["frozen"]):
            return
        chats = [channel for channel in channels if channel["kind"] == "chat"]
        c.named += 1
        roll = self.rng.random()
        if roll < 0.4 and len(chats) < 5:
            key = self.rng.choice([f"c{c.named}", "again"])
            if any(channel["key"] == key for channel in channels):
                return
            new = {"key": key, "name": f"频道{c.named}", "kind": "chat", "order": c.named}
            channels.append(new)
        elif roll < 0.7 and chats:
            channels.remove(self.rng.choice(chats))
        else:
            channel = self.rng.choice(channels)
            channel["name"], channel["order"] = f"改名{c.named}", self.rng.randrange(99)
        content = {"v": 1, "channels": channels}
        status = self.write(c, by, f"{NS}.community.channels", content)
        if self.done(c, status, may, at_once=True):
            for key in {ch["key"] for ch in c["channels"]} - {ch["key"] for ch in channels}:
                c.drop_channel(key)
            c["channels"] = channels

    def describes(self, c: Community) -> None:
        """The owner writes what the preview shows, or lists the community."""
        by, now = self.somebody_with(c, 90), self.steps
        if by is None or not self.dares(may := by.user_id == c.owner and not c["frozen"]):
            return
        match self.rng.choice(["name", "topic", "question", "listed"]):
            case "name":
                status = self.write(c, by, "m.room.name", {"name": f"试验{now}"})
                if self.done(c, status, may):
                    c["name"] = f"试验{now}"
            case "topic":
                status = self.write(c, by, "m.room.topic", {"topic": f"说明{now}"})
                if self.done(c, status, may):
                    c["topic"] = f"说明{now}"
            case "question":
                question = None if c["question"] else f"为什么想加入？{now}"
                content = {"v": 1, "question": question} if question else {}
                status = self.write(c, by, f"{NS}.community.join_question", content)
                if self.done(c, status, may, at_once=True):
                    c["question"] = question
            case "listed":
                content = {"v": 1, "listed": False} if c["listed"] else LISTING
                may = may and not (content["listed"] and c["settings"]["join_mode"] == "invite")
                if not self.dares(may):
                    return
                status = self.write(c, by, f"{NS}.community.listing", content)
                if self.done(c, status, may, at_once=True):
                    c["listed"] = content["listed"] or None

    def mutes(self, c: Community) -> None:
        by, target = self.somebody_with(c, 50), self.rng.choice(self.near).user_id
        if by is None:
            return
        until = int(time.time() * 1000) + self.rng.choice([800, 3_000, DAY_MS, DAY_MS, DAY_MS])
        if c["mute", target] and self.rng.random() < 0.6:
            until = None
        may = c.level(by.user_id) >= 50 and not c["frozen"] and not (until and c.level(target))
        if not self.dares(may):
            return
        content = {"v": 1, "until_ts": until} if until else {}
        status = self.write(c, by, f"{NS}.community.mute", content, target[1:])
        if self.done(c, status, may, at_once=True):
            c["mute", target] = until

    def mutes_everybody(self, c: Community) -> None:
        by, enabled = self.somebody_with(c, 50), not c["mute_all"]
        if by is None or not self.dares(may := c.level(by.user_id) >= 50 and not c["frozen"]):
            return
        status = self.write(c, by, f"{NS}.community.mute_all", {"v": 1, "enabled": enabled})
        if self.done(c, status, may, at_once=True):
            c["mute_all"] = enabled or None

    def freezes(self, c: Community) -> None:
        """The operator is about to close the community, takes that back, or closes it."""
        ends, what = int(time.time() * 1000) + 7 * DAY_MS, "freezes it"
        if c["frozen"]:
            ends, what = self.rng.choice([(None, "takes the freeze back")] * 4 + [(0, "closes it")])
        body = {"space_id": c.space_id, "dissolves_ts": ends}
        if self.done(c, self.ask(self.operator, what, "POST", "/_test/closing", body), True):
            c["frozen"] = bool(ends) or None
            c.dissolved = c.dissolved or ends == 0
            if ends:
                c.taken.add(None)

    def dissolves(self, c: Community) -> None:
        by = self.somebody_with(c, 90)
        if by is None:
            return
        content = {"v": 1, "dissolved_ts": int(time.time() * 1000)}
        status = self.write(c, by, f"{NS}.community.dissolved", content)
        if self.done(c, status, by.user_id == c.owner, at_once=True):
            c.dissolved = True

    # -- in the channels --------------------------------------------------------------

    def _level_there(self, c: Community, who: str, room_id: str) -> int | None:
        """What somebody may do in a channel: below what it takes to do anything if they are not
        in it; None if a mute is just ending."""
        if self.server.membership(room_id, who) != "join":
            return -2
        left_ms = (c["mute", who] or 0) - time.time() * 1000
        if abs(left_ms) < 1_500 and not c.level(who):
            return None
        return c.level(who) or (-1 if left_ms > 0 else 0)

    def says_something(self, c: Community) -> None:
        who, there = self.somebody(c, "join"), self.some_channel(c)
        if who is None or there is None:
            return
        channel, room_id = there
        level = self._level_there(c, who.user_id, room_id)
        may = None if level is None else level >= c.needed(channel) and not c["frozen"]
        if not self.dares(may):
            return
        path = f"{V3}/rooms/{q(room_id)}/send/m.room.message/{time.time_ns()}"
        body = {"msgtype": "m.text", "body": "说一句"}
        status = self.ask(who, f"says something in #{channel['key']}", "PUT", path, body)
        if self.done(c, status, may) and not self.unanswered:
            c.messages.append((room_id, self.answer["event_id"], who.user_id))

    def deletes_a_message(self, c: Community) -> None:
        by_room = {c.rooms.get(channel["key"]): channel for channel in c["channels"]}
        messages = [message for message in c.messages if message[0] in by_room]
        if not messages:
            return
        room_id, event_id, author = self.rng.choice(messages)
        who = self.somebody(c, "join")
        if self.rng.random() < 0.6:
            who = next((user for user in self.users if user.user_id == author), None)
        if who is None:
            return
        level, may = self._level_there(c, who.user_id, room_id), None
        if level is not None and c["frozen"]:
            may = level >= 0 and who.user_id == author
        elif level is not None:
            needed = max(c.needed(by_room[room_id]), 0 if who.user_id == author else 50)
            may = level >= needed
        if not self.dares(may):
            return
        whose = "their own" if who.user_id == author else "somebody's"
        path = f"{V3}/rooms/{q(room_id)}/redact/{q(event_id)}/{time.time_ns()}"
        status = self.ask(who, f"deletes {whose} message", "PUT", path, {})
        if self.done(c, status, may) and not self.unanswered:
            c.messages.remove((room_id, event_id, author))
            if self.cut:
                return  # the server can be gone before it shows it
            # They may have come in later than the message, and never see it.
            path = f"{V3}/rooms/{q(room_id)}/event/{q(event_id)}"
            answers = (user.call("GET", path) for user in (who, *self.users))
            event = next((event for status, event in answers if status == 200), {})
            if event.get("content"):
                raise Wrong(f"{self.asked}, and it is still there: {event}")

    def pins_messages(self, c: Community) -> None:
        by, there = self.somebody_with(c, 50), self.some_channel(c)
        if by is None or there is None:
            return
        channel, room_id = there
        pinned = [event_id for room, event_id, _ in c.messages if room == room_id][-3:]
        level = self._level_there(c, by.user_id, room_id)
        may = None if level is None else level >= 50 and not c["frozen"]
        if not self.dares(may):
            return
        path = f"{V3}/rooms/{q(room_id)}/state/m.room.pinned_events/"
        what = f"pins {len(pinned)} messages in #{channel['key']}"
        status = self.ask(by, what, "PUT", path, {"pinned": pinned})
        if self.done(c, status, may):
            c["pins", channel["key"]] = pinned

    def deletes_their_account(self) -> None:
        """Somebody without a community; then somebody new comes in their place."""
        owners = [c.owner for c in self.communities if not c.dissolved]
        who = self.rng.choice([user for user in self.users if user.user_id not in owners])
        body = {"user_id": who.user_id}
        self.ask(self.operator, f"deletes {who.user_id}", "POST", "/_test/deactivate", body)
        for c in self.communities:
            if c["member", who.user_id] in ("join", "invite", "knock"):
                c.by = who.user_id
                c.becomes(who.user_id, "leave")
                c.rests = False
        del self.phones[who.user_id]
        self.people += 1
        self.users[self.users.index(who)] = self.new(self.people)

    def takes_a_new_name(self) -> None:
        who = self.rng.choice(self.near)
        path = f"{V3}/profile/{q(who.user_id)}/displayname"
        name = f"名字{self.rng.randrange(1000)}"
        self.ask(who, f"renames themselves to {name}", "PUT", path, {"displayname": name})

    # -- the course of things ---------------------------------------------------------

    def does_something(self, c: Community) -> None:
        """One of them does one thing, if they find something."""
        kinds: list[tuple[float, Callable[[Community], None]]] = [
            (20, self.comes),
            (5, self.goes),
            (4, self.leaves_a_channel),
            (4, self.comes_to_a_channel),
            (6, self.lets_people_in),
            (6, lambda c: self.decides_on(c, "invite", None, "leave", "knock", "ban")),
            (5, lambda c: self.decides_on(c, "kick", "join", "invite", "knock")),
            (3, lambda c: self.decides_on(c, "ban", "join", "invite", "knock", "leave", None)),
            (5, lambda c: self.decides_on(c, "unban", "ban", *self.sometimes("leave"))),
            (6, self.appoints),
            (2, self.hands_on),
            (4, self.changes_settings),
            (5, self.changes_channels),
            (4, self.describes),
            (6, self.mutes),
            (2, self.mutes_everybody),
            (5, lambda c: self.takes_a_new_name()),
            (7, self.says_something),
            (4, self.deletes_a_message),
            (3, self.pins_messages),
            (12 if c["frozen"] else 1, self.freezes),
            (0.25, self.dissolves),
        ]
        before = self.steps
        while self.steps == before:
            [do] = self.rng.choices([do for _, do in kinds], [weight for weight, _ in kinds])
            do(c)
        c.rests = False

    def one_after_another(self, c: Community) -> None:
        self.near, pause = self.a_few(), self.rng.choice([0, 0, 0, 0.05, 0.3, 0.6])
        for _ in range(self.rng.choice([1, 2, 3, 5, 8, 13])):
            if c.dissolved:
                break
            self.does_something(c)
            time.sleep(self.rng.random() * 2 * pause)
        self.near = self.users

    def together(self, c: Community, *, cut: str = "") -> None:
        """Several people do something in the same moment, most of it to the same few. ``cut``:
        meanwhile the server is ``killed``, or its disk is ``full``."""
        self.say(f"-- together{cut and f', and the server is {cut}'}")
        near = self.a_few()
        hands: list[tuple[People, Community]] = []
        for _ in range(self.rng.choice([2, 3, 4, 6])):
            somebody = copy.copy(self)
            somebody.rng = random.Random(self.rng.getrandbits(32))  # noqa: S311
            somebody.near, somebody.cut, somebody.steps = near, bool(cut), self.steps
            hands.append((somebody, c.hand()))
        wrong: list[Exception] = []

        def act(somebody: People, mine: Community) -> None:
            try:
                time.sleep(somebody.rng.random() * 0.02)
                for _ in range(somebody.rng.choice([1, 1, 2])):
                    if not somebody.unanswered:
                        somebody.does_something(mine)
            except Exception as e:
                wrong.append(e)
            mine.unanswered = somebody.unanswered

        threads = [threading.Thread(target=act, args=hand) for hand in hands]
        for thread in threads:
            thread.start()
        if cut:
            time.sleep(self.rng.random() * 0.12)
        if cut == "killed":
            self.server.stop(signal.SIGKILL)
            self.say("-- the server is killed")
        elif cut:
            self.fill_the_disk()
        for thread in threads:
            thread.join()
        if cut == "killed":
            self.server.start()
        self.steps += sum(somebody.steps - self.steps for somebody, _ in hands)
        c.join_hands([mine for _, mine in hands])
        if wrong:
            raise wrong[0]
        # Somebody can have got the right to do it in the same moment.
        if not c.taken and (not_theirs := [line for _, mine in hands for line in mine.not_theirs]):
            raise Wrong(not_theirs[0])

    def settle(self, c: Community) -> None:
        """Wait for the reconciler; then all has to be as decided."""
        started, looks = time.time(), 0
        time.sleep(0.15)
        while True:
            now, full = time.time(), self.was_full[-1][1]
            again = now < full + AGAIN_S
            found = ["the server is not done"]
            if settled(self.server, c, since=0 if again else full):
                found = differences(self.server, c)
                looks += 1
            else:
                looks = 0
            if not found:
                break
            if (looks > LOOKS and not again) or now > started + PATIENCE_S:
                raise Wrong("\n  ".join([f"in {c.space_id}:", *found]))
            time.sleep(0.25)
        self._look_at_rejected(c)
        c.at_rest()

    def _look_at_rejected(self, c: Community) -> None:
        """What was answered with 200 is not undone, unless something came in between."""
        status = self.server.state(c.space_id).get((f"{NS}.community.status", ""), {})
        for one in status.get("rejected", []):
            if one["event_id"] in c.seen_rejected:
                continue
            c.seen_rejected.add(one["event_id"])
            what = f"{one['type']} {one.get('state_key', '')} was undone: {one['reason']}"
            self.say(f"-- {what}")
            self.counts["undone -"] += 1
            if not (c.together or c.not_handed_on):
                raise Wrong(what)

    def everybody_knows(self) -> None:
        """The phones show what the server has."""
        for user_id, phone in self.phones.items():
            for wait_s in (0, 1.5):  # a mute can have ended in between
                time.sleep(wait_s)
                phone.catch_up()
                if not (found := phone.differences(self.server)):
                    break
            else:
                raise Wrong("\n  ".join([f"on the phone of {user_id}:", *found]))

    def fill_the_disk(self) -> None:
        """For a moment the server cannot write what follows from what they did."""
        for_s = self.rng.choice(FULL_S)
        self.say(f"-- the disk is full for {for_s} s")
        began = time.time()
        with self.server.without_room():
            time.sleep(for_s)
        self.was_full.append((began, time.time()))
        self.counts["full disk -"] += 1

    def perhaps_fill_the_disk(self) -> None:
        if self.rng.random() < self.full:
            time.sleep(self.rng.random() * 0.6)  # the reconciler begins soon after they are done
            self.fill_the_disk()

    def errors(self) -> list[str]:
        """What the modules logged as an error, but not because the disk was full."""
        found = []
        for line in module_errors(self.server.api):
            logged = datetime.strptime(line[:23], "%Y-%m-%d %H:%M:%S,%f").timestamp()
            if not any(begin <= logged <= end + 1 for begin, end in self.was_full):
                found.append(line)
        return found

    def restart(self) -> None:
        how = self.rng.choice([signal.SIGTERM, signal.SIGKILL, signal.SIGKILL])
        self.say(f"-- the server gets a {how.name} and starts again")
        self.server.stop(how)
        self.server.start()

    def rest(self) -> None:
        """A server that starts again changes nothing while all is as people decided."""
        self.look_around()
        now = time.time() * 1000
        if any(-2_000 < u - now < 20_000 for c in self.communities for u in c.of("mute").values()):
            return  # that mute is about to end
        written = self._written()
        self.restart()
        deadline = time.monotonic() + PATIENCE_S
        while not self.server.has_looked():
            if time.monotonic() > deadline:
                raise Wrong("it does not look at the communities")
            time.sleep(0.1)
        if new := self._written()[len(written) :]:
            raise Wrong("\n  ".join(["all was as decided, but it wrote:", *map(str, new)]))

    def _written(self) -> list[tuple[Any, ...]]:
        events = "SELECT room_id, type, state_key, event_id FROM events ORDER BY stream_ordering"
        return self.server.rows(events)

    def live(self, steps: int) -> None:
        while self.steps < steps:
            alive = [c for c in self.communities if not c.dissolved]
            if not alive or (len(alive) < 2 and self.rng.random() < 0.3):
                self.creates()
                if self.rng.random() < 0.7:
                    self.settle(self.communities[-1])
                continue
            c = self.rng.choice(alive)
            if self.rng.random() < 0.5:
                if not c.rests:
                    self.settle(c)
                cuts = {"killed": 0.1, "full": self.full, "": 1}
                [cut] = self.rng.choices(list(cuts), list(cuts.values()))
                self.together(c, cut=cut)
                self.perhaps_fill_the_disk()
                self.settle(c)
            else:
                self.one_after_another(c)
                self.perhaps_fill_the_disk()
            if self.rng.random() < 0.04:
                self.deletes_their_account()
            if self.rng.random() < 0.05:
                self.restart()
            if self.rng.random() < 0.6:
                self.look_around()
        self.rest()

    def look_around(self) -> None:
        for c in self.communities:
            if not c.rests:
                self.settle(c)
        self.everybody_knows()
        self.say("-- all is as people decided")


def live(directory: Path, seed: int, steps: int, full: float = FULL) -> str:
    """How often what was answered with what. The story is in ``story.txt``."""
    seats = random.Random(seed).choice([4, 5, 5_000])  # noqa: S311
    tunables = {
        "common.messages_per_minute": 0,
        "community.max_members": seats,
        "community.max_owned": 1_000,
        "community.max_joined": 1_000,
        "governance.low_tier_days": 0,
    }
    server = Server(directory, tunables)
    try:
        with open(directory / STORY, "w", encoding="utf-8", buffering=1) as story:

            def say(line: str) -> None:
                now = time.time()
                clock = time.strftime("%H:%M:%S", time.localtime(now))
                story.write(f"{clock}.{int(now * 1000) % 1000:03} {line}\n")

            people = People(server, seed, seats, say, full)
            try:
                people.live(steps)
                if errors := people.errors():
                    raise Wrong("\n  ".join(["in the log:", *errors[:5]]))
            except Exception as e:
                say(f"-- WRONG: {e}")
                raise
    finally:
        server.stop()
    return ", ".join(f"{what}: {times}" for what, times in sorted(people.counts.items()))


def one_run(seed: int, steps: int, full: float) -> int:
    directory = Path(tempfile.mkdtemp(prefix=f"people-{seed}-"))
    try:
        print(f"--seed {seed}: all is as people decided. {live(directory, seed, steps, full)}")
    except Exception as e:
        if not isinstance(e, Wrong):
            traceback.print_exc(file=sys.stdout)
        story = (directory / STORY).read_text(encoding="utf-8").splitlines()
        print(f"--seed {seed}: how it ended (the rest, the log and the database: {directory})")
        print("\n".join(f"  {line}" for line in story[-60:]))
        return 1
    shutil.rmtree(directory)
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="People do things at random on a real server.")
    parser.add_argument("--seed", type=int, default=int(time.time()), help="which people")
    parser.add_argument("--steps", type=int, default=300, help="how many things they do")
    parser.add_argument("--full", type=float, default=FULL, help="how often the disk is full")
    parser.add_argument("--runs", type=int, default=1, help="how many runs, with the next seeds")
    parser.add_argument("--at-once", type=int, default=4, help="how many of them at once")
    args = parser.parse_args()
    if args.runs == 1:
        return one_run(args.seed, args.steps, args.full)

    def another(seed: int) -> int:
        command = [sys.executable, __file__, "--seed", str(seed)]
        command += ["--steps", str(args.steps), "--full", str(args.full)]
        run = subprocess.run(command, capture_output=True, text=True)  # noqa: S603
        print(run.stdout + run.stderr, end="", flush=True)
        return run.returncode

    with ThreadPoolExecutor(args.at_once) as pool:
        return max(pool.map(another, range(args.seed, args.seed + args.runs)))


if __name__ == "__main__":
    sys.exit(main())
