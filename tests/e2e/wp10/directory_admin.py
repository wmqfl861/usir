# SPDX-License-Identifier: AGPL-3.0-only
"""The directory's admin API in the dev environment (AC11, R10-08, R03-15).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/directory_admin.py

hs2 plays the official server: the directory trusts only the assertions that hs2's
module signs (server/deploy/dev/README.md). An operator of hs2 gets an assertion with
the backend session and uses it on the directory, the way the backend's pages do: takes
alice's listed community on hs1 down and restores it, holds it for review with a
keyword and approves it, refuses hs1 as a whole and lets it back, replaces the
categories, and resolves and reopens alice's report of the community. hs1 tells alice and
its own operators that the directory took the community down. hs1 signs
assertions too, but the directory refuses them, and forged or missing ones. Afterwards
the directory's record of operator actions names the assertion's session and no
account, hs2's governance log links that session to the operator, and no log holds a
note or an assertion. The keywords, the refused servers and the categories are put
back as they were.
"""

import atexit
import base64
import json
import sys
import time
import urllib.error
import urllib.request

from devenv import (
    ADMIN,
    DIRECTORY,
    HS1,
    HS2,
    Results,
    admin_session,
    directory_said,
    log_time,
    login,
    logs,
    need,
    psql,
    put_state,
    q,
    req,
    unique_word,
)

LISTING = "org.usir.community.listing"
ONE, TWO = "hs1.usir.test", "hs2.usir.test"
BACKEND = "http://127.0.0.1:8009"  # hs2's public_baseurl: the backend's origin
results = Results()
check = results.check
started = log_time()
tag = str(int(time.time()))
word = unique_word()
notes = [f"备注甲 {tag}", f"备注乙 {tag}", f"备注丙 {tag}"]
# What an assertion says (governance/assertions.py): no field for the operator's account.
CLAIMS = {
    "v",
    "ctx",
    "issuer",
    "audience",
    "session_id",
    "key_id",
    "issued_ts",
    "expires_ts",
    "sig",
}
# What the directory records for this run's changes, in order (server/directory/src/admin.rs).
RECORDED = [
    "listing.remove",
    "listing.tell",
    "listing.tell",
    "listing.restore",
    "keywords.set",
    "listing.approve",
    "keywords.set",
    "rejected_server.add",
    "rejected_server.remove",
    "categories.set",
    "categories.set",
    "report.resolve",
    "report.reopen",
]


def assertion(base, cookie):
    """An assertion from the server's module for this backend session."""
    return req(base, "POST", f"{ADMIN}/directory_assertion", {"v": 1}, cookie=cookie)


def admin(method, path, token, body=None):
    """The directory's admin API with an assertion as the bearer token."""
    return req(DIRECTORY, method, f"/admin/v1{path}", body, token)


def put_back(path, body):
    """At exit, with a new assertion: the first one lasts 5 minutes."""
    st, issued = assertion(HS2, cookie)
    token = issued.get("assertion", "") if st == 200 else ""
    _, now = admin("GET", path, token)
    if "version" in now:
        body = {**body, "version": now["version"]}
    admin("PUT", path, token, body)


def preflight(origin, method):
    """A browser's CORS preflight; the answer's Access-Control-* headers."""
    r = urllib.request.Request(  # noqa: S310
        f"{DIRECTORY}/admin/v1/listings",
        method="OPTIONS",
        headers={
            "Origin": origin,
            "Access-Control-Request-Method": method,
            "Access-Control-Request-Headers": "authorization, content-type",
        },
    )
    try:
        with urllib.request.urlopen(r, timeout=30) as resp:  # noqa: S310
            headers = resp.headers
    except urllib.error.HTTPError as e:
        headers = e.headers
    return {k.lower(): v for k, v in headers.items() if k.lower().startswith("access-control-")}


def search(token):
    st, res = req(HS1, "POST", "/_usir/client/v1/directory/search", {"v": 1, "q": word}, token)
    return [c.get("space_id") for c in res.get("items", [])] if st == 200 else []


def findable(token, space_id, want, tries=60):
    """Whether a search through hs1 finds the community, once it does (or no longer does)."""
    for _ in range(tries):
        if (space_id in search(token)) == want:
            return want
        time.sleep(0.5)
    return not want


