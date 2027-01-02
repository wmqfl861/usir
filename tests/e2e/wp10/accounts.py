# SPDX-License-Identifier: AGPL-3.0-only
"""Suspending, restoring and deactivating accounts on hs1 through its admin API (AC12).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/accounts.py

Uses only the standard library. hs1 restarts once at the start, so that it runs the
module code of this checkout. The admin session comes from a one-time login link;
neither is printed. Every account is new (a timestamp in the name). The appeal period lasts
a week at least, so for the second half this ends it in the database; carol is restored
however the run ends, dave stays deactivated (that cannot be undone).

carol is suspended and restored; while suspended, Synapse refuses her messages, the
module refuses her a new community, removing dave from her room and uploading a file, and
she can still read and redact her own message. She can ask since when and until when, and
reads what the operator wrote to her, but not the operator's note. Once she owns a
community she cannot be deactivated. dave is deactivated once the appeal period is over.
Neither the note nor what she is told reaches hs1's log.
"""

import atexit
import sys
import time

from devenv import (
    ADMIN,
    HS1,
    Results,
    admin_session,
    compose,
    end_appeal_period,
    log_time,
    login,
    logs,
    need,
    q,
    req,
    send,
    unique_word,
    wait_healthy,
)

APPEAL = "governance.appeal_period_days"

results = Results()
check = results.check
started = log_time()

compose("restart", "hs1")
wait_healthy(HS1)
cookie = admin_session("hs1", HS1)


def admin(method, path, body=None):
    return req(HS1, method, ADMIN + path, body, cookie=cookie)


def account(user):
    st, res = admin("GET", f"/accounts/{q(user)}")
    return res.get("account", {}) if st == 200 else {"http": st, "errcode": res.get("errcode")}


def suspension(user, note=None, told=None):
    body = {"v": 1} if note is None else {"v": 1, "note": note}
    if told is not None:
        body["told"] = told
    return admin("PUT", f"/accounts/{q(user)}/suspension", body)


def standing(token):
    """What the account's own app learns."""
    return req(HS1, "GET", "/_usir/client/v1/account/standing", token=token)


def restore(user):
    return admin("DELETE", f"/accounts/{q(user)}/suspension")


def deactivation(user, confirm):
    return admin("POST", f"/accounts/{q(user)}/deactivation", {"v": 1, "confirm_user_id": confirm})


def listed(state):
    st, res = admin("GET", f"/accounts?state={state}")
    return [item["user_id"] for item in res.get("items", [])] if st == 200 else []


def message(token, room, body):
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/t{time.time_ns()}"
    return req(HS1, "PUT", path, {"msgtype": "m.text", "body": body}, token)


def new_community(token):
    body = {"v": 1, "name": "封停检查", "join_mode": "open"}
    return req(HS1, "POST", "/_usir/client/v1/communities", body, token)


def remove(token, room, user):
    body = {"user_id": user}
    return req(HS1, "POST", f"/_matrix/client/v3/rooms/{q(room)}/kick", body, token)


def upload(token):
    return req(HS1, "POST", "/_matrix/media/v3/upload", {"a file": "of 20 bytes"}, token)


def got(st, res):
    return f"http {st} {res.get('errcode')}"


stamp = time.time_ns()
carol_token, carol = login(HS1, f"banc{stamp}")
dave_token, dave = login(HS1, f"band{stamp}")
atexit.register(restore, carol)
note = unique_word()
told = {"reason": "spam", "message": f"发广告。\n{unique_word()}"}

