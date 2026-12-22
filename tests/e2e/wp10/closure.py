# SPDX-License-Identifier: AGPL-3.0-only
"""Closing communities through the admin APIs of hs1 and hs2 (AC12).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/closure.py

Uses only the standard library. hs1 and hs2 restart once at the start, so that they
run the module code of this checkout, and hs1 again after a closure. The admin sessions
come from one-time login links; neither is printed. Every account is new (a timestamp in
the name). hs1's appeal period is set to 0 near the end and put back however the run ends.

erin is on hs1 and fred on hs2. erin's community on hs1 has fred in its chat channel and
is listed in the directory; fred's community on hs2 has erin in its space. hs1 cannot
close fred's community, only hs2 can. Once hs1 closes erin's, fred is removed from its
space and can no longer write in its channel, the directory no longer lists it, hs1 does
not build it again, also not when it starts anew, it cannot be closed twice, and erin, who
owned it, can be deactivated. That hs1 deletes the channels ten minutes later, and the
space after days, is checked in compressed time (tests/e2e/wp2/test_retention.py).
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
    community,
    compose,
    join,
    login,
    logs,
    membership,
    membership_becomes,
    need,
    psql,
    put_state,
    q,
    req,
    unique_word,
    wait_healthy,
)

APPEAL = "governance.appeal_period_days"
LISTING = "org.usir.community.listing"

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
cookies = {HS1: admin_session("hs1", HS1), HS2: admin_session("hs2", HS2)}


def admin(base, method, path, body=None):
    return req(base, method, ADMIN + path, body, cookie=cookies[base])


def close(base, space, note=None):
    body = {"v": 1} if note is None else {"v": 1, "note": note}
    return admin(base, "POST", f"/communities/{q(space)}/closure", body)


def set_appeal(days):
    st, res = admin(HS1, "PATCH", "/config", {"v": 1, "values": {APPEAL: days}})
    need("appeal period", st, res)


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


def refused_to_write(base, token, room, tries=20):
    """What the server answers to a message, once it takes none (403) or after ten seconds."""
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/"
    for _ in range(tries):
        message = {"msgtype": "m.text", "body": "还有人吗"}
        st, res = req(base, "PUT", f"{path}t{time.time_ns()}", message, token)
        if st == 403:
            break
        time.sleep(0.5)
    return st, res


def rooms_of_hs1():
    """How many rooms hs1 has, and how many are in the space of erin's community."""
    joined = "type = 'm.room.member' AND membership = 'join'"
    counts = (
        "SELECT (SELECT count(*) FROM rooms), (SELECT count(*) FROM current_state_events"  # noqa: S608
        f" WHERE room_id = '{space1}' AND {joined})"
    )
    found = re.search(r"(\d+) *\| *(\d+)", psql("hs1-db", "synapse", "synapse", counts))
    return int(found[1]), int(found[2])


st, config = admin(HS1, "GET", "/config")
need("config", st, config)
atexit.register(set_appeal, config["values"][APPEAL]["value"])

tag = str(time.time_ns())
erin, erin_id = login(HS1, f"erin{tag}")
fred, fred_id = login(HS2, f"fred{tag}")
note, word = unique_word(), unique_word()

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

st, res = close(HS1, space1, note)
check("hs1's operator closes erin's community", st == 200, got(st, res))
seen = membership_becomes(HS2, fred, space1, fred_id, "leave")
check("fred is removed from its space", seen == "leave", seen)
st, res = refused_to_write(HS2, fred, general1)
check("fred can no longer write in its chat channel", st == 403, got(st, res))
check("the directory no longer lists it", found(space1, False) is False, "")
st, res = req(HS1, "GET", f"/_usir/public/v1/listing/{q(space1)}")
check(
    "and hs1 no longer offers it to the directory: 404 USIR_DIRECTORY_NOT_LISTED",
    (st, res.get("errcode")) == (404, "USIR_DIRECTORY_NOT_LISTED"),
    got(st, res),
)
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
st, res = close(HS1, space1)
check(
    "a closed community cannot be closed again: 404 USIR_COMMUNITY_NOT_FOUND",
    (st, res.get("errcode")) == (404, "USIR_COMMUNITY_NOT_FOUND"),
    got(st, res),
)
check("fred's community on hs2 is not touched", membership(HS2, fred, space2, fred_id) == "join")

st, res = close(HS2, space2)
check("hs2's operator closes fred's community", st == 200, got(st, res))
seen = membership_becomes(HS1, erin, space2, erin_id, "leave")
check("erin is removed from it", seen == "leave", seen)

# erin owned a community; once it is closed she can be banned like anyone else.
set_appeal(0)
st, res = admin(HS1, "PUT", f"/accounts/{q(erin_id)}/suspension", {"v": 1})
need("suspend erin", st, res)
st, res = admin(
    HS1, "POST", f"/accounts/{q(erin_id)}/deactivation", {"v": 1, "confirm_user_id": erin_id}
)
check(
    "erin, whose community was closed, can be deactivated",
    st == 200 and res.get("account", {}).get("state") == "deactivated",
    got(st, res),
)

out = logs("hs1", started)
check("hs1's log has the closure", f"community.close {space1}" in out)
check("hs1's log never has the operator's note", note not in out)

sys.exit(results.finish())
