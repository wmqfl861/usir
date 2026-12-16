# SPDX-License-Identifier: AGPL-3.0-only
"""Server blocking in the dev environment: what hs1 keeps out once it blocks hs2 (AC8).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/server_blocking.py

Uses only the standard library and talks to the Matrix client APIs of the two dev
servers directly, until usir-cli can drive these steps. hs1 restarts once at the
start, so that it probes hs2 afresh (answers are kept a day) and runs the module code
of this checkout. The block and the unblock go through hs1's admin API, with a
session from a one-time login link, and take effect without a restart. Every account
it makes is new (a timestamp in the name); the entry is removed again however the run
ends. The findings are in docs/adr/0004-server-blocking.md.

alice is on hs1 and bob on hs2. Before the block: alice's community on hs1 (created
through the module, so its rooms belong to hs1's service account) with bob in its
chat channel; a room bob created on hs2 with alice in it, standing in for a community
there; and a private chat alice started with bob.
"""

import atexit
import datetime
import re
import sys
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    Results,
    admin_session,
    compose,
    login,
    logs,
    need,
    q,
    req,
    send,
    wait_healthy,
)

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")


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


def membership_becomes(base, token, room, user, want, tries=20):
    seen = None
    for _ in range(tries):
        seen = membership(base, token, room, user)
        if seen == want:
            break
        time.sleep(0.5)
    return seen


compose("restart", "hs1")
wait_healthy(HS1)
cookie = admin_session("hs1", HS1)
BLOCKED = ADMIN + "/blocked_servers"


def blocked_entries():
    st, res = req(HS1, "GET", BLOCKED, cookie=cookie)
    need("list the blocked servers", st, res)
    return [item["entry"] for item in res["items"]]


def unblock(entry):
    return req(HS1, "DELETE", f"{BLOCKED}/{q(entry)}", cookie=cookie)


# Left over from an earlier run that could not clean up.
for entry in blocked_entries():
    unblock(entry)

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


def community(base, token):
    """An open community through the module; its space and its chat channel."""
    st, res = req(
        base,
        "POST",
        "/_usir/client/v1/communities",
        {"v": 1, "name": "屏蔽测试", "join_mode": "open"},
        token,
    )
    need("create a community", st, res)
    space = res["space_id"]
    for _ in range(60):
        st, status = req(
            base,
            "GET",
            f"/_matrix/client/v3/rooms/{q(space)}/state/org.usir.community.status",
            token=token,
        )
        if st == 200 and "general" in status.get("channels", {}):
            return space, status["channels"]["general"]
        time.sleep(0.5)
    raise SystemExit("set-up step failed: the community got no chat channel")


# Before the block.
space, r1 = community(HS1, alice)
st, res = join(HS2, bob, space, "hs1.usir.test")
st2, res2 = join(HS2, bob, r1, "hs1.usir.test")
check(
    "before: bob joins alice's community on hs1",
    st == 200 and st2 == 200,
    (st, res.get("errcode"), st2, res2.get("errcode")),
)
r2 = create(HS2, bob)
st, res = join(HS1, alice, r2, "hs2.usir.test")
check("before: alice joins a room on hs2", st == 200, (st, res.get("errcode")))
dm = create(HS1, alice, preset="private_chat", invite=[bob_id])
st, res = join(HS2, bob, dm, "hs1.usir.test")
check("before: bob accepts alice's private chat", st == 200, (st, res.get("errcode")))
e0 = send(HS2, bob, r1, "before the block")
ev = event(HS1, alice, r1, e0)
check(
    "before: bob's message reaches alice with its content",
    ev and ev.get("content", {}).get("body") == "before the block",
    ev,
)

# Block hs2 on hs1 through the admin API: effective at once, no restart.
st, res = req(HS1, "PUT", f"{BLOCKED}/hs2.usir.test", {"v": 1, "note": "e2e"}, cookie=cookie)
# Removed again however the run ends.
atexit.register(unblock, "hs2.usir.test")
check(
    "admin: hs1's operator blocks hs2",
    st == 200 and res.get("server", {}).get("entry") == "hs2.usir.test",
    (st, res.get("errcode")),
)
check("admin: the block list shows hs2", blocked_entries() == ["hs2.usir.test"], "")
st, res = req(HS1, "PUT", f"{BLOCKED}/hs1.usir.test", {"v": 1}, cookie=cookie)
check(
    "admin: hs1 cannot block itself",
    st == 400 and res.get("errcode") == "M_INVALID_PARAM",
    (st, res.get("errcode")),
)
st, res = req(HS1, "PUT", f"{BLOCKED}/hs3.usir.test", {"v": 1})
check(
    "admin: the block list cannot be changed without a session",
    st == 401 and res.get("errcode") == "USIR_ADMIN_SESSION_REQUIRED",
    (st, res.get("errcode")),
)

# The sweep: alice leaves what she shares with hs2, except her own community.
seen = membership_becomes(HS1, alice, r2, alice_id, "leave")
check("sweep: alice leaves the room created on hs2", seen == "leave", seen)
seen = membership_becomes(HS1, alice, dm, alice_id, "leave")
check("sweep: alice leaves her private chat with bob", seen == "leave", seen)
check(
    "sweep: alice stays in her community on hs1",
    membership(HS1, alice, space, alice_id) == "join"
    and membership(HS1, alice, r1, alice_id) == "join",
    (membership(HS1, alice, space, alice_id), membership(HS1, alice, r1, alice_id)),
)


