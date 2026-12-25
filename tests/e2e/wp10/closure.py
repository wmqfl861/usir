# SPDX-License-Identifier: AGPL-3.0-only
"""Closing communities through the admin APIs of hs1 and hs2 (AC12).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/closure.py

Uses only the standard library. hs1 and hs2 restart once at the start, so that they
run the module code of this checkout, and hs1 twice more. The admin sessions come from
one-time login links; neither is printed. Every account is new (a timestamp in the name).
A closed community can be given back for three days at least, and an appeal period lasts a
week, so this ends both in the servers' databases.

erin is on hs1 and fred on hs2. erin's community on hs1 has fred in its chat channel and
is listed in the directory; fred's community on hs2 has erin in its space. hs1 cannot
close fred's community, only hs2 can. Once hs1 closes erin's, it is frozen: fred and erin
stay in it and still read it, but neither can write in it, erin, who owns it, can change
nothing, nobody can join it, its preview says when it will be dissolved, and the directory
no longer lists it. erin, and nobody else, learns from her server which rule it broke and
what the operator wrote to her. hs1's operator gives it back: fred writes again, the
directory lists it again, and correcting what erin was told does not close it. Closed once
more, it stays frozen when hs1 starts anew, and erin, who still owns it, cannot be
deactivated. When its days are over it is dissolved: fred is removed from its
space, hs1 does not build it again, also not when it starts anew, it cannot be given back
or closed again, and erin can be deactivated. hs2 does the same with fred's. That hs1
deletes the channels ten minutes later, and the space after days, is checked in compressed
time (tests/e2e/wp2/test_retention.py).

In the end hs1 goes back to a backup. In there it is closing two communities of hana, which
it gave back since, and their days are over. hs2 knows that of the one that fred is in: it
goes on. Nobody else knows it of the other one: it is frozen with all its days once more,
and hs1's operator gives it back again.
"""

import re
import sys
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    ROOT,
    Results,
    admin_session,
    closed_earlier,
    community,
    compose,
    end_appeal_period,
    end_closure,
    join,
    log_time,
    login,
    logs,
    membership,
    membership_becomes,
    need,
    psql,
    put_state,
    q,
    req,
    send,
    unique_word,
    visible,
    wait_healthy,
)

# Going back to a backup, and what the two servers need to reach each other after that.
sys.path.insert(0, str(ROOT / "tests" / "e2e" / "wp2"))
import harness

LISTING = "org.usir.community.listing"
DAY_MS = 86_400_000

results = Results()
check = results.check
started = log_time()

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
cookies = {HS1: admin_session("hs1", HS1), HS2: admin_session("hs2", HS2)}


def admin(base, method, path, body=None):
    return req(base, method, ADMIN + path, body, cookie=cookies[base])


def words(note=None, told=None):
    body = {"v": 1, "note": note, "told": told}
    return {key: value for key, value in body.items() if value is not None}


def close(base, space, note=None, told=None):
    return admin(base, "POST", f"/communities/{q(space)}/closure", words(note, told))


def correct(base, space, note=None, told=None):
    return admin(base, "PUT", f"/communities/{q(space)}/closure", words(note, told))


def why(base, token, space):
    """What the server tells an account that asks why the community is being closed."""
    st, res = req(base, "GET", f"/_usir/client/v1/communities/{q(space)}/closure", token=token)
    return st, res.get("closure") or res.get("errcode")


def reopen(base, space):
    return admin(base, "DELETE", f"/communities/{q(space)}/closure")


def deactivate_erin():
    body = {"v": 1, "confirm_user_id": erin_id}
    return admin(HS1, "POST", f"/accounts/{q(erin_id)}/deactivation", body)


def got(st, res):
    return f"http {st} {res.get('errcode')}"


def found(space, want, tries=60):
    """Whether fred finds the community through hs2 within half a minute, as ``want``."""
    seen = None
    for _ in range(tries):
        body = {"v": 1, "q": word}
        st, res = req(HS2, "POST", "/_usir/client/v1/directory/search", body, fred)
        if st == 200:
            seen = any(card.get("space_id") == space for card in res["items"])
            if seen is want:
                break
        time.sleep(0.5)
    return seen


def writes(base, token, room, want, tries=40):
    """What the server answers to a message, once that is ``want`` or after twenty seconds."""
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/"
    for _ in range(tries):
        message = {"msgtype": "m.text", "body": "还有人吗"}
        st, res = req(base, "PUT", f"{path}t{time.time_ns()}", message, token)
        if st == want:
            break
        time.sleep(0.5)
    return st, res


