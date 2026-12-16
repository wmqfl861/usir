# SPDX-License-Identifier: AGPL-3.0-only
"""Reports through hs1, checked against hs1's own copy of the events (AC6, R10-04, R10-05).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/reports.py

Needs the evidence key in hs1's module config (governance.evidence_key_path), without
which hs1 keeps the check results but not the content. Uses only the standard library;
the Megolm messages are made inside the hs1 container (megolm_sender.py), which has
``cryptography``. hs1 and hs2 restart once at the start, so that they run the module
code of this checkout. The admin session comes from a one-time login link; neither is
printed, nor is a session key. Every account is new (a timestamp in the name).

bob of hs2 has a listed community; alice of hs1 is in its chat channel. bob sends four
end-to-end encrypted messages there, the first three of one Megolm session, and a plain
one. alice reports the community with the session exported at the second message: the
second and third are verified, the first is before the export and the fourth of another
session, both failed; the plain message is read from hs1's copy. carol of hs2 harasses
alice in a private chat; alice reports her with a message of the chat and two direct
messages, which stay unverified. hs1's operator sees the reports, the content only
through decrypt, and resolves one; hs1's database and log hold neither the session key
nor the content.
"""

import atexit
import datetime
import json
import sys
import time

from devenv import (
    ADMIN,
    COMPOSE,
    HS1,
    HS2,
    ROOT,
    Results,
    admin_session,
    community,
    compose,
    join,
    login,
    logs,
    need,
    psql,
    put_state,
    q,
    req,
    send,
    wait_healthy,
)

LISTING = "org.usir.community.listing"
SENDER = ROOT / "tests/e2e/wp10/megolm_sender.py"

results = Results()
check = results.check
started = datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
cookie = admin_session("hs1", HS1)


def admin(method, path, body=None):
    return req(HS1, method, ADMIN + path, body, cookie=cookie)


def got(st, res):
    return f"http {st} {res.get('errcode')}"


def megolm_session(room_id, bodies, export_at):
    """A new Megolm session with one message per body, made in the hs1 container."""
    import subprocess

    request = {
        "events": [
            {
                "type": "m.room.message",
                "content": {"msgtype": "m.text", "body": b},
                "room_id": room_id,
            }
            for b in bodies
        ],
        "export_at": export_at,
    }
    out = subprocess.run(  # noqa: S603
        [*COMPOSE, "exec", "-T", "hs1", "python3", "-c", SENDER.read_text(encoding="utf-8")],
        input=json.dumps(request),
        capture_output=True,
        text=True,
        check=False,
    )
    if out.returncode != 0:
        raise SystemExit("set-up step failed: the Megolm messages could not be made")
    return json.loads(out.stdout)


def send_encrypted(base, token, room, session, index):
    content = {
        "algorithm": "m.megolm.v1.aes-sha2",
        "ciphertext": session["ciphertexts"][index],
        "session_id": session["session_id"],
        "device_id": "BOBPHONE",
        "sender_key": "Ym9iJ3MgY3VydmUga2V5IGZvciB0ZXN0aW5n",
    }
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.encrypted/t{time.time_ns()}"
    st, res = req(base, "PUT", path, content, token)
    need("send an encrypted message", st, res)
    return res["event_id"]


def arrives(base, token, room, event_id, tries=60):
    """Waits until the server of ``base`` has the event (over federation)."""
    for _ in range(tries):
        st, _ = req(
            base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/event/{q(event_id)}", token=token
        )
        if st == 200:
            return True
        time.sleep(0.5)
    return False


def report(body, token):
    return req(HS1, "POST", "/_usir/client/v1/reports", body, token)


tag = str(time.time_ns())
alice, alice_id = login(HS1, f"alice{tag}")
bob, bob_id = login(HS2, f"bob{tag}")
carol, carol_id = login(HS2, f"carol{tag}")

# bob's listed community on hs2, alice of hs1 in its chat channel.
space, chat = community(HS2, bob, "举报检查")
listing = {"v": 1, "listed": True, "category": "games", "tags": ["检查"], "lang": "zh-Hans"}
st, res = put_state(HS2, bob, space, LISTING, listing)
need("list the community", st, res)
atexit.register(put_state, HS2, bob, space, LISTING, {"v": 1, "listed": False})
for room in (space, chat):
    st, res = join(HS1, alice, room, "hs2.usir.test")
    need("alice joins bob's community", st, res)