st, created = req(
    HS1, "POST", "/_matrix/client/v3/createRoom", {"preset": "public_chat"}, carol_token
)
need("create room", st, created)
room = created["room_id"]
st, res = req(HS1, "POST", f"/_matrix/client/v3/rooms/{q(room)}/join", {}, dave_token)
need("dave joins carol's room", st, res)
first = send(HS1, carol_token, room, "before the suspension")
st, res = upload(carol_token)
need("upload a picture", st, res)
seen = {"name": f"小红 {stamp}", "avatar": res["content_uri"]}
for key, value in {"displayname": seen["name"], "avatar_url": seen["avatar"]}.items():
    path = f"/_matrix/client/v3/profile/{q(carol)}/{key}"
    st, res = req(HS1, "PUT", path, {key: value}, carol_token)
    need(f"carol sets {key}", st, res)

before = account(carol)
check(
    "carol is active, in the standard tier",
    before.get("state") == "active" and before.get("tier") == "standard",
    before,
)
check(
    "the operator sees the name and the picture that she chose",
    {key: before.get(key) for key in seen} == seen,
    before,
)

# -- suspension ----------------------------------------------------------------------
st, res = standing(carol_token)
check("carol's app hears of no suspension", (st, res) == (200, {"v": 1}), got(st, res))
st, res = suspension(carol, note, told)
suspended = res.get("account", {})
check(
    "the operator suspends carol; the appeal period starts",
    st == 200
    and suspended.get("state") == "suspended"
    and suspended.get("appeal_until_ts", 0) > suspended.get("suspended_ts", 0) > 0,
    got(st, res),
)
st, res = message(carol_token, room, "during the suspension")
check(
    "Synapse refuses carol's messages: 403 M_USER_SUSPENDED",
    (st, res.get("errcode")) == (403, "M_USER_SUSPENDED"),
    got(st, res),
)
st, res = new_community(carol_token)
check(
    "the module refuses carol's new community: 403 M_USER_SUSPENDED",
    (st, res.get("errcode")) == (403, "M_USER_SUSPENDED"),
    got(st, res),
)
st, res = remove(carol_token, room, dave)
check(
    "nor can carol remove dave from her room: 403 M_USER_SUSPENDED",
    (st, res.get("errcode")) == (403, "M_USER_SUSPENDED"),
    got(st, res),
)
st, res = upload(carol_token)
check(
    "nor upload a file: 403 M_USER_SUSPENDED",
    (st, res.get("errcode")) == (403, "M_USER_SUSPENDED"),
    got(st, res),
)
path = f"/_matrix/client/v3/rooms/{q(room)}/messages?dir=b&limit=5"
st, res = req(HS1, "GET", path, token=carol_token)
check("carol can still read her room", st == 200, got(st, res))
path = f"/_matrix/client/v3/rooms/{q(room)}/redact/{q(first)}/r{time.time_ns()}"
st, res = req(HS1, "PUT", path, {}, carol_token)
check("carol can still redact her own message", st == 200, got(st, res))
times = {"since_ts": "suspended_ts", "appeal_until_ts": "appeal_until_ts"}
times = {name: suspended.get(of) for name, of in times.items()}
st, res = standing(carol_token)
check(
    "her app hears since when, until when and what the operator wrote to her, and no note",
    (st, res) == (200, {"v": 1, "suspension": {**times, **told}}),
    got(st, res),
)
st, res = suspension(carol, note, {"reason": "scam"})
need("change what carol is told", st, res)
st, res = standing(carol_token)
check(
    "changed, her app hears the new reason alone, and the same times",
    (st, res) == (200, {"v": 1, "suspension": {**times, "reason": "scam"}}),
    got(st, res),
)
check("carol is on the list of suspended accounts", carol in listed("suspended"))
st, res = deactivation(carol, carol)
check(
    "deactivation is refused during the appeal period: 409 USIR_GOVERNANCE_APPEAL_PERIOD",
    (st, res.get("errcode")) == (409, "USIR_GOVERNANCE_APPEAL_PERIOD")
    and res.get("appeal_until_ts") == suspended.get("appeal_until_ts"),
    got(st, res),
)

