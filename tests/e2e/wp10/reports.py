# SPDX-License-Identifier: AGPL-3.0-only
"""Reports through hs1, checked against hs1's own copy of the events, and what whoever
reported learns of them (AC6, R10-04, R10-05, R10-17).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/reports.py

Needs the evidence key in hs1's module config (governance.evidence_key_path), without
which hs1 keeps the check results but not the content. Uses only the standard library;
the Megolm messages are made inside the hs1 container (megolm_sender.py), which has
``cryptography``. hs1 and hs2 restart once at the start, so that they run the module
code of this checkout. The admin session comes from a one-time login link; neither is
printed, nor is a message key. Every account is new (a timestamp in the name).

bob of hs2 has a listed community; alice of hs1 is in its chat channel. bob sends six
end-to-end encrypted messages there, five of one Megolm session, the fourth of them an
edit of the third and the fifth a picture, and a plain one. alice reports the community
with the keys of the second and the third message, of the edit and of the picture: hs1
opens those four, and shows what the third said before and after the edit. The messages
around them do not open with these keys: she cites the first with the second's key and
the one of the other session with the third's, and both fail. The plain message is read
from hs1's copy. The opened picture message says where the encrypted picture is and what
opens it; it is on hs2 only, and hs1's operator gets it from there. Once he is reported,
bob takes another name in the channel and gives the community another: hs1's operator sees
both, the ones of now and the ones of then. carol of hs2 harasses alice in a private chat;
alice reports her with a message of the chat and two direct messages, which stay
unverified. dave of hs1 sends alice a picture in a private chat, and deletes it once she
has reported it: no user gets it any more, but hs1 kept it with the report, so that its
operator does, until they delete it. The same goes for the picture that dave went by. hs1's
operator sees the reports, with the names that bob and carol go by where they were
reported, the content only through decrypt, and resolves one; alice then learns that
something was done about it, and dave nothing. hs1's database and log hold neither the
message keys nor the content, the pictures' keys included.
"""

import atexit
import base64
import hashlib
import json
import re
import secrets
import sys
import time

from devenv import (
    ADMIN,
    HS1,
    HS2,
    Results,
    admin_session,
    arrives,
    community,
    compose,
    confirm_file,
    download,
    join,
    log_time,
    login,
    logs,
    look,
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
    upload,
    upload_for_chat,
    wait_healthy,
)

LISTING = "org.usir.community.listing"

results = Results()
check = results.check
started = log_time()

compose("restart", "hs1", "hs2")
wait_healthy(HS1)
wait_healthy(HS2)
cookie = admin_session("hs1", HS1)


def admin(method, path, body=None):
    return req(HS1, method, ADMIN + path, body, cookie=cookie)


def got(st, res):
    return f"http {st} {res.get('errcode')}"


def b64(data):
    return base64.b64encode(data).decode().rstrip("=")


def encrypted_file(uri, stored):
    """What a message says of its encrypted file: where it is and what opens it."""
    return {
        "v": "v2",
        "url": uri,
        "key": {
            "kty": "oct",
            "alg": "A256CTR",
            "ext": True,
            "k": base64.urlsafe_b64encode(secrets.token_bytes(32)).decode().rstrip("="),
            "key_ops": ["encrypt", "decrypt"],
        },
        "iv": b64(secrets.token_bytes(8) + bytes(8)),
        "hashes": {"sha256": b64(hashlib.sha256(stored).digest())},
    }


def report(body, token):
    return req(HS1, "POST", "/_usir/client/v1/reports", body, token)


def own_reports(token):
    """What the account behind the token learns of its reports: their resolutions, by ID."""
    st, res = req(HS1, "GET", "/_usir/client/v1/reports", token=token)
    return {r["report_id"]: r.get("resolution") for r in res["items"]} if st == 200 else st


def last_decided(token):
    """When the operator last decided about a report of the account, as its app asks every few
    minutes: what makes the app say so."""
    st, res = req(HS1, "GET", "/_usir/client/v1/account/standing", token=token)
    return res.get("report_decided_ts") if st == 200 else st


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
# In its chat channel bob goes by another name than elsewhere, and with a picture.
bob_there = {"displayname": f"大当家 {tag}", "avatar_url": upload(HS2, bob, b"a face", "image/png")}
there = {"membership": "join", **bob_there}
st, res = put_state(HS2, bob, chat, "m.room.member", there, bob_id)
need("bob takes another name in the channel", st, res)
renamed = res["event_id"]

