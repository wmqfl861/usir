# SPDX-License-Identifier: AGPL-3.0-only
"""Looking at, quarantining and deleting a file on both dev servers through their admin
API (AC12, R10-05).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/media.py

Uses only the standard library. hs1 and hs2 restart once at the start, so that they
run the module code of this checkout. The admin sessions come from one-time login
links; neither the links, the cookies nor the access tokens are printed.

alice uploads a file to hs1 and bob fetches it through hs2, which keeps a copy. hs1's
operator quarantines the file (hs1 stops serving it, hs2's copy is untouched) and lifts
the quarantine; hs2's operator quarantines hs2's copy, cannot delete hs1's file and
lifts the quarantine again; then hs1's operator deletes the file. The copy on hs2
outlives it: that is what deleting cannot stop. The operator's note never reaches
hs1's log. Each operator can look at what their server holds, quarantined or not.

Then alice uploads a larger file that nobody on hs2 has fetched. hs2's operator is told
that hs2 holds no copy, has hs2 fetch it from hs1 and gets every byte; what is on no
server, or on one that does not answer, cannot be had.
"""

# A helper for scripts against the local dev servers: fixed URLs.
# ruff: noqa: S310

import datetime
import secrets
import sys
import time
import urllib.error
import urllib.request

from devenv import (
    ADMIN,
    ADMIN_COOKIE,
    HS1,
    HS2,
    Results,
    admin_session,
    compose,
    login,
    logs,
    look,
    req,
    upload,
    wait_healthy,
)

NOTE = "e2e media note " + str(time.time_ns())
# A 1x1 transparent PNG.
PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010806000000"
    "1f15c4890000000d49444154789c6360000002000154a24f5d0000000049454e44ae426082"
)

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
run = str(time.time_ns())[-8:]
alice, _ = login(HS1, f"media_alice_{run}")
bob, _ = login(HS2, f"media_bob_{run}")
hs1_cookie = admin_session("hs1", HS1)
hs2_cookie = admin_session("hs2", HS2)


def download(base, token, server, media_id):
    """The status of a download, and whether the bytes are the uploaded ones."""
    r = urllib.request.Request(
        base + f"/_matrix/client/v1/media/download/{server}/{media_id}",
        headers={"Authorization": f"Bearer {token}"},
    )
    try:
        with urllib.request.urlopen(r, timeout=60) as resp:
            return resp.status if resp.read() == PNG else "other bytes"
    except urllib.error.HTTPError as e:
        return e.code


def operator(base, cookie, method, path, body=None):
    return req(base, method, ADMIN + path, body, cookie=cookie)


def headers_of(base, cookie, path):
    r = urllib.request.Request(
        f"{base}{ADMIN}{path}/view",
        data=b'{"v": 1}',
        method="POST",
        headers={"Content-Type": "application/json", "Cookie": f"{ADMIN_COOKIE}={cookie}"},
    )
    with urllib.request.urlopen(r, timeout=60) as resp:
        return resp.headers


def errcode(answer):
    st, res = answer
    return st, res.get("errcode")


uri = upload(HS1, alice, PNG, "image/png")
server, media_id = uri.removeprefix("mxc://").split("/", 1)
file_path = f"/media/{server}/{media_id}"
check("set-up: the file is hs1's", server == "hs1.usir.test", server)
check("alice downloads her file from hs1", download(HS1, alice, server, media_id) == 200)
check(
    "bob downloads it through hs2, which keeps a copy",
    download(HS2, bob, server, media_id) == 200,
)

check("hs1's operator looks at the file", look(HS1, hs1_cookie, uri) == PNG)
check("hs2's operator looks at hs2's copy", look(HS2, hs2_cookie, uri) == PNG)
headers = headers_of(HS1, hs1_cookie, file_path)
check(
    "it comes as an attachment without its type, not to be cached",
    (headers["Content-Type"], headers["Content-Disposition"], headers["Cache-Control"])
    == ("application/octet-stream", "attachment", "no-store"),
    dict(headers),
)

st, _ = operator(HS1, hs1_cookie, "POST", file_path + "/quarantine", {"v": 1, "note": NOTE})
check("hs1's operator quarantines the file", st == 200, st)
check("hs1 no longer serves it", download(HS1, alice, server, media_id) == 404)
check("hs1's operator can still look at it", look(HS1, hs1_cookie, uri) == PNG)
check("hs2's copy is not affected", download(HS2, bob, server, media_id) == 200)
st, _ = operator(HS1, hs1_cookie, "POST", file_path + "/quarantine", {"v": 1})
check("quarantining it again changes nothing", st == 200, st)
st, _ = operator(HS1, hs1_cookie, "DELETE", file_path + "/quarantine")
check("hs1's operator lifts the quarantine", st == 200, st)
check("hs1 serves it again", download(HS1, alice, server, media_id) == 200)

st, _ = operator(HS2, hs2_cookie, "POST", file_path + "/quarantine", {"v": 1})
check("hs2's operator quarantines hs2's copy", st == 200, st)
check("hs2 no longer serves its copy", download(HS2, bob, server, media_id) == 404)
check("hs2's operator can still look at it", look(HS2, hs2_cookie, uri) == PNG)
check("hs1 still serves the file", download(HS1, alice, server, media_id) == 200)
answer = operator(HS2, hs2_cookie, "DELETE", file_path)
check(
    "hs2's operator cannot delete hs1's file",
    errcode(answer) == (409, "USIR_GOVERNANCE_NOT_LOCAL"),
    errcode(answer),
)
st, _ = operator(HS2, hs2_cookie, "DELETE", file_path + "/quarantine")
check("hs2's operator lifts the quarantine of its copy", st == 200, st)
check("hs2 serves its copy again", download(HS2, bob, server, media_id) == 200)

st, _ = operator(HS1, hs1_cookie, "DELETE", file_path)
check("hs1's operator deletes the file", st == 200, st)
check("hs1 no longer has it", download(HS1, alice, server, media_id) == 404)
answer = operator(HS1, hs1_cookie, "DELETE", file_path)
check("deleting it again answers 404", errcode(answer) == (404, "M_NOT_FOUND"), errcode(answer))
answer = operator(HS1, hs1_cookie, "POST", file_path + "/quarantine", {"v": 1})
check("a file hs1 does not hold answers 404", errcode(answer)[0] == 404, errcode(answer))
answer = look(HS1, hs1_cookie, uri, fetch=True)
check("there is nothing left to look at on hs1", answer == (404, "M_NOT_FOUND"), answer)
check(
    "cannot stop: the copy hs2 keeps outlives the deletion",
    download(HS2, bob, server, media_id) == 200,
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
