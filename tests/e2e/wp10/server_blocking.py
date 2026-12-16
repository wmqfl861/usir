# SPDX-License-Identifier: AGPL-3.0-only
"""Server blocking in the dev environment: what hs1 keeps out once it blocks hs2 (AC8).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/server_blocking.py

Uses only the standard library and talks to the Matrix client APIs of the two dev
servers directly, until usir-cli can drive these steps. The block list has no admin
API yet (phase 2), so the entry goes straight into hs1's database and hs1 restarts to
read it. Every account it makes is new (a timestamp in the name); the entry is
removed again at the end. The findings are in docs/adr/0004-server-blocking.md.
"""

# A script against the local dev servers: fixed URLs, commands and values.
# ruff: noqa: S310, S603, S608

import atexit
import json
import pathlib
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

HS1, HS2 = "http://127.0.0.1:8008", "http://127.0.0.1:8009"
ROOT = pathlib.Path(__file__).resolve().parents[3]
COMPOSE = ["docker", "compose", "-f", str(ROOT / "server/deploy/dev/compose.yaml")]
ok = True


def check(name, cond, detail=""):
    global ok
    print(("PASS " if cond else "FAIL ") + name + ("" if cond else f"  -> {detail}"), flush=True)
    ok = ok and bool(cond)


def req(base, method, path, body=None, token=None, raw=False):
    data = None if body is None else json.dumps(body).encode()
    r = urllib.request.Request(base + path, data=data, method=method)
    if body is not None:
        r.add_header("Content-Type", "application/json")
    if token:
        r.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(r, timeout=60) as resp:
            content = resp.read()
            return resp.status, (content if raw else json.loads(content or b"{}"))
    except urllib.error.HTTPError as e:
        content = e.read()
        try:
            return e.code, json.loads(content or b"{}")
        except ValueError:
            return e.code, {"raw": content[:200].decode(errors="replace")}


def need(step, st, res):
    """Stops the run when a set-up step fails; prints the status and the error code only,
    never the body (it can hold tokens)."""
    if st != 200:
        errcode = res.get("errcode") if isinstance(res, dict) else None
        raise SystemExit(f"set-up step failed: {step}: http {st} {errcode}")


def login(base, localpart):
    st, issued = req(
        base, "POST", "/_usir/client/v1/auth/dev/login", {"v": 1, "localpart": localpart}
    )
    need("dev login", st, issued)
    st, session = req(
        base,
        "POST",
        "/_matrix/client/v3/login",
        {"type": "m.login.token", "token": issued["login_token"]},
    )
    need("token login", st, session)
    return session["access_token"], session["user_id"]


def q(room):
    return urllib.parse.quote(room, safe="")


def send(base, token, room, body):
    st, res = req(
        base,
        "PUT",
        f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/t{time.time_ns()}",
        {"msgtype": "m.text", "body": body},
        token,
    )
    need("send", st, res)
    return res["event_id"]


def event(base, token, room, event_id, tries=20):
    for _ in range(tries):
        st, ev = req(
            base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/event/{q(event_id)}", token=token
        )
        if st == 200:
            return ev
        time.sleep(0.5)
    return None


def membership(base, token, room, user):
    st, ev = req(
        base,
        "GET",
        f"/_matrix/client/v3/rooms/{q(room)}/state/m.room.member/{q(user)}",
        token=token,
    )
    return ev.get("membership") if st == 200 else f"http {st} {ev.get('errcode')}"


def wait_healthy(base):
    for _ in range(120):
        try:
            urllib.request.urlopen(base + "/health", timeout=2)
            return
        except OSError:
            time.sleep(1)
    raise RuntimeError(base + " not healthy")


def sql(statement):
    subprocess.run(
        [
            *COMPOSE,
            "exec",
            "-T",
            "hs1-db",
            "psql",
            "-U",
            "synapse",
            "-d",
            "synapse",
            "-c",
            statement,
        ],
        check=True,
        capture_output=True,
    )


sql("DELETE FROM usir_governance_blocked_servers")
subprocess.run([*COMPOSE, "restart", "hs1"], check=True, capture_output=True)
wait_healthy(HS1)

tag = str(int(time.time()))
alice, alice_id = login(HS1, f"alice{tag}")
bob, bob_id = login(HS2, f"bob{tag}")


def create(base, token, **extra):
    st, res = req(
        base, "POST", "/_matrix/client/v3/createRoom", {"preset": "public_chat", **extra}, token
    )
    need("create room", st, res)
    return res["room_id"]


def join(base, token, room, via):
    return req(base, "POST", f"/_matrix/client/v3/join/{q(room)}?server_name={via}", {}, token)


# Before the block: a room on hs1 with bob in it, a room on hs2 with alice in it.
r1 = create(HS1, alice)
st, res = join(HS2, bob, r1, "hs1.usir.test")
check("before: bob joins a room on hs1", st == 200, (st, res))
r2 = create(HS2, bob)
st, res = join(HS1, alice, r2, "hs2.usir.test")
check("before: alice joins a room on hs2", st == 200, (st, res))
e0 = send(HS2, bob, r1, "before the block")
ev = event(HS1, alice, r1, e0)
check(
    "before: bob's message reaches alice with its content",
    ev and ev.get("content", {}).get("body") == "before the block",
    ev,
)