bodies = [f"第一条 {tag}", f"第二条辱骂 {tag}", f"第三条辱骂 {tag}"]
first = megolm_session(chat, bodies, [1])
other = megolm_session(chat, [f"另一批 {tag}"], [0])
encrypted = [send_encrypted(HS2, bob, chat, first, i) for i in range(3)]
encrypted.append(send_encrypted(HS2, bob, chat, other, 0))
plain = send(HS2, bob, chat, f"明文广告 {tag}")
own = send(HS1, alice, chat, f"alice 自己的 {tag}")
need(
    "bob's messages reach hs1",
    200 if all(arrives(HS1, alice, chat, e) for e in [*encrypted, plain]) else 0,
    {},
)
key = first["exports"]["1"]
comment = f"群主在群里骂人 {tag}"

# The reporter's own event cannot be cited.
own_evidence = {"type": "room", "room_id": chat, "event_ids": [own]}
st, res = report(
    {
        "v": 1,
        "target": {
            "kind": "community",
            "community": {"server_name": "hs2.usir.test", "space_id": space},
        },
        "reason": "harassment",
        "evidence": [own_evidence],
    },
    alice,
)
check(
    "citing the reporter's own message: 400 USIR_GOVERNANCE_EVIDENCE_INVALID",
    (st, res.get("errcode")) == (400, "USIR_GOVERNANCE_EVIDENCE_INVALID"),
    got(st, res),
)

# AC6: the community report with the session key.
target = {"kind": "community", "community": {"server_name": "hs2.usir.test", "space_id": space}}
body = {
    "v": 1,
    "target": target,
    "reason": "harassment",
    "comment": comment,
    "evidence": [
        {"type": "megolm", "room_id": chat, "event_ids": encrypted, "session_key": key},
        {"type": "room", "room_id": chat, "event_ids": [plain]},
    ],
}
st, res = report(body, alice)
check("alice's report of the community is taken", st == 200, got(st, res))
report_id = res.get("report_id", "")
statuses = [(e.get("event_id"), e.get("status")) for e in res.get("evidence", [])]
check(
    "the two messages from the export on are verified with her key",
    statuses[1:3] == [(encrypted[1], "verified"), (encrypted[2], "verified")],
    statuses,
)
check(
    "the message before the export and the one of another session are failed",
    statuses[0] == (encrypted[0], "failed") and statuses[3] == (encrypted[3], "failed"),
    statuses,
)
check("the plain message is read from hs1's copy", statuses[4:] == [(plain, "verified")], statuses)
check(
    "recipients: hs1, bob's server and the directory",
    res.get("recipients")
    == [
        {"kind": "this_server"},
        {"kind": "community_server", "server_name": "hs2.usir.test"},
        {"kind": "directory", "server_name": "directory"},
    ],
    res.get("recipients"),
)

# What hs1's operator sees.
st, res = admin("GET", f"/reports/{report_id}")
details = res.get("report", {}) if st == 200 else {}
check(
    "the operator sees the report, the reporter and the results",
    details.get("reporter") == alice_id
    and details.get("comment") == comment
    and details.get("verified_count") == 3
    and details.get("listed") is True,
    got(st, res),
)
failures = [e.get("failure") for e in details.get("evidence", [])]
check(
    "why they failed: before_export, other_session",
    failures[0] == "before_export" and failures[3] == "other_session",
    failures,
)
check(
    "the details hold no content and no key",
    all("content" not in e for e in details.get("evidence", [])) and key not in json.dumps(details),
    "content or key in the details",
)
st, res = admin("POST", f"/reports/{report_id}/decrypt")
shown = [e.get("content", {}).get("body") for e in res.get("evidence", [])] if st == 200 else []
check(
    "decrypt shows what bob sent",
    shown[1:3] == bodies[1:3] and shown[4] == f"明文广告 {tag}" and shown[0] is None,
    got(st, res),
)
st, res = admin("GET", f"/reports/{report_id}")
check(
    "showing the content is recorded",
    isinstance(res.get("report", {}).get("evidence_viewed_ts"), int),
    got(st, res),
)

