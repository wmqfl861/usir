# SPDX-License-Identifier: AGPL-3.0-only
"""Blocking a community of another server through hs1's admin API (AC12, R10-07).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/community_blocking.py

Uses only the standard library. hs1 and hs2 restart once at the start, so that they
run the module code of this checkout. The admin session comes from a one-time login
link; neither is printed. Every account is new (a timestamp in the name); the block
is lifted and the listing withdrawn however the run ends.

bob on hs2 has two communities: 甲, listed in the directory, and 乙. alice of hs1 is
in 甲's space and chat channel and in 乙's space. Once hs1's operator blocks 甲, alice
leaves its rooms and cannot join them again, bob cannot invite dave of hs1 into them,
and a search through hs1 no longer finds 甲. hs2 is not affected: carol of hs2 still
joins, a search through hs2 still finds it. 乙 is untouched. Lifting the block does
not bring alice back, but she can join again. At the end 乙 is blocked, too, with a
U+0000 in its name, and made-up communities by two operators at the same moment.
"""

import atexit
import datetime
import functools
import re
import secrets
import sys
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    SWEEP_TRIES,
    Results,
    admin_session,
    at_once,
    community,
    compose,
    join,
    login,
    logs,
    member_event,
    membership,
    membership_becomes,
    need,
    put_state,
    q,
    req,
    sweeps,
    undone_because,
    unique_word,
    wait_healthy,
)

LISTING = "org.usir.community.listing"
BLOCKED = "USIR_GOVERNANCE_COMMUNITY_BLOCKED"

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
cookie = admin_session("hs1", HS1)


def admin(method, path, body=None, *, session=True):
    return req(HS1, method, ADMIN + path, body, cookie=cookie if session else None)


def block(space, note=None, **kwargs):
    body = {"v": 1} if note is None else {"v": 1, "note": note}
    return admin("PUT", f"/blocked_communities/{q(space)}", body, **kwargs)


def got(st, res):
    return f"http {st} {res.get('errcode')}"


def found(base, token, word, space, *, present=True, tries=60):
    """Whether a search through ``base`` comes to find the community, or with
    ``present=False`` comes to no longer find it (waiting for the index)."""
    for _ in range(tries):
        st, res = req(base, "POST", "/_usir/client/v1/directory/search", {"v": 1, "q": word}, token)
        cards = res.get("items", []) if st == 200 else []
        if st == 200 and any(c.get("space_id") == space for c in cards) == present:
            return True
        time.sleep(0.5)
    return False


tag = str(time.time_ns())
word = unique_word()
note = unique_word()
alice, alice_id = login(HS1, f"alice{tag}")
dave, dave_id = login(HS1, f"dave{tag}")
bob, bob_id = login(HS2, f"bob{tag}")
carol, carol_id = login(HS2, f"carol{tag}")

space_a, general_a = community(HS2, bob, "屏蔽检查甲", f"屏蔽检查 {word}")
space_b, _general_b = community(HS2, bob, "屏蔽检查乙")
listing = {"v": 1, "listed": True, "category": "games", "tags": ["检查"], "lang": "zh-Hans"}
st, res = put_state(HS2, bob, space_a, LISTING, listing)
need("list 甲", st, res)
atexit.register(put_state, HS2, bob, space_a, LISTING, {"v": 1, "listed": False})

for room in (space_a, general_a, space_b):
    st, res = join(HS1, alice, room, "hs2.usir.test")
    need("alice joins bob's rooms", st, res)
check("before: a search through hs1 finds 甲", found(HS1, alice, word, space_a), word)

# What cannot be blocked.
local_space, _ = community(HS1, alice, "本服务器的社群")
st, res = block(local_space)
check(
    "a community of hs1 itself: 409 USIR_GOVERNANCE_IS_LOCAL",
    (st, res.get("errcode")) == (409, "USIR_GOVERNANCE_IS_LOCAL"),
    got(st, res),
)
st, res = block(general_a)
check(
    "a channel is not a space: 400 M_INVALID_PARAM",
    (st, res.get("errcode")) == (400, "M_INVALID_PARAM"),
    got(st, res),
)
st, res = block(space_a, session=False)
check(
    "blocking needs the admin session",
    (st, res.get("errcode")) == (401, "USIR_ADMIN_SESSION_REQUIRED"),
    got(st, res),
)

# The block.
st, res = block(space_a, note)
atexit.register(admin, "DELETE", f"/blocked_communities/{q(space_a)}")
entry = res.get("community", {}) if st == 200 else {}
check(
    "hs1's operator blocks 甲: the entry names hs2 and the community",
    st == 200
    and entry.get("server_name") == "hs2.usir.test"
    and entry.get("name") == "屏蔽检查甲"
    and entry.get("note") == note,
    got(st, res),
)
swept = functools.partial(membership_becomes, HS1, alice, want="leave", tries=SWEEP_TRIES)
seen = swept(space_a, alice_id)
check("alice leaves 甲's space", seen == "leave", seen)
seen = swept(general_a, alice_id)
check("alice leaves 甲's chat channel", seen == "leave", seen)
seen = undone_because(HS1, alice, space_a, alice_id)
check(f"the event in the space tells her why: {BLOCKED}", seen == BLOCKED, seen)
# Once hs2 hears that she left the space it takes her out of the channels, and may be there
# before hs1's sweep. Its events name the one in the space.
seen = undone_because(HS1, alice, general_a, alice_id)
left = member_event(HS1, alice, space_a, alice_id)["event_id"]
cause = member_event(HS1, alice, general_a, alice_id)["content"].get("org.usir.cause", {})
check(
    "the one in the chat channel says so too, or names it",
    seen == BLOCKED or cause.get("event_id") == left,
    (seen, cause),
)
counts = sweeps("hs1", started)
check("hs1 gets through all its rooms", counts and counts[0][0] >= 2, counts)
check("alice stays in 乙", membership(HS1, alice, space_b, alice_id) == "join")
check(
    "hs2 sees alice leave 甲",
    membership_becomes(HS2, bob, space_a, alice_id, "leave") == "leave",
)

