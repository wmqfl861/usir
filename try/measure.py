# SPDX-License-Identifier: AGPL-3.0-only
"""How long things take in a bad network, and whether everything gets there."""

import argparse
import random
import statistics
import subprocess
import sys
import threading
import time
import traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests/e2e/wp8/three_phones"))
import pictures  # noqa: E402
from phones import CoreError, Phone, eventually  # noqa: E402
from walk import Walk  # noqa: E402
from world import World, is_connected  # noqa: E402

PEOPLE = ("ada", "ben", "cleo", "dora")
BEGAN = time.monotonic()


def say(*words):
    print(f"{time.monotonic() - BEGAN:6.0f}", *words, flush=True)


def network(how):
    """What goes to everybody, and what comes from them."""
    for who in PEOPLE:
        for inside, device in (((), f"out-{who}"), (("-n", who), "in")):
            tc = ["tc", *inside, "qdisc"]
            subprocess.run([*tc, "del", "dev", device, "root"], capture_output=True)
            if how:
                subprocess.run([*tc, "add", "dev", device, "root", "netem", *how], check=True)


class Mover(threading.Thread):
    """A phone that goes from one network into another one every now and then, as in a train.

    What was connected is not any more, and nobody says so: only the system tells the app
    that it has another network, a moment later.
    """

    def __init__(self, phone, seed, pause):
        super().__init__(daemon=True)
        self.phone, self.chance, self.pause = phone, random.Random(seed), pause
        self.who = phone.name
        self.is_over = threading.Event()
        self.moves = 0

    def run(self):
        while not self.is_over.wait(self.chance.uniform(*self.pause)):
            self.move(self.chance.choice((0, 0, 0.5, 3)))

    def stop(self):
        self.is_over.set()
        self.join()

    def move(self, without):
        """Into another network, after `without` seconds in none."""
        self.moves += 1
        net = 10 + self.moves % 200
        at = PEOPLE.index(self.who) + 1
        inside = ("ip", "-n", self.who)
        subprocess.run([*inside, "addr", "flush", "dev", "in"], check=True)
        if without:
            self.tell("none")
            time.sleep(without)
        subprocess.run([*inside, "addr", "add", f"10.233.{at}.{net}/24", "dev", "in"], check=True)
        subprocess.run([*inside, "route", "replace", "default", "via", f"10.233.{at}.1"], check=True)
        time.sleep(self.chance.uniform(0, 0.5))
        kind = self.chance.choice(("wifi", "cellular"))
        if not without and kind == getattr(self, "kind", None):
            self.tell("none")
        self.kind = kind
        self.tell(kind)

    def tell(self, kind):
        # In the walk a phone is without a network at times, or its app is not open.
        if self.phone.runs and self.phone.online:
            try:
                self.phone.begin("network", kind=kind)
            except Exception as error:  # It was killed this moment.
                say("  not told:", repr(error))


def shown(phone, place):
    return phone.call("shown", place=place.calls[phone.name])["items"]


def numbers(times):
    times = sorted(times)
    if not times:
        return "none"
    return f"middle {statistics.median(times):.1f} s, worst {times[-1]:.1f} s, of {len(times)}"


