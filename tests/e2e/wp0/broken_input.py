# SPDX-License-Identifier: AGPL-3.0-only
"""Whatever a phone, a browser or another server sends, no server ends in an internal error.

    tools/dev/env.sh up
    python3 tests/e2e/wp0/broken_input.py [--seed N] [--rounds N] [--events N] [requests|events]

``requests`` asks every operation of contracts/http, on hs1 and at the directory. What it
asks with is made up from the contract, and then mostly broken in one to three places: a
value of another kind, a number that no database holds, a NUL, half a character, a field
less. An answer has to be one that the contract names for the operation, with an errcode
if it is an error.

``events`` lets hs3, which has no U社 module, make a community, a channel and a private
chat of its own, with people from hs1 and hs2 in them. It says there what the schemas of
contracts/events have as examples, broken in the same way. What it says afterwards has to
arrive at the others. hs1 and hs2 restart once at the start: where another server answers,
they keep for an hour, also when it was hs3 that did not run yet.

Neither may leave an error in the log of a homeserver. Both find a new operation or event
in the contracts by themselves. What goes wrong is printed as it was sent, with the seed.

The settings of hs1, its lists of blocked servers and communities and its announcements are
something else afterwards: ``tools/dev/env.sh reset`` before anything else is tested there.
Needs PyYAML; the rest is the standard library and the helpers of tests/e2e/wp10.
"""

import argparse
import atexit
import collections
import contextlib
import copy
import http.client
import json
import random
import re
import sys
import threading
import time
import urllib.parse
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "tests/e2e/wp10"))

from devenv import (  # noqa: E402
    ADMIN,
    ADMIN_COOKIE,
    DIRECTORY,
    HS1,
    HS2,
    HS3,
    Results,
    admin_session,
    arrives,
    community,
    compose,
    create_room,
    interoperate_with_all,
    join,
    log_time,
    login,
    logs,
    need,
    profile,
    put_state,
    q,
    register,
    req,
    send,
    third_server,
    wait_healthy,
)

THREADS = 4
#: What stands where something else belongs. Copied on use, so nothing holds itself.
ODD = [
    None, True, False, 0, -1, 1, 1.5, 2**31, 2**53, 2**63, -(2**63) - 1, 10**30,
    "", " ", "\0", "a\0b", "\ud800", "\u202e", "a" * 5000, "\U0001f600" * 70, "%", "../..", "'\"--",
    "@", "@:", "@a:b", "!", "!a:b", "$", "$" + "A" * 43, "mxc://", "mxc://a/../b", "2026-01-01",
    [], {}, [[]], [None], [0] * 500, {"v": 1}, {"": ""},
]  # fmt: skip
#: Bodies that are no JSON object, or hardly one.
RAW = [
    b"", b"null", b'"x"', b"[]", b"1", b"[", b"\xff\xfe", b'\xef\xbb\xbf{"v":1}',
    b"[" * 100_000, b'{"a":' * 50_000, b'{"v":1}' + b" " * 200_000, b'{"v":' + b"9" * 5000 + b"}",
    b'{"v":1e999}', b'{"v":NaN}', b'{"v":Infinity}', b'{"v":1,"v":2}',
]  # fmt: skip


def places(value):
    """Every place in a JSON value: what holds it, and its key or index there."""
    if isinstance(value, dict):
        inside = list(value.items())
    else:
        inside = list(enumerate(value)) if isinstance(value, list) else []
    for key, item in inside:
        yield value, key
        yield from places(item)


def broken(rng, value, times):
    """The value with ``times`` places of it changed."""
    value = copy.deepcopy(value)
    for _ in range(times):
        found = list(places(value))
        if not found:
            return copy.deepcopy(rng.choice(ODD))
        held_by, key = rng.choice(found)
        old, how = held_by[key], rng.random()
        if how < 0.15:
            del held_by[key]
        elif how < 0.25:
            held_by[key] = [copy.deepcopy(old)]
        elif how < 0.45 and isinstance(old, str):
            end = rng.choice(["\0", "\ud800", " ", "\n", "a" * 300, "\u0301" * 50])
            held_by[key] = rng.choice([old[: rng.randrange(len(old) + 1)], old + end])
        elif how < 0.45 and type(old) is int:
            held_by[key] = rng.choice([-old, old + 1, old * 1000])
        else:
            held_by[key] = copy.deepcopy(rng.choice(ODD))
    return value