def entry(token, space_id, statuses=None):
    """The directory's entry of the community, from the admin API's list."""
    path = "/listings" + (f"?status={statuses}" if statuses else "")
    st, page = admin("GET", path, token)
    found = [e for e in page.get("items", []) if e.get("space_id") == space_id] if st == 200 else []
    return found[0] if found else None


def not_taken(cookie):
    """What hs1's own backend lists of its communities that the directory has not got."""
    found, cursor = {}, ""
    while cursor is not None:
        path = f"{ADMIN}/listed_communities?problems=true{cursor}"
        st, page = req(HS1, "GET", path, cookie=cookie)
        need("read hs1's listed communities", st, page)
        found.update({c["space_id"]: c for c in page["items"]})
        cursor = f"&cursor={q(page['next_cursor'])}" if "next_cursor" in page else None
    return found


def status_becomes(token, space_id, want, tries=60):
    seen = None
    for _ in range(tries):
        found = entry(token, space_id)
        seen = found.get("status") if found else None
        if seen == want:
            break
        time.sleep(0.5)
    return seen


def tampered(token):
    """The same assertion with one bit of its signature flipped."""
    padded = token + "=" * (-len(token) % 4)
    obj = json.loads(base64.urlsafe_b64decode(padded))
    sig = bytearray(base64.urlsafe_b64decode(obj["sig"] + "=="))
    sig[0] ^= 1
    obj["sig"] = base64.urlsafe_b64encode(bytes(sig)).decode().rstrip("=")
    body = json.dumps(obj, separators=(",", ":"), sort_keys=True).encode()
    return base64.urlsafe_b64encode(body).decode().rstrip("=")


def claims(token):
    return json.loads(base64.urlsafe_b64decode(token + "=" * (-len(token) % 4)))


# ---------------------------------------------------------------------------
# Set-up: alice lists a community on hs1.

alice, alice_id = login(HS1, f"alice{tag}")
st, created = req(
    HS1,
    "POST",
    "/_usir/client/v1/communities",
    {"v": 1, "name": "目录管理检查", "description": f"运营者的检查 {word}", "join_mode": "open"},
    alice,
)
need("create the community", st, created)
space = created["space_id"]
listing = {"v": 1, "listed": True, "category": "games", "tags": ["检查"], "lang": "zh-Hans"}
st, res = put_state(HS1, alice, space, LISTING, listing)
need("list the community", st, res)
atexit.register(put_state, HS1, alice, space, LISTING, {"v": 1, "listed": False})
need("the directory lists it", 200 if findable(alice, space, True) else 0, {})

# ---------------------------------------------------------------------------
# AC11: the directory takes only the official server's assertions.

cookie = admin_session("hs2", HS2)
st, issued = assertion(HS2, cookie)
token = issued.get("assertion", "") if st == 200 else ""
now_ms = int(time.time() * 1000)
check(
    "hs2's module signs an assertion for its backend session, good for 5 minutes",
    st == 200 and token and now_ms < issued.get("expires_ts", 0) <= now_ms + 5 * 60_000 + 5_000,
    (st, issued.get("errcode")),
)
session_id = claims(token).get("session_id", "") if token else ""
check(
    "the assertion names hs2 and the directory, and no account",
    token
    and claims(token).get("issuer") == TWO
    and claims(token).get("audience") == "directory"
    and len(session_id) == 22
    and set(claims(token)) == CLAIMS,
    sorted(claims(token)) if token else "",
)
st, checked = admin("GET", "/session", token)
check(
    "the directory accepts hs2's assertion",
    st == 200 and checked.get("assertion", {}).get("session_id") == session_id,
    (st, checked.get("errcode")),
)
st2, again = assertion(HS2, cookie)
check(
    "the same backend session gets the same session_id again",
    st2 == 200 and claims(again.get("assertion", "e30")).get("session_id") == session_id,
    st2,
)
st, res = req(HS2, "POST", f"{ADMIN}/directory_assertion", {"v": 1})
check(
    "without a backend session hs2 signs nothing",
    st == 401 and res.get("errcode") == "USIR_ADMIN_SESSION_REQUIRED",
    (st, res.get("errcode")),
)