class Measured:
    """Things that `one` sends to `other` in `place`: until they are there, and how they went."""

    def __init__(self, world, place, one, other):
        self.place, self.one, self.other = place, world.phones[one], world.phones[other]
        self.copies = self.one.copies
        self.home = world.home
        for phone in (self.one, self.other):
            phone.call("open", place=place.calls[phone.name], at="latest")

    def send(self, what, limit, **content):
        known = {phone.name: {it["id"] for it in shown(phone, self.place)} for phone in (self.one, self.other)}

        def new(phone):
            items = [it for it in shown(phone, self.place) if it["id"] not in known[phone.name]]
            return next((it for it in items if it["kind"] == content["kind"]), None)

        began = time.monotonic()
        try:
            self.one.call("send", place=self.place.calls[self.one.name], **content)
        except CoreError as error:
            say("   refused:", what, error)
            return None
        answered = time.monotonic() - began
        seen = whole = done = None
        asked = False
        states = []
        while time.monotonic() - began < limit:
            now = time.monotonic() - began
            there, mine = new(self.other), new(self.one) or {}
            state = (mine.get("sending"), there and there.get("file"))
            if not states or states[-1][1] != state:
                states.append((round(now, 1), state))
            if there:
                seen = seen or now
                if there.get("file", "local") == "local":
                    whole = whole or now
                elif there["file"] not in ("transferring", "paused") and (
                    not asked or now > asked + 20
                ):
                    asked = now
                    self.other.begin("download", place=self.place.calls[self.other.name], message=there["id"])
            if mine.get("sending") in (("delivered",) if self.place.is_chat else ("sent", "delivered")):
                done = done or now
            if whole and done:
                break
            time.sleep(0.05)
        path = there and there.get("path")
        if not (whole and done) or whole > 30:
            say("   slow:", what, f"answered {answered:.1f}, seen {seen}, whole {whole}, done {done}", states[:14])
        return {"seen": seen, "whole": whole, "done": done, "path": path, "answered": answered}

    def several(self, what, count, limit, make):
        results = []
        for number in range(count):
            time.sleep(random.uniform(0.2, 3))
            results.append(self.send(what, limit, **make(number)))
        good = [it for it in results if it and it["whole"] and it["done"]]
        ways = {it["path"] for it in results if it}
        say(
            f"  {what} in {self.place.name}: {len(good)} of {count} there; seen "
            f"{numbers([it['seen'] for it in good])}; whole {numbers([it['whole'] for it in good])}; "
            f"ticked {numbers([it['done'] for it in good])}; answered "
            f"{numbers([it['answered'] for it in results if it])}; path {ways}"
        )
        return len(good) == count


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--phone", type=Path, required=True)
    parser.add_argument("--library", type=Path, required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--steps", type=int, required=True)
    parser.add_argument("--worlds", type=int, default=2)
    parser.add_argument("--moving", action="store_true")
    arguments, how = parser.parse_known_args()
    chance = random.Random(7)
    home = Path("/tmp/badnet")
    network([])
    world = World(arguments.phone, arguments.library, home / "measure")
    world.open()
    say("everybody is there")
    places = {place.name: place for place in world.places.values()}
    good = True
    for level in ([], how):
        say(f"== {arguments.name}:", *(level or ["a good network"]))
        for phone in world.phones.values():
            phone.quit()
        network(level)
        opened = []
        for phone in world.phones.values():
            began = time.monotonic()
            phone.start()
            eventually("connected", lambda it=phone: is_connected(it), 300)
            opened.append(time.monotonic() - began)
        say(f"  the app opens until it is connected: {numbers(opened)}")

        def picture(number, name="picture", size=(3000, 2000)):
            path = world.phones["ada"].copies / f"{name}-{time.time_ns()}"
            path.write_bytes(pictures.png(chance, *size))
            return {"kind": "image", "path": str(path)}

        def file(size):
            def make(number):
                path = world.phones["ada"].copies / f"file-{time.time_ns()}"
                path.write_bytes(chance.randbytes(size))
                return {"kind": "file", "path": str(path), "name": f"{path.name}.bin"}
            return make

        for name in ("ada and ben", "open general", "closed general"):
            it = Measured(world, places[name], "ada", "ben")
            good &= it.several("texts", 12, 120, lambda n: {"kind": "text", "text": f"text {time.time_ns()}"})
            good &= it.several("pictures", 3, 400, picture)
            good &= it.several("files of 300 kB", 2, 400, file(300_000))
            if name != "closed general":
                good &= it.several("a file of 4 MB", 1, 1200, file(4_000_000))
        state = world.phones["ada"].call("shown", place=places["open general"].calls["ada"])["items"]
        say("  pictures weigh", [it.get("size") for it in state if it["kind"] == "image"][-3:])
        began = time.monotonic()
        dora = Phone(arguments.phone, arguments.library, home / f"new-{bool(level)}", "dora", "hs1.usir.test")
        dora.start()
        try:
            World._sign_up(dora)
            say(f"  a new account until it is connected: {time.monotonic() - began:.1f} s")
        except (CoreError, TimeoutError) as error:
            good = False
            say("  no new account:", error)
        dora.kill()
    if arguments.moving:
        for name in ("ada and ben", "open general"):
            place = places[name]
            for mover, one, other in (("ben", "ada", "ben"), ("ada", "ada", "ben")):
                it = Measured(world, place, one, other)
                moving = Mover(world.phones[mover], 5, (1, 2))
                for without in (0, 3):
                    results = []
                    for number in range(8):
                        time.sleep(random.uniform(3, 9))
                        began = time.monotonic()
                        moving.move(without)
                        took = time.monotonic() - began
                        time.sleep(random.choice((0, 0, 1, 4)))
                        text = {"kind": "text", "text": f"text {time.time_ns()}"}
                        results.append(it.send("a text after moving", 300, **text))
                    fine = [it for it in results if it and it["whole"] and it["done"]]
                    good &= len(fine) == 8
                    say(f"  {mover} moves ({without} s without), {one} writes in {name}: {len(fine)} of 8 there; "
                        f"seen {numbers([it['seen'] for it in fine])}; ticked {numbers([it['done'] for it in fine])}; "
                        f"path {[it['path'] for it in fine]}")
    for phone in world.phones.values():
        phone.quit()

    say("== they walk at random")
    problems = []

    def go(number):
        try:
            network_is = World(arguments.phone, arguments.library, home / f"walk-{number}")
            network_is.open()
            walk = Walk(network_is, 11 + number, arguments.steps)
            movers = [Mover(phone, number, (15, 60)) for phone in network_is.phones.values()] if arguments.moving else []
            for mover in movers:
                mover.start()
            found = walk.go()
            for mover in movers:
                mover.stop()
            say("  moved", [mover.moves for mover in movers], "times")
            lines = [it for it in walk.log if "all show the same" in it or "were asked" in it]
            say(f"  seed {11 + number}: {len(walk.messages)} messages, {len(found)} problems, "
                f"refused {dict(walk.refusals)}", *lines)
            problems.extend(found)
            if found:
                print("\n".join(walk.log)[-60000:], flush=True)
            for phone in network_is.phones.values():
                phone.kill()
        except Exception:
            problems.append(traceback.format_exc())

    walkers = [threading.Thread(target=go, args=(it,)) for it in range(arguments.worlds)]
    for walker in walkers:
        walker.start()
        if arguments.moving:
            walker.join()
    for walker in walkers:
        walker.join()
    for problem in problems:
        say("  problem:", problem[:600])
    for phone in world.phones.values():
        for line in phone.complaints():
            say("  complaint:", line[:300])
    say("== everything got there" if good and not problems else "== something is wrong")
    return 0 if good and not problems else 1


sys.exit(main())