def preview(base, token, space, server_name):
    where = f"server_name={server_name}&space_id={q(space)}"
    return req(base, "GET", f"/_usir/client/v1/communities/preview?{where}", token=token)


def closing(base):
    """The communities that the server's operator can still give back, by space ID."""
    st, res = admin(base, "GET", "/closing_communities")
    need("list the communities that are being closed", st, res)
    return {item["space_id"]: item for item in res["items"]}


def rooms_of_hs1():
    """How many rooms hs1 has, and how many are in the space of erin's community."""
    joined = "type = 'm.room.member' AND membership = 'join'"
    counts = (
        "SELECT (SELECT count(*) FROM rooms), (SELECT count(*) FROM current_state_events"  # noqa: S608
        f" WHERE room_id = '{space1}' AND {joined})"
    )
    found = re.search(r"(\d+) *\| *(\d+)", psql("hs1-db", "synapse", "synapse", counts))
    return int(found[1]), int(found[2])


tag = str(time.time_ns())
erin, erin_id = login(HS1, f"erin{tag}")
fred, fred_id = login(HS2, f"fred{tag}")
gina, _gina_id = login(HS2, f"gina{tag}")
dora, _dora_id = login(HS1, f"dora{tag}")
note, word = unique_word(), unique_word()
told = {"reason": "scam", "message": f"转卖账号。\n申诉请写信来 {unique_word()}"}

space1, general1 = community(HS1, erin, "关闭检查", word)
st, res = join(HS2, fred, space1, "hs1.usir.test")
st2, res2 = join(HS2, fred, general1, "hs1.usir.test")
check(
    "before: fred joins erin's community on hs1",
    st == 200 and st2 == 200,
    (got(st, res), got(st2, res2)),
)
space2, _general2 = community(HS2, fred, "关闭检查")
st, res = join(HS1, erin, space2, "hs2.usir.test")
check("before: erin joins fred's community on hs2", st == 200, got(st, res))

listing = {"v": 1, "listed": True, "category": "games", "tags": ["桌游"], "lang": "zh-Hans"}
st, res = put_state(HS1, erin, space1, LISTING, listing)
need("list the community", st, res)
check("before: fred finds erin's community in the directory", found(space1, True), "")

st, res = close(HS1, space2)
check(
    "hs1 cannot close fred's community on hs2: 409 USIR_GOVERNANCE_NOT_LOCAL",
    (st, res.get("errcode")) == (409, "USIR_GOVERNANCE_NOT_LOCAL"),
    got(st, res),
)
st, res = close(HS1, general1)
check(
    "a channel is not a community: 404 USIR_COMMUNITY_NOT_FOUND",
    (st, res.get("errcode")) == (404, "USIR_COMMUNITY_NOT_FOUND"),
    got(st, res),
)
st, res = req(HS1, "POST", f"{ADMIN}/communities/{q(space1)}/closure", {"v": 1})
check(
    "closing needs the admin session",
    (st, res.get("errcode")) == (401, "USIR_ADMIN_SESSION_REQUIRED"),
    got(st, res),
)

said = send(HS2, fred, general1, f"关闭以前 {tag}")
asked_at = time.time_ns() // 1_000_000
st, res = close(HS1, space1, note, told)
closure = res.get("community", {})
left_ms = closure.get("dissolves_ts", 0) - asked_at
check(
    "hs1's operator closes erin's community, which is to be dissolved in seven days",
    st == 200 and closure.get("name") == "关闭检查" and abs(left_ms - 7 * DAY_MS) < 60_000,
    (got(st, res), left_ms),
)
check(
    "it is on hs1's list with the operator's note and what erin is told",
    closing(HS1).get(space1) == closure
    and (closure.get("note"), closure.get("told")) == (note, told),
)
times = {key: closure.get(key) for key in ("closed_ts", "dissolves_ts")}
said_to = why(HS1, erin, space1)
check("erin, who owns it, learns why, and not the note", said_to == (200, times | told), said_to)
said_to = why(HS2, fred, space1), why(HS1, dora, space1)
check(
    "nobody else does, neither fred, who is in it, nor dora of hs1: 404 M_NOT_FOUND",
    said_to == ((404, "M_NOT_FOUND"),) * 2,
    said_to,
)
st, res = writes(HS2, fred, general1, 403)
check("fred can no longer write in its chat channel", st == 403, got(st, res))
st, res = writes(HS1, erin, general1, 403)
check("nor can erin, who owns it", st == 403, got(st, res))
st, res = put_state(HS1, erin, space1, "m.room.name", {"name": "换个名字"})
check("and she can change nothing in it", st == 403, got(st, res))
both = (membership(HS2, fred, space1, fred_id), membership(HS2, fred, general1, fred_id))
check("fred is still in it", both == ("join", "join"), both)
st, shown = visible(HS2, fred, general1, said, f"关闭以前 {tag}")
check("and reads what was said there", (st, shown) == (200, True), (st, shown))
st, res = join(HS2, gina, space1, "hs1.usir.test")
check("nobody new can join it", st == 403, got(st, res))
st, res = preview(HS2, gina, space1, "hs1.usir.test")
check(
    "its preview says on hs2 too when it will be dissolved",
    st == 200 and res.get("dissolves_ts") == closure.get("dissolves_ts"),
    (got(st, res), res.get("dissolves_ts")),
)
check("the directory no longer lists it", found(space1, False) is False, "")
st, res = req(HS1, "GET", f"/_usir/public/v1/listing/{q(space1)}")
check(
    "and hs1 no longer offers it to the directory: 404 USIR_DIRECTORY_NOT_LISTED",
    (st, res.get("errcode")) == (404, "USIR_DIRECTORY_NOT_LISTED"),
    got(st, res),
)