# Block hs2 on hs1.
sql(
    "INSERT INTO usir_governance_blocked_servers (entry, note, blocked_ts)"
    f" VALUES ('hs2.usir.test', 'test', {int(time.time() * 1000)})"
)
# Removed again however the run ends; hs1 re-reads the list within a minute.
atexit.register(sql, "DELETE FROM usir_governance_blocked_servers")
subprocess.run([*COMPOSE, "restart", "hs1"], check=True, capture_output=True)
wait_healthy(HS1)
time.sleep(3)


# a. Messages from hs2 are not shown at all: Synapse soft-fails events its spam checker refuses.
def visible(base, token, room, event_id, body):
    st, _ = req(base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/event/{q(event_id)}", token=token)
    _st2, msgs = req(
        base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/messages?dir=b&limit=20", token=token
    )
    bodies = [e.get("content", {}).get("body") for e in msgs.get("chunk", [])]
    return st, body in bodies


wake = send(HS1, alice, r1, "wake hs2's queue for hs1")
e1 = send(HS2, bob, r1, "after the block, room on hs1")
e2 = send(HS2, bob, r2, "after the block, room on hs2")
time.sleep(8)
st, shown = visible(HS1, alice, r1, e1, "after the block, room on hs1")
check(
    "blocked: bob's message in a room on hs1 is not shown to alice",
    st == 404 and not shown,
    (st, shown),
)
st, shown = visible(HS1, alice, r2, e2, "after the block, room on hs2")
check(
    "blocked: bob's message in a room on hs2 is not shown to alice",
    st == 404 and not shown,
    (st, shown),
)

# b. Invites from hs2 are refused.
r3 = create(HS2, bob, preset="private_chat")
st, res = req(HS2, "POST", f"/_matrix/client/v3/rooms/{q(r3)}/invite", {"user_id": alice_id}, bob)
check("blocked: an invite from hs2 to alice is refused", st >= 400, (st, res))
print("   invite from hs2 answered", st, res.get("errcode"), flush=True)

# c. Invites to hs2 are refused.
r4 = create(HS1, alice, preset="private_chat")
st, res = req(HS1, "POST", f"/_matrix/client/v3/rooms/{q(r4)}/invite", {"user_id": bob_id}, alice)
check(
    "blocked: alice cannot invite bob",
    st == 403 and res.get("errcode") == "USIR_GOVERNANCE_SERVER_BLOCKED",
    (st, res),
)

# d. Joining a new room created on hs2: allowed at first, then alice leaves again.
r5 = create(HS2, bob)
st, res = join(HS1, alice, r5, "hs2.usir.test")
print("   join of a room on hs2 answered", st, res.get("errcode"), flush=True)
left = None
for _ in range(20):
    left = membership(HS1, alice, r5, alice_id)
    if left == "leave":
        break
    time.sleep(0.5)
check(
    "blocked: after joining a room created on hs2 alice leaves it again",
    st == 200 and left == "leave",
    (st, res, left),
)
st, res = join(HS1, alice, r5, "hs2.usir.test")
check(
    "blocked: joining it again is refused up front",
    st == 403 and res.get("errcode") == "USIR_GOVERNANCE_SERVER_BLOCKED",
    (st, res),
)

# e. What it cannot stop: alice's messages still reach bob on hs2.
e3 = send(HS1, alice, r1, "alice after the block")
ev = event(HS2, bob, r1, e3)
check(
    "cannot stop: alice's message still reaches bob on hs2",
    ev is not None and ev.get("content", {}).get("body") == "alice after the block",
    ev,
)

# g. What it cannot stop: media on hs2.
st, up = req(HS2, "POST", "/_matrix/media/v3/upload?filename=x.txt", {"x": 1}, bob)
media = up.get("content_uri", "")
st, _ = req(
    HS1,
    "GET",
    "/_matrix/client/v1/media/download/" + media.removeprefix("mxc://"),
    token=alice,
    raw=True,
)
check("cannot stop: alice can still download media from hs2", st == 200, st)

# h. A new user of hs2 joining the room on hs1 does not become a member there.
bob2, bob2_id = login(HS2, f"bobtwo{tag}")
st, res = join(HS2, bob2, r1, "hs1.usir.test")
print("   join of hs2's new user into the room on hs1 answered", st, res.get("errcode"), flush=True)
time.sleep(4)
m = membership(HS1, alice, r1, bob2_id)
check("blocked: hs1 does not count hs2's new user as a member", m != "join", m)

# i. bob's leave still reaches hs1, so hs1 stops sending this room to hs2.
st, res = req(HS2, "POST", f"/_matrix/client/v3/rooms/{q(r1)}/leave", {}, bob)
time.sleep(6)
check(
    "state: hs1 sees bob leave its room",
    membership(HS1, alice, r1, bob_id) == "leave",
    membership(HS1, alice, r1, bob_id),
)

# f. What it cannot stop: profiles of hs2's users.
st, res = req(HS1, "GET", f"/_matrix/client/v3/profile/{q(bob_id)}", token=alice)
check("cannot stop: alice can still look up bob's profile", st == 200, st)

log = subprocess.run(
    [*COMPOSE, "logs", "--no-color", "--since", "5m", "hs1"], capture_output=True, text=True
).stdout
check("hs1 logs the soft-failed events", "Event contains spam, soft-failing" in log, "")
check(
    "hs1 asked hs2's /version through federation",
    "matrix-federation://hs2.usir.test/_usir/public/v1/version" in log,
    "",
)
check(
    "no module errors on hs1",
    "Traceback" not in log,
    [line for line in log.splitlines() if "Error" in line][:5],
)
print("ALL PASS" if ok else "SOME FAILED")
sys.exit(0 if ok else 1)
