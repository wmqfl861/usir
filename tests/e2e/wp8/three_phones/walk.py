# SPDX-License-Identifier: AGPL-3.0-only
"""One walk: three people do things at random while their phones lose the
network and are killed, and in the end everybody has to show the same.
"""

# Chance decides what happens, and nothing here is a secret.
# ruff: noqa: S311

from __future__ import annotations

import hashlib
import itertools
import random
import time
from collections import Counter, defaultdict
from collections.abc import Callable, Iterator
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import pictures
from lines import Line
from phones import Answer, CoreError, Killed, Phone, eventually
from world import Place, World, community_of, is_connected, is_in

#: One item of a page as app/test/three_phones/phone.dart describes it.
Item = dict[str, Any]
#: What everybody shows everywhere: by the name of the place and who shows it.
Views = dict[tuple[str, str], list[Item]]

MIB = 1 << 20
#: A file up to this size comes by itself between two phones; a larger one waits for a tap
#: (docs/protocols/direct-chat.md).
BY_ITSELF = 20 * MIB
#: How long everybody may take until all show the same, in seconds. A phone that could not
#: reach the server waits up to a minute before it tries again, and a server takes some ten
#: messages a second, from all walks together.
SETTLES_IN = 240
#: What the core library says when something is wrong inside of it.
INTERNAL = "USIR_CLIENT_INTERNAL"
#: What it says of a message whose writer was put out of a community or muted before it got
#: there.
NOT_ALLOWED = ("M_FORBIDDEN", "USIR_MATRIX_OUTSIDE_COMMUNITY", "USIR_MEDIA_NOT_ALLOWED")
#: What it says when there is nobody to approve or to let in.
NOT_FOUND = "USIR_CLIENT_NOT_FOUND"
#: Everybody in a community who does not run it.
ALL = "everybody"
#: What the log says of how somebody gets out of a community, and back.
OUT = {
    "left": "leaves",
    "removed": "removes {} from",
    "banned": "bans {} from",
    "muted": "mutes {} in",
}
IN = {
    "join": "joins",
    "apply": "applies to",
    "approve": "approves {} for",
    "unban": "lifts the ban of {} from",
    "change": "lets {} write in",
    "leave": "goes on leaving",
}
#: What becomes of the line of a phone, without any sign of it from the phone's system.
LINES: dict[str, Callable[[Line, random.Random], None]] = {
    "is slow": lambda it, by: it.is_slow(by.choice([5_000, 30_000, 150_000]), by.uniform(0, 1)),
    "is silent for a while": lambda it, by: it.is_silent(by.uniform(2, 40)),
    "breaks all connections": lambda it, _: it.cuts_all(),
    "loses all connections": lambda it, _: it.loses_all(),
    "is good": lambda it, _: it.is_good(),
}
#: How long a phone may take to hear that somebody is in an encrypted community, or is not any
#: more, or that a message was taken back, and a server whom somebody blocks, in seconds.
HEARS_IN = 10
#: How long a phone may take after it was opened until it shows what a message quotes that it
#: does not have itself, in seconds.
QUOTES_COME_IN = 30
#: The items that are no messages with something in them.
EMPTY = ("note", "recalled")
#: What a phone shows of a message for which it has no key, or one that only came with those that
#: somebody was given on coming in, for a message from after that.
SEALED = {
    ("unreadable", "keyMissing"),
    ("unreadable", "notThereYet"),
    ("unvouched", "unknownDevice"),
}


@dataclass
class Message:
    """What somebody has sent, and what has become of it."""

    place: str
    #: What tells it from others: its kind and its text, its size or its name.
    says: str
    #: Who wrote it.
    by: str
    #: Whether the phone has taken it in. One that was killed before it answered may have.
    is_sure: bool = False
    #: When it was sent, which every phone says alike, once somebody has taken it back or deleted
    #: it: there can be several with the same content.
    sent_at: float | None = None
    #: What came of that, "yes", "no" when it was refused, or "perhaps": for each time, as two
    #: can do it at the same time.
    went: list[str] = field(default_factory=list)
    #: When the last time was, as `time.monotonic` tells it, and who has done it so far.
    gone_at: float = 0
    gone_by: set[str] = field(default_factory=set)
    #: Who may lack it. All the others, when Ada had put its writer out of the community: their
    #: server refuses it, and the writer's own one took it because it did not know yet. And
    #: whoever has blocked its writer.
    may_lack: set[str] = field(default_factory=set)
    #: Who may still have it when it is gone. Whoever was not in the encrypted community: the
    #: others hear of it in a notice, whose key they only get from somebody else later. And
    #: whoever has blocked the one who took it back or deleted it.
    may_keep: set[str] = field(default_factory=set)

    @property
    def is_gone(self) -> str:
        """Whether it was taken back or deleted: "no", "yes", or "perhaps"."""
        return next((outcome for outcome in ("yes", "perhaps") if outcome in self.went), "no")


