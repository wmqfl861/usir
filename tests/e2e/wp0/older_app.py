# SPDX-License-Identifier: AGPL-3.0-only
"""An older version of the app is updated, and nothing that it kept is lost.
Started by tests/e2e/wp0/older_app.sh, which has more about it.
"""

import argparse
import contextlib
import itertools
import random
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "tests/e2e/wp8/three_phones"))

from phones import CoreError, Phone, eventually  # noqa: E402
from walk import Walk  # noqa: E402
from world import World, is_connected  # noqa: E402

PRINTS = threading.Lock()
#: How long a page may take to open to the beginning, in milliseconds. All of it is on the
#: phone by then, and nobody else has it.
OPENS_IN = 2_000
#: No message says this: a page that looks for it opens the whole conversation.
NOWHERE = "nobody ever says this"


def say(text):
    with PRINTS:
        print(text, flush=True)


@dataclass(frozen=True)
class Version:
    """An app without pages, and its core library."""

    program: Path
    library: Path


@contextlib.contextmanager
def nobody_reaches_the_servers():
    compose = ["docker", "compose", "-f", str(ROOT / "server/deploy/dev/compose.yaml")]
    ingress = ["hs1-ingress", "hs2-ingress"]
    subprocess.run([*compose, "pause", *ingress], check=True, capture_output=True)
    try:
        yield
    finally:
        subprocess.run([*compose, "unpause", *ingress], check=True, capture_output=True)


