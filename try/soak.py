# SPDX-License-Identifier: AGPL-3.0-only
"""An experiment, not to be merged: hours of ordinary life on the two development servers.

    python try/soak.py SECONDS [RATE] [IDLE]

RATE requests a second in all (20), then IDLE seconds of nothing (900). Every minute the memory
of the containers, every ten what is in Synapse (usir_soak). At the end what grew, and which
errors there were.
"""

from __future__ import annotations

import json
import random
import re
import secrets
import subprocess
import sys
import threading
import time
from collections import Counter, OrderedDict, defaultdict, deque
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests/e2e/wp2"))
import harness as h  # noqa: E402

SECONDS = int(sys.argv[1])
RATE = float(sys.argv[2]) if len(sys.argv) > 2 else 20.0
IDLE = int(sys.argv[3]) if len(sys.argv) > 3 else 900
THREADS = 24
MAX_USERS, MAX_COMMUNITIES, MAX_DMS = 240, 40, 200
CONTAINERS = ["hs1", "hs2", "hs1-db", "hs2-db", "hs1-ingress", "hs2-ingress", "hs1-turn", "hs2-turn",
              "directory", "directory-db"]
STARTED = time.monotonic()
ends = STARTED + SECONDS
lock = threading.Lock()
done: Counter[str] = Counter()
errors: Counter[str] = Counter()
took: dict[str, list[float]] = defaultdict(list)


class Person:
    def __init__(self, server: h.Homeserver, name: str) -> None:
        self.name = name
        self.user = server.login(name)
        self.since: str | None = None
        self.device = self.user.ok("GET", "/_matrix/client/v3/account/whoami")["device_id"]
        self.gone = False
        self.busy = threading.Lock()


class Community:
    def __init__(self, owner: Person, space: str) -> None:
        self.owner, self.space = owner, space
        self.channels: dict[str, str] = {}
        self.members: list[Person] = [owner]
        self.muted: list[Person] = []
        self.gone = False


people: list[Person] = []
communities: list[Community] = []
dms: list[tuple[Person, Person, str]] = []


class Paced:
    """At most RATE requests a second, however many threads ask."""

    def __init__(self) -> None:
        self.next = time.monotonic()
        self.lock = threading.Lock()

    def __call__(self) -> None:
        with self.lock:
            now = time.monotonic()
            self.next = max(self.next, now) + 1 / RATE
            wait = self.next - now
        if wait > 0:
            time.sleep(wait)


pace = Paced()
_request = h.Homeserver.request


def paced(self: h.Homeserver, method: str, path: str, body: Any = None, *, token: str | None = None):
    pace()
    begun = time.monotonic()
    status, answer = _request(self, method, path, body, token=token)
    where = method + " " + re.sub(r"(%21|%40|%24|!|@|\$|mxc)[^/?]*", "*", path.split("?")[0])
    where = re.sub(r"/(e2e|f)?[0-9a-f-]{12,}[^/]*", "/N", where)
    where = re.sub(r"/soak[0-9a-f]+[^/]*", "/WHO", where)
    with lock:
        done[where] += 1
        took[where].append(time.monotonic() - begun)
        if status >= 400:
            code = answer.get("errcode") if isinstance(answer, dict) else "?"
            errors[f"{where} {status} {code}"] += 1
    return status, answer


h.Homeserver.request = paced


def one(items: list[Any]) -> Any:
    with lock:
        here = [i for i in items if not getattr(i, "gone", False)] if items is not dms else items
        return random.choice(here) if here else None


def new_person() -> None:
    person = Person(random.choice((h.HS1, h.HS2)), f"soak{secrets.token_hex(5)}")
    with lock:
        people.append(person)
        old = people.pop(0) if len(people) > MAX_USERS else None
    if old is not None:
        old.gone = True
        with old.busy:
            old.user.call("POST", "/_matrix/client/v3/logout", {})