class Walk:
    """`steps` things that chance picks, the same ones for the same `seed`: what
    comes of them depends on the servers and the phones, too.
    """

    def __init__(self, world: World, seed: int, steps: int) -> None:
        self.world = world
        self.steps = steps
        self.random = random.Random(seed)
        self.name = f"{seed}-{time.time_ns() % 1_000_000:06}"
        #: The first message of the walk in every place.
        self.mark = f"walk {self.name} begins"
        self.messages: list[Message] = []
        self.problems: list[str] = []
        #: What happened, one line each.
        self.log: list[str] = []
        self.refusals: Counter[str] = Counter()
        self._began, self._began_at = time.monotonic(), 1000 * time.time()
        self._count = self._bursts = 0
        self._pending: list[tuple[str, Answer, Callable[[str], None]]] = []
        #: The SHA-256 of what was sent, by what the message says.
        self._hashes: dict[str, str] = {}
        #: The copies whose sending was cut off: they are the app's to delete.
        self._cut_off: set[str] = set()
        #: The drafts, by the place and who has begun to write there.
        self._drafts: dict[tuple[str, str], str] = {}
        #: How often a phone was told to shut the page of a place.
        self._shuts: Counter[tuple[str, str]] = Counter()
        #: Whether an announcement is pinned, None for not sure.
        self._pinned: dict[tuple[str, str], bool | None] = {}
        #: The communities, by their kind, where others than Ada have pinned something, too. When
        #: two do at the same time, the whole list is that of the later one.
        self._others_pin: set[str] = set()
        #: What a phone still showed as pinned when the walk began.
        self._pinned_before: defaultdict[str, set[str]] = defaultdict(set)
        #: Who may not write in a community now or is not in it, and why, by the community and
        #: who it is: "muted", "banned", "removed" or "left".
        self._outside: dict[tuple[str, str], str] = {}
        #: What came of putting them out, None as long as there is no answer, and who did it.
        self._came_of: dict[tuple[str, str], str | None] = {}
        self._put_out_by: dict[tuple[str, str], str] = {}
        #: Those of them whose phone has heard of it.
        self._have_heard: set[tuple[str, str]] = set()
        #: Since when all phones are there, at the end.
        self._all_here_at = float("inf")
        #: From when to when that was true of whom, in milliseconds as phones tell the time.
        self._were_outside: dict[tuple[str, str], list[list[float]]] = defaultdict(list)
        #: Who has blocked whom, now or before. What those say in the communities, and what they
        #: take back there, need not come then. When the server hears that it may come again, the
        #: walk does not know.
        self._have_blocked: set[tuple[str, str]] = set()
        #: The same of before the last words. What was said until then does not come any more.
        self._had_blocked: set[tuple[str, str]] = set()
        #: Whom Ada has made an admin, by the community and who it is, and whether they surely are
        #: one now: not before all know of it, and not any more once she has begun to dismiss them.
        self._admins: dict[tuple[str, str], bool] = {}
        #: Those of whom that is changing.
        self._in_change: set[tuple[str, str]] = set()
        #: The places of the channels that Ada has added, by their name, and since when who is in
        #: them, in milliseconds as phones tell the time.
        self._added: dict[str, dict[str, float]] = {}
        #: When a ban was lifted.
        self._unbanned: dict[tuple[str, str], float] = {}
        #: When somebody was let in, until they are, and from when to when it was so.
        self._let_in_at: dict[tuple[str, str], float] = {}
        self._got_in: dict[tuple[str, str], list[tuple[float, float]]] = defaultdict(list)
        self._steps = {
            self._write: 40,
            self._write_a_lot: 2,
            self._take_back: 10,
            self._delete: 5,
            self._forward: 6,
            self._download_or_stop: 9,
            self._lose_the_network: 6,
            self._kill: 6,
            self._leave: 6,
            self._read: 4,
            self._write_draft: 4,
            self._pin_or_unpin: 4,
            self._make_room: 1,
            self._open_page: 14,
            self._move_page: 9,
            self._set_chat: 10,
            self._put_out: 4,
            self._let_in: 9,
            self._appoint_or_dismiss: 5,
            self._add_or_remove_a_channel: 3,
        }
        has_lines = all(phone.line for phone in world.phones.values())
        if has_lines and self.random.random() < 0.5:
            self._steps[self._change_the_line] = 10

    def say(self, *words: Any) -> None:
        self.log.append(f"{time.monotonic() - self._began:6.1f} {' '.join(map(str, words))}")

    def go(self) -> list[str]:
        """Walks, and gives what was wrong in the end."""
        try:
            self._begin()
            for _ in range(self.steps):
                self._step()
                self._look_at_answers()
                time.sleep(self.random.choice([0, 0.05, 0.2, 0.5, 1.2]))
            self._end()
        except (CoreError, Killed, TimeoutError) as error:
            self.problems.append(f"the walk broke off: {type(error).__name__} {error}")
        for phone in self.world.phones.values():
            self.problems += (f"{phone.name}: {line}" for line in phone.complaints())
        return self.problems

    def _places(self, who: str | None = None) -> list[Place]:
        """All of them, or those where `who` may write."""
        places = self.world.places.values()
        return [place for place in places if who is None or who in place.writers]

    # Walking

    def _begin(self) -> None:
        # Another walk may have broken off.
        self._have_good_lines()
        chats = [chat for phone in self.world.phones.values() for chat in _chats(phone)]
        self._unblock_everybody()
        if any(chat.get("blocked") for chat in chats):
            time.sleep(HEARS_IN)
        everybody = itertools.product(self.world.communities.values(), ("ben", "cleo"))
        self._all_here_at = time.monotonic() - HEARS_IN
        self._let_everybody_in(list(everybody))
        self._all_here_at = float("inf")
        self._dismiss_everybody()
        # The channels that the walk before has added go, too.
        for name in [it for it in self.world.places if it.endswith(" extra")]:
            self._forget(name)
        self._wait_for_channels()
        for place in self._places():
            if not place.is_files:
                by = place.writers[0]
                self._phone(by).call("send", place=place.calls[by], kind="text", text=self.mark)
        for place in self._places():
            for who in () if place.is_files else place.calls:
                eventually(
                    f"{who} sees that the walk begins in {place.name}",
                    lambda it=place, by=who: self._since(self._phone(by), it, 1000)["found"],
                )
        self._read_everything()
        for community in self.world.communities.values():
            # What Ada took back while somebody was outside may stay on that one's phone, and if
            # it is pinned there is nobody else who sees it and could take it off.
            for who, phone in self.world.phones.items():
                shown = phone.call("pinned", community=community)
                self._pinned_before[who] |= {message["id"] for message in shown}
            for message in self._phone("ada").call("pinned", community=community):
                self._phone("ada").call("unpin", community=community, message=message["id"])

    def _phone(self, who: str) -> Phone:
        return self.world.phones[who]

    def _step(self) -> None:
        phone = self.random.choice(list(self.world.phones.values()))
        if phone.crashed:
            self.problems.append(f"the app of {phone.name} has crashed")
            phone.kill()
        if not phone.runs:
            self.say(phone.name, "opens the app")
            phone.start()
            return
        if not phone.front:
            # Nobody does anything in an app that is not on the screen, except for the system.
            steps = {self._come_back: 6, self._kill: 1, self._switch_the_network: 1}
        elif not phone.online and self.random.random() < 0.25:
            steps = {self._switch_the_network: 1}
        else:
            steps = self._steps
        [step] = self.random.choices(list(steps), list(steps.values()))
        step(phone)

    def _do(
        self,
        phone: Phone,
        what: str,
        do: str,
        then: Callable[[str], None] = lambda _: None,
        **arguments: Any,
    ) -> None:
        """Begins something. `then` gets to know what comes of it: "done",
        "refused", or "cut off" when the phone was killed meanwhile.
        """
        self.say(phone.name, what)
        self._pending.append((f"{phone.name} {what}", phone.begin(do, **arguments), then))

    def _look_at_answers(self, patience: float = 0) -> None:
        pending, self._pending = self._pending, []
        for what, answer, then in pending:
            try:
                answer.get(patience)
                then("done")
            except TimeoutError:
                self._pending.append((what, answer, then))
            except Killed:
                then("cut off")
            except CoreError as error:
                self.say(f"{what}: {error}"[:400])
                self.refusals[error.code[:200]] += 1
                if not error.code.startswith(("USIR_", "M_")) or error.code == INTERNAL:
                    self.problems.append(f"{what}: {error}")
                then("refused")

    def _since(self, phone: Phone, place: Place, patience: int, **more: Any) -> dict[str, Any]:
        """What the page of `place` shows from the beginning of the walk on."""
        return phone.call(
            "since",
            place=place.calls[phone.name],
            mark=self._mark_in(place),
            patience=patience,
            **more,
        )

    def _mark_in(self, place: Place) -> str | None:
        """After what the messages of this walk begin. All of them are in a channel that it has
        added, where somebody may not hear Ada just then.
        """
        return None if place.name in self._added else self.mark

    def _ask(
        self, phone: Phone, place: Place, patience: int = 0, pause: int = 0
    ) -> Callable[[], list[Item]]:
        """What waits for the messages and files of the walk that `phone` shows in `place`."""
        if place.is_files:
            files = phone.begin("group files", community=place.community, patience=patience)
            return lambda: [it for it in files.get() if self._is_of_this_walk(it)]
        mark = self._mark_in(place)
        page = phone.begin(
            "since",
            place=place.calls[phone.name],
            mark=mark,
            patience=patience,
            pause=pause,
        )

        def items() -> list[Item]:
            found = page.get()
            if patience and not found["found"]:
                return [{"id": "", "kind": "no beginning", "says": found["older"]}]
            items = found["items"] if mark is None else found["items"][1:]
            return [item for item in items if self._is_judged(item)]

        return items

    def _is_judged(self, item: Item) -> bool:
        """Not a line between the messages, and nothing that somebody said before
        this walk: whoever had blocked them gets that after having been outside.
        """
        return item["kind"] != "note" and item.get("at", self._began_at) >= self._began_at

    def _is_of_this_walk(self, file: Item) -> bool:
        """One that the phone cannot read has no name."""
        if file["kind"] == "unreadable":
            return file["at"] > self._began_at
        return file["says"].startswith(f"{self.name}-")

    def _find(
        self,
        phone: Phone,
        fits: Callable[[Item], bool] = lambda _: True,
        places: list[Place] | None = None,
    ) -> tuple[Place, Item] | None:
        """One of the messages of the walk that `phone` shows this moment and that `fits`."""
        if places is None:
            places = [place for place in self._places() if self._is_in(phone.name, place)]
        asked = [(place, self._ask(phone, place)) for place in places]
        found = [
            (place, fitting)
            for place, items in asked
            if (fitting := [it for it in items() if it["kind"] not in ("gap", *EMPTY) and fits(it)])
        ]
        if not found:
            return None
        # Each place as often as another one, however much was written there.
        place, items = self.random.choice(found)
        return place, self.random.choice(items)

    def _talks(self, phone: Phone) -> list[Place]:
        """The places of `phone` that have a page with messages."""
        places = self._places()
        return [it for it in places if self._is_in(phone.name, it) and not it.is_files]

    def _any(self, phone: Phone, *, files: bool = True) -> Place:
        """Some place where the owner of `phone` may write."""
        places = [
            place
            for place in self._places()
            if self._is_in(phone.name, place)
            and (phone.name in place.writers or self._may_run(phone.name, place.community))
        ]
        # A private chat has as much to go wrong as a community with its three channels.
        weights = [0 if place.is_files and not files else 3 if place.is_chat else 1.5
                   for place in places]  # fmt: skip
        return self.random.choices(places, weights)[0]

    def _is_in(self, who: str, place: Place) -> bool:
        """Whether `who` has a phone that shows `place`, as far as the walk knows."""
        since = self._added.get(place.name, {who: 0})
        if who not in since and self._has_channel(who, place):
            since[who] = 1000 * time.time()
        why = self._outside.get((place.community or "", who), "muted")
        return who in place.calls and who in since and why == "muted"

    # The steps

    def _write(self, phone: Phone) -> None:
        place = self._any(phone)
        kinds = {"text": 40, "image": 22, "small file": 12, "file": 12, "voice": 8, "large file": 3}
        if place.is_files:
            kinds = {"small file": 3, "file": 3, "large file": 1}
        [kind] = self.random.choices(list(kinds), list(kinds.values()))
        self._count += 1
        name = f"{self.name}-{self._count}"
        copy = phone.copies / name
        if kind == "text":
            text = f"{phone.name} {name}"
            is_loud = phone.name == "ada" and not place.is_chat and self.random.random() < 0.3
            if is_loud:
                text = f"@all {text}"
            if self.random.random() < 0.1:
                text += " and on" * self.random.randrange(1, 1500)
            says, content = f"text {text}", {"text": text, "everyone": is_loud}
        elif kind == "image":
            width, height = 900 + self._count, 600
            if self.random.random() < 0.3:
                width, height = height, width
            copy.write_bytes(pictures.png(self.random, width, height))
            says = f"image {width}x{height}"
            content = {"path": str(copy), "original": self.random.random() < 0.3}
        else:
            size = {
                "voice": self.random.randrange(5_000, 200_000),
                "small file": self.random.randrange(1, 60_000),
                "file": self.random.randrange(60_000, 4_000_000),
                "large file": BY_ITSELF + 100_000 + self._count,
            }[kind]
            copy.write_bytes(self.random.randbytes(size))
            content = {"path": str(copy)}
            if kind == "voice":
                content["ms"] = 1000 + self._count
                says = f"voice {content['ms']} ms"
            else:
                content["name"] = f"{name}.bin"
                kind, says = "file", f"file {name}.bin {size}"
            self._hashes[says] = _sha256(copy)
        if self.random.random() < 0.15 and (about := self._find(phone, _has("quote"), [place])):
            content["reply"] = about[1]["id"]
        self._send(phone, place, says, f"writes in {place.name}: {says[:70]}", kind=kind, **content)

    def _write_a_lot(self, phone: Phone) -> None:
        """More than a phone gets at once that comes back: a gap is left, which it fills."""
        if self._bursts == 2:
            return  # The page of a place has room for 300 messages.
        self._bursts += 1
        place = self._any(phone, files=False)
        self._count += 1
        for line in range(self.random.randrange(55, 110)):
            text = f"{phone.name} {self.name}-{self._count}.{line}"
            self._send(phone, place, f"text {text}", f"writes {text}", kind="text", text=text)

    def _message(self, phone: Phone, place: Place, says: str) -> Message:
        """One that the owner of `phone` sends to `place` now."""
        message = Message(place.name, says, phone.name, may_lack=self._blockers_of(phone, place))
        is_outside = any((place.community, who) in self._outside for who in (phone.name, ALL))
        is_none_soon = place.is_for_admins and self._may_be_none(phone.name, place.community)
        if is_outside or is_none_soon:
            message.may_lack |= self._elsewhere(phone.name)
        self.messages.append(message)
        return message

    def _blockers_of(self, phone: Phone, place: Place) -> set[str]:
        """Who need not get what the owner of `phone` does in `place`."""
        if place.is_chat:
            return set()  # It comes later.
        return {who for who, whom in self._have_blocked if whom == phone.name}

    def _elsewhere(self, who: str) -> set[str]:
        """Who need not hear of what `who` does in a community in the very moment in which they
        may not any more: the own server may take it, and another one that heard of that first
        does not. Ada may always, as the communities are hers.
        """
        if who == "ada":
            return set()
        server = self._phone(who).server
        return {name for name, phone in self.world.phones.items() if phone.server != server}

    def _send(self, phone: Phone, place: Place, says: str, what: str, **content: Any) -> None:
        message = self._message(phone, place, says)

        def then(outcome: str) -> None:
            message.is_sure = outcome == "done"
            if outcome != "done" and "path" in content:
                self._cut_off.add(Path(content["path"]).name)
            if outcome == "refused" and message in self.messages:
                self.messages.remove(message)

        self._do(phone, what, "send", then, place=place.calls[phone.name], **content)

    def _forward(self, phone: Phone) -> None:
        # What goes on mentions nobody.
        found = self._find(
            phone, lambda it: "forward" in it["actions"] and "@all" not in it["says"]
        )
        if found is None:
            return
        (place, item), to = found, self._any(phone, files=False)
        message = self._message(phone, to, _says(item))

        def then(outcome: str) -> None:
            message.is_sure = outcome == "done"
            if outcome == "refused" and message in self.messages:
                self.messages.remove(message)

        self._do(
            phone,
            f"forwards from {place.name} to {to.name}: {message.says[:70]}",
            "forward",
            then,
            place=place.calls[phone.name],
            message=item["id"],
            to=to.calls[phone.name],
        )

    def _take_back(self, phone: Phone) -> None:
        self._take_away(phone, "recall")

    def _delete(self, phone: Phone) -> None:
        phone, _ = self._whoever_runs(phone)
        if phone.runs and phone.front:
            self._take_away(phone, "delete")

    def _take_away(self, phone: Phone, how: str) -> None:
        if (found := self._find(phone, _has(how))) is None:
            return
        place, item = found
        same = [it for it in self.messages if (it.place, it.says) == (place.name, _says(item))]
        # Somebody may be doing that just now, or was refused before. Which one it is of several
        # with the same content does not matter, as they are counted. One that may never have gone
        # out comes last, or one too many had to be there.
        known = [it for it in same if it.sent_at == item["at"]]
        others = [it for it in same if it.is_gone == "no"]
        nobody = Message(place.name, _says(item), phone.name)
        message = max(
            known or others, key=lambda it: (it.sent_at is None, it.is_sure), default=nobody
        )
        if message.is_gone == "no":
            message.may_keep, message.gone_by = set(), set()
        message.sent_at, message.gone_at = item["at"], time.monotonic()
        message.gone_by.add(phone.name)
        message.may_keep |= self._blockers_of(phone, place) | self._those_without_key(place)
        if message.by != phone.name and self._may_be_none(phone.name, place.community):
            message.may_keep |= self._elsewhere(phone.name)
        attempt = len(message.went)
        message.went.append("perhaps")

        def then(outcome: str) -> None:
            went = {"done": "yes", "refused": "no", "cut off": "perhaps"}[outcome]
            message.went[attempt] = went

        what = f"{how}s in {place.name}: {message.says[:70]}"
        self._do(phone, what, how, then, place=place.calls[phone.name], message=item["id"])

    def _download_or_stop(self, phone: Phone) -> None:
        found = self._find(phone, lambda it: not it["mine"] and it.get("file", "local") != "local")
        if found is None:
            return
        place, item = found
        how = "cancel" if item["file"] in ("transferring", "paused") else "download"
        what = f"{how}s in {place.name}: {_says(item)}, which is {item['file']}"
        self._do(phone, what, how, place=place.calls[phone.name], message=item["id"])

    def _lose_the_network(self, phone: Phone) -> None:
        if phone.online:
            self._switch_the_network(phone)

    def _switch_the_network(self, phone: Phone) -> None:
        phone.online = not phone.online
        kind = self.random.choice(["wifi", "cellular"]) if phone.online else "none"
        self._do(phone, f"has the network {kind}", "network", kind=kind)

    def _change_the_line(self, phone: Phone) -> None:
        how = self.random.choice([*LINES, "is good"])
        self.say(f"the line of {phone.name} {how}")
        LINES[how](phone.line, self.random)

    def _have_good_lines(self) -> None:
        for phone in self.world.phones.values():
            if phone.line:
                phone.line.is_good()

    def _kill(self, phone: Phone) -> None:
        self.say(phone.name, "is killed")
        phone.kill()
        if self.random.random() < 0.6:
            self.say(phone.name, "opens the app at once")
            phone.start()

    def _leave(self, phone: Phone) -> None:
        phone.front = False
        self._do(phone, "leaves the app", "background")

    def _come_back(self, phone: Phone) -> None:
        phone.front = True
        self._do(phone, "comes back to the app", "foreground")

    def _read(self, phone: Phone) -> None:
        if (found := self._find(phone, places=self._talks(phone))) is None:
            return
        place, item = found
        what = f"reads in {place.name} up to {_says(item)[:70]}"
        self._do(phone, what, "read", place=place.calls[phone.name], message=item["id"])

    def _write_draft(self, phone: Phone) -> None:
        place = self._any(phone, files=False)
        self._count += 1
        text = self.random.choice(["", f"a draft {self.name}-{self._count}"])
        self.say(phone.name, f"leaves in {place.name} {text or 'no draft'}")
        phone.call("save the draft", place=place.calls[phone.name], text=text)
        self._drafts[place.name, phone.name] = text

    def _pin_or_unpin(self, phone: Phone) -> None:
        phone, communities = self._whoever_runs(phone)
        places = [it for it in self._places() if it.is_for_admins and it.community in communities]
        if not phone.runs or not phone.front or not (found := self._find(phone, places=places)):
            return
        place, item = found
        key = place.name.split()[0], item["id"]
        how = "unpin" if self._pinned.get(key) else "pin"
        is_first = key not in self._pinned
        self._pinned[key] = None
        if phone.name != "ada":
            self._others_pin.add(key[0])

        def then(outcome: str) -> None:
            if is_first and outcome == "done":
                self._pinned[key] = True

        what = f"{how}s in {place.name}: {_says(item)[:70]}"
        self._do(phone, what, how, then, community=place.community, message=item["id"])

    def _make_room(self, phone: Phone) -> None:
        self._do(phone, "clears the files of the channels", "clear the files of the channels")

    def _open_page(self, phone: Phone) -> None:
        at = self.random.choice(["latest", "unread", "mention", "message"])
        place = self.random.choice(self._talks(phone))
        if at == "message":
            if (found := self._find(phone, places=self._talks(phone))) is None:
                return
            place, at = found[0], found[1]["id"]
        name, key = place.calls[phone.name], (phone.name, place.name)
        starts, shuts = phone.starts, self._shuts[key]

        def then(outcome: str) -> None:
            # It may have been killed after it answered.
            if outcome != "done" or phone.starts != starts:
                return
            if self._shuts[key] == shuts:
                phone.pages.add(place.name)
            else:
                # The phone may have been told to shut it before it was open, or after that.
                phone.begin("shut", place=name)

        what = f"opens the page of {place.name} at {at}"
        self._do(phone, what, "open", then, place=name, at=at)

    def _move_page(self, phone: Phone) -> None:
        if not phone.pages:
            return
        place = self.world.places[self.random.choice(sorted(phone.pages))]
        how = self.random.choice(["older", "newer", "shut"])
        if how == "shut":
            if self._is_in(phone.name, place):
                self._compare_page(phone, place, 0, is_quiet=False)
            self._shut(phone, place)
        self._do(phone, f"{how} on the page of {place.name}", how, place=place.calls[phone.name])

    def _shut(self, phone: Phone, place: Place) -> None:
        """The page of `place` counts as shut, also one that is about to open."""
        phone.pages.discard(place.name)
        self._shuts[phone.name, place.name] += 1

    def _set_chat(self, phone: Phone) -> None:
        place = self.random.choice([it for it in self._places(phone.name) if it.is_chat])
        how = self.random.choice(
            ["block", "unblock", "unblock"] + 2 * ["never the server", "hide the address"]
        )
        more = {} if "block" in how else {"on": self.random.choice([True, False, None])}
        if how == "block":
            # Nobody blocks who is letting them in.
            if any(who == phone.name for _, who in self._let_in_at):
                return
            self._note_block(phone, *(set(place.calls) - {phone.name}))
        chat = place.calls[phone.name].split("|")[1]
        self._do(phone, f"{how} {place.name} {more.get('on', '')}", how, chat=chat, **more)

    def _note_block(self, phone: Phone, whom: str) -> None:
        self._have_blocked.add((phone.name, whom))
        # What is there by now stays.
        has = self._has_of_communities(phone)
        for message in self.messages:
            if self.world.places[message.place].is_chat:
                continue
            is_there = (message.place, message.says) in has
            if message.by == whom and not is_there:
                message.may_lack.add(phone.name)
            # It may also come later than this, and nobody says then that it was taken back.
            if message.is_gone != "no" and whom in message.gone_by:
                message.may_keep.add(phone.name)

    def _has_of_communities(self, phone: Phone) -> set[tuple[str, str]]:
        """What `phone` shows in the communities, by the name of the place."""
        here = [it for it in self._places() if not it.is_chat and self._is_in(phone.name, it)]
        asked = [(place.name, self._ask(phone, place)) for place in here]
        return {(name, _says(item)) for name, items in asked for item in items()}

    # Who runs the communities

    def _role(self, who: str, community: str) -> str | None:
        """What the phone of `who` says that they are there."""
        return community_of(self._phone(who), community).get("role")

    def _may_run(self, who: str, community: str | None) -> bool:
        """Whether the app offers `who` what only admins do there."""
        if who == "ada" or (community, who) not in self._admins:
            return who == "ada" and community is not None
        return self._role(who, community) == "admin"

    def _whoever_runs(self, phone: Phone) -> tuple[Phone, list[str]]:
        """The phone of somebody who runs a community: `phone`, or else Ada's. And which ones."""
        communities = sorted(self.world.communities.values())
        theirs = [it for it in communities if self._may_run(phone.name, it)]
        return (phone, theirs) if theirs else (self._phone("ada"), communities)

    def _some_admin(self, community: str, whom: str) -> str:
        """Who does something about `whom` there: Ada, or an admin with all the keys that somebody
        needs who comes in.
        """
        others = [
            who
            for (its, who), is_sure in sorted(self._admins.items())
            if its == community and is_sure and who != whom
            if self._phone(who).is_in_use and (community, who) not in self._were_outside
            if self._may_run(who, community)
        ]
        return self.random.choice(["ada", *others])

    def _may_be_none(self, who: str | None, community: str | None) -> bool:
        """Whether `who` may be no admin of `community` any more, or not yet."""
        return not self._admins.get((community or "", who or ""), True)

    def _appoint_or_dismiss(self, _: Phone) -> None:
        """Ada makes somebody an admin of a community, or takes that from them, whatever they are
        doing just then.
        """
        community = self.random.choice(sorted(self.world.communities.values()))
        key = community, self.random.choice(["ben", "cleo"])
        ada = self._phone("ada")
        if key in self._outside or key in self._in_change or not ada.is_in_use:
            return
        do = "dismiss" if self._admins.get(key) else "appoint"
        if do == "dismiss":
            self._note_dismissal(*key)
        self._admins[key] = False
        self._in_change.add(key)

        def then(outcome: str) -> None:
            self._in_change.discard(key)
            self._admins[key] = (do, outcome) == ("appoint", "done")

        how = f"makes {key[1]} an admin" if do == "appoint" else f"dismisses {key[1]} as an admin"
        what = f"{how} of the {self._kind(community)} community"
        user = self.world.users[key[1]]
        self._do(ada, what, "change", then, community=community, change=do, user=user)

    def _note_dismissal(self, community: str, who: str) -> None:
        """What `who` has done as an admin and Ada does not have yet may come to nothing."""
        has = self._has_of_communities(self._phone("ada"))
        for message in self.messages:
            place = self.world.places[message.place]
            is_there = (message.place, message.says) in has
            if place.community != community:
                continue
            if place.is_for_admins and message.by == who and not is_there:
                message.may_lack |= self._elsewhere(who)
            took_it = who != message.by and who in message.gone_by
            if message.is_gone != "no" and took_it and is_there:
                message.may_keep |= self._elsewhere(who)

    def _dismiss_everybody(self) -> None:
        """A walk begins with Ada alone running the communities."""
        for community, who in itertools.product(self.world.communities.values(), ("ben", "cleo")):
            if self._role(who, community) != "admin":
                continue
            user = self.world.users[who]
            self._phone("ada").call("change", community=community, change="dismiss", user=user)
            eventually(
                f"{who} is no admin of the {self._kind(community)} community any more",
                lambda it=(who, community): self._role(*it) == "member",
            )

    def _appoint_again(self) -> None:
        """Whoever was an admin is one in the end, so that they can send what was refused."""
        for community, who in sorted(self._admins):
            if not self._admins[community, who]:
                eventually(
                    f"{who} is an admin of the {self._kind(community)} community again",
                    lambda it=(community, who): self._is_appointed(*it),
                )

    def _is_appointed(self, community: str, who: str) -> bool:
        user = self.world.users[who]
        try:
            self._phone("ada").call("change", community=community, change="appoint", user=user)
        except CoreError as error:
            # They are an admin for Ada's phone.
            self.say(f"  {error}"[:400])
        self._admins[community, who] = self._role(who, community) == "admin"
        return self._admins[community, who]

    # Channels that come and go

    def _has_channel(self, who: str, place: Place) -> bool:
        """Whether the phone of `who` says that they are in the channel `place`."""
        key = place.calls[who].split("|")[2]
        return key in community_of(self._phone(who), place.community).get("channels", ())

    def _add_or_remove_a_channel(self, _: Phone) -> None:
        """Ada adds a channel to a community, or removes it with all that was said there."""
        community = self.random.choice(sorted(self.world.communities.values()))
        name, ada = f"{self._kind(community)} extra", self._phone("ada")
        if not ada.is_in_use:
            return
        if name in self._added:
            self.say("ada removes the channel", name)
            self._forget(name)
            self._remove_others(community)
            return
        self.say("ada adds the channel", name)
        try:
            ada.call("change", community=community, change="add a channel", name=name)
            key = eventually("ada is in it", lambda: self._key_of(community, name))
        except (CoreError, TimeoutError) as error:
            # It may come later. The next walk does away with it.
            self.say(f"  {error}"[:400])
            return
        calls = dict.fromkeys(self.world.phones, f"channel|{community}|{key}")
        place = Place(name, calls, tuple(calls), community)
        self.world.places[name], self._added[name] = place, {}

    def _key_of(self, community: str, name: str) -> str | None:
        channels = community_of(self._phone("ada"), community).get("channels", {})
        return next((key for key, channel in channels.items() if channel["name"] == name), None)

    def _forget(self, name: str) -> None:
        """Nobody looks at the place `name` any more, nor at what was sent there."""
        place = self.world.places.pop(name)
        self._added.pop(name, None)
        self.messages = [it for it in self.messages if it.place != name]
        self._drafts = {key: text for key, text in self._drafts.items() if key[0] != name}
        for phone in self.world.phones.values():
            if name in phone.pages:
                phone.begin("shut", place=place.calls[phone.name])
            self._shut(phone, place)

    def _strays(self, who: str, community: str) -> set[str]:
        """The channels of `community` that `who` is in and that no place is for."""
        places = [it for it in self._places() if it.community == community]
        kept = {place.calls[who].split("|")[2] for place in places}
        # A phone that has just started has no list yet.
        return community_of(self._phone(who), community).get("channels", {}).keys() - kept

    def _remove_others(self, community: str) -> None:
        ada = self._phone("ada")
        for key in self._strays("ada", community):
            try:
                ada.call("change", community=community, change="remove a channel", key=key)
            except CoreError as error:
                self.say(f"  {error}"[:400])

    def _wait_for_channels(self) -> None:
        """Everybody is in those that there are, and in no others."""
        for community in self.world.communities.values():
            self._remove_others(community)
            for who in self.world.phones:
                eventually(
                    f"the other channels of the {self._kind(community)} community go for {who}",
                    lambda it=(who, community): not self._strays(*it),
                )
        for name in self._added:
            for who in self.world.phones:
                since = time.monotonic()
                eventually(
                    f"{who} is in {name}",
                    lambda it=(who, self.world.places[name], since): self._gets_into(*it),
                )

    def _gets_into(self, who: str, place: Place, since: float) -> bool:
        """Whether `who` is in a channel that Ada has added. Somebody who was let into the
        encrypted community before that, and opened the app after it, waits for an admin to see to
        that (#1741).
        """
        if self._is_in(who, place):
            return True
        if time.monotonic() - since > HEARS_IN:
            self.say("ada sends", who, "what is left of the invitations, for", place.name)
            user = self.world.users[who]
            try:
                self._phone("ada").call("invite to the rest", community=place.community, user=user)
            except CoreError as error:
                self.say(f"  {error}"[:400])
            time.sleep(2)
        return False

    # Who is in the communities

    def _put_out(self, _: Phone) -> None:
        """Somebody leaves a community, or an admin puts them out of it or mutes them, whatever
        they are sending just then.
        """
        community = self.random.choice(sorted(self.world.communities.values()))
        who = self.random.choice(["ben", "ben", "cleo", ALL])
        how = self.random.choice(["left", "removed", "banned", "muted"]) if who != ALL else "muted"
        ada = self._phone("ada")
        phone = self._phone(who if how == "left" else self._some_admin(community, who))
        if (community, who) in self._outside or not phone.is_in_use or not ada.is_in_use:
            return
        if (community, who) in self._admins:
            # Nobody mutes an admin, and only Ada puts one out. After that they are none.
            if how == "muted" or (community, who) in self._in_change:
                return
            if how != "left":
                phone = ada
                self._note_dismissal(community, who)
                self._admins[community, who] = False
        has = self._has_of_communities(ada)
        for message in self.messages:
            if self.world.places[message.place].community != community:
                continue
            # Ada has it, so it was in time.
            is_in_time = (message.place, message.says) in has
            if who in (message.by, ALL) and not is_in_time:
                message.may_lack |= self._elsewhere(message.by)
            # The notice may still be on its way.
            if who != ALL and how != "muted" and time.monotonic() - message.gone_at < 60:
                message.may_keep |= {who} if self._is_encrypted(community) else set()
        now = int(1000 * time.time())
        self._outside[community, who] = how
        self._were_outside[community, who].append([now, float("inf")])
        until = now + 3_600_000
        do, more = {
            "left": ("leave", {}),
            "removed": ("remove", {}),
            "banned": ("ban", {}),
            "muted": ("change", {"change": "mute", "until": until}),
        }[how]
        if who == ALL:
            more = {"change": "mute all", "on": True}
        elif how != "left":
            more["user"] = self.world.users[who]
        self._came_of[community, who] = None
        self._put_out_by[community, who] = phone.name

        def then(outcome: str) -> None:
            self._came_of[community, who] = outcome

        what = f"{OUT[how].format(who)} the {self._kind(community)} community"
        self._do(phone, what, do, then, community=community, **more)

    def _is_encrypted(self, community: str | None) -> bool:
        """Those are where Ada approves who comes in."""
        return community == self.world.communities["closed"]

    def _those_without_key(self, place: Place) -> set[str]:
        """Who gets no key from a phone that sends something to the channel `place` now."""
        if not self._is_encrypted(place.community):
            return set()
        now, outside = 1000 * time.time(), set()
        for who in place.calls:
            why = self._outside.get((place.community, who), "muted")
            came = [end for _, end in self._got_in.get((place.community, who), [])]
            if place.name in self._added:
                came.append(self._added[place.name].get(who, now))
            if why != "muted" or any(now < end + 1000 * HEARS_IN for end in came):
                outside.add(who)
        return outside

    def _let_in(self, _: Phone) -> None:
        """The next thing that somebody needs to come back or to write again."""
        if not self._outside:
            return
        community, who = self.random.choice(sorted(self._outside))
        if not self._phone("ada").is_in_use or (who != ALL and not self._phone(who).is_in_use):
            return
        if (step := self._next_step_in(community, who, self._some_admin(community, who))) is None:
            return
        by, do, more = step

        def then(outcome: str) -> None:
            if outcome == "done":
                self._is_done(community, who, do)

        what = f"{IN[do].format(who)} the {self._kind(community)} community"
        self._do(self._phone(by), what, do, then, community=community, **more)

    def _next_step_in(
        self, community: str, who: str, admin: str = "ada"
    ) -> tuple[str, str, dict[str, Any]] | None:
        """Who has to do what, so that `who` is in the community again and may write. None when
        that is so, or takes only some time.
        """
        why = self._outside[community, who]
        if who == ALL:
            return admin, "change", {"change": "mute all", "on": False}
        user = {"user": self.world.users[who]}
        if why == "muted":
            return admin, "change", {"change": "unmute", **user}
        if why == "banned":
            return admin, "unban", user
        shown, of_ada = (community_of(self._phone(it), community) for it in (who, "ada"))
        if not shown or not of_ada:
            return None  # An app that was opened this moment has no list of them yet.
        state = shown["state"]
        had_time = time.monotonic() - self._all_here_at > HEARS_IN
        if state == "member":
            # The phone says so, too, until it has heard that they were put out, and it may be
            # cut off for long. If that did not go through, it never hears of it: whether it did
            # shows at the end, when nobody is cut off.
            has_heard = (community, who) in self._have_heard
            may_be_in = self._came_of.get((community, who), "refused") in ("refused", "cut off")
            may_be_in |= self._may_be_none(self._put_out_by.get((community, who)), community)
            if is_in(self._phone(who), community):
                if has_heard or (may_be_in and had_time):
                    self._is_back(community, who)
            elif not has_heard and may_be_in and (why == "left" or had_time):
                # It stopped half-way: they are out of some channels only (#1681).
                return who, "leave", {}
            return None
        self._have_heard.add((community, who))
        if state == "applied":
            # Within a second after a ban some channels may be left out (#1595).
            if time.monotonic() - self._unbanned.get((community, who), 0) < 3:
                return None
            # An invitation does not come as long as their server has its writer on the list of
            # whom they block.
            if (who, admin) in self._have_blocked and not had_time:
                return None
            self._let_in_at[community, who] = 1000 * time.time()
            return admin, "approve", user
        do = "join" if community == self.world.communities["open"] else "apply"
        return who, do, {"link": of_ada["link"]}

    def _is_done(self, community: str, who: str, do: str) -> None:
        """A step of `_next_step_in` went through."""
        if do == "change":
            self._is_back(community, who)
        elif do == "unban":
            self._outside[community, who] = "removed"
            self._unbanned[community, who] = time.monotonic()

    def _is_back(self, community: str, who: str) -> None:
        if self._outside.pop((community, who), None):
            self.say(who, f"may write again in the {self._kind(community)} community")
        self._have_heard.discard((community, who))
        self._came_of.pop((community, who), None)
        now = 1000 * time.time()
        if spans := self._were_outside.get((community, who)):
            spans[-1][1] = now
        if since := self._let_in_at.pop((community, who), None):
            self._got_in[community, who].append((since, now))
        for name, people in self._added.items():
            if self.world.places[name].community == community:
                people.pop(who, None)

    def _was_outside(self, place: Place, who: str, at: float) -> bool:
        """Whether somebody put `who` out of the community of `place` before `at` who came back
        after that, give or take the time that it takes.
        """
        spans = self._were_outside.get((place.community or "", who), [])
        came = self._added.get(place.name, {}).get(who, 0)
        return at < came or any(begin - 10_000 < at < end + 10_000 for begin, end in spans)

    def _just_got_in(self, place: Place, who: str, at: float) -> bool:
        """Whether Ada was letting `who` into the community of `place` at that time. A phone that
        has not heard of it yet gives them no key to what it sends.
        """
        spans = self._got_in.get((place.community or "", who), [])
        return any(begin < at < end + 1000 * HEARS_IN for begin, end in spans)

    def _let_everybody_in(self, who_of_them: list[tuple[str, str]]) -> None:
        """Has those come back who are not in a community or may not write there."""
        people = {
            (community, one)
            for community, who in who_of_them
            for one in (("ben", "cleo") if who == ALL else (who,))
        }
        for community, who in sorted(people):
            phone = self._phone(who)
            if not is_in(phone, community):
                self._outside.setdefault((community, who), "banned")
            elif not phone.call("may write", place=f"channel|{community}|general"):
                self._outside |= {(community, who): "muted", (community, ALL): "muted"}
        for community, who in sorted(self._outside):
            eventually(
                f"{who} is back in the {self._kind(community)} community",
                lambda it=(community, who): self._gets_back(*it),
            )

    def _gets_back(self, community: str, who: str) -> bool:
        """Does the next thing that it takes. Whether there is nothing left to do."""
        if (step := self._next_step_in(community, who)) is not None:
            by, do, more = step
            self.say(by, f"{IN[do].format(who)} the {self._kind(community)} community")
            try:
                self._phone(by).call(do, community=community, **more)
                self._is_done(community, who, do)
            except CoreError as error:
                # The application has not come yet, or there was no ban that Ada has heard of.
                if error.code != NOT_FOUND:
                    self.say(f"  {error}"[:400])
                    if who == by:
                        self._outside[community, who] = "banned"
                    time.sleep(1)
                elif do == "unban":
                    self._is_done(community, who, do)
        return (community, who) not in self._outside

    def _kind(self, community: str) -> str:
        return next(kind for kind, it in self.world.communities.items() if it == community)

    # The end

    def _end(self) -> None:
        self.say("everybody comes back")
        self._have_good_lines()
        for phone in self.world.phones.values():
            if not phone.runs:
                phone.start()
            phone.call("network", kind="wifi")
            phone.call("foreground")
            phone.online = phone.front = True
        for phone in self.world.phones.values():
            eventually(f"{phone.name} is connected", lambda it=phone: is_connected(it))
        self._all_here_at = time.monotonic()
        self._unblock_everybody()
        self._look_at_answers(60)
        self.problems += (f"no answer: {what}" for what, _, _ in self._pending)
        self._settle()
        self._say_the_last_word()
        # What has not come by now does not come in the same time again.
        self._settle(60 if self.problems else SETTLES_IN)
        self._fetch_all()
        self._settle(20, has_files=True)
        self._compare_pages()
        self._compare_pinned()
        self._count_unread()
        self._read_everything()
        self._look_at_lists()
        self._compare_pages()
        self._open_again()

    def _unblock_everybody(self) -> None:
        """And everybody may use every way to each other again."""
        for phone in self.world.phones.values():
            for place in self._places(phone.name):
                if place.is_chat:
                    chat = place.calls[phone.name].split("|")[1]
                    phone.call("unblock", chat=chat)
                    phone.call("never the server", chat=chat, on=None)
                    phone.call("hide the address", chat=chat, on=None)

    def _say_the_last_word(self) -> None:
        """Everybody hears everybody else again, whoever was outside or blocked."""
        if self._have_blocked:
            # The servers still have to hear that nobody is blocked any more.
            time.sleep(max(0, self._all_here_at + HEARS_IN - time.monotonic()))
            self._had_blocked, self._have_blocked = self._have_blocked, set()
        for place in self._places():
            admins = [
                who for community, who in sorted(self._admins) if community == place.community
            ]
            writers = [*place.writers, *(admins if place.is_for_admins else ())]
            for who in () if place.is_files else writers:
                self._count += 1
                text = f"{who} {self.name}-{self._count} says the last word"
                what = f"says the last word in {place.name}: {text}"
                self._send(self._phone(who), place, f"text {text}", what, kind="text", text=text)
        self._look_at_answers(60)

    def _settle(self, patience: float = SETTLES_IN, *, has_files: bool = False) -> None:
        """Waits until everybody shows the same, as long as it should take."""
        began = time.monotonic()
        while True:
            # Somebody's phone may just have heard that they were put out.
            self._let_everybody_in(sorted(self._were_outside))
            self._appoint_again()
            self._wait_for_channels()
            views = self._views()
            wrong = list(self._differences(views, has_files=has_files))
            took = time.monotonic() - began
            if not wrong:
                self.say(f"all show the same after {took:.0f} s")
                return
            if took > patience:
                break
            time.sleep(1)
        self.problems += (it for it in wrong if it not in self.problems)
        self.say("not all show the same:")
        for (place, who), items in views.items():
            if any(place in it for it in wrong):
                self.say(f"  {who} in {place}:")
                for item in items:
                    self.say("    ", {k: v for k, v in item.items() if k != "actions"})

    def _views(self) -> Views:
        asked = {
            (place.name, who): self._ask(self._phone(who), place, 15_000, 150)
            for place in self._places()
            for who in place.calls
        }
        views = {key: items() for key, items in asked.items()}
        for (name, who), items in views.items():
            for at, item in enumerate(items):
                if (item["kind"], item["says"]) not in SEALED:
                    continue
                # The phone of whoever wrote it knows which message it is.
                own = (
                    (by, it)
                    for (place, by), its in views.items()
                    if place == name and by != who
                    for it in its
                    if it["mine"] and it["at"] == item["at"]
                )
                by, known = next(own, (who, item))
                if self._may_be_sealed(self.world.places[name], who, by, item["at"]):
                    # Its file cannot come to this one, nor does it know whom it mentions.
                    known = {key: known[key] for key in known if key != "file"}
                    is_for_all = _says(known).startswith("text @all ")
                    items[at] = known | {"mine": False, "mentionsMe": is_for_all}
        return {key: self._without_late(*key, items) for key, items in views.items()}

    def _may_be_sealed(self, place: Place, who: str, by: str, at: float) -> bool:
        """Whether `who` need not be able to read what `by` wrote in `place` at that time."""
        # Whoever approves hands over the keys that they have seen in use, and sees nothing of
        # what those write whom they have blocked.
        blocks = self._have_blocked | self._had_blocked
        is_blocked = any(whom == by and blocker != who for blocker, whom in blocks)
        was_outside = self._was_outside(place, who, at)
        return self._just_got_in(place, who, at) or (is_blocked and was_outside)

    def _without_late(self, name: str, who: str, items: list[Item]) -> list[Item]:
        """`items` without those that are gone and that `who` may still have."""
        written = [it for it in self.messages if it.place == name]
        late = Counter(it.says for it in written if it.is_gone == "yes" and who in it.may_keep)
        others = Counter(it.says for it in written if it.is_gone != "yes")
        here = Counter(map(_says, items))
        rest = []
        for item in items:
            says = _says(item)
            # What the server did not delete stands again, and is to be taken back once more.
            stands_again = item.get("sending", "").startswith("notRecalled")
            if late[says] and here[says] > others[says] and not stands_again:
                late[says] -= 1
                here[says] -= 1
            else:
                rest.append(item)
        return rest

    def _may_differ(self, place: Place, *people: str) -> set[str]:
        """What one of `people` may lack in `place`, or still have."""

        def may(message: Message) -> bool:
            keeps = message.is_gone != "no" and not message.may_keep.isdisjoint(people)
            return keeps or not message.may_lack.isdisjoint(people)

        return {it.says for it in self.messages if it.place == place.name and may(it)}

    def _differences(self, views: Views, *, has_files: bool) -> Iterator[str]:
        for (name, who), items in views.items():
            place, here = self.world.places[name], f"{who} in {name}"
            for item in items:
                yield from (f"{here}: {it}" for it in self._wrong_with(item, place, who, has_files))
            # Nothing is missing, and nothing is there twice.
            seen = Counter(_says(item) for item in items if item["kind"] != "recalled")
            sent = [message for message in self.messages if message.place == name]
            least = Counter(
                it.says
                for it in sent
                if it.is_sure and it.is_gone == "no" and who not in it.may_lack
            )
            most = Counter(it.says for it in sent if it.is_gone != "yes" or who in it.may_keep)
            for says in seen | least:
                if not least[says] <= seen[says] <= most[says]:
                    yield (
                        f"{here}: {seen[says]} times {says[:70]}, "
                        f"which was sent {least[says]} to {most[says]} times"
                    )
        for place in self._places():
            first, *others = place.calls
            for who in others:
                yield from self._order(place, views, first, who)

    def _wrong_with(self, item: Item, place: Place, who: str, has_files: bool) -> Iterator[str]:
        says, sending = _says(item)[:70], item.get("sending", "sent")
        if item["kind"] in ("gap", "unreadable", "unvouched", "unknown", "no beginning"):
            yield says
            return
        # Whoever let them in again gave them the keys to what was said meanwhile.
        why = item.get("unproven")
        if why and not (why == "handedOver" and self._was_outside(place, who, item["at"])):
            yield f"{says} is unproven: {why}"
        if sending == "asks":
            self._phone(who).begin("allow the server", place=place.calls[who], message=item["id"])
        how, _, code = sending.partition(" ")
        was_outside = any((place.community, it) in self._were_outside for it in (who, ALL))
        was_outside |= (place.community, who) in self._admins
        if how in ("failed", "notRecalled") and code in NOT_ALLOWED and was_outside:
            # Now they may.
            do = "send again" if how == "failed" else "recall"
            self._phone(who).begin(do, place=place.calls[who], message=item["id"])
        is_waiting = sending in ("waiting peerDownload", "sending")
        if is_waiting and item.get("size", 0) > BY_ITSELF and not has_files:
            return  # Until somebody taps on it.
        # The peer need not hear of a message that was taken back before.
        wanted = "delivered" if place.is_chat and item["mine"] else "sent"
        is_enough = ("sent", "delivered") if item["kind"] == "recalled" else (wanted, "delivered")
        if sending not in is_enough:
            yield f"{says} is {sending}"
        if item.get("mentionsMe", False) != ("text @all " in says and not item["mine"]):
            yield f"{says} mentions the user: {item.get('mentionsMe', False)}"

    def _order(self, place: Place, views: Views, one: str, other: str) -> Iterator[str]:
        """The same messages, in the same order: except between two servers, which
        may get in another order what was sent at the same time.
        """
        unsure = self._may_differ(place, one, other)
        # Nobody has a line for a message that was taken back before they heard of it.
        mine, theirs = (
            [
                _line(item, unsure)
                for item in views[place.name, who]
                if item["kind"] != "recalled" and _says(item) not in unsure
            ]
            for who in (one, other)
        )
        if not place.is_chat and self._phone(one).server != self._phone(other).server:
            mine, theirs = sorted(mine), sorted(theirs)
        for at, (left, right) in enumerate(itertools.zip_longest(mine, theirs)):
            if left != right:
                yield f"{place.name}: at {at} {one} has {left} and {other} {right}"
                return

    def _fetch_all(self) -> None:
        """Everybody gets every file, and it is the one that was sent."""
        asked = set()

        def left() -> list[str]:
            waiting = []
            for (name, who), items in self._views().items():
                unsure = self._may_differ(self.world.places[name], who)
                for item in items:
                    state = item.get("file", "local")
                    if state == "local" or (state == "gone" and _says(item) in unsure):
                        continue
                    waiting.append(f"{who} in {name}: {_says(item)} is {state}")
                    key = name, who, item["id"]
                    if state not in ("transferring", "paused") and key not in asked:
                        asked.add(key)
                        where = self.world.places[name].calls[who]
                        self._phone(who).begin("download", place=where, message=item["id"])
            return waiting

        end = time.monotonic() + 120
        while waiting := left():
            if time.monotonic() > end:
                self.problems += waiting
                break
            time.sleep(1)
        self.say(f"{len(asked)} files were asked for")
        self._look_into_files()

    def _look_into_files(self) -> None:
        written = []
        for (name, who), items in self._views().items():
            for item in items:
                if item.get("file") != "local":
                    continue
                path = self.world.home / f"written-{time.time_ns()}"
                this = {"place": self.world.places[name].calls[who], "message": item["id"]}
                how = "export" if item["kind"] == "file" else "write"
                answers = [self._phone(who).begin(how, path=str(path), **this)]
                if item["kind"] == "image":
                    answers.append(self._phone(who).begin("thumbnail", **this))
                written.append((f"{who} in {name}", _says(item), path, answers))
        found = defaultdict(set)
        for here, says, path, answers in written:
            try:
                for answer in answers:
                    answer.get()
                found[says].add(_sha256(path))
            except CoreError as error:
                self.problems.append(f"{here}: {says} cannot be opened: {error}")
            path.unlink(missing_ok=True)
        for says, hashes in found.items():
            if says in self._hashes:
                hashes.add(self._hashes[says])
            if len(hashes) > 1:
                self.problems.append(f"{says} is not the same file everywhere")

    def _compare_pages(self) -> None:
        for phone in self.world.phones.values():
            for name in sorted(phone.pages):
                self._compare_page(phone, self.world.places[name], 15_000, is_quiet=True)

    def _compare_page(self, phone: Phone, place: Place, patience: int, *, is_quiet: bool) -> None:
        """A page that stayed open shows what one shows that opens now. While everybody goes on
        writing (not `is_quiet`), it may show more by the time that it is looked at, and further
        on its way what goes out just then.
        """
        end = time.monotonic() + 6
        while wrong := self._wrong_on_page(phone, place, patience, is_quiet=is_quiet):
            if time.monotonic() > end:
                self.problems.append(f"the open page of {phone.name} in {place.name}: {wrong}")
                self.say(self.problems[-1])
                break
            time.sleep(0.5)

    def _wrong_on_page(
        self, phone: Phone, place: Place, patience: int, *, is_quiet: bool
    ) -> str | None:
        where = place.calls[phone.name]
        now = self._since(phone, place, patience, pause=200)
        for _ in range(40):
            page = phone.call("shown", place=where)
            if page["newer"] == "end":
                break
            phone.call("newer", place=where)
            time.sleep(0.1)
        # What the two say of a gap depends on whether they have tried to fill it.
        old, new = (
            [_plain(it) for it in one["items"] if it["kind"] != "gap"] for one in (page, now)
        )
        # The page may begin later than the walk, or long before it.
        ids = [item["id"] for item in old]
        begins = next((at for at, item in enumerate(new) if item["id"] in ids), None)
        if begins is None:
            # Nobody has said anything yet in a channel that the walk has added.
            return f"nothing of the walk: {old[-1:]}" if old or new else None
        if begins > 0 and ids[0] != new[begins]["id"]:
            return f"lacks {new[begins - 1]}"
        old, new = old[ids.index(new[begins]["id"]) :], new[begins:]
        if not is_quiet:
            old = old[: len(new)]
            for item in old + new:
                item.pop("sending", None)
        pairs = itertools.zip_longest(old, new)
        return next((f"{left} for {right}" for left, right in pairs if left != right), None)

    def _compare_pinned(self) -> None:
        for kind in ("open", "closed"):
            place = self.world.places[f"{kind} announcements"]

            def wrong(it: Place = place, name: str = kind) -> list[str]:
                shown = {
                    who: [
                        _says(item)
                        for item in phone.call("pinned", community=it.community)
                        if item["id"] not in self._pinned_before[who]
                    ]
                    for who, phone in self.world.phones.items()
                }
                differences = []
                for who in shown:
                    unsure = self._may_differ(it, who, "ada")
                    here, there = (
                        [says for says in shown[one] if says not in unsure] for one in (who, "ada")
                    )
                    if here != there:
                        differences.append(
                            f"{who} has other pinned announcements in the {name} community: {shown}"
                        )
                of_ada = {item["id"]: _says(item) for item in self._ask(self._phone("ada"), it)()}
                for (where, message), is_pinned in self._pinned.items():
                    if (
                        where == name
                        and name not in self._others_pin
                        and is_pinned
                        and message in of_ada
                        and not of_ada[message].startswith("recalled")
                        and of_ada[message] not in shown["ada"]
                    ):
                        differences.append(f"{of_ada[message]} is not pinned in {it.name}: {shown}")
                return differences

            end = time.monotonic() + 40
            while (found := wrong()) and time.monotonic() < end:
                time.sleep(0.5)
            self.problems += found

    def _count_unread(self) -> None:
        """The number of unread messages fits the line above which they begin."""
        for place in self._places():
            for who in () if place.is_files else place.calls:
                got = self._since(self._phone(who), place, 15_000, at="unread")
                ids = [item["id"] for item in got["items"]]
                first, count = got["firstUnread"], got["unread"]
                if first is None or count == 0:
                    if first is not None or count != 0:
                        self.problems.append(f"{who} in {place.name}: {count} from {first} on")
                    continue
                if first not in ids:
                    self.problems.append(f"{who} in {place.name}: the unread begin before the walk")
                    continue
                unread = [
                    item
                    for item in got["items"][ids.index(first) :]
                    if item["kind"] not in ("gap", *EMPTY) and not item["mine"]
                ]
                mentions = sum("mentionsMe" in item for item in unread)
                # In a private chat one that came late can lie among those that were read.
                fits = len(unread) >= count if place.is_chat else len(unread) == count
                if not fits or mentions != got["mentions"]:
                    self.problems.append(
                        f"{who} in {place.name}: {count} unread, {got['mentions']} of them "
                        f"mentions, but {len(unread)} and {mentions} after the line"
                    )

    def _read_everything(self) -> None:
        for place in self._places():
            for who, where in place.calls.items():
                self._phone(who).call("read everything", place=where)

    def _look_at_lists(self) -> None:
        """Nothing counts as unread any more, and each chat shows its last message."""
        views = self._views()

        def left() -> list[str]:
            wrong = []
            for who, phone in self.world.phones.items():
                lists = phone.call("lists")
                for chat in lists["chats"]:
                    if chat["unread"] or chat["alerts"]:
                        wrong.append(f"{who}: {chat} after everything was read")
                    name = next(
                        place.name
                        for place in self._places(who)
                        if place.calls[who] == f"chat|{chat['id']}"
                    )
                    last = (views[name, who] or [{"kind": ""}])[-1]
                    if last["kind"] == "text" and not last["says"].startswith(chat["last"][:40]):
                        wrong.append(f"{who} in {name}: the list shows {chat['last']} for {last}")
                for community in lists["communities"]:
                    for key, channel in community["channels"].items():
                        if channel["unread"]:
                            wrong.append(f"{who}: {community['name']} {key} has {channel} unread")
            return wrong

        end = time.monotonic() + 15
        while (wrong := left()) and time.monotonic() < end:
            time.sleep(0.5)
        self.problems += wrong

    def _open_again(self) -> None:
        """All of it is still there when everybody opens the app again."""
        before = self._views()
        for phone in self.world.phones.values():
            phone.kill()
            phone.start()
        self.problems += _changed(before, self._views(), lambda it: {**_plain(it), "quote": None})
        # A phone that does not have the message that another one quotes asks the server again.
        end = time.monotonic() + QUOTES_COME_IN
        while quotes := _changed(before, self._views(), lambda it: (it["id"], it.get("quote", ""))):
            if time.monotonic() > end:
                self.problems += quotes
                break
            time.sleep(1)
        for (name, who), text in self._drafts.items():
            draft = self._phone(who).call("draft", place=self.world.places[name].calls[who])
            if (draft or "") != text:
                self.problems.append(f"{who} in {name} has the draft {draft} and not {text}")
        for phone in self.world.phones.values():
            eventually(f"{phone.name} is connected", lambda it=phone: is_connected(it))
            for copy in phone.copies.iterdir():
                # Those of a walk that broke off say nothing about this one.
                if copy.name.startswith(self.name) and copy.name not in self._cut_off:
                    self.problems.append(f"{phone.name} still has the copy {copy.name}")
                copy.unlink()