class Update:
    """Three phones, of which some are updated first and the others later."""

    def __init__(self, number, home, older, newer, seed, steps):
        self.newer, self.seed, self.steps = newer, seed * 10 + number, steps
        self.world = World(older.program, older.library, home / f"world-{number}")
        people = list(self.world.phones)
        # One of them or two, and who it is changes with the seed.
        at, count = (seed + number) % 3, 1 + number % 2
        first = (people + people)[at : at + count]
        #: Who updates now, and then the others.
        self.turns = [first, [name for name in people if name not in first]]
        #: What waits on the phone of whom.
        self.waiting = []
        self.problems, self.messages, self.has_failed = [], 0, False

    def attempt(self, step, *arguments):
        try:
            step(self, *arguments)
        except Exception:
            # Whatever it is: the others go on, and this is a failure.
            self.has_failed = True
            self.wrong(traceback.format_exc())

    def wrong(self, what):
        self.problems.append(f"seed {self.seed}: {what}")
        say(self.problems[-1])

    def open(self):
        self.world.open()

    def walk(self, who, number):
        walk = Walk(self.world, self.seed * 10 + number, self.steps)
        problems = walk.go()
        self.messages += len(walk.messages)
        say(f"seed {self.seed}: {who}: {len(walk.messages)} messages")
        for problem in problems:
            self.wrong(f"{who}: {problem}")
        if problems:
            say("\n".join(walk.log))

    def places(self, phone, *, to_write=False):
        """The conversations of a phone, or those where its owner writes."""
        for place in self.world.places.values():
            may = place.writers if to_write else place.calls
            if phone.name in may and not place.is_files:
                yield place, place.calls[phone.name]

    def prepare(self, turn):
        """Something is unread everywhere, and the user is about to take something back."""
        for name in self.turns[turn]:
            phone = self.world.phones[name]
            self.others_write_to(phone)
            for place, calls in self.places(phone, to_write=True):
                it = Waiting(phone, place, calls)
                phone.call("send", place=calls, kind="text", text=it.gone)
                for other, there in place.calls.items():
                    arrives(self.world.phones[other], there, it.gone)
                self.waiting.append(it)

    def update(self, turn):
        """The phone is killed while things wait, and opens with the newer version."""
        for name in self.turns[turn]:
            phone = self.world.phones[name]
            phone.call("network", kind="none")
            waiting = [it for it in self.waiting if it.phone is phone]
            for it in waiting:
                it.leave()
            before = self.everything(phone)
            phone.kill()
            program, library = self.newer.program, self.newer.library
            phone = Phone(program, library, self.world.home, name, phone.server)
            self.world.phones[name] = phone
            phone.start()
            self.compare(phone, before, waiting)

    def what_waited_arrives(self):
        for phone in self.world.phones.values():
            eventually(f"{phone.name} is connected", lambda it=phone: is_connected(it))
        for it in self.waiting:
            self.arrives_everywhere(it)
        self.waiting.clear()

    def close(self):
        self.world.close()

    def others_write_to(self, phone):
        """Something is unread in every conversation when the phone is updated."""
        for place, calls in self.places(phone):
            writer = next((name for name in place.writers if name != phone.name), None)
            if writer is None:
                continue  # Only she writes the announcements.
            text = f"unread {time.time_ns()}"
            other = self.world.phones[writer]
            other.call("send", place=place.calls[writer], kind="text", text=text)
            arrives(phone, calls, text)

    @staticmethod
    def lists(phone):
        lists = phone.call("lists")
        shows = {f"chat {chat['id']}": chat for chat in lists["chats"]}
        return shows | {f"community {one['id']}": one for one in lists["communities"]}

    def everything(self, phone):
        """What the phone shows of all conversations, from their beginning on."""
        shows = self.lists(phone)
        asked = {}
        for place in self.world.places.values():
            calls, community = place.calls.get(phone.name), place.community
            if community:
                asked[f"pinned in {community}"] = phone.begin("pinned", community=community)
            if place.is_files:
                files = phone.begin("group files", community=community, patience=OPENS_IN)
                asked[f"{place.name}, all"] = files
            elif calls:
                # At the beginning of a channel it asks the server for what was before, and
                # nobody answers, so all of them do that at once.
                asked[place.name] = begin_page(phone, calls, OPENS_IN)
                asked[f"{place.name}, draft"] = phone.begin("draft", place=calls)
        for what, answer in asked.items():
            shows[what] = answer.get()
            if what in self.world.places:
                page = shows.pop(what)
                shows[f"{what}, all"] = page["items"]
                shows[f"{what}, unread"] = [page["unread"], page["mentions"], page["firstUnread"]]
        return shows

    def compare(self, phone, before, waiting):
        """The phone shows all that it showed before, and nothing else, soon after it opens."""
        count = sum(what.startswith(("chat ", "community ")) for what in before)
        with contextlib.suppress(TimeoutError):
            eventually("the lists", lambda: len(self.lists(phone)) == count, patience=20)
        for _ in range(5):
            if not (lost := list(differences(before, self.everything(phone), waiting))):
                break
            time.sleep(1)
        for what in lost:
            self.wrong(f"{phone.name} after the update: {what}")

    def arrives_everywhere(self, it):
        """What waited comes to everybody, once and whole."""
        for name, calls in it.place.calls.items():
            phone, here = self.world.phones[name], f"{name} in {it.place.name}"

            def there(phone=phone, calls=calls):
                items = latest(phone, calls)
                says = [item["says"] for item in items if item.get("sending") in SENT]
                return it.gone not in says and it.text in says and it.says_file in says

            try:
                eventually(f"what {it.phone.name} left waiting is there", there)
                items = [item for item in latest(phone, calls) if item["says"] == it.says_file]
                texts = [item for item in latest(phone, calls) if item["says"] == it.text]
                if len(items) != 1 or len(texts) != 1:
                    self.wrong(f"{here}: {len(texts)} × {it.text}, {len(items)} × {it.copy.name}")
                if not self.is_whole(phone, calls, items[0]["id"], it.bytes):
                    self.wrong(f"{here}: {it.copy.name} is another file")
            except (CoreError, TimeoutError) as error:
                self.wrong(f"{here}: {error}, and there is {latest(phone, calls)[-6:]}")
        # The next walk looks for the copies that its own files have left.
        it.copy.unlink(missing_ok=True)

    def is_whole(self, phone, calls, message, content):
        def state():
            return next(it["file"] for it in latest(phone, calls) if it["id"] == message)

        if state() != "local":
            phone.call("download", place=calls, message=message)
            eventually("the file is there", lambda: state() == "local")
        path = self.world.home / f"written-{time.time_ns()}"
        phone.call("export", place=calls, message=message, path=str(path))
        written = path.read_bytes()
        path.unlink()
        return written == content


#: What a message says of its way when it is with the others, and None for theirs.
SENT = ("sent", "delivered", None)