def new_community() -> None:
    owner = one(people)
    mode = random.choice(("open", "open", "approval", "invite"))
    space = owner.user.create_community(name=f"社群{secrets.token_hex(2)}", join_mode=mode)
    group = Community(owner, space)
    for _ in range(4):  # the owner may take another phone in the meantime
        try:
            group.channels = owner.user.channels(space, timeout_s=30)
            break
        except AssertionError as wrong:
            print(f"no channels yet: {wrong}", flush=True)
    with lock:
        communities.append(group)
        old = communities.pop(0) if len(communities) > MAX_COMMUNITIES else None
    for _ in range(random.randint(4, 14)):
        come(group)
    if old is not None:
        old.gone = True
        old.owner.user.put_state(old.space, f"{h.NS}.community.dissolved", "",
                                 {"v": 1, "dissolved_ts": h.now_ms()})


def come(group: Community | None = None) -> None:
    group = group or one(communities)
    person = one(people)
    if group is None or person in group.members:
        return
    owner = group.owner.user
    status, _ = person.user.join(group.space, owner.server.name)
    if status != 200:
        status, _ = person.user.knock(group.space, owner.server.name, "随便看看")
        status, _ = owner.act(group.space, "invite", person.user.user_id)
        if status != 200:
            return
        time.sleep(1)
        status, _ = person.user.join(group.space, owner.server.name)
        if status != 200:
            return
    for room in group.channels.values():
        person.user.join(room, owner.server.name)
    with lock:
        group.members.append(person)


def go() -> None:
    group = one(communities)
    with lock:
        if group is None or len(group.members) < 3:
            return
        person = group.members.pop(random.randrange(1, len(group.members)))
    if random.random() < 0.5:
        person.user.leave(group.space)
    else:
        group.owner.user.act(group.space, random.choice(("kick", "ban")), person.user.user_id)
        group.owner.user.act(group.space, "unban", person.user.user_id)


def say() -> None:
    group = one(communities)
    if group is None or not group.channels:
        return
    person = one(group.members)
    if person is not None:
        person.user.send_text(random.choice(list(group.channels.values())), "话" * random.randint(1, 200))


def moderate() -> None:
    group = one(communities)
    person = one(group.members[1:]) if group else None
    if person is None:
        return
    owner, space = group.owner.user, group.space
    what = random.randrange(5)
    if what == 0:
        owner.put_state(space, h.MUTE, person.user.state_key,
                        {"v": 1, "until_ts": h.now_ms() + random.choice((60_000, 3_600_000))})
    elif what == 1:
        owner.put_state(space, h.MUTE, person.user.state_key, {})
    elif what == 2:
        owner.put_state(space, h.ROLES, "", {"v": 1, "admins": [person.user.user_id]})
    elif what == 3:
        owner.put_state(space, "m.room.name", "", {"name": f"改名{secrets.token_hex(2)}"})
    else:
        owner.put_state(space, h.MUTE_ALL, "", {"v": 1, "enabled": random.random() < 0.3})


def file() -> None:
    group = one(communities)
    person = one(group.members) if group else None
    if person is None or "files" not in group.channels:
        return
    sent = h.post_file(person.user, group.space, group.channels["files"], "files",
                       secrets.token_bytes(random.randint(100, 20_000)))
    reader = one(group.members)
    h.downloadable(reader.user, sent.mxc)
    if random.random() < 0.5:
        person.user.redact(group.channels["files"], sent.event_id)


def new_dm() -> None:
    a, b = one(people), one(people)
    if a is b:
        return
    body = {"invite": [b.user.user_id], "is_direct": True, "initial_state": [
        {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": h.MEGOLM}},
        {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}}]}
    status, answer = a.user.call("POST", "/_matrix/client/v3/createRoom", body)
    if status != 200:
        return
    time.sleep(1)
    status, _ = b.user.join(answer["room_id"], a.user.server.name)
    if status == 200:
        with lock:
            dms.append((a, b, answer["room_id"]))
            if len(dms) > MAX_DMS:
                dms.pop(0)


def write() -> None:
    found = one(dms)
    if found is None:
        return
    a, b, room = found
    if random.random() < 0.5:
        a, b = b, a
    if a.gone or b.gone:
        with lock:
            if found in dms:
                dms.remove(found)
        return
    content = {"algorithm": h.MEGOLM, "ciphertext": secrets.token_urlsafe(200)}
    txn = secrets.token_hex(8)
    a.user.call("PUT", f"/_matrix/client/v3/rooms/{h.q(room)}/send/m.room.encrypted/{txn}", content)
    a.user.call("PUT", f"/_matrix/client/v3/sendToDevice/m.room.encrypted/{txn}",
                {"messages": {b.user.user_id: {b.device: content}}})