# a. Messages from hs2 are not shown: Synapse soft-fails events its spam checker refuses.
def visible(base, token, room, event_id, body):
    st, _ = req(base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/event/{q(event_id)}", token=token)
    _st2, msgs = req(
        base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/messages?dir=b&limit=20", token=token
    )
    bodies = [e.get("content", {}).get("body") for e in msgs.get("chunk", [])]
    return st, body in bodies


wake = send(HS1, alice, r1, "wake hs2's queue for hs1")
e1 = send(HS2, bob, r1, "after the block, room on hs1")
time.sleep(8)
st, shown = visible(HS1, alice, r1, e1, "after the block, room on hs1")
check(
    "blocked: bob's message in alice's community is not shown to alice",
    st == 404 and not shown,
    (st, shown),
)

# b. Invites from hs2 are refused.
r3 = create(HS2, bob, preset="private_chat")
st, res = req(HS2, "POST", f"/_matrix/client/v3/rooms/{q(r3)}/invite", {"user_id": alice_id}, bob)
check("blocked: an invite from hs2 to alice is refused", st >= 400, (st, res.get("errcode")))
print("   invite from hs2 answered", st, res.get("errcode"), flush=True)

# c. Invites to hs2 are refused, so no new private chats either.
r4 = create(HS1, alice, preset="private_chat")
st, res = req(HS1, "POST", f"/_matrix/client/v3/rooms/{q(r4)}/invite", {"user_id": bob_id}, alice)
check(
    "blocked: alice cannot invite bob",
    st == 403 and res.get("errcode") == "USIR_GOVERNANCE_SERVER_BLOCKED",
    (st, res.get("errcode")),
)

# d. Joining a new room created on hs2: allowed at first, then alice leaves again.
r5 = create(HS2, bob)
st, res = join(HS1, alice, r5, "hs2.usir.test")
print("   join of a room on hs2 answered", st, res.get("errcode"), flush=True)
left = membership_becomes(HS1, alice, r5, alice_id, "leave")
check(
    "blocked: after joining a room created on hs2 alice leaves it again",
    st == 200 and left == "leave",
    (st, res.get("errcode"), left),
)
st, res = join(HS1, alice, r5, "hs2.usir.test")
check(
    "blocked: joining it again is refused up front",
    st == 403 and res.get("errcode") == "USIR_GOVERNANCE_SERVER_BLOCKED",
    (st, res.get("errcode")),
)

# e. What it cannot stop: alice's messages in her community still reach bob on hs2.
e3 = send(HS1, alice, r1, "alice after the block")
ev = event(HS2, bob, r1, e3)
check(
    "cannot stop: alice's message in her community still reaches bob on hs2",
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

# h. A new user of hs2 joining alice's community does not become a member there.
bob2, bob2_id = login(HS2, f"bobtwo{tag}")
st, res = join(HS2, bob2, space, "hs1.usir.test")
print("   join of hs2's new user into the community answered", st, res.get("errcode"), flush=True)
time.sleep(4)
m = membership(HS1, alice, space, bob2_id)
check("blocked: hs1 does not count hs2's new user as a member", m != "join", m)

# i. bob's leave still reaches hs1, so hs1 stops sending the channel to hs2.
st, res = req(HS2, "POST", f"/_matrix/client/v3/rooms/{q(r1)}/leave", {}, bob)
seen = membership_becomes(HS1, alice, r1, bob_id, "leave")
check("state: hs1 sees bob leave the chat channel", seen == "leave", seen)

# f. What it cannot stop: profiles of hs2's users.
st, res = req(HS1, "GET", f"/_matrix/client/v3/profile/{q(bob_id)}", token=alice)
check("cannot stop: alice can still look up bob's profile", st == 200, st)

# Unblocking: effective at once; what was refused or left meanwhile stays so.
st, res = unblock("hs2.usir.test")
check("admin: hs1's operator unblocks hs2", st == 200, (st, res.get("errcode")))
check("admin: the block list is empty again", blocked_entries() == [], "")
check(
    "unblocked: alice is not brought back into the rooms she left",
    membership(HS1, alice, r2, alice_id) == "leave"
    and membership(HS1, alice, dm, alice_id) == "leave",
    (membership(HS1, alice, r2, alice_id), membership(HS1, alice, dm, alice_id)),
)
st, res = join(HS2, bob, r1, "hs1.usir.test")
check("unblocked: bob joins the chat channel again", st == 200, (st, res.get("errcode")))
e6 = send(HS2, bob, r1, "after the unblock")
ev = event(HS1, alice, r1, e6)
check(
    "unblocked: bob's new message reaches alice again",
    ev is not None and ev.get("content", {}).get("body") == "after the unblock",
    ev,
)
st, shown = visible(HS1, alice, r1, e1, "after the block, room on hs1")
check(
    "unblocked: bob's message from the blocked time is still not shown",
    st == 404 and not shown,
    (st, shown),
)
st, res = req(HS1, "POST", f"/_matrix/client/v3/rooms/{q(r4)}/invite", {"user_id": bob_id}, alice)
check("unblocked: alice can invite bob again", st == 200, (st, res.get("errcode")))

log = logs("hs1", started)
check("hs1 logs the soft-failed events", "Event contains spam, soft-failing" in log, "")
check(
    "hs1 asked hs2's /version through federation",
    "matrix-federation://hs2.usir.test/_usir/public/v1/version" in log,
    "",
)
check(
    "hs1 logs the block and the unblock",
    "server.block hs2.usir.test" in log and "server.unblock hs2.usir.test" in log,
    "",
)
# Earlier runs leave rooms behind, so the count is at least this run's two.
sweeps = re.findall(r"server block sweep: left (\d+) rooms.*", log)
check(
    "hs1 logs the sweep with counts only",
    sweeps and int(sweeps[-1]) >= 2 and not re.search(r"server block sweep:.*[!@]", log),
    sweeps,
)
check(
    "no module errors on hs1",
    "Traceback" not in log,
    [line for line in log.splitlines() if "Error" in line][:5],
)
sys.exit(results.finish())
