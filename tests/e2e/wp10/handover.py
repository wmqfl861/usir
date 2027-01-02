# SPDX-License-Identifier: AGPL-3.0-only
"""Reports handed over from hs1 to hs2 (AC7, R10-04): hs2 plays the official server.

    tools/dev/env.sh up
    python3 tests/e2e/wp10/handover.py

Needs each server's own evidence key (governance.evidence_key_path), which
tools/dev/env.sh up makes. Uses only the standard library; the Megolm messages are
made inside the hs1 container (megolm_sender.py). hs1 and hs2 restart once at the
start, so that they run the module code of this checkout. The admin sessions come from
one-time login links; neither is printed, nor is a message key. Every account is new.

bob of hs2 has a community that is not listed; alice of hs1 is in its chat channel and
reports it, with three encrypted messages of bob's, each with its key, and a plain one:
hs2's backend gets the report and its evidence, checked again by hs2 against its own
copy, and never sees alice's account. carol of hs2 harasses alice in a private chat, with
a message and a picture: hs2's backend gets that report too. carol then deletes the
picture's message, and hs2 gives the picture to nobody any more; both operators still see
it, as each server kept what it held with its own report. Not forwarded, hs2 gets
neither report. A forged
announcement in hs1's name is dropped: hs1 knows no such report. Announcements that name a
server which never answers do not keep alice's next report away: hs2 lets one caller have
ten of them waiting, and the next free fetch is for somebody else. bob's second community
is listed: alice's reports of it go into the directory's queue too, forwarded or not,
fetched back from hs1, and a forged announcement to the directory is dropped as well.
One of them cites messages that bob sent with a changed client, so that a server could
fail on them although every app shows them: written another way than Megolm does, with
a byte that is not UTF-8 and a U+0000; nearly as long as an event can be; nested very
deep. hs1, hs2 and the directory all keep the report, and what the messages say.
Before sending, the app's preview of the recipients lists the same servers the reports
went to. (That a pickup token works once is checked by the module's tests,
tests/governance/test_handover.py, and the directory's,
server/directory/tests/reports.rs.)

Ten minutes after a report was picked up hs1 announces it once more; this does not wait
for them. hs2 and the directory say that they have it, and that is the end. One that hs2
has lost, as if the answer with it had never come, it fetches again.

What anybody does to the room afterwards keeps no report away: carol marks another chat
as a channel of bob's community, lets eve into it, bans alice from it and leaves with
eve, so that nobody of either server is in it; alice turns down a chat request of
carol's; bob bans alice, the only one from hs1, from his community; hs2's operator
closes the other one, and bob dissolves it before its days are over. alice can report each
of them, and both servers check what was said against their own copies. What was said in
the marked chat does not pass for said in bob's community, and a chat alice has nothing to
do with is refused as before.
"""

import atexit
import base64
import contextlib
import json
import secrets
import subprocess
import sys
import time

from devenv import (
    ADMIN,
    COMPOSE,
    DIRECTORY,
    HS1,
    HS2,
    Results,
    admin_session,
    arrives,
    community,
    compose,
    confirm_file,
    directory_rows,
    download,
    handed_to,
    in_directory_queue,
    join,
    log_time,
    login,
    logs,
    look_kept,
    megolm_session,
    need,
    psql,
    put_state,
    q,
    redact,
    req,
    send,
    send_encrypted,
    upload_for_chat,
    wait_healthy,
)

LISTING = "org.usir.community.listing"
ONE, TWO = "hs1.usir.test", "hs2.usir.test"
#: The port of ``silent_server`` in hs1's container.
SILENT_PORT = 8499

results = Results()
check = results.check
started = log_time()

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
cookies = {HS1: admin_session("hs1", HS1), HS2: admin_session("hs2", HS2)}


def admin(base, method, path, body=None):
    return req(base, method, ADMIN + path, body, cookie=cookies[base])


def got(st, res):
    return f"http {st} {res.get('errcode')}"


def report(body, token):
    return req(HS1, "POST", "/_usir/client/v1/reports", body, token)