def sync() -> None:
    person = one(people)
    if not person.busy.acquire(blocking=False):
        return
    try:
        suffix = f"&since={h.q(person.since)}" if person.since else ""
        status, answer = person.user.call("GET", f"/_matrix/client/v3/sync?timeout=0{suffix}")
        if status == 200:
            person.since = answer["next_batch"]
    finally:
        person.busy.release()


def again() -> None:
    """The same account on another phone."""
    person = one(people)
    with person.busy:
        person.user = person.user.server.login(person.name)
        person.device = person.user.ok("GET", "/_matrix/client/v3/account/whoami")["device_id"]
        person.since = None


def keys() -> None:
    person, other = one(people), one(people)
    names = [f"signed_curve25519:{secrets.token_hex(4)}" for _ in range(5)]
    person.user.call("POST", "/_matrix/client/v3/keys/upload",
                     {"one_time_keys": {n: {"key": n, "signatures": {}} for n in names}})
    person.user.call("POST", "/_matrix/client/v3/keys/query", {"device_keys": {other.user.user_id: []}})
    person.user.call("POST", "/_matrix/client/v3/keys/claim",
                     {"one_time_keys": {other.user.user_id: {other.device: "signed_curve25519"}}})


def look() -> None:
    person = one(people)
    what = random.randrange(4)
    if what == 0:
        person.user.call("GET", "/_usir/client/v1/relay/credentials")
    elif what == 1:
        person.user.call("GET", "/_usir/client/v1/server_info")
    elif what == 2:
        person.user.call("GET", "/_usir/client/v1/media/usage")
    else:
        group = one(communities)
        if group is not None:
            path = f"/_usir/client/v1/communities/preview?space_id={h.q(group.space)}&server_name={group.owner.user.server.name}"
            person.user.call("GET", path)


def rename() -> None:
    person = one(people)
    path = f"/_matrix/client/v3/profile/{h.q(person.user.user_id)}/displayname"
    person.user.call("PUT", path, {"displayname": f"人{secrets.token_hex(3)}"})


def older() -> None:
    group = one(communities)
    person = one(group.members) if group else None
    if person is not None and group.channels:
        room = random.choice(list(group.channels.values()))
        person.user.call("GET", f"/_matrix/client/v3/rooms/{h.q(room)}/messages?dir=b&limit=30")


ACTIONS = [(sync, 40), (say, 25), (write, 12), (moderate, 4), (come, 5), (go, 3), (keys, 4), (look, 4),
           (file, 2), (older, 3), (new_person, 1.5), (again, 0.7), (new_dm, 1.2), (rename, 0.4),
           (new_community, 0.25)]


def worker() -> None:
    while time.monotonic() < ends:
        action = random.choices([a for a, _ in ACTIONS], [w for _, w in ACTIONS])[0]
        try:
            action()
        except (h.RequestFailed, AssertionError) as e:
            with lock:
                errors[f"{action.__name__}: {re.sub(r'[!@$][^ ]*|[0-9]{6,}', '*', str(e))[:160]}"] += 1
        except (OSError, KeyError, ValueError) as e:
            with lock:
                errors[f"{action.__name__}: {type(e).__name__} {str(e)[:100]}"] += 1
                time.sleep(0.5)


def memory() -> dict[str, float]:
    """MiB that the programs of each container hold, without the kernel's cache of files."""
    found = {}
    out = subprocess.run(["docker", "stats", "--no-stream", "--format", "{{.Name}} {{.MemUsage}}"],
                         capture_output=True, text=True).stdout
    unit = {"B": 1 / 2**20, "KiB": 1 / 1024, "MiB": 1, "GiB": 1024}
    for name, value, kind in re.findall(r"^usir-dev-(\S+)-1 ([0-9.]+)([A-Za-z]+)", out, re.M):
        if name in CONTAINERS:
            found[name] = round(float(value) * unit[kind], 1)
    for name in CONTAINERS:
        out = subprocess.run(["docker", "exec", f"usir-dev-{name}-1", "cat", "/sys/fs/cgroup/memory.stat"],
                             capture_output=True, text=True).stdout
        m = re.search(r"^anon (\d+)$", out, re.M)
        if m:
            found[name] = round(int(m[1]) / 2**20, 1)
    return found


