# SPDX-License-Identifier: AGPL-3.0-only
"""Server blocking in the dev environment: what hs1 keeps out once it blocks hs2, and what
becomes of what the two already share (AC8).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/server_blocking.py

Uses only the standard library and talks to the Matrix client APIs of the dev servers
directly, until usir-cli can drive these steps; the servers reach each other through their
ingress proxies. hs1 and hs2 restart once at the start, so that they meet the others afresh
(answers are kept a day) and run the module code of this checkout. hs3, a Matrix server
without the U社 module, is the third server here: the script starts it and stops it again at
the end, unless it ran before, and hs1 and hs2 deal with all servers meanwhile. The block,
the unblock and that setting go through the admin APIs, with sessions from one-time login
links, and take effect without a restart. Every account it makes is new (a timestamp in the
name); the entry and the setting are put back however the run ends. The findings are in
docs/adr/0004-server-blocking.md.

alice is on hs1, bob and his friends on hs2, carol on hs3. Before the block there are

- alice's community on hs1, made through the module, with bob and carol in its chat channel,
  and another one where one of hs2's users waits for an answer and one is invited;
- a room bob made on hs2 with alice in it, standing in for a community there;
- a private chat alice started with bob, and one that bob started with alice;
- a room carol made on hs3 with alice and bob in it, standing in for a community on a third
  server.
"""

import atexit
import datetime
import functools
import re
import sys
import threading
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    HS3,
    SWEEP_TRIES,
    Results,
    admin_session,
    arrives,
    at_once,
    community,
    compose,
    create_room,
    event,
    ingress,
    interoperate_with_all,
    invite,
    join,
    knock,
    login,
    logs,
    member_event,
    membership,
    membership_becomes,
    need,
    profile,
    psql,
    q,
    register,
    req,
    send,
    sweeps,
    third_server,
    undone_because,
    visible,
    wait_healthy,
)

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
REFUSED = (403, "USIR_GOVERNANCE_SERVER_BLOCKED")
SERVICE = "@usir-service:hs1.usir.test"


def got(answer):
    """Status and error code of an answer."""
    st, res = answer
    return st, res.get("errcode")


def named(server_name):
    """hs1's answer, through its ingress, to a federation request that names a server.
    Nobody signed it, so Synapse answers 401 once it gets there."""
    header = f'X-Matrix origin="{server_name}",key="ed25519:e2e",sig="AAAA"'
    path = "/_matrix/federation/v1/version"
    return ingress("hs1.usir.test", "GET", path, {"Authorization": header})


# While hs1 restarts, hs2 must find it out of service, not be refused.
answers, restarted = set(), threading.Event()


def keep_asking():
    while not restarted.is_set():
        answers.add(named("hs2.usir.test")[0])
        time.sleep(0.1)


atexit.register(third_server())
asking = threading.Thread(target=keep_asking)
asking.start()
compose("restart", "hs1", "hs2")
wait_healthy(HS1)
restarted.set()
asking.join()
wait_healthy(HS2)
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


def block(entry):
    return req(HS1, "PUT", f"{BLOCKED}/{q(entry)}", {"v": 1, "note": "e2e"}, cookie=cookie)


def unblock(entry):
    return req(HS1, "DELETE", f"{BLOCKED}/{q(entry)}", cookie=cookie)


# Left over from an earlier run that could not clean up.
for entry in blocked_entries():
    unblock(entry)
for server, session in ((HS1, cookie), (HS2, admin_session("hs2", HS2))):
    need("deal with all servers", *interoperate_with_all(server, session, True))
    atexit.register(interoperate_with_all, server, session, False)

tag = str(int(time.time()))
alice, alice_id = login(HS1, f"alice{tag}")
bob, bob_id = login(HS2, f"bob{tag}")
applicant, applicant_id = login(HS2, f"applicant{tag}")
guest, guest_id = login(HS2, f"guest{tag}")
carol, carol_id = register(HS3, f"carol{tag}")


def shown(room, event_id, body):
    """Whether alice sees the message with its text."""
    ev = event(HS1, alice, room, event_id)
    return ev is not None and ev.get("content", {}).get("body") == body


def on_hs2(event_id):
    """Whether hs2 has the event, whoever may see it there."""
    rows = f"SELECT count(*) FROM events WHERE event_id = '{event_id}'"  # noqa: S608
    return re.search(r"^ *1$", psql("hs2-db", "synapse", "synapse", rows), re.M) is not None