class Waiting:
    """What somebody has done in a conversation when the app is updated."""

    def __init__(self, phone, place, calls):
        mark = time.time_ns()
        self.phone, self.place, self.calls = phone, place, calls
        self.text, self.draft = f"waiting {mark}", f"a draft {mark}"
        self.gone, self.gone_id = f"soon taken back {mark}", ""
        self.copy = phone.copies / f"waiting-{mark}.bin"
        self.bytes = random.Random(mark).randbytes(200_000)
        self.says_file = f"{self.copy.name} {len(self.bytes)}"

    def leave(self):
        """Writes, sends a file, takes something back and begins to write once more."""
        self.copy.write_bytes(self.bytes)
        file = {"path": str(self.copy), "name": self.copy.name}
        self.phone.call("send", place=self.calls, kind="text", text=self.text)
        self.phone.call("send", place=self.calls, kind="file", **file)
        [message] = [it for it in latest(self.phone, self.calls) if it["says"] == self.gone]
        self.gone_id = message["id"]
        self.phone.call("recall", place=self.calls, message=self.gone_id)
        self.phone.call("save the draft", place=self.calls, text=self.draft)
        for it in latest(self.phone, self.calls):
            if it["says"] in (self.text, self.says_file) and it["sending"] in SENT:
                raise AssertionError(f"without a network it is {it}")


def differences(before, after, waiting):
    """What is not as it was. What waited may be on its way now."""
    on_their_way = {it.text for it in waiting} | {it.says_file for it in waiting}
    gone = {it.gone_id for it in waiting}

    def settled(items):
        for item in items or []:
            if item["says"] not in on_their_way and item["id"] not in gone:
                yield {key: value for key, value in item.items() if key != "actions"}

    for what in sorted(before | after):
        was, now = before.get(what), after.get(what)
        if what.endswith(", all"):
            pairs = itertools.zip_longest(settled(was), settled(now))
            was, now = next(((left, right) for left, right in pairs if left != right), (0, 0))
        if was != now:
            yield f"{what}: {now} for {was}"


def begin_page(phone, calls, patience=0):
    """Opens the page of a conversation, to its beginning if there is patience."""
    return phone.begin("since", place=calls, mark=NOWHERE, patience=patience, pause=150)


def latest(phone, calls):
    """What the page shows when it is opened."""
    return begin_page(phone, calls).get()["items"]


def arrives(phone, calls, says):
    eventually(
        f"{phone.name} hears {says}",
        lambda: any(item["says"] == says for item in latest(phone, calls)),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    for name in ("older-phone", "older-library", "phone", "library"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--home", type=Path, help="where the phones keep their data")
    parser.add_argument("--seed", type=int, default=random.randrange(1_000_000))
    parser.add_argument("--worlds", type=int, default=3, help="how many go on side by side")
    parser.add_argument("--steps", type=int, default=100, help="the steps of each walk")
    options = parser.parse_args()
    say(f"--seed {options.seed}")
    older = Version(options.older_phone, options.older_library)
    newer = Version(options.phone, options.library)
    with tempfile.TemporaryDirectory(prefix="older-app-") as home:
        home = options.home or Path(home)
        updates = [
            Update(number, home, older, newer, options.seed, options.steps)
            for number in range(options.worlds)
        ]

        def everybody(step, *arguments):
            """All of them at the same time, but for those where something went wrong."""
            threads = [
                threading.Thread(target=update.attempt, args=(step, *arguments), daemon=True)
                for update in updates
                if not update.has_failed
            ]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join()

        everybody(Update.open)
        everybody(Update.walk, "all with the older version", 0)
        for turn, versions in enumerate(("both versions", "all with the newer version")):
            everybody(Update.prepare, turn)
            with nobody_reaches_the_servers():
                everybody(Update.update, turn)
            everybody(Update.what_waited_arrives)
            everybody(Update.walk, versions, 1 + turn)
        everybody(Update.close)
        for update in updates:
            for phone in update.world.phones.values():
                phone.kill()
    problems = [problem for update in updates for problem in update.problems]
    say(f"{sum(update.messages for update in updates)} messages, {len(problems)} problems")
    for problem in problems:
        say(f"  {problem.splitlines()[-1][:300]}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
