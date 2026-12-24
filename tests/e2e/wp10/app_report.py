# SPDX-License-Identifier: AGPL-3.0-only
"""What the operators get when somebody reports in the app (AC6, AC7, R10-04, R10-05).

    began=$(date +%s)
    (cd app && flutter test integration_test/two_people_test.dart -d flutter-tester)
    python3 tests/e2e/wp10/app_report.py "$began"

tests/e2e/wp8/app.sh and android_app.sh run it after the two people with the app, whose
last steps are the two reports: only the app with its core library tells here what goes
into them. The owner on hs1 reports two messages of the private chat with the guest on
hs2: one that the servers held, which hs1 and hs2 each check against their own copy and
find to be so, and one that went through a relay, for which there is only the word of the
owner's phone. Then the guest reports the owner's community, which is in the directory:
hs2 has that report first, and hs1 and the directory get it from there. None of those who
get a report from another server is told who reported.

Looks only at reports that came in since the app's test began, in seconds since 1970.
Uses only the standard library and restarts nothing. The admin sessions come from one-time
login links; neither is printed, nor is what the messages say.
"""

import json
import sys

from devenv import ADMIN, HS1, HS2, Results, admin_session, handed_to, in_directory_queue, need, req

ONE, TWO = "hs1.usir.test", "hs2.usir.test"
# What the two write and choose in app/integration_test/two_people_test.dart.
HELD, UNHELD = "记得带水", "八点，在南门见"
ABOUT_CHAT = {"reason": "harassment", "comment": "一直来催我"}
ABOUT_COMMUNITY = {"reason": "scam", "comment": "说好免费，去了要交钱"}

results = Results()
check = results.check
began = int(sys.argv[1]) * 1000
cookies = {HS1: admin_session("hs1", HS1), HS2: admin_session("hs2", HS2)}


def admin(base, method, path):
    return req(base, method, ADMIN + path, cookie=cookies[base])


def reported(base, kind):
    """The report about a kind of thing that a user of the server made since then; empty
    unless there is exactly one."""
    st, res = admin(base, "GET", "/reports?origin=local")
    found = [
        item["report_id"]
        for item in (res.get("items", []) if st == 200 else [])
        if item["received_ts"] >= began and item["target"]["kind"] == kind
    ]
    check(f"one {kind} was reported on {base}", len(found) == 1, f"http {st}, {len(found)}")
    if len(found) != 1:
        return {}
    st, res = admin(base, "GET", f"/reports/{found[0]}")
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
        return {}
    return {item["type"]: item.get("content", {}).get("body") for item in res["evidence"]}


def names_nobody(report, copy):
    """Whether a copy is there and leaves out who reported: the name of the account, also
    where it stands without the server."""
    name = report["reporter"].removeprefix("@").partition(":")[0]
    return bool(copy) and bool(name) and name not in json.dumps(copy)


chat, whole = reported(HS1, "dm"), reported(HS2, "community")
if not (chat and whole):
    sys.exit(results.finish())

# The two messages of the private chat.
check(
    "hs1's operator has the report of the owner, about somebody of hs2",
    is_as_sent(chat, ABOUT_CHAT)
    and chat["reporter"].endswith(f":{ONE}")
    and chat["target"]["user_id"].endswith(f":{TWO}"),
    chat.get("reason"),
)
check(
    "hs1 found the one message as it was sent, and has the owner's word for the other",
    checks_of(chat) == [("direct", "unverified", ""), ("megolm", "verified", ONE)],
    checks_of(chat),
)
check("hs1's operator can read both", read(HS1, chat) == {"megolm": HELD, "direct": UNHELD})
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
check("hs2's operator can read both", read(HS2, copy) == {"megolm": HELD, "direct": UNHELD})

# The community.
check(
    "hs2's operator has the report of the guest, about a community of hs1 in the directory",
    is_as_sent(whole, ABOUT_COMMUNITY)
    and whole["reporter"].endswith(f":{TWO}")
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