hs1_cookie = admin_session("hs1", HS1)
st, hs1_issued = assertion(HS1, hs1_cookie)
hs1_token = hs1_issued.get("assertion", "") if st == 200 else ""
st2, res2 = admin("GET", "/listings", hs1_token)
check(
    "hs1 signs assertions too, but the directory refuses them",
    st == 200
    and hs1_token
    and st2 == 401
    and res2.get("errcode") == "USIR_DIRECTORY_ASSERTION_INVALID",
    (st, st2, res2.get("errcode")),
)
st, res = admin("GET", "/listings", tampered(token))
check(
    "an assertion with a changed signature is refused",
    st == 401 and res.get("errcode") == "USIR_DIRECTORY_ASSERTION_INVALID",
    (st, res.get("errcode")),
)
st, res = admin("GET", "/listings", None)
check("no assertion, no admin API", st == 401, (st, res.get("errcode")))
st, res = admin("PATCH", f"/listings/{ONE}/{q(space)}", hs1_token, {"v": 1, "listed": False})
check(
    "hs1's assertion cannot take a community down",
    st == 401 and entry(token, space).get("status") == "listed",
    (st, res.get("errcode")),
)

allowed = preflight(BACKEND, "PATCH")
other = preflight(HS1, "PATCH")
check(
    "a browser may call it from hs2's backend, with the assertion and no cookies",
    allowed.get("access-control-allow-origin") == BACKEND
    and "authorization" in allowed.get("access-control-allow-headers", "").lower()
    and "access-control-allow-credentials" not in allowed,
    allowed,
)
check(
    "and from no other origin",
    "access-control-allow-origin" not in other,
    other,
)

# ---------------------------------------------------------------------------
# R10-08: the project can take a community down at any time, and restore it.

found = entry(token, space)
check(
    "the admin API lists alice's community, from hs1",
    found is not None
    and found.get("server_name") == ONE
    and found.get("status") == "listed"
    and found.get("card", {}).get("name") == "目录管理检查",
    found,
)
path = f"/listings/{ONE}/{q(space)}"
told = {"reason": "scam", "message": f"有人在里面卖账号 {tag}"}
down = {"v": 1, "listed": False, "note": notes[0], "told": told}
st, res = admin("PATCH", path, token, down)
check(
    "the operator takes it down, with a note and with words to its owner",
    st == 200
    and (res.get("status"), res.get("note"), res.get("told")) == ("removed", notes[0], told)
    and "heard_ts" not in res,
    (st, res.get("errcode")),
)
removed_ts = res.get("status_ts")
check("searches no longer find it", findable(alice, space, False) is False, word)
st, res = put_state(HS1, alice, space, "m.room.topic", {"topic": f"改了简介 {word}"})
time.sleep(5)
check(
    "alice's next change does not bring it back",
    st == 200 and entry(token, space).get("status") == "removed" and space not in search(alice),
    st,
)
said = directory_said(HS1, alice, space, "refused")
removal = {"removed_ts": removed_ts, **told}
check(
    "hs1 tells alice that the directory's operators took it down, and what they wrote",
    (said.get("state"), said.get("reason"), said.get("removal")) == ("refused", "removed", removal)
    and said.get("directory") == "directory",
    said,
)
shown = not_taken(hs1_cookie).get(space, {})
check(
    "and hs1's operators, without the note",
    {k: shown.get(k) for k in ("name", "state", "reason", "removal")}
    == {"name": "目录管理检查", "state": "refused", "reason": "removed", "removal": removal}
    and notes[0] not in json.dumps(shown, ensure_ascii=False),
    shown,
)
heard = entry(token, space).get("heard_ts", 0)
check("the directory's backend says since when hs1 knows", heard >= (removed_ts or 0) > 0, heard)

# Anybody may submit a community, and hears that it was taken down, not why.
st, public = req(HS1, "GET", f"/_usir/public/v1/listing/{q(space)}")
check(
    "hs1 shows the hash of its secret for the community, and not the secret",
    st == 200 and len(public.get("ask_sha256", "")) == 43 and "ask" not in public,
    (st, sorted(public)),
)
submission = {"v": 1, "server_name": ONE, "space_id": space}
guesses = ({}, {"ask": "A" * 43}, {"ask": public.get("ask_sha256", "")})
answers = [req(DIRECTORY, "POST", "/v1/submit", {**submission, **guess}) for guess in guesses]
check(
    "whoever submits it without the secret hears only that",
    all(
        (st, res.get("reason"), "removal" in res) == (403, "removed", False) for st, res in answers
    ),
    answers,
)

