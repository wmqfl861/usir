# SPDX-License-Identifier: AGPL-3.0-only
"""Looking at, quarantining and deleting a file on both dev servers through their admin
API (AC12, R10-05).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/media.py

Uses only the standard library. hs1 and hs2 restart once at the start, so that they
run the module code of this checkout. The admin sessions come from one-time login
links; neither the links, the cookies nor the access tokens are printed.

alice uploads a file to hs1 and bob fetches it through hs2, which keeps a copy. The
ingress proxy hands it out so that it could not act as the back end, which has the same
address, if somebody opened it as a page; the back end itself keeps its own policy. hs1's
operator quarantines the file (hs1 stops serving it, hs2's copy is untouched) and lifts
the quarantine; hs2's operator quarantines hs2's copy, cannot delete hs1's file and
lifts the quarantine again; then hs1's operator deletes the file. The copy on hs2
outlives it: that is what deleting cannot stop. The operator's note never reaches
hs1's log. Each operator can look at what their server holds, quarantined or not.
alice uploaded the same content under another address too: the quarantine takes both,
and one she uploads meanwhile, but not a copy that hs1 fetches from hs2 meanwhile; the
deletion takes only the one.

Then alice uploads a larger file that nobody on hs2 has fetched. hs2's operator is told
that hs2 holds no copy, has hs2 fetch it from hs1 and gets every byte; what is on no
server, or on one that does not answer, cannot be had.
"""

import datetime
import secrets
import sys
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    Results,
    admin_session,
    compose,
    download,
    from_outside,
    login,
    logs,
    look,
    req,
    upload,
    view,
    wait_healthy,
)

run = str(time.time_ns())
NOTE = "e2e media note " + run
#: Takes a page its scripts and its origin.
SANDBOX = "sandbox; default-src 'none'; frame-ancestors 'none'"
# A 1x1 transparent PNG with the run after its end: the quarantine goes by the content, so
# this is no other check's file.
PNG = (
    bytes.fromhex(
        "89504e470d0a1a0a0000000d4948445200000001000000010806000000"
        "1f15c4890000000d49444154789c6360000002000154a24f5d0000000049454e44ae426082"
    )
    + run.encode()
)

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
alice, _ = login(HS1, f"media_alice_{run}")
bob, _ = login(HS2, f"media_bob_{run}")
hs1_cookie = admin_session("hs1", HS1)
hs2_cookie = admin_session("hs2", HS2)


def served(base, token, uri):
    """The status of a download, 200 only with the uploaded bytes."""
    got = download(base, token, uri)
    if isinstance(got, bytes):
        return 200 if got == PNG else "other bytes"
    return got


def operator(base, cookie, method, path, body=None):
    return req(base, method, ADMIN + path, body, cookie=cookie)


def errcode(answer):
    st, res = answer
    return st, res.get("errcode")


uri = upload(HS1, alice, PNG, "image/png")
twin = upload(HS1, alice, PNG, "image/png")
server, media_id = uri.removeprefix("mxc://").split("/", 1)
file_path = f"/media/{server}/{media_id}"
check("set-up: the file is hs1's", server == "hs1.usir.test", server)
check("alice downloads her file from hs1", served(HS1, alice, uri) == 200)
check(
    "bob downloads it through hs2, which keeps a copy",
    served(HS2, bob, uri) == 200,
)
download_path = f"/_matrix/client/v1/media/download/{server}/{media_id}"
token = {"Authorization": f"Bearer {alice}"}
st, headers, content = from_outside(server, "GET", download_path, token)
policy = headers.get("Content-Security-Policy")
check("alice gets the same file through hs1's ingress proxy", (st, content) == (200, PNG), st)
check("which lets no page of it run a script or have an origin", policy == SANDBOX, policy)
st, headers, _ = from_outside(server, "GET", "/admin/", {})
policy = headers.get("Content-Security-Policy") or ""
check(
    "the back end has a policy of its own there",
    st == 200 and "script-src 'self'" in policy and "sandbox" not in policy,
    (st, policy),
)

check("hs1's operator looks at the file", look(HS1, hs1_cookie, uri) == PNG)
check("hs2's operator looks at hs2's copy", look(HS2, hs2_cookie, uri) == PNG)
_, headers, _ = view(HS1, hs1_cookie, uri)
check(
    "it comes as an attachment without its type, not to be cached",
    (headers["Content-Type"], headers["Content-Disposition"], headers["Cache-Control"])
    == ("application/octet-stream", "attachment", "no-store"),
    dict(headers),
)