class Contracts:
    """The files of contracts/, with what their references point to."""

    def __init__(self):
        self.files = {}

    def file(self, path):
        if path not in self.files:
            self.files[path] = yaml.safe_load(path.read_text(encoding="utf-8"))
        return self.files[path]

    def resolved(self, node, path):
        """What a reference stands for, and the file that it is in."""
        while isinstance(node, dict) and "$ref" in node:
            name, _, inside = node["$ref"].partition("#")
            path = (path.parent / name).resolve() if name else path
            node = self.file(path)
            for part in filter(None, inside.split("/")):
                node = node[part.replace("~1", "/").replace("~0", "~")]
        return node, path

    def operations(self):
        """(file, method, path, operation, parameters, path of the file) of every operation."""
        for path in sorted((ROOT / "contracts/http").glob("*.yaml")):
            if path.stem == "dev":
                continue
            for route, methods in (self.file(path).get("paths") or {}).items():
                for method in ("get", "put", "post", "patch", "delete"):
                    # Whoever ends the session of the operator ends the run.
                    if method in methods and (method, route.rsplit("/", 1)[-1]) not in (
                        ("delete", "session"),
                        ("delete", "sessions"),
                    ):
                        operation = methods[method]
                        both = methods.get("parameters", []) + operation.get("parameters", [])
                        yield path.stem, method.upper(), route, operation, both, path

    def made_up(self, rng, schema, path, known, name="", depth=0):
        """A value as the schema wants it, as far as a few keywords tell."""
        schema, path = self.resolved(schema, path)
        if name in known:
            return rng.choice(known[name])
        if not isinstance(schema, dict) or depth > 8:
            return "x"
        for key in ("const", "example"):
            if key in schema:
                return copy.deepcopy(schema[key])
        for key in ("examples", "enum"):
            if isinstance(schema.get(key), list) and schema[key]:
                return copy.deepcopy(rng.choice(schema[key]))
        for key in ("oneOf", "anyOf"):
            if key in schema:
                return self.made_up(rng, rng.choice(schema[key]), path, known, name, depth + 1)
        if "allOf" in schema:
            whole = {}
            for part in schema["allOf"]:
                value = self.made_up(rng, part, path, known, name, depth + 1)
                if not isinstance(value, dict):
                    return value
                whole |= value
            return whole
        kind = schema.get("type")
        kind = kind[0] if isinstance(kind, list) else kind
        if kind == "object" or "properties" in schema:
            wanted = schema.get("required", [])
            return {
                key: self.made_up(rng, inner, path, known, key, depth + 1)
                for key, inner in (schema.get("properties") or {}).items()
                if key in wanted or rng.random() < 0.5
            }
        if kind == "array":
            items, count = schema.get("items", {}), rng.choice([1, 1, 2])
            return [self.made_up(rng, items, path, known, name, depth + 1) for _ in range(count)]
        if kind in ("integer", "number"):
            return rng.choice([schema.get("minimum", 1), schema.get("maximum", 5), 1])
        return rng.random() < 0.5 if kind == "boolean" else "x" * max(1, schema.get("minLength", 1))