# Before the block.
space, chat = community(HS1, alice, "屏蔽测试")
answer = got(join(HS2, bob, space, "hs1.usir.test"))
answer2 = got(join(HS2, bob, chat, "hs1.usir.test"))
check(
    "before: bob joins alice's community on hs1",
    answer == answer2 == (200, None),
    (answer, answer2),
)
answer = got(join(HS3, carol, space, "hs1.usir.test"))
answer2 = got(join(HS3, carol, chat, "hs1.usir.test"))
check(
    "before: so does carol of hs3",
    answer == answer2 == (200, None),
    (answer, answer2),
)
closed, _ = community(HS1, alice, "要审核的社群", join_mode="approval")
answer = got(knock(HS2, applicant, closed, "hs1.usir.test"))
answer2 = got(invite(HS1, alice, closed, guest_id))
seen = [membership_becomes(HS1, alice, closed, applicant_id, "knock")]
seen.append(membership(HS1, alice, closed, guest_id))
check(
    "before: one of hs2's users waits for an answer from another community, one is invited",
    seen == ["knock", "invite"],
    (answer, answer2, seen),
)
there = create_room(HS2, bob)
answer = got(join(HS1, alice, there, "hs2.usir.test"))
check("before: alice joins a room on hs2", answer == (200, None), answer)
dm = create_room(HS1, alice, preset="private_chat", invite=[bob_id])
answer = got(join(HS2, bob, dm, "hs1.usir.test"))
check("before: bob accepts alice's private chat", answer == (200, None), answer)
from_bob = create_room(HS2, bob, preset="private_chat", invite=[alice_id])
answer = got(join(HS1, alice, from_bob, "hs2.usir.test"))
check("before: alice accepts bob's", answer == (200, None), answer)
third = create_room(HS3, carol)
answer = got(join(HS1, alice, third, "hs3.usir.test"))
answer2 = got(join(HS2, bob, third, "hs3.usir.test"))
check(
    "before: alice and bob join a room on hs3",
    answer == answer2 == (200, None),
    (answer, answer2),
)
e = send(HS2, bob, chat, "before the block")
check(
    "before: bob's message reaches alice with its content",
    shown(chat, e, "before the block"),
)
e = send(HS1, alice, chat, "alice before the block")
check("before: alice's message reaches hs2", arrives(HS2, bob, chat, e) and on_hs2(e))
answer = profile(HS2, bob, alice_id)
check("before: hs2 can look up alice's profile", answer == (200, None), answer)

# Block hs2 on hs1 through the admin API: effective at once, no restart.
st, res = block("hs2.usir.test")
# Removed again however the run ends.
atexit.register(unblock, "hs2.usir.test")
check(
    "admin: hs1's operator blocks hs2",
    st == 200 and res.get("server", {}).get("entry") == "hs2.usir.test",
    (st, res.get("errcode")),
)
check("admin: the block list shows hs2", blocked_entries() == ["hs2.usir.test"], "")
answer = got(req(HS1, "PUT", f"{BLOCKED}/hs1.usir.test", {"v": 1}, cookie=cookie))
check("admin: hs1 cannot block itself", answer == (400, "M_INVALID_PARAM"), answer)
answer = got(req(HS1, "PUT", f"{BLOCKED}/other.usir.test", {"v": 1}))
check(
    "admin: the block list cannot be changed without a session",
    answer == (401, "USIR_ADMIN_SESSION_REQUIRED"),
    answer,
)

# The ingress: hs1 refuses what hs2 sends, and nobody else.
answer = profile(HS2, bob, alice_id)
check("ingress: hs2's signed request is refused", answer == REFUSED, answer)
answer = named("hs2.usir.test")
check("ingress: so is one that only names hs2", answer == REFUSED, answer)
answer = named("other.usir.test")
check("ingress: a server that is not blocked reaches Synapse", answer[0] == 401, answer)
answer = ingress("hs1.usir.test", "GET", "/_matrix/key/v2/server", {})
check("ingress: hs1's signing keys stay available", answer[0] == 200, answer)

