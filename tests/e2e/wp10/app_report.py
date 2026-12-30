# SPDX-License-Identifier: AGPL-3.0-only
"""What the operators get when somebody reports in the app (AC6, AC7, R10-04, R10-05).

    began=$(date +%s)
    (cd app && flutter test integration_test/two_people_test.dart -d flutter-tester)
    python3 tests/e2e/wp10/app_report.py "$began"

tests/e2e/wp8/app.sh and android_app.sh run it after the two people with the app, who
send three reports: only the app with its core library tells here what goes into them. The
owner on hs1 reports two messages of the private chat with the guest on hs2: one that the
servers held, which hs1 and hs2 each check against their own copy and find to be so, and
one that went through a relay, for which there is only the word of the owner's phone. The
guest reports two communities of the owner. hs2 has those reports first, and hs1 gets them
from there. One is encrypted, and a picture in it goes with the report, which both servers
find to be as it was sent: either operator opens it and gets the very files that the owner's
phone encrypted. The other is in the directory, which gets the report as well.
None of those who get a report from another server is told who reported.

Looks only at reports that came in since the app's test began, in seconds since 1970.
Uses only the standard library and restarts nothing. The admin sessions come from one-time
login links; neither is printed. What an operator read is, but only when it is not what the
two people of the test wrote.
"""

import base64
import hashlib
import json
import sys
from functools import partial

from devenv import (
    ADMIN,
    HS1,
    HS2,
    Results,
    admin_session,
    handed_to,
    in_directory_queue,
    look_kept,
    need,
    req,
)

ONE, TWO = "hs1.usir.test", "hs2.usir.test"
# What the two write and choose in app/integration_test/two_people_test.dart. The message that
# went through a relay is the first of these that did: one that was written before the phones
# were connected went through the server, and the guest wrote the next.
HELD = "记得带水"
UNHELD = ("八点，在南门见", "穿好走路的鞋", "早饭吃了再来", "到了打个招呼")
BOTH = [{"megolm": HELD, "direct": text} for text in UNHELD]
ABOUT_CHAT = {"reason": "harassment", "comment": "一直来催我"}
ABOUT_PICTURE = {"reason": "harassment", "comment": "没有问过我就发了"}
ABOUT_COMMUNITY = {"reason": "scam", "comment": "说好免费，去了要交钱"}

results = Results()
check = results.check
began = int(sys.argv[1]) * 1000
cookies = {HS1: admin_session("hs1", HS1), HS2: admin_session("hs2", HS2)}


def admin(base, method, path):
    return req(base, method, ADMIN + path, cookie=cookies[base])


def reported(base, kind, words):
    """The report about a kind of thing that a user of the server made since then, for the
    reason and with the comment in words; empty unless there is exactly one."""
    st, res = admin(base, "GET", "/reports?origin=local")
    since = [
        item["report_id"]
        for item in (res.get("items", []) if st == 200 else [])
        if item["received_ts"] >= began and item["target"]["kind"] == kind
    ]
    found = [report for report in map(partial(whole_of, base), since) if is_as_sent(report, words)]
    title = f"one {kind} was reported on {base} for {words['reason']}"
    check(title, len(found) == 1, f"http {st}, {len(found)} of {len(since)}")
    return found[0] if len(found) == 1 else {}


def whole_of(base, report_id):
    st, res = admin(base, "GET", f"/reports/{report_id}")
    need("read the report", st, res)
    return res["report"]


def is_as_sent(report, words):
    return {key: report.get(key) for key in words} == words


def checks_of(report):
    """How each message was cited, what came of it, and which server looked."""
    return sorted(
        (item["type"], item["status"], item.get("verified_by") or "")
        for item in report.get("evidence", [])
    )


def read(base, report):
    """What the operator reads on opening the messages, by how each was cited."""
    st, res = admin(base, "POST", f"/reports/{report.get('report_id', 'r_x')}/decrypt")
    if st != 200:
        return {"http": st}
    return {item["type"]: item.get("content", {}).get("body") for item in res["evidence"]}