def preview(target, token, forward=True):
    """The recipients the app shows before sending (previewReportRecipients)."""
    body = {"v": 1, "target": target, "forward": forward}
    st, res = req(HS1, "POST", "/_usir/client/v1/reports/recipients", body, token)
    return res.get("recipients") if st == 200 else got(st, res)


def handed_to_hs2(source_report_id, tries=60):
    """hs2's copy of a report of hs1, waiting for the hand-over; None when none came."""
    return handed_to(HS2, cookies[HS2], source_report_id, tries)


def directory_lists(space_id, tries=60):
    """Whether the directory has the community, waiting for its pull."""
    for _ in range(tries):
        if f'"space_id":"{space_id}","status":"listed"' in directory_rows("entries"):
            return True
        time.sleep(0.5)
    return False


def handed_over(report_id, want, tries=30):
    """hs1's view of where the report went, once it says ``want`` (or the last view)."""
    seen = None
    for _ in range(tries):
        st, res = admin(HS1, "GET", f"/reports/{report_id}")
        seen = res.get("report", {}).get("handed_over") if st == 200 else None
        if seen == want:
            break
        time.sleep(0.5)
    return seen


def act(base, token, room, action, **body):
    st, res = req(base, "POST", f"/_matrix/client/v3/rooms/{q(room)}/{action}", body, token)
    need(action, st, res)


def chat_with(base, token, user):
    """A new chat; the user's server has the invite when this returns."""
    st, res = req(
        base,
        "POST",
        "/_matrix/client/v3/createRoom",
        {"preset": "private_chat", "is_direct": True, "invite": [user]},
        token,
    )
    need("start a chat", st, res)
    return res["room_id"]


def is_out_of(base, token, *rooms):
    st, res = req(base, "GET", "/_matrix/client/v3/joined_rooms", token=token)
    return st == 200 and not set(rooms) & set(res["joined_rooms"])


def until(step, seen, tries=120):
    for _ in range(tries):
        if seen():
            return
        time.sleep(0.5)
    need(step, 0, {})


def checked(evidence):
    return [(e.get("status"), e.get("verified_by")) for e in evidence or []]


def written_oddly(ciphertext):
    """The same message as a changed client can send it: the index of another message
    first, its own fields in the other order, and between them a field that nobody
    knows. The MAC and the signature cover the usual way to write it, so apps open it."""
    data = base64.b64decode(ciphertext + "=" * (-len(ciphertext) % 4))
    version, index, encrypted, end = data[:1], data[1:3], data[3:-72], data[-72:]
    data = version + b"\x08\x7f" + encrypted + b"\x1a\x03abc" + index + end
    return base64.b64encode(data).decode("ascii").rstrip("=")


def nested(levels):
    value = "x"
    for _ in range(levels):
        value = {"deeper": value}
    return value


tag = str(time.time_ns())
alice, alice_id = login(HS1, f"alice{tag}")
bob, bob_id = login(HS2, f"bob{tag}")
carol, carol_id = login(HS2, f"carol{tag}")

# bob's community on hs2, not listed; alice of hs1 in its chat channel.
space, chat = community(HS2, bob, "转交检查")
st, res = put_state(HS2, bob, space, LISTING, {"v": 1, "listed": False})
need("keep the community out of the directory", st, res)
for room in (space, chat):
    st, res = join(HS1, alice, room, TWO)
    need("alice joins bob's community", st, res)

bodies = [f"第一条 {tag}", f"第二条辱骂 {tag}", f"第三条辱骂 {tag}"]
session = megolm_session(chat, bodies)
keys = session["message_keys"]
encrypted = [send_encrypted(HS2, bob, chat, session, i) for i in range(3)]
plain = send(HS2, bob, chat, f"明文辱骂 {tag}")
need(
    "bob's messages reach hs1",
    200 if all(arrives(HS1, alice, chat, e) for e in [*encrypted, plain]) else 0,
    {},
)
comment = f"群主骂人 {tag}"
target = {"kind": "community", "community": {"server_name": TWO, "space_id": space}}