# The sweep: alice leaves what is not hers, hs2's users are removed from what is.
swept = functools.partial(membership_becomes, HS1, alice, want="leave", tries=SWEEP_TRIES)
seen = swept(there, alice_id)
check("sweep: alice leaves the room created on hs2", seen == "leave", seen)
seen = [swept(room, alice_id) for room in (dm, from_bob)]
check(
    "sweep: alice leaves her private chats with bob, whoever started them",
    seen == ["leave", "leave"],
    seen,
)
seen = [undone_because(HS1, alice, room, alice_id) for room in (there, dm, from_bob)]
check("sweep: the events tell her that it is the block", seen == [REFUSED[1]] * 3, seen)
seen = [swept(room, bob_id) for room in (space, chat)]
check(
    "sweep: bob is removed from alice's community and its chat channel",
    seen == ["leave", "leave"],
    seen,
)
seen = [swept(closed, user) for user in (applicant_id, guest_id)]
check("sweep: so are who applied and who was invited", seen == ["leave", "leave"], seen)
removal, in_chat = (member_event(HS1, alice, room, bob_id) for room in (space, chat))
check(
    "sweep: hs1's service account did it, in the channel because of the space",
    removal["sender"] == in_chat["sender"] == SERVICE
    and in_chat["content"].get("org.usir.cause") == {"v": 1, "event_id": removal["event_id"]},
    (removal["sender"], in_chat["sender"]),
)
# Who stays shows once it is through. Earlier runs leave rooms behind, so the counts are at
# least this run's.
counts = sweeps("hs1", started)
check(
    "sweep: hs1 gets through all its rooms without a failure",
    counts and counts[0][0] >= 3 and counts[0][1] >= 3 and counts[0][2] == 0,
    counts,
)
seen = [membership(HS1, alice, room, alice_id) for room in (space, chat, closed)]
check("sweep: alice stays in her communities", seen == ["join"] * 3, seen)
seen = [membership(HS1, alice, third, user) for user in (alice_id, bob_id)]
check("sweep: alice and bob both stay in the room on hs3", seen == ["join", "join"], seen)
seen = membership_becomes(HS2, bob, chat, bob_id, "leave")
check("sweep: hs2 hears of bob's removal", seen == "leave", seen)
membership_becomes(HS2, bob, space, bob_id, "leave")
seen = undone_because(HS2, bob, space, bob_id)
check("sweep: and tells him that it is the block", seen == REFUSED[1], seen)
answer = got(
    req(
        HS2,
        "PUT",
        f"/_matrix/client/v3/rooms/{q(chat)}/send/m.room.message/b{tag}",
        {"msgtype": "m.text", "body": "bob after his removal"},
        bob,
    )
)
check("sweep: bob cannot send there any more", answer == (403, "M_FORBIDDEN"), answer)


# a. What alice writes in her community stays away from hs2; in the room on hs3 it cannot.
# What hs2's users write there is hidden from her, whichever server it comes through.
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


st, res = req(
    HS2,
    "PUT",
    f"/_matrix/client/v3/sendToDevice/org.usir.e2e/t{tag}",
    {"messages": {alice_id: {"*": {"nonce": tag}}}},
    bob,
)
need("send to device", st, res)
in_community = send(HS1, alice, chat, "alice in her community after the block")
on_hs3 = send(HS1, alice, third, "alice on hs3 after the block")
check(
    "cannot stop: alice's message in the room on hs3 still reaches bob on hs2",
    event(HS2, bob, third, on_hs3) is not None,
)
hidden = send(HS2, bob, third, "bob on hs3 after the block")
check("blocked: hs3 has bob's message", arrives(HS3, carol, third, hidden))
e = send(HS3, carol, third, "carol after bob")
check("blocked: carol's next message reaches alice", shown(third, e, "carol after bob"))
time.sleep(5)
answer = visible(HS1, alice, third, hidden, "bob on hs3 after the block")
check("blocked: bob's is not shown to her", answer == (404, False), answer)
check("blocked: alice's message in her community does not go to hs2", not on_hs2(in_community))
inbox = Inbox(HS1, alice)
check("blocked: what bob's device sends to alice's does not arrive", not inbox.has(tag))

# b. Invites from hs2 are refused.
room = create_room(HS2, bob, preset="private_chat")
answer = got(invite(HS2, bob, room, alice_id))
check("blocked: an invite from hs2 to alice is refused", answer == REFUSED, answer)

# c. Invites to hs2 are refused, so no new private chats either.
new_dm = create_room(HS1, alice, preset="private_chat")
answer = got(invite(HS1, alice, new_dm, bob_id))
check("blocked: alice cannot invite bob", answer == REFUSED, answer)

# d. Joining a new room created on hs2: allowed at first, then alice leaves again.
new = create_room(HS2, bob)
answer = got(join(HS1, alice, new, "hs2.usir.test"))
left = membership_becomes(HS1, alice, new, alice_id, "leave")
why = undone_because(HS1, alice, new, alice_id)
check(
    "blocked: after joining a room created on hs2 alice leaves it again, and is told why",
    answer == (200, None) and left == "leave" and why == REFUSED[1],
    (answer, left, why),
)
answer = got(join(HS1, alice, new, "hs2.usir.test"))
check("blocked: joining it again is refused up front", answer == REFUSED, answer)

