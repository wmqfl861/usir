# SPDX-License-Identifier: AGPL-3.0-only
"""Whom a U社 server deals with: by default only other U社 servers (AC9).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/interop.py

Uses only the standard library and talks to the client APIs of the dev servers directly; the
servers reach each other through their ingress proxies. hs3 is a Matrix server without the
U社 module. The script starts it and stops it again at the end, unless it ran before. hs1
and hs2 restart once at the start, so that they meet hs3 afresh: how to reach another
server, or that it cannot be reached, and whether it is a U社 one are kept for hours. The
setting goes through the admin APIs, with sessions from one-time login links, takes effect
without a restart, and is put back however the run ends. Every account it makes is new (a
timestamp in the name). The findings are in docs/adr/0004-server-blocking.md.

alice is on hs1, bob on hs2, carol and dave on hs3. carol's spaces stand in for communities
there; alice's community on hs1 is made through the module.
"""

import atexit
import sys
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    HS3,
    INTEROPERATE_WITH_ALL,
    Results,
    admin_session,
    community,
    compose,
    create_room,
    event,
    interoperate_with_all,
    invite,
    join,
    log_time,
    login,
    logs,
    membership,
    membership_becomes,
    need,
    profile,
    q,
    register,
    req,
    send,
    third_server,
    undone_because,
    visible,
    wait_healthy,
)

results = Results()
check = results.check
started = log_time()
REFUSED = (403, "USIR_GOVERNANCE_SERVER_BLOCKED")

atexit.register(third_server())
compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
cookies = {HS1: admin_session("hs1", HS1), HS2: admin_session("hs2", HS2)}


def got(answer):
    """Status and error code of an answer."""
    st, res = answer
    return st, res.get("errcode")


def shown(room, event_id, body):
    """What alice sees of a message: its text, or None."""
    ev = event(HS1, alice, room, event_id)
    return ev is not None and ev.get("content", {}).get("body") == body