# The private chat with carol: her message and two direct messages.
st, res = req(
    HS1,
    "POST",
    "/_matrix/client/v3/createRoom",
    {"preset": "trusted_private_chat", "is_direct": True, "invite": [carol_id]},
    alice,
)
need("alice starts a private chat with carol", st, res)
dm_room = res["room_id"]
st, res = join(HS2, carol, dm_room, "hs1.usir.test")
need("carol joins", st, res)
threat = send(HS2, carol, dm_room, f"你给我等着 {tag}")
need("carol's message reaches hs1", 200 if arrives(HS1, alice, dm_room, threat) else 0, {})
dm_body = {
    "v": 1,
    "target": {"kind": "dm", "room_id": dm_room, "user_id": carol_id},
    "reason": "harassment",
    "evidence": [
        {"type": "room", "room_id": dm_room, "event_ids": [threat]},
        {
            "type": "direct",
            "messages": [
                {
                    "from": "reported",
                    "ts": int(time.time() * 1000) - 60_000,
                    "body": f"直连威胁 {tag}",
                },
                {"from": "reporter", "ts": int(time.time() * 1000) - 30_000, "body": "别再找我"},
            ],
        },
    ],
}
st, res = report(dm_body, alice)
dm_report = res.get("report_id", "")
check(
    "the chat report: her message verified, the direct messages unverified",
    st == 200
    and [e.get("status") for e in res.get("evidence", [])]
    == ["verified", "unverified", "unverified"],
    got(st, res),
)
check(
    "it goes to carol's server too",
    res.get("recipients")
    == [{"kind": "this_server"}, {"kind": "peer_server", "server_name": "hs2.usir.test"}],
    res.get("recipients"),
)
st, res = report({**dm_body, "forward": False, "evidence": []}, alice)
check(
    "not forwarded: only hs1",
    st == 200 and res.get("recipients") == [{"kind": "this_server"}],
    res.get("recipients"),
)
st, res = report({"v": 1, "target": target, "reason": "spam", "forward": False}, alice)
check(
    "not forwarded, a listed community: hs1 and the directory",
    st == 200
    and res.get("recipients")
    == [{"kind": "this_server"}, {"kind": "directory", "server_name": "directory"}],
    res.get("recipients"),
)
st, res = report(
    {"v": 1, "target": {"kind": "dm", "room_id": chat, "user_id": bob_id}, "reason": "harassment"},
    alice,
)
check(
    "a community channel is no private chat: 400 USIR_GOVERNANCE_TARGET_INVALID",
    (st, res.get("errcode")) == (400, "USIR_GOVERNANCE_TARGET_INVALID"),
    got(st, res),
)

# Resolving and the list.
st, res = admin(
    "PUT",
    f"/reports/{dm_report}/resolution",
    {"v": 1, "outcome": "action_taken", "note": f"已转交 {tag}"},
)
check(
    "the operator resolves the chat report",
    st == 200 and res.get("report", {}).get("state") == "resolved",
    got(st, res),
)
st, res = admin("GET", "/reports?state=open")
open_ids = [r.get("report_id") for r in res.get("items", [])] if st == 200 else []
st, res = admin("GET", "/reports?state=resolved")
resolved_ids = [r.get("report_id") for r in res.get("items", [])] if st == 200 else []
check(
    "the lists by state",
    report_id in open_ids and dm_report in resolved_ids and dm_report not in open_ids,
    (len(open_ids), len(resolved_ids)),
)
st, res = admin("DELETE", f"/reports/{dm_report}/resolution")
check("reopening", st == 200 and res.get("report", {}).get("state") == "open", got(st, res))
st, res = req(HS1, "GET", ADMIN + f"/reports/{report_id}")
check(
    "no admin session, no report",
    (st, res.get("errcode")) == (401, "USIR_ADMIN_SESSION_REQUIRED"),
    got(st, res),
)

# What hs1 keeps and logs.
# Every report of the dev env, this run's among them: the key and the bodies carry this
# run's tag, so no older row can hold them.
rows = psql("hs1-db", "synapse", "synapse", "SELECT r::text FROM usir_governance_reports r")
check("hs1's database has the reports", report_id in rows and dm_report in rows, "rows missing")
check(
    "hs1's database holds neither the session key nor the content",
    key not in rows and not any(b in rows for b in [*bodies, f"明文广告 {tag}", f"直连威胁 {tag}"]),
    "key or content stored in the clear",
)
log = logs("hs1", started)
check("hs1's log records the reports", f"report {report_id} taken: 5 evidence entries" in log, "")
check(
    "hs1's log has no key, content, comment or note",
    not any(s in log for s in [key, *bodies, comment, f"直连威胁 {tag}", f"已转交 {tag}"]),
    "found in the log",
)
check(
    "hs1's log has the operator's actions",
    f"report.view_evidence {report_id}" in log and f"report.resolve {dm_report}" in log,
    "",
)

sys.exit(results.finish())