# e. Nor can hs2's users join a community here: hs1 refuses it, or hs2 does not even ask
# while it waits after earlier refusals (502). Through hs3 they get into the space of an
# open one, as hs2 and hs3 see it, but not into its channels, where the messages are: that
# would take an admin of the community on hs3.
answer = got(join(HS2, bob, space, "hs1.usir.test"))
check(
    "blocked: bob cannot join alice's community again",
    answer == REFUSED or answer[0] == 502,
    answer,
)
answer = got(join(HS2, applicant, space, "hs3.usir.test"))
seen = membership(HS3, carol, space, applicant_id)
check(
    "cannot stop: through hs3 one of hs2's users gets into its space",
    answer == (200, None) and seen == "join",
    (answer, seen),
)
answer = got(join(HS2, applicant, chat, "hs3.usir.test"))
check("blocked: but not into its chat channel", answer[0] >= 400, answer)
e = send(HS3, carol, chat, "carol in alice's community")
check("blocked: carol's message there reaches alice", shown(chat, e, "carol in alice's community"))
time.sleep(3)
check("blocked: it does not go to hs2", not on_hs2(e))
seen = membership(HS1, alice, space, applicant_id)
check("blocked: hs1 does not count who came through hs3 as a member", seen != "join", seen)

# f. What it cannot stop: media on hs2 and profiles of hs2's users.
st, up = req(HS2, "POST", "/_matrix/media/v3/upload?filename=x.txt", {"x": 1}, bob)
media = up.get("content_uri", "").removeprefix("mxc://")
st, _ = req(HS1, "GET", "/_matrix/client/v1/media/download/" + media, token=alice, raw=True)
check("cannot stop: alice can still download media from hs2", st == 200, st)
answer = profile(HS1, alice, bob_id)
check("cannot stop: alice can still look up bob's profile", answer == (200, None), answer)

# Unblocking: effective at once. hs1 tells hs2, which then sends all that waited; what
# was refused, left by hs1's users or taken from hs2's, stays so.
late = send(HS2, bob, third, "bob's last message before the unblock")
check("blocked: hs3 has bob's last message, too", arrives(HS3, carol, third, late))
unblocked = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
answer = got(unblock("hs2.usir.test"))
check("admin: hs1's operator unblocks hs2", answer == (200, None), answer)
check("admin: the block list is empty again", blocked_entries() == [], "")
answer = profile(HS2, bob, alice_id)
check("unblocked: hs2 can look up alice's profile again", answer == (200, None), answer)
check(
    "unblocked: a message hs1 had not heard of arrives late",
    shown(third, late, "bob's last message before the unblock"),
)
answer = visible(HS1, alice, third, hidden, "bob on hs3 after the block")
check("unblocked: one it had hidden stays hidden", answer == (404, False), answer)
check("unblocked: what bob's device sent to alice's arrives late", inbox.has(tag, tries=20))
seen = [membership(HS1, alice, room, alice_id) for room in (there, dm, from_bob)]
seen += [membership(HS1, alice, room, bob_id) for room in (space, chat)]
check("unblocked: nobody is brought back", seen == ["leave"] * 5, seen)
answer = got(join(HS2, bob, space, "hs1.usir.test"))
# hs2 is in the space already, through hs3: it joins him itself and then tells hs1.
seen = membership_becomes(HS1, alice, space, bob_id, "join")
answer2 = got(join(HS2, bob, chat, "hs1.usir.test"))
check(
    "unblocked: bob can join alice's community and its chat channel again",
    answer == answer2 == (200, None) and seen == "join",
    (answer, seen, answer2),
)
e = send(HS2, bob, chat, "bob after the unblock")
check("unblocked: bob's new message reaches alice", shown(chat, e, "bob after the unblock"))
e = send(HS1, alice, chat, "alice after the unblock")
check("unblocked: alice's new message reaches bob", event(HS2, bob, chat, e) is not None)
answer = got(invite(HS1, alice, new_dm, bob_id))
check("unblocked: alice can invite bob again", answer == (200, None), answer)

# Two operators, or one who presses the button twice.
seen = []
for made_up in (f"twice{n}-{tag}.example" for n in range(3)):
    atexit.register(unblock, made_up)
    seen += [got(answer) for answer in at_once(*[functools.partial(block, made_up)] * 2)]
check(
    "admin: two at the same moment block the same server: both are told that it is blocked",
    seen == [(200, None)] * 6,
    seen,
)

log = logs("hs1", started)
# What hs3 passed on of bob's, and what hs1 fetched for alice's join of the room on hs2.
check("hs1 logs the soft-failed events", "Event contains spam, soft-failing" in log, "")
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
seen = re.findall(r"block sweep:.*", log)
check(
    "hs1 logs the sweep with counts only",
    seen and not any(re.search(r"[!@]", line) for line in seen),
    seen,
)
check(
    "no module errors on hs1",
    "Traceback" not in log,
    [line for line in log.splitlines() if "Error" in line][:5],
)
sys.exit(results.finish())