def picture_in(base, report):
    """What the operator gets on opening the one message of a report, which has a picture:
    for the picture and the small version of it whether the server hands out what the
    message names, a file with this hash, and that it kept a copy for this report. The page
    of the console opens the file with the key that the message has for it."""
    number = report["report_id"]
    _, res = admin(base, "POST", f"/reports/{number}/decrypt")
    content = next((item.get("content", {}) for item in res.get("evidence", [])), {})
    got = {}
    for name, file in (
        ("picture", content.get("file")),
        ("small", content.get("info", {}).get("thumbnail_file")),
    ):
        if file is not None:
            answer, kept_for = look_kept(base, cookies[base], file["url"], report_id=number)
            got[name] = isinstance(answer, bytes) and hash_of(answer) == file["hashes"]["sha256"]
            got[f"{name} kept"] = kept_for == number
    return got


def hash_of(content):
    """As messages write it: Base64 without the padding."""
    return base64.b64encode(hashlib.sha256(content).digest()).decode().rstrip("=")


def names_nobody(report, copy):
    """Whether a copy is there and leaves out who reported: the name of the account, also
    where it stands without the server."""
    name = report["reporter"].removeprefix("@").partition(":")[0]
    return bool(copy) and bool(name) and name not in json.dumps(copy)


chat = reported(HS1, "dm", ABOUT_CHAT)
picture = reported(HS2, "community", ABOUT_PICTURE)
whole = reported(HS2, "community", ABOUT_COMMUNITY)
if not (chat and picture and whole):
    sys.exit(results.finish())

# The two messages of the private chat.
check(
    "hs1's operator has the report of the owner, about somebody of hs2",
    chat["reporter"].endswith(f":{ONE}") and chat["target"]["user_id"].endswith(f":{TWO}"),
    chat.get("reason"),
)
check(
    "hs1 found the one message as it was sent, and has the owner's word for the other",
    checks_of(chat) == [("direct", "unverified", ""), ("megolm", "verified", ONE)],
    checks_of(chat),
)
on_hs1 = read(HS1, chat)
check("hs1's operator can read both", on_hs1 in BOTH, on_hs1)
copy = handed_to(HS2, cookies[HS2], chat["report_id"]) or {}
check(
    "hs2's operator has it too, and is not told who reported",
    is_as_sent(copy, ABOUT_CHAT) and names_nobody(chat, copy),
    copy.get("reason"),
)
check(
    "hs2 looked at its own copy of the one message",
    checks_of(copy) == [("direct", "unverified", ""), ("megolm", "verified", TWO)],
    checks_of(copy),
)
on_hs2 = read(HS2, copy)
check("hs2's operator reads the same two", on_hs2 in BOTH and on_hs2 == on_hs1, on_hs2)

# The picture in the encrypted community.
check(
    "hs2's operator has the report of the guest, about a community that is not in the directory",
    picture["reporter"].endswith(f":{TWO}")
    and picture["target"]["community"]["server_name"] == ONE
    and picture["listed"] is False,
    picture.get("reason"),
)
check(
    "hs2 found the picture as it was sent",
    checks_of(picture) == [("megolm", "verified", TWO)],
    checks_of(picture),
)
both_files = {"picture": True, "picture kept": True, "small": True, "small kept": True}
got = picture_in(HS2, picture)
check("hs2's operator gets the picture and its small version", got == both_files, got)
copy = handed_to(HS1, cookies[HS1], picture["report_id"]) or {}
check(
    "hs1's operator has it too, and is not told who reported",
    is_as_sent(copy, ABOUT_PICTURE) and names_nobody(picture, copy),
    copy.get("reason"),
)
check(
    "hs1 looked at its own copy of the message",
    checks_of(copy) == [("megolm", "verified", ONE)],
    checks_of(copy),
)
got = picture_in(HS1, copy) if copy else {}
check("hs1's operator gets the picture and its small version", got == both_files, got)

# The community in the directory.
check(
    "hs2's operator has the report of the guest, about a community of hs1 in the directory",
    whole["reporter"].endswith(f":{TWO}")
    and whole["target"]["community"]["server_name"] == ONE
    and whole["listed"] is True,
    whole.get("reason"),
)
number = whole["report_id"]
copy = handed_to(HS1, cookies[HS1], number) or {}
check(
    "hs1's operator has it too, and is not told who reported",
    is_as_sent(copy, ABOUT_COMMUNITY) and names_nobody(whole, copy),
    copy.get("reason"),
)
row = in_directory_queue([number]).get(number, {})
check("nor does the directory, which has it in its queue", names_nobody(whole, row), len(row))

sys.exit(results.finish())