# The operator writes something else: alice reads it once hs1 has submitted again.
st, res = admin("PATCH", path, token, {"v": 1, "listed": False, "told": {"reason": "spam"}})
check(
    "the operator changes the words, and the note stays",
    st == 200
    and (res.get("note"), res.get("told")) == (notes[0], {"reason": "spam"})
    and "heard_ts" not in res,
    (st, res.get("errcode")),
)
st, res = put_state(HS1, alice, space, "m.room.topic", {"topic": f"再改简介 {word}"})
removal = {"removed_ts": removed_ts, "reason": "spam"}
for _ in range(60):
    said = directory_said(HS1, alice, space, "refused")
    if said.get("removal") == removal:
        break
    time.sleep(0.5)
check("after alice's next change she reads the new ones", said.get("removal") == removal, said)
st, res = admin("PATCH", path, token, {"v": 1, "listed": True})
check(
    "the operator restores it; the note stays, and the words to the owner are gone",
    st == 200 and res.get("note") == notes[0] and not {"told", "heard_ts"} & set(res),
    (st, res.get("errcode")),
)
check(
    "it is pulled again and found again",
    status_becomes(token, space, "listed") == "listed" and findable(alice, space, True),
    entry(token, space),
)
st, res = put_state(HS1, alice, space, "m.room.topic", {"topic": f"又改了简介 {word}"})
said = directory_said(HS1, alice, space, "taken")
check(
    "after alice's next change hs1 says that the directory has it, and nothing of a removal",
    st == 200
    and said.get("state") == "taken"
    and "removal" not in said
    and space not in not_taken(hs1_cookie),
    (st, said),
)

# Review: a new keyword holds it back until an operator approves it.
st, old_keywords = admin("GET", "/keywords", token)
need("read the keywords", st, old_keywords)
keywords = old_keywords.get("items", [])
atexit.register(put_back, "/keywords", {"v": 1, "items": keywords})
st, res = admin("PUT", "/keywords", token, {"v": 1, "items": [*keywords, word]})
check("the operator adds a keyword that the community's text has", st == 200, st)
st, queue = admin("GET", "/review_queue", token)
held = [e for e in queue.get("items", []) if e.get("space_id") == space] if st == 200 else []
check(
    "the community moves to the review queue, with the keyword as the reason",
    held and held[0].get("status") == "review" and held[0].get("review_reason") == word,
    held,
)
check("and searches do not find it", findable(alice, space, False) is False, word)
# Alice writes another description while the operator still reads the first one.
read = held[0] if held else {}
topic = f"改过的检查 {word}"
st, res = put_state(HS1, alice, space, "m.room.topic", {"topic": topic})
need("change the description", st, res)
now = {}
for _ in range(60):
    st, now = admin("GET", path, token)
    if st != 200 or now.get("card", {}).get("description") == topic:
        break
    time.sleep(0.5)
approval = {"v": 1, "listed": True, "note": notes[1]}
st, res = admin("PATCH", path, token, {**approval, "revision": read.get("revision")})
st2, still = admin("GET", path, token)
check(
    "what the operator approves is what they have read: of another by now, nothing is done",
    st == 409
    and res.get("errcode") == "USIR_DIRECTORY_CHANGED"
    and st2 == 200
    and still.get("status") == "review"
    and still.get("revision") == now.get("revision") != read.get("revision"),
    (st, res.get("errcode"), st2, still.get("status")),
)
st, res = admin("PATCH", path, token, {**approval, "revision": now.get("revision")})
check(
    "the operator approves the one there is now",
    st == 200 and res.get("status") == "listed" and res.get("approved") is True,
    (st, res.get("errcode"), res.get("status")),
)
check("and searches find it again", findable(alice, space, True), word)
st, res = admin("PUT", "/keywords", token, {"v": 1, "items": keywords})
check("the keywords are put back", st == 200 and res.get("items") == keywords, st)

# Refusing a whole server.
st, old_rejected = admin("GET", "/rejected_servers", token)
need("read the refused servers", st, old_rejected)
rejected = old_rejected.get("items", [])
atexit.register(put_back, "/rejected_servers", {"v": 1, "items": rejected})
st, res = admin("PUT", "/rejected_servers", token, {"v": 1, "items": [*rejected, ONE]})
check(
    "the operator refuses hs1: its communities leave the index at once",
    st == 200
    and status_becomes(token, space, "rejected_server") == "rejected_server"
    and space not in search(alice),
    (st, entry(token, space)),
)
st, res = admin("PUT", "/rejected_servers", token, {"v": 1, "items": rejected})
check(
    "letting hs1 back pulls its communities again",
    st == 200
    and status_becomes(token, space, "listed") == "listed"
    and findable(alice, space, True),
    (st, entry(token, space)),
)