def tables(db: str) -> dict[str, int]:
    out = subprocess.run(
        ["docker", "exec", f"usir-dev-{db}-1", "psql", "-U", "synapse", "-d", "synapse", "-qAtc",
         "SELECT relname, pg_total_relation_size(relid) FROM pg_catalog.pg_statio_user_tables"],
        capture_output=True, text=True).stdout
    return {n: int(s) for n, s in (line.split("|") for line in out.splitlines() if "|" in line)}


samples: list[tuple[float, dict[str, float]]] = []
looks: list[tuple[float, dict[str, Any]]] = []
sizes: list[tuple[float, dict[str, Any]]] = []


def watch() -> None:
    n = 0
    while time.monotonic() < ends + IDLE:
        at = (time.monotonic() - STARTED) / 60
        samples.append((at, memory()))
        if n % 10 == 0:
            probe(at)
        n += 1
        time.sleep(60)


def probe(at: float) -> None:
    here = {}
    for server in (h.HS1, h.HS2):
        try:
            status, answer = _request(server, "GET", "/_soak")
            if status == 200:
                here[server.service] = answer
        except OSError as e:
            print("probe:", e)
    looks.append((at, here))
    sizes.append((at, {db: tables(db) for db in ("hs1-db", "hs2-db")}))
    with lock:
        total, wrong = sum(done.values()), sum(errors.values())
    print(f"{at:6.1f} min  {total} requests, {wrong} refused  "
          + "  ".join(f"{k} {v}" for k, v in samples[-1][1].items()), flush=True)