# AC7: a self-hosted server's user reports a community of the official server.
st, res = report(
    {
        "v": 1,
        "target": target,
        "reason": "harassment",
        "comment": comment,
        "evidence": [
            {
                "type": "megolm",
                "room_id": chat,
                "events": [
                    {"event_id": e, "message_key": k} for e, k in zip(encrypted, keys, strict=True)
                ],
            },
            {"type": "room", "room_id": chat, "event_ids": [plain]},
        ],
    },
    alice,
)
check("alice's report is taken", st == 200, got(st, res))
report_id = res.get("report_id", "")
check(
    "it goes to bob's server",
    res.get("recipients")
    == [{"kind": "this_server"}, {"kind": "community_server", "server_name": TWO}],
    res.get("recipients"),
)
copy = handed_to_hs2(report_id)
check("hs2's backend has the report", copy is not None, "not handed over")
copy = copy or {}
check(
    "from hs1, with the comment, without alice's account",
    copy.get("from_server") == ONE
    and copy.get("origin") == "inbound"
    and copy.get("comment") == comment
    and "reporter" not in copy
    and alice_id not in json.dumps(copy),
    "",
)
evidence = [
    (e.get("event_id"), e.get("status"), e.get("verified_by")) for e in copy.get("evidence", [])
]
check(
    "hs2 checked the evidence itself, the encrypted messages with the handed-over keys",
    evidence == [(e, "verified", TWO) for e in [*encrypted, plain]]
    and copy.get("verified_here_count") == copy.get("verified_count") == 4,
    evidence,
)
st, res = admin(HS2, "POST", f"/reports/{copy.get('report_id', 'r_x')}/decrypt")
shown = [e.get("content", {}).get("body") for e in res.get("evidence", [])] if st == 200 else []
check("hs2's operator sees what bob sent", shown == [*bodies, f"明文辱骂 {tag}"], got(st, res))
check(
    "hs1 records the pickup",
    handed_over(report_id, [{"kind": "community_server", "server_name": TWO, "state": "picked_up"}])
    == [{"kind": "community_server", "server_name": TWO, "state": "picked_up"}],
    "",
)

# Harassment in a private chat goes to the other account's server.
st, res = req(
    HS1,
    "POST",
    "/_matrix/client/v3/createRoom",
    {"preset": "trusted_private_chat", "is_direct": True, "invite": [carol_id]},
    alice,
)
need("alice starts a private chat with carol", st, res)
dm_room = res["room_id"]
st, res = join(HS2, carol, dm_room, ONE)
need("carol joins", st, res)
threat = send(HS2, carol, dm_room, f"你给我等着 {tag}")
photo = secrets.token_bytes(50_000)
photo_uri, claim = upload_for_chat(HS2, carol, photo)
photo_session = megolm_session(
    dm_room, [{"msgtype": "m.image", "body": "dot.png", "file": {"url": photo_uri}}]
)
keys += photo_session["message_keys"]
photo_event = send_encrypted(HS2, carol, dm_room, photo_session, 0)
confirm_file(HS2, carol, claim, dm_room, photo_event)
need(
    "carol's messages reach hs1",
    200 if all(arrives(HS1, alice, dm_room, e) for e in (threat, photo_event)) else 0,
    {},
)
need("alice loads the picture", 200 if download(HS1, alice, photo_uri) == photo else 0, {})
dm_target = {"kind": "dm", "room_id": dm_room, "user_id": carol_id}
cited = {"event_id": photo_event, "message_key": photo_session["message_keys"][0]}
st, res = report(
    {
        "v": 1,
        "target": dm_target,
        "reason": "harassment",
        "evidence": [
            {"type": "room", "room_id": dm_room, "event_ids": [threat]},
            {"type": "megolm", "room_id": dm_room, "events": [cited]},
        ],
    },
    alice,
)
dm_report = res.get("report_id", "")
check("alice's report of carol is taken", st == 200, got(st, res))
dm_copy = handed_to_hs2(dm_report) or {}
check(
    "carol's server has it, her messages checked there",
    dm_copy.get("target") == dm_target
    and [(e.get("status"), e.get("verified_by")) for e in dm_copy.get("evidence", [])]
    == [("verified", TWO)] * 2
    and alice_id not in json.dumps(dm_copy),
    "",
)
redact(HS2, carol, dm_room, photo_event)
until("hs2 deletes the picture", lambda: download(HS2, carol, photo_uri) == 404)
for base, name, own_report in ((HS2, "hs2", dm_copy.get("report_id")), (HS1, "hs1", dm_report)):
    answer = look_kept(base, cookies[base], photo_uri, report_id=own_report)
    check(
        f"carol deletes the picture: {name}'s operator still sees it, kept with {name}'s report",
        answer == (photo, own_report),
        answer if answer[0] != photo else answer[1],
    )