# Categories.
st, old_categories = req(DIRECTORY, "GET", "/v1/categories")
need("read the categories", st, old_categories)
atexit.register(put_back, "/categories", old_categories)
extra = {"key": f"check{tag}"[:32], "names": {"zh-Hans": "检查", "en": "Check"}}
new = {**old_categories, "categories": [*old_categories["categories"], extra]}
st, res = admin("PUT", "/categories", token, new)
st2, public = req(DIRECTORY, "GET", "/v1/categories")
check(
    "the operator replaces the categories; the public list has the new one, with a new version",
    st == 200
    and res.get("version", 0) > old_categories["version"]
    and st2 == 200
    and extra in public.get("categories", [])
    and public.get("version") == res.get("version"),
    (st, st2),
)
changed = res
st, res = admin("PUT", "/categories", token, old_categories)
check(
    "a change of the categories as they were before is refused",
    st == 409 and res.get("errcode") == "USIR_DIRECTORY_CHANGED",
    (st, res.get("errcode")),
)
old = {**old_categories, "version": changed.get("version")}
st, res = admin("PUT", "/categories", token, old)
st2, public = req(DIRECTORY, "GET", "/v1/categories")
check(
    "the categories are put back",
    st == 200 and st2 == 200 and public.get("categories") == old_categories["categories"],
    (st, st2),
)

# Reports: alice reports the listed community; the directory's queue has it.
st, res = req(
    HS1,
    "POST",
    "/_usir/client/v1/reports",
    {
        "v": 1,
        "target": {"kind": "community", "community": {"server_name": ONE, "space_id": space}},
        "reason": "spam",
        "comment": f"举报说明 {tag}",
    },
    alice,
)
need("alice reports the community", st, res)
report = None
for _ in range(60):
    st, page = admin("GET", "/reports?state=open", token)
    mine = [r for r in page.get("items", []) if r.get("listing", {}).get("space_id") == space]
    if mine:
        report = mine[0]
        break
    time.sleep(0.5)
check(
    "the directory's queue has alice's report, from hs1, without her account",
    report is not None and report.get("from_server") == ONE and alice_id not in json.dumps(report),
    report,
)
report_id = report.get("id", "") if report else ""
st, res = admin(
    "PUT", f"/reports/{q(report_id)}", token, {"v": 1, "state": "resolved", "note": notes[2]}
)
st2, res2 = admin("PUT", f"/reports/{q(report_id)}", token, {"v": 1, "state": "open"})
check(
    "the operator resolves it with a note and reopens it; the note stays",
    st == 200
    and res.get("state") == "resolved"
    and st2 == 200
    and res2.get("state") == "open"
    and res2.get("note") == notes[2],
    (st, st2),
)

# ---------------------------------------------------------------------------
# What is recorded, and what is not.

out = psql(
    "directory-db",
    "directory",
    "directory",
    "SELECT row_to_json(t)::text FROM (SELECT * FROM admin_actions"  # noqa: S608
    f" WHERE session_id = '{session_id}' ORDER BY id) t",
)
rows = [json.loads(line) for line in out.splitlines() if line.strip().startswith("{")]
actions = [r.get("action") for r in rows]
check(
    "the directory records each change under the assertion's session, in order",
    actions == RECORDED,
    actions,
)
check(
    "its record names the session and what changed, and no account or note",
    all(set(r) == {"id", "ts", "session_id", "action", "target"} for r in rows)
    and alice_id not in out
    and not any(n in out for n in notes),
    "",
)
time.sleep(1)
hs2_log = logs("hs2", started)
directory_log = logs("directory", started)
check(
    "hs2's governance log links the session to the operator, once",
    hs2_log.count(f"admin e2e: directory.session {session_id}") == 1,
    hs2_log.count("directory.session"),
)
check(
    "no log holds an assertion or a note",
    all(
        token[:40] not in log and not any(n in log for n in notes)
        for log in (hs2_log, directory_log)
    )
    and hs1_token[:40] not in logs("hs1", started),
    "",
)

sys.exit(results.finish())