bodies = [f"第一条 {tag}", f"第二条辱骂 {tag}", f"第三条辱骂 {tag}"]
edited, elsewhere = f"第三条改过了 {tag}", f"另一批 {tag}"
new_content = {"msgtype": "m.text", "body": edited}
# A picture as it lies on the server, encrypted. What is in it, the operator's page finds
# out (browser/governance.mjs); here it is any bytes.
picture = secrets.token_bytes(50_000)
picture_uri = upload(HS2, bob, picture, "application/octet-stream")
picture_file = encrypted_file(picture_uri, picture)
picture_key = picture_file["key"]["k"]
first = megolm_session(
    chat,
    [
        *bodies,
        {"msgtype": "m.text", "body": f"* {edited}", "m.new_content": new_content},
        {"msgtype": "m.image", "body": "dot.png", "file": picture_file},
    ],
)
other = megolm_session(chat, [elsewhere])
encrypted = [send_encrypted(HS2, bob, chat, first, i) for i in range(3)]
edit = {"rel_type": "m.replace", "event_id": encrypted[2]}
encrypted.append(send_encrypted(HS2, bob, chat, first, 3, relates_to=edit))
encrypted.append(send_encrypted(HS2, bob, chat, other, 0))
encrypted.append(send_encrypted(HS2, bob, chat, first, 4))
plain = send(HS2, bob, chat, f"明文广告 {tag}")
own = send(HS1, alice, chat, f"alice 自己的 {tag}")
need(
    "bob's messages reach hs1",
    200 if all(arrives(HS1, alice, chat, e) for e in [renamed, *encrypted, plain]) else 0,
    {},
)
# The key alice hands over for each. For the first and the one of the other session, which
# she does not mean to open, those of messages next to them.
second_key, third_key, edit_key, image_key = first["message_keys"][1:]
keys = [second_key, second_key, third_key, edit_key, third_key, image_key]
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

# AC6: the community report with a key for each message.
target = {"kind": "community", "community": {"server_name": "hs2.usir.test", "space_id": space}}
body = {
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
}
st, res = report(body, alice)
check("alice's report of the community is taken", st == 200, got(st, res))
report_id = res.get("report_id", "")
statuses = [(e.get("event_id"), e.get("status")) for e in res.get("evidence", [])]
check(
    "the messages whose keys she handed over are verified, the edit and the picture too",
    [*statuses[1:4], *statuses[5:6]] == [(e, "verified") for e in [*encrypted[1:4], encrypted[5]]],
    statuses,
)
check(
    "their keys open neither the message before them nor one of another session",
    statuses[0] == (encrypted[0], "failed") and statuses[4] == (encrypted[4], "failed"),
    statuses,
)
check("the plain message is read from hs1's copy", statuses[6:] == [(plain, "verified")], statuses)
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
    "the operator sees the report, the reporter and the results, checked by this server",
    details.get("reporter") == alice_id
    and details.get("comment") == comment
    and details.get("verified_count") == 5
    and details.get("verified_here_count") == 5
    and details.get("listed") is True,
    got(st, res),
)
check(
    "who sent the messages has the name and the picture that the others in the channel see",
    details.get("people")
    == [
        {
            "user_id": bob_id,
            "name": bob_there["displayname"],
            "avatar": bob_there["avatar_url"],
        }
    ],
    details.get("people"),
)
# bob takes another name there, without a picture, and his community gets another as well.
third_name = f"新来的 {tag}"
st, res = put_state(
    HS2, bob, chat, "m.room.member", {"membership": "join", "displayname": third_name}, bob_id
)
need("bob takes a third name in the channel", st, res)
changes = [(chat, res["event_id"])]
st, res = put_state(HS2, bob, space, "m.room.name", {"name": "摄影爱好者"})
need("bob gives the community another name", st, res)
changes.append((space, res["event_id"]))
need("hs1 hears of both", 200 if all(arrives(HS1, alice, *c) for c in changes) else 0, {})
st, res = admin("GET", f"/reports/{report_id}")
changed = res.get("report", {}) if st == 200 else {}
check(
    "once he has taken another, the operator sees that one and what he had when reported",
    changed.get("people")
    == [
        {
            "user_id": bob_id,
            "name": third_name,
            "before": [{"name": bob_there["displayname"], "avatar": bob_there["avatar_url"]}],
        }
    ],
    changed.get("people"),
)
check(
    "and what the community was called then, which was no news while it still was",
    changed.get("community_before") == {"name": "举报检查"} and "community_before" not in details,
    (changed.get("community_before"), details.get("community_before")),
)
failures = [e.get("failure") for e in details.get("evidence", [])]
check(
    "why they failed: bad_mac",
    failures == ["bad_mac", None, None, None, "bad_mac", None, None],
    failures,
)
check(
    "the details hold no content and no key",
    all("content" not in e for e in details.get("evidence", []))
    and not any(k in json.dumps(details) for k in [*keys, picture_key]),
    "content or key in the details",
)
st, res = admin("POST", f"/reports/{report_id}/decrypt")
contents = [e.get("content", {}) for e in res.get("evidence", [])] if st == 200 else []
shown = [c.get("body") for c in contents]
check(
    "decrypt shows what bob sent, and nothing of the two that failed",
    shown == [None, bodies[1], bodies[2], f"* {edited}", None, "dot.png", f"明文广告 {tag}"],
    got(st, res),
)
check(
    "of the edited message, what it said before and after, and that one replaces the other",
    len(contents) == 7
    and contents[3].get("m.new_content") == new_content
    and contents[3].get("m.relates_to") == edit,
    got(st, res),
)
named = contents[5].get("file") if len(contents) == 7 else None
check("of the picture, where it is and what opens it", named == picture_file, "another file object")
answer = look(HS1, cookie, picture_uri)
check(
    "the operator learns that hs1 holds no copy of the picture",
    answer == (404, "USIR_GOVERNANCE_MEDIA_NOT_HELD"),
    answer,
)
answer = look(HS1, cookie, picture_uri, fetch=True)
check(
    "and has hs1 get it from hs2: the bytes whose hash the message names",
    answer == picture,
    answer if isinstance(answer, tuple) else "other bytes",
)
answer = look_kept(HS1, cookie, picture_uri, report_id=report_id)
check(
    "it was not kept with the report: hs1 did not hold it then",
    answer == (picture, None),
    answer if answer[0] != picture else answer[1],
)
st, res = admin("GET", f"/reports/{report_id}")
check(
    "showing the content is recorded",
    isinstance(res.get("report", {}).get("evidence_viewed_ts"), int),
    got(st, res),
)