def series(values: list[float]) -> str:
    step = max(1, len(values) // 12)
    shown = values[::step] + ([values[-1]] if (len(values) - 1) % step else [])
    return " ".join(f"{v:g}" for v in shown)


def grew(values: list[float]) -> bool:
    """Still growing at the end: the last third above the middle one, that above the first."""
    if len(values) < 4 or values[-1] < 20:
        return False
    third = max(1, len(values) // 3)
    parts = [values[:third], values[third:2 * third], values[2 * third:]]
    a, b, c = (sum(p) / len(p) for p in parts)
    return c > b * 1.1 and b > a * 1.05


def report() -> None:
    print("\n== memory in MiB, over the time")
    for name in CONTAINERS:
        print(f"{name:14} {series([s.get(name, 0) for _, s in samples])}")
    for service in ("hs1", "hs2"):
        seen = [(at, there[service]) for at, there in looks if service in there]
        for part, title in (("usir", "what our module holds"), ("synapse", "what Synapse holds"),
                            ("kinds", "objects of each kind")):
            print(f"\n== {service}: {title}, that still grows (summed lengths)")
            names = sorted({n for _, there in seen for n in there[part]})
            rows = []
            for name in names:
                values = [there[part].get(name, 0) for _, there in seen]
                values = [v[1] if isinstance(v, list) else v for v in values]
                if grew(values):
                    rows.append((values[-1], name, values))
            for _, name, values in sorted(rows, reverse=True)[:45]:
                print(f"  {name[-90:]:90} {series(values)}")
    for db in ("hs1-db", "hs2-db"):
        seen = [there[db] for _, there in sizes]
        print(f"\n== {db}: tables in MiB, the largest 25")
        for name in sorted(seen[-1], key=lambda n: -seen[-1][n])[:25]:
            print(f"  {name:45} {series([round(t.get(name, 0) / 2**20, 1) for t in seen])}")
    print("\n== requests: how many, median and slowest 1 % in ms")
    for where, n in done.most_common(40):
        times = sorted(took[where])
        print(f"  {n:7} {times[len(times) // 2] * 1000:7.0f} {times[int(len(times) * 0.99)] * 1000:7.0f}  {where[:110]}")
    print("\n== refused")
    for what, n in errors.most_common(60):
        print(f"  {n:6} {what[:200]}")


def at_once(what: Any, times: int) -> None:
    def some() -> None:
        try:
            what()
        except (h.RequestFailed, AssertionError, OSError) as e:
            print("setting up:", str(e)[:200])

    threads = [threading.Thread(target=some) for _ in range(times)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()


class Whole:
    """The first two errors of each kind, with what the same request logged before and the
    traceback after them."""

    def __init__(self) -> None:
        self.before: OrderedDict[str, deque[str]] = OrderedDict()
        self.kinds: Counter[str] = Counter()
        self.found: list[list[str]] = []
        self.open: list[str] | None = None

    def take(self, line: str) -> None:
        head = re.match(r"20\d\d-\S+ \S+ - (\S+) - \d+ - (\w+) - (\S+) - (.*)", line)
        if not head:
            if self.open is not None and len(self.open) < 90:
                self.open.append(line[:400].rstrip())
            return
        self.open = None
        _, level, context, text = head.groups()
        if context != "sentinel":
            self.before.setdefault(context, deque(maxlen=14)).append(line[:600].rstrip())
            self.before.move_to_end(context)
            if len(self.before) > 4000:
                self.before.popitem(last=False)
        if level not in ("ERROR", "CRITICAL"):
            return
        kind = re.sub(r"%[0-9A-F]{2}\S+|[$!@#]\S+|\d+", "*", f"{head[1]} {text}")[:60]
        self.kinds[kind] += 1
        if self.kinds[kind] <= 4:
            before = self.before.get(context)
            self.open = list(before) if before else [line[:600].rstrip()]
            self.found.append(self.open)

    def show(self, name: str) -> None:
        for block in self.found:
            if any("event_txn_id_device_id" in line for line in block):
                continue
            print(f"\n== {name}: an error whole")
            print("\n".join(f"  {line}" for line in block))


def complaints() -> None:
    """What the servers wrote into their logs as warnings and errors, counted."""
    for name in ("hs1", "hs2", "directory", "hs1-ingress", "hs2-ingress", "hs1-db", "hs2-db"):
        wrong: Counter[str] = Counter()
        warned: Counter[str] = Counter()
        first: dict[str, str] = {}
        at = ""
        whole = Whole()
        with subprocess.Popen(["docker", "logs", f"usir-dev-{name}-1"], stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True, errors="replace") as log:
            for line in log.stdout or ():
                if re.match(r"20\d\d-", line):
                    at = line[:19]
                whole.take(line)
                if "finished log context" in line or "Called stop on logcontext" in line:
                    continue
                bad = re.search(r" - (ERROR|CRITICAL) - |ERROR:|FATAL:|\"level\":\"error|"
                                r"^[A-Za-z_.]+(Error|Exception|Timeout)\b", line)
                if not bad and not re.search(r" - WARNING - |WARNING:|\"level\":\"warn", line):
                    continue
                key = re.sub(r"^\S+ \S+ - ", "", line)
                key = re.sub(r"%[0-9A-F]{2}\S+|[$!@#][^ ,)'\"\]]+|0x[0-9a-f]+|"
                             r"\b(?=[\w-]*[A-Z])(?=[\w-]*[a-z])[\w-]{16,}\b|"
                             r"\b[A-Z]+-[0-9A-Za-z-]+|\d+(\.\d+)?", "*", key)[:220].strip()
                (wrong if bad else warned)[key] += 1
                first.setdefault(key, line[:19] if re.match(r"20\d\d-", line) else at)
        for title, found, most in (("errors", wrong, 80), ("warnings", warned, 25)):
            print(f"\n== {name}: {title} in its log, {len(found)} kinds")
            for key, n in found.most_common(most):
                print(f"  {n:6} (first {first[key]}) {key}")
        whole.show(name)


def main() -> None:
    global ends
    for _ in range(4):
        at_once(new_person, 20)
    at_once(new_community, 10)
    at_once(new_dm, 30)
    print(f"started with {len(people)} accounts, {len(communities)} communities, {len(dms)} DMs", flush=True)
    ends = time.monotonic() + SECONDS
    threading.Thread(target=watch, daemon=True).start()
    threads = [threading.Thread(target=worker, daemon=True) for _ in range(THREADS)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    print("the traffic ends", flush=True)
    time.sleep(IDLE)
    probe((time.monotonic() - STARTED) / 60)
    report()
    complaints()


if __name__ == "__main__":
    main()