# AC7: a listed community's reports also go into the directory's queue, forwarded or
# not; the directory fetches them back from hs1.
listed, listed_chat = community(HS2, bob, "目录举报检查")
listing = {"v": 1, "listed": True, "category": "games", "tags": ["检查"], "lang": "zh-Hans"}
st, res = put_state(HS2, bob, listed, LISTING, listing)
need("list bob's second community", st, res)
atexit.register(put_state, HS2, bob, listed, LISTING, {"v": 1, "listed": False})
for room in (listed, listed_chat):
    st, res = join(HS1, alice, room, TWO)
    need("alice joins bob's second community", st, res)
need("the directory lists it", 200 if directory_lists(listed) else 0, {})
spam = send(HS2, bob, listed_chat, f"目录里的广告 {tag}")
crafted = megolm_session(
    listed_chat,
    [
        f"坏字节\udcff和空字符\x00 {tag}",
        f"{tag} " + "长" * 15_700,
        {"msgtype": "m.text", "body": f"很深 {tag}", "org.example.deep": nested(100)},
    ],
)
crafted["ciphertexts"][0] = written_oddly(crafted["ciphertexts"][0])
keys += crafted["message_keys"]
crafted_events = [send_encrypted(HS2, bob, listed_chat, crafted, i) for i in range(3)]
need(
    "bob's messages reach hs1",
    200 if all(arrives(HS1, alice, listed_chat, e) for e in [spam, *crafted_events]) else 0,
    {},
)
#: What every app shows of them, and the reports with them.
said = [
    f"目录里的广告 {tag}",
    f"坏字节\ufffd和空字符\x00 {tag}",
    f"{tag} " + "长" * 15_700,
    f"很深 {tag}",
]
listed_target = {"kind": "community", "community": {"server_name": TWO, "space_id": listed}}
listed_comment = f"上架的社群发广告 {tag}"
st, res = report(
    {
        "v": 1,
        "target": listed_target,
        "reason": "spam",
        "comment": listed_comment,
        "evidence": [
            {"type": "room", "room_id": listed_chat, "event_ids": [spam]},
            {
                "type": "megolm",
                "room_id": listed_chat,
                "events": [
                    {"event_id": e, "message_key": k}
                    for e, k in zip(crafted_events, crafted["message_keys"], strict=True)
                ],
            },
        ],
    },
    alice,
)
listed_report = res.get("report_id", "")
statuses = [(e.get("event_id"), e.get("status")) for e in res.get("evidence", [])]
check(
    "hs1 opens what bob sent with a changed client",
    statuses == [(e, "verified") for e in [spam, *crafted_events]],
    statuses or got(st, res),
)
st2, res2 = report({"v": 1, "target": listed_target, "reason": "scam", "forward": False}, alice)
listed_kept = res2.get("report_id", "")
check(
    "the reports of the listed community go to the directory, forwarded or not",
    st == 200
    and st2 == 200
    and res.get("recipients")
    == [
        {"kind": "this_server"},
        {"kind": "community_server", "server_name": TWO},
        {"kind": "directory", "server_name": "directory"},
    ]
    and res2.get("recipients")
    == [{"kind": "this_server"}, {"kind": "directory", "server_name": "directory"}],
    (got(st, res), got(st2, res2)),
)
queued = in_directory_queue([listed_report, listed_kept])
check(
    "the directory's queue has both, from hs1, open",
    sorted(queued) == sorted([listed_report, listed_kept])
    and all(
        r["from_server"] == ONE
        and r["server_name"] == TWO
        and r["space_id"] == listed
        and r["state"] == "open"
        for r in queued.values()
    ),
    sorted(queued),
)
queued_report = queued.get(listed_report, {}).get("report", {})
check(
    "with the comment and the evidence as hs1 checked it, without alice's account",
    queued_report.get("comment") == listed_comment
    and [
        (e.get("event_id"), e.get("status"), e.get("verified_by"), e.get("content", {}).get("body"))
        for e in queued_report.get("evidence", [])
    ]
    # PostgreSQL keeps no U+0000 in JSON.
    == [
        (e, "verified", ONE, body.replace("\x00", "\ufffd"))
        for e, body in zip([spam, *crafted_events], said, strict=True)
    ]
    and alice_id not in json.dumps(queued),
    "",
)
check(
    "hs1 records the pickups of hs2 and the directory",
    handed_over(
        listed_report,
        [
            {"kind": "community_server", "server_name": TWO, "state": "picked_up"},
            {"kind": "directory", "server_name": "directory", "state": "picked_up"},
        ],
    )
    == [
        {"kind": "community_server", "server_name": TWO, "state": "picked_up"},
        {"kind": "directory", "server_name": "directory", "state": "picked_up"},
    ],
    "",
)
listed_copy = handed_to_hs2(listed_report)
check(
    "hs2 has the forwarded one only",
    listed_copy is not None and handed_to_hs2(listed_kept, tries=1) is None,
    "",
)
listed_copy = listed_copy or {}
evidence = [
    (e.get("event_id"), e.get("status"), e.get("verified_by"))
    for e in listed_copy.get("evidence", [])
]
st, res = admin(HS2, "POST", f"/reports/{listed_copy.get('report_id', 'r_x')}/decrypt")
shown = [e.get("content", {}).get("body") for e in res.get("evidence", [])] if st == 200 else []
check(
    "hs2 opens bob's messages, too, and its operator sees what they say",
    evidence == [(e, "verified", TWO) for e in [spam, *crafted_events]] and shown == said,
    (evidence, got(st, res)),
)
forged_listed = "r_" + secrets.token_urlsafe(16)[:22]
st, res = req(
    DIRECTORY,
    "POST",
    "/v1/reports",
    {
        "v": 1,
        "from_server": ONE,
        "report_id": forged_listed,
        "pickup_token": secrets.token_urlsafe(32)[:43],
    },
)
check(
    "the directory answers a forged announcement at once",
    (st, res) == (202, {"v": 1, "known": False}),
    got(st, res),
)
time.sleep(3)
check(
    "and keeps nothing of it",
    in_directory_queue([forged_listed], tries=1) == {},
    "",
)

