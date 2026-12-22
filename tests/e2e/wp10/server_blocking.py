# SPDX-License-Identifier: AGPL-3.0-only
"""Server blocking in the dev environment: what hs1 keeps out once it blocks hs2 (AC8).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/server_blocking.py

Uses only the standard library and talks to the Matrix client APIs of the two dev
servers directly, until usir-cli can drive these steps; the two servers reach each
other through their ingress proxies. hs1 restarts once at the start, so that it probes
hs2 afresh (answers are kept a day) and runs the module code of this checkout. The
block and the unblock go through hs1's admin API, with a session from a one-time login
link, and take effect without a restart. Every account it makes is new (a timestamp in
the name); the entry is removed again however the run ends. The findings are in
docs/adr/0004-server-blocking.md.

alice is on hs1 and bob on hs2. Before the block: alice's community on hs1 (created
through the module, so its rooms belong to hs1's service account) with bob in its
chat channel, and another one without anybody of hs2; a room bob created on hs2 with
alice in it, standing in for a community there; and a private chat alice started with
bob.
"""

import atexit
import datetime
import re
import sys
import threading
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    Results,
    admin_session,
    community,
    compose,
    ingress,
    join,
    login,
    logs,
    membership,
    membership_becomes,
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


def named(server_name):
    """hs1's answer, through its ingress, to a federation request that names a server.
    Nobody signed it, so Synapse answers 401 once it gets there."""
    header = f'X-Matrix origin="{server_name}",key="ed25519:e2e",sig="AAAA"'
    path = "/_matrix/federation/v1/version"
    return ingress("hs1.usir.test", "GET", path, {"Authorization": header})


def profile(base, token, user):
    """Another server's user, so asked of that server; Synapse keeps no copy."""
    st, res = req(base, "GET", f"/_matrix/client/v3/profile/{q(user)}", token=token)
    return st, res.get("errcode")


# While hs1 restarts, hs2 must find it out of service, not be refused.
answers, restarted = set(), threading.Event()


def keep_asking():
    while not restarted.is_set():
        answers.add(named("hs2.usir.test")[0])
        time.sleep(0.1)


asking = threading.Thread(target=keep_asking)
asking.start()
compose("restart", "hs1")
wait_healthy(HS1)
restarted.set()
asking.join()
check(
    "restart: meanwhile hs1's ingress answers federation with 5xx, never with a refusal",
    max(answers) >= 500 and all(st == 401 or st >= 500 for st in answers),
    sorted(answers),
)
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


# Before the block.
space, r1 = community(HS1, alice, "屏蔽测试")
elsewhere, _ = community(HS1, alice, "没有 hs2 的人")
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
got = profile(HS2, bob, alice_id)
check("before: hs2 can look up alice's profile", got == (200, None), got)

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

# The ingress: hs1 refuses what hs2 sends, and nobody else.
REFUSED = (403, "USIR_GOVERNANCE_SERVER_BLOCKED")
got = profile(HS2, bob, alice_id)
check("ingress: hs2's signed request is refused", got == REFUSED, got)
got = named("hs2.usir.test")
check("ingress: so is one that only names hs2", got == REFUSED, got)
got = named("hs3.usir.test")
check("ingress: a server that is not blocked reaches Synapse", got[0] == 401, got)
got = ingress("hs1.usir.test", "GET", "/_matrix/key/v2/server", {})
check("ingress: hs1's signing keys stay available", got[0] == 200, got)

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