def private_chat(base, token, user):
    """A new private chat the way the app starts one (usir_synapse/dm/template.py): the
    invite goes with the room, which is encrypted and carries the marker."""
    megolm = {"algorithm": "m.megolm.v1.aes-sha2"}
    body = {
        "preset": "trusted_private_chat",
        "is_direct": True,
        "invite": [user],
        "initial_state": [
            {"type": "m.room.encryption", "state_key": "", "content": megolm},
            {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
        ],
    }
    return req(base, "POST", "/_matrix/client/v3/createRoom", body, token)


def preview(space):
    """What the app shows for a link to a community, before anyone joins."""
    path = "/_usir/client/v1/communities/preview?server_name=hs3.usir.test&space_id="
    return req(HS1, "GET", path + q(space), token=alice)


def community_on_hs3(name):
    return create_room(HS3, carol, name=name, creation_content={"type": "m.space"})


# Left over from an earlier run that could not clean up.
for server in (HS1, HS2):
    interoperate_with_all(server, cookies[server], False)
    atexit.register(interoperate_with_all, server, cookies[server], False)

tag = str(int(time.time()))
alice, alice_id = login(HS1, f"alice{tag}")
bob, bob_id = login(HS2, f"bob{tag}")
carol, carol_id = register(HS3, f"carol{tag}")
dave, dave_id = register(HS3, f"dave{tag}")
there = community_on_hs3("没有 U社 模块的社群")
space, chat = community(HS1, alice, "互通测试")

# The default. The servers can reach each other: what follows is hs1's decision.
st, res = req(HS1, "GET", ADMIN + "/config", cookie=cookies[HS1])
need("read the settings", st, res)
default = res["values"][INTEROPERATE_WITH_ALL]["default"]
check("default: interoperating with all servers is off", default is False, default)
st, _ = req(HS3, "GET", "/_usir/public/v1/version")
check("default: hs3 has no U社 module", st == 404, st)
answer = profile(HS3, carol, alice_id)
check("default: hs1 does answer hs3's federation requests", answer == (200, None), answer)

# a. Communities there. hs1 meets hs3 for the first time and finds out what it is first.
answer = got(preview(there))
check("default: alice gets no preview of a community on hs3", answer == REFUSED, answer)
answer = got(join(HS1, alice, there, "hs3.usir.test"))
left = membership_becomes(HS1, alice, there, alice_id, "leave")
why = undone_because(HS1, alice, there, alice_id)
check(
    "default: joining it anyway, alice leaves it again at once, and is told why",
    answer == (200, None) and left == "leave" and why == REFUSED[1],
    (answer, left, why),
)
answer = got(join(HS1, alice, there, "hs3.usir.test"))
check("default: joining it again is refused up front", answer == REFUSED, answer)

# b. Private chats, both ways.
answer = got(private_chat(HS1, alice, carol_id))
check("default: alice cannot start a private chat with carol", answer == REFUSED, answer)
room = create_room(HS1, alice, preset="private_chat")
answer = got(invite(HS1, alice, room, carol_id))
check("default: alice cannot invite carol into a room", answer == REFUSED, answer)
answer = got(private_chat(HS3, carol, alice_id))
check("default: carol cannot start a private chat with alice", answer == REFUSED, answer)
# hs2 has not met hs3 yet. Refused at the invite, the room would stay behind.
answer = got(private_chat(HS2, bob, carol_id))
st, res = req(HS2, "GET", "/_matrix/client/v3/joined_rooms", token=bob)
check(
    "default: nor can bob on hs2, and no room of his is left behind",
    answer == REFUSED and res.get("joined_rooms") == [],
    (answer, st, len(res.get("joined_rooms", []))),
)

# c. hs3's users in communities here: hs3 lets carol in, hs1 does not count her.
answer = got(join(HS3, carol, space, "hs1.usir.test"))
print("   carol's join of alice's community answered", *answer, flush=True)
answer = got(join(HS3, carol, chat, "hs1.usir.test"))
check(
    "default: carol gets into no channel of alice's community",
    answer == (403, "M_FORBIDDEN"),
    answer,
)
seen = membership(HS1, alice, space, carol_id)
check("default: hs1 does not count carol as a member", seen != "join", seen)

# With the setting on, all of it works at once.
answer = got(interoperate_with_all(HS1, cookies[HS1], True))
check("on: hs1's operator turns the setting on", answer == (200, None), answer)
st, res = preview(there)
check(
    "on: alice sees the preview of the community on hs3",
    st == 200 and res.get("name") == "没有 U社 模块的社群" and res.get("join_mode") == "open",
    (st, res.get("errcode")),
)
answer = got(join(HS1, alice, there, "hs3.usir.test"))
time.sleep(2)  # hs1 looks at every join again right after it
seen = membership(HS1, alice, there, alice_id)
check("on: alice joins it and stays", answer == (200, None) and seen == "join", (answer, seen))
st, res = private_chat(HS1, alice, carol_id)
check("on: alice starts a private chat with carol", st == 200, (st, res.get("errcode")))
dm = res.get("room_id", "")
answer = got(join(HS3, carol, dm, "hs1.usir.test"))
check("on: carol accepts it", answer == (200, None), answer)
e = send(HS1, alice, dm, "alice to carol")
ev = event(HS3, carol, dm, e)
check("on: alice's message reaches carol", ev is not None)
e = send(HS3, carol, dm, "carol to alice")
check("on: carol's message reaches alice", shown(dm, e, "carol to alice"))
st, res = private_chat(HS3, carol, alice_id)
check("on: carol starts a private chat with alice", st == 200, (st, res.get("errcode")))
answer = got(join(HS1, alice, res.get("room_id", ""), "hs3.usir.test"))
check("on: alice accepts it", answer == (200, None), answer)
answer = got(join(HS3, dave, space, "hs1.usir.test"))
# hs3 is in the space already, with carol: it joins him itself and then tells hs1.
seen = membership_becomes(HS1, alice, space, dave_id, "join")
answer2 = got(join(HS3, dave, chat, "hs1.usir.test"))
check(
    "on: dave joins alice's community and its chat channel",
    answer == answer2 == (200, None) and membership(HS1, alice, chat, dave_id) == "join",
    (answer, seen, answer2),
)
e = send(HS3, dave, chat, "dave in the community")
check("on: dave's message reaches alice", shown(chat, e, "dave in the community"))
answer = got(private_chat(HS1, alice, bob_id.replace(":hs2.", ":HS2.")))
check("on: a server name with capitals still belongs to no server", answer == REFUSED, answer)

# Off again: also at once. What it does not undo is who is a member already.
answer = got(interoperate_with_all(HS1, cookies[HS1], False))
check("off again: hs1's operator turns the setting off", answer == (200, None), answer)
e = send(HS3, dave, chat, "dave after the change")
e2 = send(HS1, alice, chat, "alice after the change")
check("off again: alice's message still reaches dave", event(HS3, dave, chat, e2) is not None)
time.sleep(3)
answer = visible(HS1, alice, chat, e, "dave after the change")
check("off again: dave's new message is not shown to alice", answer == (404, False), answer)
answer = got(private_chat(HS1, alice, dave_id))
check("off again: alice cannot start a private chat with dave", answer == REFUSED, answer)
answer = got(preview(there))
check("off again: alice gets no preview of the community on hs3", answer == REFUSED, answer)
seen = membership(HS1, alice, there, alice_id), membership(HS1, alice, chat, dave_id)
check("off again: who is a member already stays one", seen == ("join", "join"), seen)

# All three servers in one room, made on hs2, whose operator deals with all servers while
# hs1's does not: the two see different members and messages.
answer = got(interoperate_with_all(HS2, cookies[HS2], True))
check("three servers: hs2's operator turns the setting on", answer == (200, None), answer)
room = create_room(HS2, bob)
answer = got(join(HS1, alice, room, "hs2.usir.test"))
answer2 = got(join(HS3, carol, room, "hs2.usir.test"))
check(
    "three servers: alice and carol join bob's room on hs2",
    answer == answer2 == (200, None),
    (answer, answer2),
)
e = send(HS3, carol, room, "carol in bob's room")
check("three servers: bob sees carol's message", event(HS2, bob, room, e) is not None)
seen = membership(HS1, alice, room, carol_id)
check("three servers: hs1 does not count carol as a member at first", seen != "join", seen)
e2 = send(HS1, alice, room, "alice in bob's room")
check("three servers: alice's message reaches bob", event(HS2, bob, room, e2) is not None)
e3 = send(HS2, bob, room, "bob in his room")
check("three servers: bob's message reaches alice", shown(room, e3, "bob in his room"))
seen = membership_becomes(HS1, alice, room, carol_id, "join")
check("cannot stop: from bob's message on hs1 lists carol as a member", seen == "join", seen)
# hs1 did not send it to hs3, which fetches it once bob's message follows it.
check("cannot stop: alice's message reaches carol", event(HS3, carol, room, e2) is not None)
e4 = send(HS3, carol, room, "carol again")
check("three servers: bob sees carol's next message", event(HS2, bob, room, e4) is not None)
time.sleep(3)
answers = [
    visible(HS1, alice, room, e, "carol in bob's room"),
    visible(HS1, alice, room, e4, "carol again"),
]
check(
    "three servers: neither of carol's messages is shown to alice",
    answers == [(404, False)] * 2,
    answers,
)

log = logs("hs1", started)
check(
    "hs1 asked hs3's /version through federation",
    "matrix-federation://hs3.usir.test/_usir/public/v1/version" in log,
)
check(
    "no module errors on hs1",
    "Traceback" not in log,
    [line for line in log.splitlines() if "Error" in line][:5],
)
sys.exit(results.finish())