# Not forwarded: neither server gets it.
st, res = report({"v": 1, "target": dm_target, "reason": "spam", "forward": False}, alice)
kept = res.get("report_id", "")
st2, res2 = report({"v": 1, "target": target, "reason": "spam", "forward": False}, alice)
kept_community = res2.get("report_id", "")
check(
    "not forwarded: the reports stay on hs1",
    st == 200
    and st2 == 200
    and res.get("recipients") == res2.get("recipients") == [{"kind": "this_server"}],
    (got(st, res), got(st2, res2)),
)
# What the app shows before sending: the servers each of the reports above went to.
this, there = {"kind": "this_server"}, {"kind": "community_server", "server_name": TWO}
in_directory = {"kind": "directory", "server_name": "directory"}
shown = [
    preview(target, alice),
    preview(dm_target, alice),
    preview(listed_target, alice),
    preview(listed_target, alice, forward=False),
    preview(dm_target, alice, forward=False),
    preview(target, alice, forward=False),
]
check(
    "the preview lists the recipients the reports got",
    shown
    == [
        [this, there],
        [this, {"kind": "peer_server", "server_name": TWO}],
        [this, there, in_directory],
        [this, in_directory],
        [this],
        [this],
    ],
    shown,
)
time.sleep(5)
check(
    "hs2 has neither",
    handed_to_hs2(kept, tries=1) is None and handed_to_hs2(kept_community, tries=1) is None,
    "",
)