class Requests:
    """Asks all operations, and keeps what was not answered as it should be."""

    def __init__(self, seed):
        self.contracts, self.seed = Contracts(), seed
        self.operations = list(self.contracts.operations())
        self.lock = threading.Lock()
        self.answers = collections.defaultdict(collections.Counter)
        self.wrong = {}
        tag = str(int(time.time()))
        self.alice, alice_id = login(HS1, f"alice{tag}")
        bob, bob_id = login(HS1, f"bob{tag}")
        space, chat = community(HS1, self.alice, "接口")
        others, _ = community(HS1, bob, "别人的")
        need("join", *join(HS1, bob, space, "hs1.usir.test"))
        event = send(HS1, self.alice, chat, "x")
        self.cookies = {HS1: admin_session("hs1", HS1), HS2: admin_session("hs2", HS2)}
        # hs2 stands in for the official server, whose operators the directory knows.
        assertion = f"{ADMIN}/directory_assertion"
        status, answer = req(HS2, "POST", assertion, {"v": 1}, cookie=self.cookies[HS2])
        need("assertion", status, answer)
        self.operator = answer["assertion"]
        self.known = {
            "v": [1],
            "server_name": ["hs1.usir.test", "hs2.usir.test"],
            "space_id": [space, others],
            "room_id": [chat, space],
            "event_id": [event],
            "user_id": [alice_id, bob_id],
            "display_name": ["名字"],
            "name": ["名字"],
        }
        # An operator closes and suspends others than those who go on asking.
        _, victim = login(HS1, f"victim{tag}")
        self.known_to_operators = self.known | {"user_id": [victim, bob_id], "space_id": [others]}

    def ask(self, rng, stem, method, route, operation, parameters, path):
        is_admin, at_directory = stem.startswith("admin"), stem == "directory"
        known = self.known_to_operators if is_admin or at_directory else self.known
        times = rng.choice([0, 0, 1, 1, 1, 2, 3])
        target, asked = route, []
        for parameter in parameters:
            parameter, of = self.contracts.resolved(parameter, path)
            schema, name = parameter.get("schema", {}), parameter["name"]
            value = self.contracts.made_up(rng, schema, of, known, name)
            if times and rng.random() < 0.3:
                value = rng.choice(ODD)
            value = urllib.parse.quote(str(value).encode("utf-8", "surrogatepass"), safe="")
            if times and rng.random() < 0.05:
                value = rng.choice(["%00", "%ff", "%ed%a0%80", "%2e%2e", "%zz", "%"])
            if parameter["in"] == "path":
                target = target.replace("{" + name + "}", value or "x")
            elif parameter["in"] == "query" and (parameter.get("required") or rng.random() < 0.5):
                asked.append(f"{name}={value}")
        if asked:
            target += "?" + "&".join(asked)
        headers, body = {}, None
        wanted, of = self.contracts.resolved(operation.get("requestBody", {}), path)
        if schema := wanted.get("content", {}).get("application/json", {}).get("schema"):
            content = self.contracts.made_up(rng, schema, of, known)
            body = json.dumps(broken(rng, content, times)).encode()
            if times and rng.random() < 0.08:
                body = rng.choice(RAW)
            headers["Content-Type"] = "application/json"
        if is_admin:
            headers["Cookie"] = f"{ADMIN_COOKIE}={self.cookies[HS1]}"
            headers["Content-Type"] = "application/json"
        elif at_directory:
            headers["Authorization"] = f"Bearer {self.operator}"
        elif not stem.startswith("public"):
            headers["Authorization"] = f"Bearer {self.alice}"
        host = urllib.parse.urlsplit(DIRECTORY if at_directory else HS1)
        try:
            connection = http.client.HTTPConnection(host.hostname, host.port, timeout=90)
            connection.request(method, target, body, headers)
            answer = connection.getresponse()
            status, text = answer.status, answer.read()
            connection.close()
        except OSError as e:
            status, text = 0, repr(e).encode()
        self.judge(f"{method} {route}", operation, status, text, (target, body))

    def judge(self, name, operation, status, text, sent):
        errcode = ""
        if status >= 400:
            with contextlib.suppress(ValueError, AttributeError):
                errcode = json.loads(text).get("errcode", "")
        with self.lock:
            self.answers[name][status] += 1
            if str(status) not in operation["responses"] or (status >= 400 and not errcode):
                self.wrong.setdefault((name, status, errcode), (sent, text))

    def run(self, rounds):
        def work(number):
            rng = random.Random(self.seed * THREADS + number)
            for _ in range(rounds):
                for operation in self.operations[number::THREADS]:
                    self.ask(rng, *operation)

        threads = [threading.Thread(target=work, args=(n,)) for n in range(THREADS)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        done = sum(sum(statuses.values()) for statuses in self.answers.values())
        check("every operation was asked", done == rounds * len(self.operations), done)
        for (name, status, errcode), ((target, body), text) in sorted(self.wrong.items()):
            print(f"  {name}: {status} {errcode or text[:200]!r}\n    {target[:300]}")
            print(f"    {(body or b'')[:600]!r}")
        check(f"{done} requests: the answers are in the contract", not self.wrong)
        well = [name for name, statuses in self.answers.items() if any(s < 300 for s in statuses)]
        print(f"  {len(well)} of {len(self.operations)} operations did something at least once")
        still_there = send(HS1, self.alice, self.known["room_id"][0], "still there")
        check("hs1 goes on", still_there.startswith("$"))


RETENTION = "m.room.retention"
#: Events of Matrix itself that a community or a private chat has.
MATRIX_STATE = {
    "m.room.name": {"name": "x"},
    "m.room.topic": {"topic": "x"},
    "m.room.avatar": {"url": "mxc://hs3.usir.test/abc"},
    "m.room.join_rules": {
        "join_rule": "restricted",
        "allow": [{"type": "m.room_membership", "room_id": "!a:b"}],
    },
    "m.room.encryption": {"algorithm": "m.megolm.v1.aes-sha2", "rotation_period_ms": 604_800_000},
    "m.room.pinned_events": {"pinned": ["$a"]},
    RETENTION: {"max_lifetime": 86_400_000},
    "m.room.tombstone": {"body": "x", "replacement_room": "!a:b"},
    "m.space.child": {"via": ["hs3.usir.test"], "order": "a", "suggested": True},
    "m.space.parent": {"via": ["hs3.usir.test"], "canonical": True},
}
PICTURE = {
    "msgtype": "m.image",
    "body": "x",
    "url": "mxc://hs3.usir.test/abc",
    "info": {"size": 5, "w": 1, "h": 1},
}
MATRIX_MESSAGES = {
    "m.room.message": [{"msgtype": "m.text", "body": "x"}, PICTURE],
    "m.reaction": [{"m.relates_to": {"rel_type": "m.annotation", "event_id": "$a", "key": "x"}}],
}


class Events:
    """hs3 says whatever it likes in rooms of its own."""

    def __init__(self, seed):
        self.seed, self.state, self.messages, self.fields = seed, {}, {}, {}
        for path in sorted((ROOT / "contracts/events").glob("*/*.schema.json")):
            schema = json.loads(path.read_text(encoding="utf-8"))
            about, examples = schema.get("x-usir") or {}, schema.get("examples")
            if not examples:
                continue
            if about.get("kind") == "field":
                self.fields[about["field"]] = examples
            else:
                of_its_kind = self.state if about.get("kind") == "state" else self.messages
                of_its_kind[path.name.removesuffix(".schema.json")] = examples
        self.state |= {name: [content] for name, content in MATRIX_STATE.items()}
        self.messages |= MATRIX_MESSAGES
        self.answers, self.lock = collections.Counter(), threading.Lock()
        for base, server in ((HS1, "hs1"), (HS2, "hs2")):
            cookie = admin_session(server, base)
            interoperate_with_all(base, cookie, True)
            atexit.register(interoperate_with_all, base, cookie, False)
        tag = str(int(time.time()))
        self.carol, carol_id = register(HS3, f"carol{tag}")
        self.others = {HS1: login(HS1, f"alice{tag}"), HS2: login(HS2, f"bob{tag}")}
        for _, user_id in self.others.values():
            # A server that did not reach hs3 waits before it tries again, or hears from it.
            need("say hello", *profile(HS3, self.carol, user_id))
        self.people = [carol_id, *(user_id for _, user_id in self.others.values())]
        origin = {"v": 1, "encrypted": False}
        space = self.room({"type": "m.space", "org.usir.origin": origin}, "org.usir.community")
        channel = {"space_id": space, "key": "general", "kind": "chat"}
        creation = {"org.usir.origin": origin | channel}
        chat = self.room(creation, "org.usir.channel", {"v": 1, **channel})
        self.rooms = [space, chat, self.room({}, "org.usir.dm")]
        for room in self.rooms:
            for base, (token, _) in self.others.items():
                need("join", *join(base, token, room, "hs3.usir.test"))

    def room(self, creation, says, content=None):
        state = [{"type": says, "state_key": "", "content": content or self.state[says][0]}]
        return create_room(HS3, self.carol, creation_content=creation, initial_state=state)

    def here(self, rng, content):
        """The content with some of its made-up IDs changed to those of who and what is here."""
        for held_by, key in list(places(content)):
            if isinstance(held_by[key], str) and rng.random() < 0.6:
                if re.fullmatch(r"@.+:.+", held_by[key]):
                    held_by[key] = rng.choice(self.people)
                elif re.fullmatch(r"!.{20,}", held_by[key]):
                    held_by[key] = rng.choice(self.rooms)
        return content

    def talk(self, number, room, count):
        rng, said = random.Random(self.seed * 10 + number), []
        for i in range(count):
            transaction = f"{number}-{i}-{time.time_ns()}"
            how, times = rng.random(), rng.choice([0, 1, 1, 1, 2, 4])
            if how < 0.6:
                name = rng.choice(sorted(self.state))
                content = self.here(rng, broken(rng, rng.choice(self.state[name]), times))
                key = rng.choice(["", "", "", *self.people, *self.rooms, "general", "@", "x" * 200])
                if name == RETENTION:  # Synapse goes by any of them, whatever its key is.
                    key = ""
                status, _ = put_state(HS3, self.carol, room, name, content, key)
            elif how < 0.95 or not said:
                name = rng.choice(sorted(self.messages))
                content = broken(rng, rng.choice(self.messages[name]), times)
                if isinstance(content, dict) and rng.random() < 0.5:
                    field = rng.choice(sorted(self.fields))
                    content[field] = broken(rng, rng.choice(self.fields[field]), times)
                to = f"/_matrix/client/v3/rooms/{q(room)}/send/{q(name)}/{transaction}"
                status, answer = req(HS3, "PUT", to, self.here(rng, content), self.carol)
                if status == 200:
                    said.append(answer["event_id"])
            else:
                event, cause = (
                    rng.choice(said),
                    broken(rng, self.fields["org.usir.cause"][0], times),
                )
                to = f"/_matrix/client/v3/rooms/{q(room)}/redact/{q(event)}/{transaction}"
                content = {"reason": "x", "org.usir.cause": cause}
                status, _ = req(HS3, "PUT", to, content, self.carol)
            with self.lock:
                self.answers[status] += 1

    def run(self, count):
        threads = [
            threading.Thread(target=self.talk, args=(number, room, count))
            for number, room in enumerate(self.rooms)
        ]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        print(f"  the answers of hs3 to {sum(self.answers.values())} events: {dict(self.answers)}")
        check("hs3 took most of them", self.answers[200] > sum(self.answers.values()) / 2)
        for number, room in enumerate(self.rooms):
            # By now it may have said that messages are kept for a millisecond, and nobody
            # sees those. Only another number takes that back, not an empty content.
            long = {"max_lifetime": 90 * 86_400_000}
            need("keep messages", *put_state(HS3, self.carol, room, RETENTION, long))
            last = send(HS3, self.carol, room, "to the end")
            for base, (token, _) in self.others.items():
                # hs3 sends one after the other, so this one waits for all before it.
                there = arrives(base, token, room, last, 360)
                check(f"room {number}: what hs3 says afterwards arrives", there, base)


def errors(service, since):
    """The errors in a homeserver's log, each kind once with how often it is there."""
    found = collections.Counter()
    for line in logs(service, since).splitlines():
        line = line.partition("| ")[2]
        if re.search(r" - (ERROR|CRITICAL) - |^[\w.]+(Error|Exception)\b", line):
            found[re.sub(r"[!$@][\w/+-]{20,}(:[\w.]+)?|\d+", "#", line)[:300]] += 1
    return found


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--seed", type=int, default=random.SystemRandom().randrange(10**6))
    parser.add_argument("--rounds", type=int, default=30, help="questions to each operation")
    parser.add_argument("--events", type=int, default=500, help="events in each of the three rooms")
    parser.add_argument("part", nargs="?", choices=["requests", "events"])
    options = parser.parse_args()
    print(f"--seed {options.seed}")
    results = Results()
    check = results.check
    if options.part != "requests":
        atexit.register(third_server())
        compose("restart", "hs1", "hs2")
        for base in (HS1, HS2):
            wait_healthy(base)
    started = log_time()
    if options.part != "requests":
        Events(options.seed).run(options.events)
    if options.part != "events":
        Requests(options.seed).run(options.rounds)
    for service in ("hs1", "hs2"):
        found = errors(service, started)
        for line, times in found.most_common(20):
            print(f"  {times} × {line}")
        check(f"no error in the log of {service}", not found)
    sys.exit(results.finish())