st, res = reopen(HS1, space1)
check("hs1's operator gives it back", st == 200, got(st, res))
st, res = writes(HS2, fred, general1, 200)
check("fred can write in it again", st == 200, got(st, res))
st, res = put_state(HS1, erin, space1, "m.room.name", {"name": "关闭检查"})
check("and erin can change it", st == 200, got(st, res))
check("the directory lists it again", found(space1, True) is True, "")
check("it is off hs1's list", space1 not in closing(HS1))
said_to = why(HS1, erin, space1)
check("and there is nothing to tell erin any more", said_to == (404, "M_NOT_FOUND"), said_to)
st, res = correct(HS1, space1, note, told)
st2, res2 = writes(HS2, fred, general1, 200)
check(
    "writing down why does not close it again: 404 M_NOT_FOUND",
    (st, res.get("errcode"), st2) == (404, "M_NOT_FOUND", 200),
    (got(st, res), got(st2, res2)),
)
st, res = reopen(HS1, space1)
check(
    "and cannot be given back twice: 404 M_NOT_FOUND",
    (st, res.get("errcode")) == (404, "M_NOT_FOUND"),
    got(st, res),
)

st, res = close(HS1, space1, note)
need("close erin's community again", st, res)
times = {key: res["community"][key] for key in ("closed_ts", "dissolves_ts")}
said_to = why(HS1, erin, space1)
check("this time the operator says nothing to erin", said_to == (200, times), said_to)
st, res = correct(HS1, space1, note, {"reason": "spam"})
said_to = why(HS1, erin, space1)
check(
    "and then does, which changes nothing else",
    (st, said_to) == (200, (200, times | {"reason": "spam"})),
    (got(st, res), said_to),
)
check("fred's community on hs2 is not touched", membership(HS2, fred, space2, fred_id) == "join")
st, res = close(HS2, space2)
check("hs2's operator closes fred's community", st == 200, got(st, res))
st, res = writes(HS2, fred, general1, 403)
need("freeze erin's community again", 200 if st == 403 else st, res)
compose("restart", "hs1")
wait_healthy(HS1)
time.sleep(5)
st, res = writes(HS2, fred, general1, 403)
check("it stays frozen when hs1 starts anew", st == 403, got(st, res))

# erin's account is to go. That needs her community dissolved, not only closed.
st, res = admin(HS1, "PUT", f"/accounts/{q(erin_id)}/suspension", {"v": 1})
need("suspend erin", st, res)
said_to = why(HS1, erin, space1)
check("erin can ask why while she is suspended too", said_to[0] == 200, said_to)
end_appeal_period("hs1", erin_id)
st, res = deactivate_erin()
check(
    "erin cannot be deactivated yet: 409 USIR_AUTH_OWNS_COMMUNITIES",
    (st, res.get("errcode")) == (409, "USIR_AUTH_OWNS_COMMUNITIES"),
    got(st, res),
)

# The days are over. Each server sees that within a minute.
end_closure("hs1", space1)
end_closure("hs2", space2)
seen = membership_becomes(HS2, fred, space1, fred_id, "leave", tries=180)
check("then hs1 dissolves it: fred is removed from its space", seen == "leave", seen)
seen = membership_becomes(HS1, erin, space2, erin_id, "leave", tries=60)
check("and hs2 dissolves fred's: erin is removed from it", seen == "leave", seen)
st, res = writes(HS2, fred, general1, 403)
check("fred still cannot write in erin's", st == 403, got(st, res))
check("the directory does not list it", found(space1, False) is False, "")
for _ in range(40):
    before = rooms_of_hs1()
    if before[1] == 1:
        break
    time.sleep(0.5)