# What anybody does to the room afterwards keeps no report away. The first chat gets all
# that a channel of bob's community says of itself, eve comes in and alice is banned; then
# carol and eve leave, so that hs2 has nobody in it either.
eve, eve_id = login(HS2, f"eve{tag}")
last_word = f"举报也没有用 {tag}"
left_chat = chat_with(HS2, carol, alice_id)
st, res = join(HS1, alice, left_chat, TWO)
need("alice joins carol's chat", st, res)
said_there = send(HS2, carol, left_chat, last_word)
need("carol's message reaches hs1", 200 if arrives(HS1, alice, left_chat, said_there) else 0, {})
for event_type, state_key, content in (
    ("org.usir.channel", "", {"v": 1, "space_id": space, "key": "general", "kind": "chat"}),
    ("m.space.parent", space, {"via": [TWO], "canonical": True}),
):
    st, res = put_state(HS2, carol, left_chat, event_type, content, state_key)
    need("carol marks the chat as a channel", st, res)
act(HS2, carol, left_chat, "invite", user_id=eve_id)
st, res = join(HS2, eve, left_chat, TWO)
need("eve comes into the chat", st, res)
act(HS2, carol, left_chat, "ban", user_id=alice_id)
until("alice is out of the chat", lambda: is_out_of(HS1, alice, left_chat))
for token in (eve, carol):
    act(HS2, token, left_chat, "leave")
from_the_chat = [{"type": "room", "room_id": left_chat, "event_ids": [said_there]}]
st, res = report(
    {
        "v": 1,
        "target": {"kind": "dm", "room_id": left_chat, "user_id": carol_id},
        "reason": "harassment",
        "evidence": from_the_chat,
    },
    alice,
)
check(
    "carol cannot keep a chat from being reported by letting eve in and banning alice",
    st == 200 and [e["status"] for e in res["evidence"]] == ["verified"],
    got(st, res),
)
left_copy = handed_to_hs2(res.get("report_id", "")) or {}
check(
    "nor by leaving it: hs2 takes the report and finds what she said",
    checked(left_copy.get("evidence")) == [("verified", TWO)],
    left_copy.get("evidence"),
)
st, res = report(
    {"v": 1, "target": target, "reason": "scam", "evidence": from_the_chat, "forward": False},
    alice,
)
check(
    "what was said in it does not pass for said in bob's community",
    (st, res.get("errcode")) == (400, "USIR_GOVERNANCE_EVIDENCE_INVALID"),
    got(st, res),
)

# A chat request alice turns down. Without a message on any server, what she adds is a lead.
request = chat_with(HS2, carol, alice_id)
act(HS1, alice, request, "leave")
note = f"又是我 {tag}"
wrote = {"from": "reported", "ts": int(time.time() * 1000) - 60_000, "body": note}
st, res = report(
    {
        "v": 1,
        "target": {"kind": "dm", "room_id": request, "user_id": carol_id},
        "reason": "harassment",
        "evidence": [{"type": "direct", "messages": [wrote]}],
    },
    alice,
)
check("a chat request can be reported after it was turned down", st == 200, got(st, res))
request_copy = handed_to_hs2(res.get("report_id", "")) or {}
check(
    "hs2 takes that one, too",
    checked(request_copy.get("evidence")) == [("unverified", None)],
    request_copy.get("evidence"),
)
theirs = chat_with(HS2, carol, eve_id)
st, res = report(
    {"v": 1, "target": {"kind": "dm", "room_id": theirs, "user_id": carol_id}, "reason": "spam"},
    alice,
)
check(
    "a chat alice has nothing to do with is refused",
    (st, res.get("errcode")) == (400, "USIR_GOVERNANCE_TARGET_INVALID"),
    got(st, res),
)