for name, room in (("space", space_a), ("chat channel", general_a)):
    st, res = join(HS1, alice, room, "hs2.usir.test")
    check(
        f"alice cannot join 甲's {name} again: 403 {BLOCKED}",
        (st, res.get("errcode")) == (403, BLOCKED),
        got(st, res),
    )
    st, res = req(
        HS2, "POST", f"/_matrix/client/v3/rooms/{q(room)}/invite", {"user_id": dave_id}, bob
    )
    if room == space_a:
        check(
            f"bob cannot invite dave of hs1 into 甲's space: hs1 answers 403 {BLOCKED}",
            (st, res.get("errcode")) == (403, BLOCKED),
            got(st, res),
        )
    else:
        # hs2 itself refuses invites into a channel for someone outside the space.
        check(f"bob cannot invite dave of hs1 into 甲's {name}", st == 403, got(st, res))
check(
    "dave got no invite",
    membership(HS1, dave, space_a, dave_id) not in ("invite", "join"),
)

st, res = join(HS2, carol, space_a, "hs2.usir.test")
check("hs2 is not affected: carol of hs2 joins 甲", st == 200, got(st, res))
check("bob is still in 甲", membership(HS2, bob, space_a, bob_id) == "join")
st, res = join(HS1, dave, space_b, "hs2.usir.test")
check("other communities of hs2 are not affected: dave joins 乙", st == 200, got(st, res))

check(
    "a search through hs1 no longer finds 甲",
    found(HS1, alice, word, space_a, present=False),
    word,
)
check("a search through hs2 still finds 甲", found(HS2, carol, word, space_a), word)

st, res = admin("GET", "/blocked_communities")
items = res.get("items", []) if st == 200 else []
check(
    "the list shows 甲 first",
    bool(items) and items[0].get("space_id") == space_a and items[0].get("note") == note,
    got(st, res),
)

# Lifting the block.
st, res = admin("DELETE", f"/blocked_communities/{q(space_a)}")
check("hs1's operator lifts the block", st == 200, got(st, res))
st, res = admin("DELETE", f"/blocked_communities/{q(space_a)}")
check(
    "lifting it twice: 404 M_NOT_FOUND",
    (st, res.get("errcode")) == (404, "M_NOT_FOUND"),
    got(st, res),
)
check("alice is not brought back", membership(HS1, alice, space_a, alice_id) == "leave")
st, res = join(HS1, alice, space_a, "hs2.usir.test")
check("alice can join 甲 again", st == 200, got(st, res))
check("a search through hs1 finds 甲 again", found(HS1, alice, word, space_a), word)

# A name that hs1's database cannot keep as it is does not protect a community.
st, res = put_state(HS2, bob, space_b, "m.room.name", {"name": "屏蔽检查\x00乙"})
need("rename 乙", st, res)
for _ in range(20):
    path = f"/_matrix/client/v3/rooms/{q(space_b)}/state/m.room.name"
    st, res = req(HS1, "GET", path, token=alice)
    if "\x00" in res.get("name", ""):
        break
    time.sleep(0.5)
atexit.register(admin, "DELETE", f"/blocked_communities/{q(space_b)}")
st, res = block(space_b)
seen = res.get("community", {}).get("name")
check(
    "a community with U+0000 in its name can be blocked",
    (st, seen) == (200, "屏蔽检查\ufffd乙"),
    (got(st, res), seen),
)
seen = swept(space_b, alice_id)
check("alice leaves 乙's space", seen == "leave", seen)

# Two operators, or one who presses the button twice.
answers = []
for made_up in ("!" + secrets.token_urlsafe(32) for _ in range(3)):
    atexit.register(admin, "DELETE", f"/blocked_communities/{q(made_up)}")
    answers += at_once(*[functools.partial(block, made_up)] * 2)
check(
    "two at the same moment block the same community: both are told that it is blocked",
    [st for st, _ in answers] == [200] * 6,
    [got(st, res) for st, res in answers],
)

out = logs("hs1", started)
check("hs1's log has the block", f"community.block {space_a}" in out)
check("hs1's log has the lifted block", f"community.unblock {space_a}" in out)
check("hs1's log never has the operator's note", note not in out)
seen = re.findall(r"block sweep:.*", out)
check(
    "the sweep logged counts only",
    seen and not any(re.search(r"[!@]", line) for line in seen),
    seen,
)

sys.exit(results.finish())