check("nobody but the service account is left in its space", before[1] == 1, before)
# As it starts, hs1 goes through its communities and puts right what is missing.
compose("restart", "hs1")
wait_healthy(HS1)
time.sleep(5)
after = rooms_of_hs1()
# The rooms of communities that other tests dissolved may go in between.
check(
    "and does not build it again when it starts anew",
    after[0] <= before[0] and after[1] == before[1],
    (before, after),
)
for _ in range(40):  # 410 as long as hs1 is not through with it
    st, res = close(HS1, space1)
    if st != 410:
        break
    time.sleep(0.5)
check(
    "a dissolved community cannot be closed again: 404 USIR_COMMUNITY_NOT_FOUND",
    (st, res.get("errcode")) == (404, "USIR_COMMUNITY_NOT_FOUND"),
    got(st, res),
)
st, res = reopen(HS1, space1)
check(
    "nor given back: 404 M_NOT_FOUND",
    (st, res.get("errcode")) == (404, "M_NOT_FOUND"),
    got(st, res),
)
check("both servers have it off their lists", not {space1, space2} & {*closing(HS1), *closing(HS2)})
st, res = deactivate_erin()
check(
    "erin, who owned it, can now be deactivated",
    st == 200 and res.get("account", {}).get("state") == "deactivated",
    got(st, res),
)

hana, hana_id = login(HS1, f"hana{tag}")
shared, shared_general = community(HS1, hana, "恢复检查")
alone, alone_general = community(HS1, hana, "恢复检查，没有别人")
for room in (shared, shared_general):
    st, res = join(HS2, fred, room, "hs1.usir.test")
    need("have fred join one of hana's communities", st, res)
for space, general, base, token in (
    (shared, shared_general, HS2, fred),
    (alone, alone_general, HS1, hana),
):
    st, res = close(HS1, space, note)
    need("close it", st, res)
    st, res = writes(base, token, general, 403)
    need("freeze it", 200 if st == 403 else st, res)
    closed_earlier("hs1", space, 7 * DAY_MS - 60_000)
harness.back_up(harness.HS1)
for space, general, base, token in (
    (shared, shared_general, HS2, fred),
    (alone, alone_general, HS1, hana),
):
    st, res = reopen(HS1, space)
    need("give it back", st, res)
    st, res = writes(base, token, general, 200)
    need("write in it again", st, res)
asked_at = time.time_ns() // 1_000_000
harness.bring_back(harness.HS1)
again = closing(HS1).get(alone, {})
left_ms = again.get("dissolves_ts", 0) - asked_at
check(
    "hs1 goes back to a backup from before two closings were taken back: their days count anew",
    0 <= left_ms - 7 * DAY_MS < 300_000,
    left_ms,
)
for _ in range(180):  # the first look is a minute after the start
    if shared not in (listed := closing(HS1)):
        break
    time.sleep(1)
check("it learns from hs2 that one of them was given back", shared not in listed)
st, res = writes(HS2, fred, shared_general, 200)
check("fred can write in that one", st == 200, got(st, res))
st, res = writes(HS1, hana, shared_general, 200)
check("and so can hana, who owns it", st == 200, got(st, res))
st, res = writes(HS1, hana, alone_general, 403)
seen = membership(HS1, hana, alone, hana_id)
check("the other one is frozen, and not dissolved", (st, seen) == (403, "join"), (st, seen))
for _ in range(60):  # hs1 goes through the two in no order that this script knows
    st, res = preview(HS1, hana, alone, "hs1.usir.test")
    if res.get("dissolves_ts") == again.get("dissolves_ts"):
        break
    time.sleep(1)
check(
    "it says when it will be dissolved",
    st == 200 and res.get("dissolves_ts") == again.get("dissolves_ts"),
    (got(st, res), res.get("dissolves_ts")),
)
st, res = reopen(HS1, alone)
check("hs1's operator gives it back once more", st == 200, got(st, res))
st, res = writes(HS1, hana, alone_general, 200)
check("and hana can write in it", st == 200, got(st, res))

out = logs("hs1", started)
check(
    "hs1's log has the closures and that it was given back",
    out.count(f"community.close {space1}") == 2 and out.count(f"community.reopen {space1}") == 1,
)
check(
    "hs1's log has neither the operator's note nor what erin was told",
    f"community.tell {space1}" in out
    and note not in out
    and told["message"].split("\n")[1] not in out,
)

sys.exit(results.finish())