# bob bans alice from his community, where she is the only one from hs1.
act(HS2, bob, space, "ban", user_id=alice_id)
until("alice is out of the community", lambda: is_out_of(HS1, alice, space, chat))
st, res = report(
    {
        "v": 1,
        "target": target,
        "reason": "harassment",
        "evidence": [
            {
                "type": "megolm",
                "room_id": chat,
                "events": [{"event_id": encrypted[1], "message_key": keys[1]}],
            },
            {"type": "room", "room_id": chat, "event_ids": [plain]},
        ],
    },
    alice,
)
check(
    "somebody a community has banned can report it with what was said there",
    st == 200 and [e["status"] for e in res["evidence"]] == ["verified"] * 2,
    got(st, res),
)
banned_copy = handed_to_hs2(res.get("report_id", "")) or {}
check(
    "hs2 checks that against its own copy",
    checked(banned_copy.get("evidence")) == [("verified", TWO)] * 2,
    banned_copy.get("evidence"),
)

# hs2's operator closes the other community, which freezes it for some days, and bob, who
# owns it, dissolves it at once. The admin API answers "no such community" from the moment
# everybody is out; the space stays for days, the channels for some minutes.
closure = f"/communities/{q(listed)}/closure"
st, res = admin(HS2, "POST", closure, {"v": 1})
need("hs2's operator closes the community", st, res)
now = {"v": 1, "dissolved_ts": time.time_ns() // 1_000_000}
st, res = put_state(HS2, bob, listed, "org.usir.community.dissolved", now)
need("its owner dissolves it", st, res)
until("the community is over", lambda: admin(HS2, "POST", closure, {"v": 1})[0] == 404)
until("alice is out of its space", lambda: is_out_of(HS1, alice, listed))
st, res = report(
    {
        "v": 1,
        "target": listed_target,
        "reason": "scam",
        "evidence": [{"type": "room", "room_id": listed_chat, "event_ids": [spam]}],
    },
    alice,
)
check(
    "a closed community can still be reported, no longer to the directory",
    st == 200
    and [e["status"] for e in res["evidence"]] == ["verified"]
    and res["recipients"] == [this, there],
    got(st, res),
)
closed_copy = handed_to_hs2(res.get("report_id", "")) or {}
check(
    "hs2 takes the report and still finds the message",
    checked(closed_copy.get("evidence")) == [("verified", TWO)],
    closed_copy.get("evidence"),
)


@contextlib.contextmanager
def silent_server():
    """In hs1's container, a server that takes every connection and never says a word.

    Synapse's own plain HTTP port will not do: hs2 greets it in TLS, and in one greeting
    of about sixty the random part has a line break, which HTTP answers at once."""
    program = f"""
import socket, sys
with socket.create_server(("", {SILENT_PORT}), backlog=64):
    print("up", flush=True)
    sys.stdin.read()
"""
    with subprocess.Popen(  # noqa: S603
        [*COMPOSE, "exec", "-T", "hs1", "python", "-c", program],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
    ) as server:
        need("start the silent server", 200 if server.stdout.readline() == b"up\n" else 0, {})
        yield f"hs1:{SILENT_PORT}"


def announce_to_hs2(from_server):
    """An announcement of a report that was never made: its ID, and hs2's answer."""
    report_id = "r_" + secrets.token_urlsafe(16)[:22]
    body = {
        "v": 1,
        "report_id": report_id,
        "from_server": from_server,
        "pickup_token": secrets.token_urlsafe(32)[:43],
    }
    return report_id, *req(HS2, "POST", "/_usir/public/v1/reports/inbound", body)


# A forged announcement: hs1 never made this report, so hs2 drops it.
forged, st, res = announce_to_hs2(ONE)
check(
    "hs2 answers the forged announcement at once",
    (st, res) == (200, {"v": 1, "known": False}),
    got(st, res),
)
time.sleep(5)
check("hs2 keeps nothing of it", handed_to_hs2(forged, tries=1) is None, "")

# Many of them, of a server that never answers. hs2 waits 20 seconds for each: one after
# the other, alice's next report would have to wait for minutes, and longer the more there
# are.
with silent_server() as silent:
    answers = [announce_to_hs2(silent)[1] for _ in range(11)]
    check("one caller has ten reports waiting at most", answers == [200] * 10 + [429], answers)
    since = time.monotonic()
    st, res = report(
        {
            "v": 1,
            "target": listed_target,
            "reason": "scam",
            "comment": f"还在骗 {tag}",  # without it, it would be the report from before
            "evidence": [{"type": "room", "room_id": listed_chat, "event_ids": [spam]}],
        },
        alice,
    )
    behind = handed_to_hs2(res.get("report_id", "")) if st == 200 else None
check(
    "alice's next report gets to hs2 all the same",
    behind is not None,
    got(st, res) if st != 200 else f"not after {time.monotonic() - since:.0f} s",
)

# What hs2 keeps and logs.
rows = psql("hs2-db", "synapse", "synapse", "SELECT r::text FROM usir_governance_reports r")
check("hs2's database has the reports", report_id in rows and dm_report in rows, "rows missing")
check(
    "hs2's database has neither alice's account nor the message keys nor the content",
    not any(
        s in rows for s in [alice_id, *keys, *bodies, *said, f"你给我等着 {tag}", last_word, note]
    ),
    "",
)

# The first announcement after a pickup, which is due ten minutes later.
psql(
    "hs2-db",
    "synapse",
    "synapse",
    f"DELETE FROM usir_governance_reports WHERE source_report_id = '{report_id}'",  # noqa: S608
)
psql(
    "hs1-db",
    "synapse",
    "synapse",
    "UPDATE usir_governance_handovers SET next_try_ts = 0"  # noqa: S608
    f" WHERE report_id IN ('{report_id}', '{dm_report}', '{listed_report}')"
    " AND picked_up_ts IS NOT NULL AND next_try_ts IS NOT NULL",
)
again = handed_to_hs2(report_id, tries=120)
check("a report that did not arrive is fetched once more", again is not None, "not handed over")
check(
    "without the message keys, which hs2 had: hs1's word stands for the encrypted ones",
    checked((again or {}).get("evidence")) == [*[("verified", ONE)] * 3, ("verified", TWO)],
    checked((again or {}).get("evidence")),
)
has_it = [
    f"report {dm_report}: the peer_server has it",
    f"report {listed_report}: the community_server has it",
    f"report {listed_report}: the directory has it",
]
until("hs1 hears who has the others", lambda: all(s in logs("hs1", started) for s in has_it))
still_due = psql(
    "hs1-db",
    "synapse",
    "synapse",
    "SELECT 'due ' || report_id FROM usir_governance_handovers"  # noqa: S608
    f" WHERE report_id IN ('{dm_report}', '{listed_report}') AND next_try_ts IS NOT NULL",
)
check("nobody is told of them again", "due r_" not in still_due, still_due)

log2 = logs("hs2", started)
check(
    "hs2's log shows the hand-overs and the dropped forgery",
    "handed over by another server: 4 evidence entries, 4 verified here" in log2
    and "a report announcement was dropped: its server did not hand it over (answer 403)" in log2,
    "",
)
log1 = logs("hs1", started)
check(
    "hs1's log shows the pickups",
    f"report {report_id} picked up by the community_server" in log1
    and f"report {dm_report} picked up by the peer_server" in log1,
    "",
)
log3 = logs("directory", started)
check(
    "the directory's log shows the queued reports and the dropped forgery",
    log3.count("report received") >= 2 and "report announcement dropped: not handed over" in log3,
    "",
)
check(
    "no log has the keys, the contents or the comments, the directory's no account",
    not any(
        s in log
        for log in (log1, log2, log3)
        for s in [
            *keys,
            *bodies,
            comment,
            f"你给我等着 {tag}",
            *said,
            listed_comment,
            last_word,
            note,
        ]
    )
    and alice_id not in log3,
    "",
)
sys.exit(results.finish())