st, _ = operator(HS1, hs1_cookie, "POST", file_path + "/quarantine", {"v": 1, "note": NOTE})
check("hs1's operator quarantines the file", st == 200, st)
check("hs1 no longer serves it", served(HS1, alice, uri) == 404)
later = upload(HS1, alice, PNG, "image/png")
seen = [served(HS1, alice, twin), served(HS1, alice, later)]
check("nor the same content at another address, uploaded before or after", seen == [404, 404], seen)
elsewhere = upload(HS2, bob, PNG, "image/png")
check(
    "Synapse does not compare a copy it fetches later: that one is served",
    served(HS1, alice, elsewhere) == 200,
)
st, _ = operator(
    HS1, hs1_cookie, "POST", f"/media/{elsewhere.removeprefix('mxc://')}/quarantine", {"v": 1}
)
check("until it is quarantined as well", (st, served(HS1, alice, elsewhere)) == (200, 404), st)
check("hs1's operator can still look at it", look(HS1, hs1_cookie, uri) == PNG)
check("hs2's copy is not affected", served(HS2, bob, uri) == 200)
st, _ = operator(HS1, hs1_cookie, "POST", file_path + "/quarantine", {"v": 1})
check("quarantining it again changes nothing", st == 200, st)
st, _ = operator(HS1, hs1_cookie, "DELETE", file_path + "/quarantine")
check("hs1's operator lifts the quarantine", st == 200, st)
seen = [served(HS1, alice, each) for each in (uri, twin, later, elsewhere)]
check("hs1 serves it again, and the same content elsewhere", seen == [200] * 4, seen)

st, _ = operator(HS2, hs2_cookie, "POST", file_path + "/quarantine", {"v": 1})
check("hs2's operator quarantines hs2's copy", st == 200, st)
check("hs2 no longer serves its copy", served(HS2, bob, uri) == 404)
check("hs2's operator can still look at it", look(HS2, hs2_cookie, uri) == PNG)
check("hs1 still serves the file", served(HS1, alice, uri) == 200)
answer = operator(HS2, hs2_cookie, "DELETE", file_path)
check(
    "hs2's operator cannot delete hs1's file",
    errcode(answer) == (409, "USIR_GOVERNANCE_NOT_LOCAL"),
    errcode(answer),
)
st, _ = operator(HS2, hs2_cookie, "DELETE", file_path + "/quarantine")
check("hs2's operator lifts the quarantine of its copy", st == 200, st)
check("hs2 serves its copy again", served(HS2, bob, uri) == 200)

st, _ = operator(HS1, hs1_cookie, "DELETE", file_path)
check("hs1's operator deletes the file", st == 200, st)
check("hs1 no longer has it", served(HS1, alice, uri) == 404)
check("the same content at another address stays", served(HS1, alice, twin) == 200)
answer = operator(HS1, hs1_cookie, "DELETE", file_path)
check("deleting it again answers 404", errcode(answer) == (404, "M_NOT_FOUND"), errcode(answer))
answer = operator(HS1, hs1_cookie, "POST", file_path + "/quarantine", {"v": 1})
check("a file hs1 does not hold answers 404", errcode(answer)[0] == 404, errcode(answer))
answer = look(HS1, hs1_cookie, uri, fetch=True)
check("there is nothing left to look at on hs1", answer == (404, "M_NOT_FOUND"), answer)
check(
    "cannot stop: the copy hs2 keeps outlives the deletion",
    served(HS2, bob, uri) == 200,
)
answer = operator(HS1, None, "POST", file_path + "/quarantine", {"v": 1})
check("without the admin session nothing happens", errcode(answer)[0] == 401, errcode(answer))
answer = look(HS1, None, uri)
check("nor is a file shown", answer[0] == 401, answer)

# A file hs2 holds no copy of, larger than what Synapse reads and sends at once.
large = secrets.token_bytes(3 * 1024 * 1024)
large_uri = upload(HS1, alice, large, "application/octet-stream")
answer = look(HS2, hs2_cookie, large_uri)
check(
    "hs2's operator learns that hs2 holds no copy of another file",
    answer == (404, "USIR_GOVERNANCE_MEDIA_NOT_HELD"),
    answer,
)
check(
    "asked to, hs2 fetches it from hs1, every byte of it",
    look(HS2, hs2_cookie, large_uri, fetch=True) == large,
)
check("and keeps the copy", look(HS2, hs2_cookie, large_uri) == large)
answer = look(HS2, hs2_cookie, "mxc://hs1.usir.test/neveruploadedanywhere", fetch=True)
check("a file hs1 does not have either: 404", answer == (404, "M_NOT_FOUND"), answer)
answer = look(HS2, hs2_cookie, "mxc://nowhere.usir.test/neveruploadedanywhere", fetch=True)
check("a server that cannot be reached: 502", answer == (502, "M_UNKNOWN"), answer)

hs1_log = logs("hs1", started)
for action in ("media.view", "media.quarantine", "media.unquarantine", "media.delete"):
    check(f"hs1's log has {action}", f"admin e2e: {action} {uri}" in hs1_log)
check("hs1's log never has the operator's note", NOTE not in hs1_log)

sys.exit(results.finish())