# The private chat with carol, who calls herself something: her message and two direct ones.
carol_name = f"官方客服 {tag}"
path = f"/_matrix/client/v3/profile/{q(carol_id)}/displayname"
st, res = req(HS2, "PUT", path, {"displayname": carol_name}, carol)
need("carol takes a name", st, res)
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
st, res = admin("GET", f"/reports/{dm_report}")
people = res.get("report", {}).get("people")
check(
    "the operator sees what carol calls herself in that chat, and nothing of alice",
    people == [{"user_id": carol_id, "name": carol_name}],
    people,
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

# A picture in a private chat on hs1, which dave deletes once alice has reported it. He
# has one of himself too, and takes it away then.
dave, dave_id = login(HS1, f"dave{tag}")
face = secrets.token_bytes(2000)
face_uri = upload(HS1, dave, face, "image/png")
dave_picture = f"/_matrix/client/v3/profile/{q(dave_id)}/avatar_url"
st, res = req(HS1, "PUT", dave_picture, {"avatar_url": face_uri}, dave)
need("dave takes a picture", st, res)
st, res = req(
    HS1,
    "POST",
    "/_matrix/client/v3/createRoom",
    {"preset": "trusted_private_chat", "is_direct": True, "invite": [dave_id]},
    alice,
)
need("alice starts a private chat with dave", st, res)
dave_room = res["room_id"]
st, res = join(HS1, dave, dave_room, "hs1.usir.test")
need("dave joins", st, res)
photo = secrets.token_bytes(50_000)
photo_uri, claim = upload_for_chat(HS1, dave, photo)
photo_file = encrypted_file(photo_uri, photo)
photo_session = megolm_session(
    dave_room, [{"msgtype": "m.image", "body": "dot.png", "file": photo_file}]
)
photo_event = send_encrypted(HS1, dave, dave_room, photo_session, 0)
confirm_file(HS1, dave, claim, dave_room, photo_event)
[photo_key] = photo_session["message_keys"]
keys += [photo_key, photo_file["key"]["k"]]
cited = {"event_id": photo_event, "message_key": photo_key}
st, res = report(
    {
        "v": 1,
        "target": {"kind": "dm", "room_id": dave_room, "user_id": dave_id},
        "reason": "harassment",
        "evidence": [{"type": "megolm", "room_id": dave_room, "events": [cited]}],
    },
    alice,
)
photo_report = res.get("report_id", "")
check(
    "alice reports a picture that dave sent her",
    st == 200 and [e.get("status") for e in res.get("evidence", [])] == ["verified"],
    got(st, res),
)
check("she can load it, as it is encrypted", download(HS1, alice, photo_uri) == photo)
redact(HS1, dave, dave_room, photo_event)
for _ in range(60):
    answer = download(HS1, alice, photo_uri)
    if answer == 404:
        break
    time.sleep(0.5)
check("dave deletes his message: nobody can load it any more", answer == 404)
answers = [
    look_kept(HS1, cookie, photo_uri, **asked)
    for asked in ({"report_id": photo_report}, {"report_id": report_id}, {})
]
check(
    "the operator still can, as it was kept with the report, and learns with which one",
    answers == [(photo, photo_report)] * 3,
    [kept_for for _, kept_for in answers],
)
st, res = admin("DELETE", f"/media/{photo_uri.removeprefix('mxc://')}")
answer = look(HS1, cookie, photo_uri, report_id=photo_report)
check(
    "until the operator deletes it",
    st == 200 and answer == (404, "M_NOT_FOUND"),
    (got(st, res), answer if isinstance(answer, tuple) else "still there"),
)
st, res = req(HS1, "PUT", dave_picture, {"avatar_url": ""}, dave)
need("dave takes his own picture away", st, res)
membership = f"/_matrix/client/v3/rooms/{q(dave_room)}/state/m.room.member/{q(dave_id)}"
for _ in range(60):
    # Synapse tells the rooms a moment later.
    st, res = req(HS1, "GET", membership, token=alice)
    if st == 200 and not res.get("avatar_url"):
        break
    time.sleep(0.5)
st, res = admin("GET", f"/reports/{photo_report}")
[who] = res.get("report", {}).get("people") or [{}]
before = [look_then.get("avatar") for look_then in who.get("before", [])]
answer = look_kept(HS1, cookie, face_uri, report_id=photo_report)
check(
    "the picture that dave went by was kept with the report as well, once he has none",
    (who.get("user_id"), who.get("avatar"), before) == (dave_id, None, [face_uri])
    and answer == (face, photo_report),
    (who, answer[1]),
)

# Resolving and the list.
check("alice waits for the operator", last_decided(alice) is None, last_decided(alice))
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
learnt = own_reports(alice)
check(
    "alice learns that something was done about the chat, and nothing yet about the rest",
    isinstance(learnt, dict)
    and {report_id, dm_report, photo_report} <= learnt.keys()
    and learnt[dm_report] is not None
    and learnt[dm_report].keys() == {"outcome", "ts"}
    and learnt[dm_report]["outcome"] == "action_taken"
    and learnt[report_id] is None,
    learnt,
)
decided = last_decided(alice)
check(
    "and her app hears that there is something to see",
    decided is not None and decided == learnt[dm_report]["ts"],
    (decided, learnt),
)
check(
    "dave, who reported nothing, learns of none",
    own_reports(dave) == {} and last_decided(dave) is None,
    (own_reports(dave), last_decided(dave)),
)
st, res = admin("DELETE", f"/reports/{dm_report}/resolution")
check("reopening", st == 200 and res.get("report", {}).get("state") == "open", got(st, res))
check(
    "alice then waits again",
    own_reports(alice)[dm_report] is None and last_decided(alice) is None,
    "still resolved",
)
st, res = req(HS1, "GET", ADMIN + f"/reports/{report_id}")
check(
    "no admin session, no report",
    (st, res.get("errcode")) == (401, "USIR_ADMIN_SESSION_REQUIRED"),
    got(st, res),
)

# What hs1 keeps and logs.
# Every report of the dev env, this run's among them: the bodies carry this run's tag,
# and the keys are new, so no older row can hold them.
said = [*bodies, edited, elsewhere, f"明文广告 {tag}", f"直连威胁 {tag}"]
rows = psql("hs1-db", "synapse", "synapse", "SELECT r::text FROM usir_governance_reports r")
check("hs1's database has the reports", report_id in rows and dm_report in rows, "rows missing")
check(
    "hs1's database holds neither the message keys nor the content",
    not any(s in rows for s in [*keys, picture_key, *said]),
    "key or content stored in the clear",
)
stored = compose("exec", "-T", "hs1", "ls", "/data/media_store/usir_reports").split()
rows = psql("hs1-db", "synapse", "synapse", "SELECT file_id FROM usir_governance_report_files")
check(
    "hs1's media store holds the kept files that its database has, and nothing else beside them",
    sorted(stored) == sorted(re.findall(r"\b[0-9a-f]{32}\b", rows)),
    f"{len(stored)} files",
)
log = logs("hs1", started)
check("hs1's log records the reports", f"report {report_id} taken: 7 evidence entries" in log, "")
check(
    "and how many files it kept, not which",
    f"report {photo_report} names 2 files: 2 are here, 2 kept" in log
    and f"report {report_id} names 2 files: 0 are here, 0 kept" in log,
    "",
)
check(
    "hs1's log has no key, content, comment or note",
    not any(s in log for s in [*keys, picture_key, *said, comment, f"已转交 {tag}"]),
    "found in the log",
)
check(
    "hs1's log has the operator's actions",
    all(
        action in log
        for action in (
            f"report.view_evidence {report_id}",
            f"media.view {picture_uri}",
            f"report.resolve {dm_report}",
        )
    ),
    "",
)

sys.exit(results.finish())