def _chats(phone: Phone) -> list[dict[str, Any]]:
    return phone.call("lists")["chats"]


def _has(action: str) -> Callable[[Item], bool]:
    """Whether the menu of a message has `action`."""
    return lambda item: action in item["actions"]


def _says(item: Item) -> str:
    return f"{item['kind']} {item['says']}"


def _line(item: Item, unsure: set[str]) -> str:
    """What has to be the same on all phones, but for what it quotes of `unsure`."""
    line = f"{_says(item)[:200]} at {item.get('at')}"
    if "quote" in item:
        # Those of pictures and voice messages have no words.
        quote = (item["quote"] or "recalled")[:60].removesuffix("null")
        if quote.startswith("recalled") or any(says.startswith(quote) for says in unsure):
            quote = "something taken back"
        line += f" about {quote}"
    return line


def _plain(item: Item) -> Item:
    """What has to be the same on all pages of a phone."""
    return {key: value for key, value in item.items() if key != "actions"}


def _changed(before: Views, after: Views, part: Callable[[Item], Any]) -> list[str]:
    """What `part` gives for another once the app was opened again, the first one of each page."""
    found = []
    for key, items in before.items():
        pairs = itertools.zip_longest(map(part, items), map(part, after[key]))
        if other := next((pair for pair in pairs if pair[0] != pair[1]), None):
            found.append(f"{key} after opening the app again: {other[1]} for {other[0]}")
    return found


def _sha256(path: Path) -> str:
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()