# -- restoring -----------------------------------------------------------------------
st, res = restore(carol)
check(
    "the operator lifts the suspension",
    st == 200 and res.get("account", {}).get("state") == "active",
    got(st, res),
)
st, res = message(carol_token, room, "after the suspension")
check("carol can send again", st == 200, got(st, res))
st, res = standing(carol_token)
check("and her app hears of no suspension", (st, res) == (200, {"v": 1}), got(st, res))
st, res = upload(carol_token)
check("carol can upload again", st == 200, got(st, res))
st, res = remove(carol_token, room, dave)
check("carol can remove dave again", st == 200, got(st, res))
st, res = new_community(carol_token)
check("carol can create a community again", st == 200, got(st, res))
check("carol is off the list of suspended accounts", carol not in listed("suspended"))
st, res = restore(carol)
check(
    "lifting it twice: 409 USIR_GOVERNANCE_NOT_SUSPENDED",
    (st, res.get("errcode")) == (409, "USIR_GOVERNANCE_NOT_SUSPENDED"),
    got(st, res),
)

# -- deactivation, once the appeal period is over ----------------------------------------
st, res = admin("PATCH", "/config", {"v": 1, "values": {APPEAL: 0}})
check(
    "the back end cannot make the appeal period shorter than a week: 400 M_INVALID_PARAM",
    (st, res.get("errcode")) == (400, "M_INVALID_PARAM"),
    got(st, res),
)
st, res = suspension(carol)
need("suspend carol again", st, res)
end_appeal_period("hs1", carol)
st, res = deactivation(carol, carol)
check(
    "an account that owns a community is not deactivated: 409 USIR_AUTH_OWNS_COMMUNITIES",
    (st, res.get("errcode")) == (409, "USIR_AUTH_OWNS_COMMUNITIES"),
    got(st, res),
)
check("carol stays suspended", account(carol).get("state") == "suspended")
st, res = restore(carol)
need("restore carol", st, res)

st, res = suspension(dave, note)
need("suspend dave", st, res)
end_appeal_period("hs1", dave)
st, res = deactivation(dave, carol)
check(
    "deactivation must repeat the account ID: 400 M_INVALID_PARAM",
    (st, res.get("errcode")) == (400, "M_INVALID_PARAM"),
    got(st, res),
)
st, res = deactivation(dave, dave)
done = res.get("account", {})
check(
    "the operator deactivates dave once the appeal period is over",
    st == 200 and done.get("state") == "deactivated" and done.get("deactivated_ts", 0) > 0,
    got(st, res),
)
st, res = req(HS1, "GET", "/_matrix/client/v3/account/whoami", token=dave_token)
# As on a phone that the account has left: the app tells the two apart by what it knew before.
check(
    "dave's phone is logged out for good, and does not hear why: 401 M_UNKNOWN_TOKEN",
    (st, res.get("errcode"), res.get("soft_logout", False)) == (401, "M_UNKNOWN_TOKEN", False),
    got(st, res),
)
st, res = suspension(dave)
check("a deactivated account cannot be suspended again: 404", st == 404, got(st, res))
st, res = restore(dave)
check("nor restored: 404", st == 404, got(st, res))
check("dave is on the list of deactivated accounts", dave in listed("deactivated"))
check("dave's account shows the deactivation", account(dave) == done)

st, res = admin("GET", f"/accounts/{q('@someone:hs2.usir.test')}")
check(
    "hs2's accounts are not handled on hs1: 409 USIR_GOVERNANCE_NOT_LOCAL",
    (st, res.get("errcode")) == (409, "USIR_GOVERNANCE_NOT_LOCAL"),
    got(st, res),
)

out = logs("hs1", started)
check(
    "hs1's log has the actions",
    f"account.suspend {carol}" in out
    and f"account.tell {carol}" in out
    and f"account.deactivate {dave}" in out,
)
check(
    "hs1's log has neither the operator's note nor what carol was told",
    note not in out and told["message"].split("\n")[1] not in out,
)

sys.exit(results.finish())