# a. Messages from hs2 do not arrive, nor what one device sends to another.
def visible(base, token, room, event_id, body):
    st, _ = req(base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/event/{q(event_id)}", token=token)
    _st2, msgs = req(
        base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/messages?dir=b&limit=20", token=token
    )
    bodies = [e.get("content", {}).get("body") for e in msgs.get("chunk", [])]
    return st, body in bodies


class Inbox:
    """What other devices send to one device, as its client collects it. Each sync goes on
    from the last one: Synapse answers the same sync again from its cache for minutes."""

    def __init__(self, base, token):
        self.base, self.token, self.since, self.nonces = base, token, "", set()

    def has(self, nonce, tries=1):
        for attempt in range(tries):
            if attempt:
                time.sleep(0.5)
            path = f"/_matrix/client/v3/sync?timeout=0{self.since}"
            st, res = req(self.base, "GET", path, token=self.token)
            need("sync", st, res)
            self.since = f"&since={q(res['next_batch'])}"
            arrived = res.get("to_device", {}).get("events", [])
            self.nonces.update(e.get("content", {}).get("nonce") for e in arrived)
            if nonce in self.nonces:
                return True
        return False


wake = send(HS1, alice, r1, "wake hs2's queue for hs1")
e1 = send(HS2, bob, r1, "after the block, room on hs1")
st, res = req(
    HS2,
    "PUT",
    f"/_matrix/client/v3/sendToDevice/org.usir.e2e/t{tag}",
    {"messages": {alice_id: {"*": {"nonce": tag}}}},
    bob,
)
need("send to device", st, res)
time.sleep(8)
st, shown = visible(HS1, alice, r1, e1, "after the block, room on hs1")
check(
    "blocked: bob's message in alice's community is not shown to alice",
    st == 404 and not shown,
    (st, shown),
)
inbox = Inbox(HS1, alice)
check("blocked: what bob's device sends to alice's does not arrive", not inbox.has(tag))

# b. Invites from hs2 are refused.
r3 = create(HS2, bob, preset="private_chat")
st, res = req(HS2, "POST", f"/_matrix/client/v3/rooms/{q(r3)}/invite", {"user_id": alice_id}, bob)
got = (st, res.get("errcode"))
check("blocked: an invite from hs2 to alice is refused", got == REFUSED, got)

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

# h. A new user of hs2 cannot join a community there that hs2 is not in: hs1 refuses
# it, or hs2 does not even ask while it waits after earlier refusals (502). In one
# that hs2 is in, hs2 needs nobody's consent, but hs1 does not hear of it.
bob2, bob2_id = login(HS2, f"bobtwo{tag}")
st, res = join(HS2, bob2, elsewhere, "hs1.usir.test")
got = (st, res.get("errcode"))
check(
    "blocked: hs2's new user cannot join a community hs2 is not in",
    got == REFUSED or st == 502,
    got,
)
st, res = join(HS2, bob2, space, "hs1.usir.test")
print("   join of hs2's new user into the community answered", st, res.get("errcode"), flush=True)

# i. Nor does hs1 hear that bob leaves, so he still counts as a member there.
st, res = req(HS2, "POST", f"/_matrix/client/v3/rooms/{q(r1)}/leave", {}, bob)
need("bob leaves", st, res)
time.sleep(5)
m = membership(HS1, alice, space, bob2_id)
check("blocked: hs1 does not count hs2's new user as a member", m != "join", m)
m = membership(HS1, alice, r1, bob_id)
check("blocked: hs1 does not hear that bob left the chat channel", m == "join", m)

# f. What it cannot stop: profiles of hs2's users.
got = profile(HS1, alice, bob_id)
check("cannot stop: alice can still look up bob's profile", got == (200, None), got)

# Unblocking: effective at once. hs1 tells hs2, which then sends all that waited; what
# was refused, or left by hs1's users, stays so.
unblocked = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
st, res = unblock("hs2.usir.test")
check("admin: hs1's operator unblocks hs2", st == 200, (st, res.get("errcode")))
check("admin: the block list is empty again", blocked_entries() == [], "")
check(
    "unblocked: alice is not brought back into the rooms she left",
    membership(HS1, alice, r2, alice_id) == "leave"
    and membership(HS1, alice, dm, alice_id) == "leave",
    (membership(HS1, alice, r2, alice_id), membership(HS1, alice, dm, alice_id)),
)
got = profile(HS2, bob, alice_id)
check("unblocked: hs2 can look up alice's profile again", got == (200, None), got)
seen = membership_becomes(HS1, alice, r1, bob_id, "leave")
check("unblocked: hs1 hears that bob left the chat channel", seen == "leave", seen)
ev = event(HS1, alice, r1, e1)
check(
    "unblocked: bob's message from the blocked time arrives late",
    ev is not None and ev.get("content", {}).get("body") == "after the block, room on hs1",
    ev,
)
check("unblocked: so does what his device sent to alice's", inbox.has(tag, tries=20))
seen = membership_becomes(HS1, alice, space, bob2_id, "join")
check("unblocked: hs2's new user now counts as a member", seen == "join", seen)
st, res = join(HS2, bob, r1, "hs1.usir.test")
check("unblocked: bob joins the chat channel again", st == 200, (st, res.get("errcode")))
e6 = send(HS2, bob, r1, "after the unblock")
ev = event(HS1, alice, r1, e6)
check(
    "unblocked: bob's new message reaches alice again",
    ev is not None and ev.get("content", {}).get("body") == "after the unblock",
    ev,
)
st, res = req(HS1, "POST", f"/_matrix/client/v3/rooms/{q(r4)}/invite", {"user_id": bob_id}, alice)
check("unblocked: alice can invite bob again", st == 200, (st, res.get("errcode")))

log = logs("hs1", started)
# Among what hs1 fetched for alice's join of the room on hs2: bob's own join.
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
check(
    "hs1 told hs2 right after the unblock that it takes its requests again",
    re.search(
        r"\{hs1\.usir\.test\} Processed request.*GET /_matrix/federation/v1/version",
        logs("hs2", unblocked),
    ),
)
# Earlier runs leave rooms behind, so the count is at least this run's two.
sweeps = re.findall(r"block sweep: left (\d+) rooms.*", log)
check(
    "hs1 logs the sweep with counts only",
    sweeps and int(sweeps[-1]) >= 2 and not re.search(r"block sweep:.*[!@]", log),
    sweeps,
)
check(
    "no module errors on hs1",
    "Traceback" not in log,
    [line for line in log.splitlines() if "Error" in line][:5],
)
sys.exit(results.finish())
