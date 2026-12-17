# SPDX-License-Identifier: AGPL-3.0-only
"""The operator's announcements on the dev environment's hs1 (R01-09): the admin API,
server_info, the limits on PostgreSQL, the governance log and a restart.

    tools/dev/env.sh up
    python3 tests/e2e/wp10/announcements.py

Uses only the standard library. The admin API is called with a session from a one-time
login link; server_info is read as every app reads it, without logging in. hs1 restarts
once, to show the announcements are read back from its database. Announcements already
on hs1 stay and count towards the limits; the run stops at once if they leave too
little room. Every announcement this run publishes is taken down again however it ends.
Never prints a response body, the link or the cookie.
"""

import atexit
import datetime
import json
import re

from devenv import (
    ADMIN,
    HS1,
    Results,
    admin_session,
    compose,
    logs,
    need,
    psql,
    req,
    unique_word,
    wait_healthy,
)

MAX_COUNT = 10
MAX_BYTES = 65_536
ID = re.compile(r"[A-Za-z0-9_-]{22}")

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
session = {"cookie": admin_session("hs1", HS1)}
mine: list[str] = []


def admin(method, path, body=None, cookie=None):
    return req(HS1, method, ADMIN + path, body, cookie=cookie or session["cookie"])


def published():
    """server_info.announcements, as an app reads it before login."""
    st, info = req(HS1, "GET", "/_usir/client/v1/server_info")
    need("server_info", st, info)
    return info["announcements"]


def publish(body, **fields):
    st, res = admin("POST", "/announcements", {"v": 1, "body": body, **fields})
    if st == 200:
        mine.append(res["announcement"]["id"])
    return st, res


def take_down(announcement_id):
    st, res = admin("DELETE", f"/announcements/{announcement_id}")
    if st == 200:
        mine.remove(announcement_id)
    return st, res


def size(items):
    return len(json.dumps(items, ensure_ascii=False, separators=(",", ":")).encode())


@atexit.register
def clean_up():
    for announcement_id in list(mine):
        take_down(announcement_id)
    req(HS1, "DELETE", ADMIN + "/session", cookie=session["cookie"])


before = published()
st, listed = admin("GET", "/announcements")
need("list announcements", st, listed)
check(
    "the admin API lists what server_info carries, in the same order",
    [a["id"] for a in listed["items"]] == [a["id"] for a in before],
)
if len(before) > 3 or size(before) > 4_000:
    raise SystemExit("set-up step failed: hs1 has announcements that leave too little room")

word = unique_word()
title = f"停止服务的通知 {word}"
body = f"{word}\n" + "停" * (10_000 - len(word) - 1)
st, res = publish(body, title=title, lang="zh-Hans")
first = res.get("announcement", {})
shown = next((a for a in published() if a["id"] == first.get("id")), None)
check(
    "an announcement of 10 000 characters (about 30 000 bytes) is in server_info at once",
    st == 200
    and ID.fullmatch(first.get("id", "")) is not None
    and shown
    == {"id": first["id"], "ts": first["ts"], "title": title, "body": body, "lang": "zh-Hans"},
    f"http {st} {res.get('errcode', '')}",
)

count = len(published())
for refused, errcode in (("停" * 10_001, "M_INVALID_PARAM"), (" \n\t", "M_INVALID_PARAM")):
    st, res = publish(refused)
    check(
        f"a body of {len(refused)} characters is refused with 400 {errcode}",
        (st, res.get("errcode")) == (400, errcode) and len(published()) == count,
        f"http {st} {res.get('errcode', '')}",
    )

small = []
while len(published()) < MAX_COUNT:
    st, res = publish(f"第 {len(small) + 1} 条 {word}")
    need("publish a small one", st, res)
    small.append(res["announcement"]["id"])
listing = published()
st, res = publish(f"多出来的一条 {word}")
check(
    f"with {MAX_COUNT} announcements one more is refused with 413, and nothing changes",
    (st, res.get("errcode")) == (413, "M_TOO_LARGE") and published() == listing,
    f"http {st} {res.get('errcode', '')}",
)
for announcement_id in small:
    need("take a small one down", *take_down(announcement_id))

st, res = publish("止" * 10_000)
need("publish a second big one", st, res)
listing = published()
st, res = publish("务" * 10_000)
check(
    f"together past {MAX_BYTES} bytes ({size(listing)} now), another big one is refused",
    (st, res.get("errcode")) == (413, "M_TOO_LARGE") and published() == listing,
    f"http {st} {res.get('errcode', '')}",
)
need("take the second big one down", *take_down(mine[-1]))

st, res = admin("PUT", f"/announcements/{first['id']}", {"v": 1, "body": f"改过的通知 {word}"})
changed = res.get("announcement", {})
now = published()
check(
    "a change replaces the announcement, moves it to the top and gives it a later ts",
    st == 200
    and now[0] == {"id": first["id"], "ts": changed.get("ts"), "body": f"改过的通知 {word}"}
    and changed.get("ts", 0) > first["ts"],
    f"http {st} {res.get('errcode', '')}",
)

unknown = "A" * 22
checks = [
    (admin("PUT", f"/announcements/{unknown}", {"v": 1, "body": "x"}), 404, "M_NOT_FOUND"),
    (admin("DELETE", f"/announcements/{unknown}"), 404, "M_NOT_FOUND"),
    (admin("DELETE", "/announcements/not-an-id"), 400, "M_INVALID_PARAM"),
    (
        req(HS1, "POST", ADMIN + "/announcements", {"v": 1, "body": "x"}),
        401,
        "USIR_ADMIN_SESSION_REQUIRED",
    ),
]
check(
    "unknown ids answer 404, malformed ones 400, and without a session 401",
    all((st, res.get("errcode")) == (want, errcode) for (st, res), want, errcode in checks),
    [(st, res.get("errcode")) for (st, res), _, _ in checks],
)

compose("restart", "hs1")
wait_healthy(HS1)
if admin("GET", "/announcements")[0] == 401:
    session["cookie"] = admin_session("hs1", HS1)
check(
    "after a restart hs1 still carries the announcement, as it was changed",
    next((a for a in published() if a["id"] == first["id"]), None) == now[0],
)

need("take the announcement down", *take_down(first["id"]))
check(
    "taken down, it is gone from server_info",
    all(a["id"] != first["id"] for a in published()),
)

if ID.fullmatch(first["id"]) is None:  # the ID goes into SQL below
    raise SystemExit("set-up step failed: the announcement has no valid ID")
actions = (
    "SELECT string_agg(action || ' ' || (note IS NULL)::text, ',' ORDER BY action_id)"  # noqa: S608
    f" FROM usir_governance_actions WHERE target = '{first['id']}'"
)
rows = psql("hs1-db", "synapse", "synapse", actions)
check(
    "the governance log records publishing, the change and taking down, without a note",
    "announcement.publish true,announcement.update true,announcement.delete true" in rows,
)

log = logs("hs1", started)
check(
    "hs1's log names the announcement but has neither its title nor its body",
    first["id"] in log and word not in log and "停停停" not in log,
)

raise SystemExit(results.finish())
