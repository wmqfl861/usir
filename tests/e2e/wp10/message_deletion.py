# SPDX-License-Identifier: AGPL-3.0-only
"""An operator deletes messages that were reported, on two servers (R10-06).

    tools/dev/env.sh up
    python3 tests/e2e/wp10/message_deletion.py

Needs hs1's evidence key (governance.evidence_key_path), which tools/dev/env.sh up makes.
Uses only the standard library; the Megolm message is made inside the hs1 container
(megolm_sender.py). hs1 and hs2 restart once at the start, so that they run the module code
of this checkout. The admin sessions come from one-time login links; neither is printed.
Every account is new (a timestamp in the name).

olga of hs1 has an open community; alice and dave of hs1 and carol of hs2 are in its chat
channel. dave writes four advertisements there, one more that is end-to-end encrypted, one
with a picture, and a sentence that breaks no rule. carol writes an advertisement, too.
alice reports the community with all of them but that sentence, and carol tells her own
server about it.

hs2's operator cannot delete anything in olga's community, and hs1's only what alice cited.
What hs1's operator deletes is empty on both servers, by hs1's service account, which is how
the apps know that an operator did it, and hs1 gives nobody the picture any more. The other
messages stay, and hs1's operator still sees all that was reported. dave, and nobody else,
learns from his server which rule he broke and what the operator wrote to him, also after
the operator corrected it. He takes back one of the advertisements himself: that one is
gone when the operator wants to delete it. Closing the community, which freezes it, does not
keep hs1's operator from deleting one more. Once olga has dissolved it there is nothing left
to delete.
"""

import json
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
    event,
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
    upload,
    wait_healthy,
)

ONE = "hs1.usir.test"
SERVICE = f"@usir-service:{ONE}"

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


def upload_for_chat_channel(token, space_id, content):
    """Uploads a picture for a channel of hs1 the way the app does, which declares it first;
    its address and its claim. Once that is confirmed, the file goes with its message."""
    st, reserved = req(HS1, "POST", "/_matrix/media/v1/create", {}, token)
    need("reserve an address", st, reserved)
    body = {
        "v": 1,
        "mxc_uri": reserved["content_uri"],
        "kind": "community",
        "community": {"server_name": ONE, "space_id": space_id},
        "channel_key": "general",
        "size": len(content),
    }
    st, claim = req(HS1, "POST", "/_usir/client/v1/media/declare", body, token)
    need("declare a file", st, claim)
    return upload(HS1, token, content, "image/png", to=body["mxc_uri"]), claim["claim_id"]


def report(base, token, **more):
    st, res = req(base, "POST", "/_usir/client/v1/reports", {"v": 1, **more}, token)
    need("report the community", st, res)
    return res


def delete(base, report_id, *event_ids, **written):
    """What the server answers to its operator who deletes the messages."""
    body = {"v": 1, "event_ids": list(event_ids), **written}
    return admin(base, "POST", f"/reports/{report_id}/deletions", body)


def as_everybody_sees(room, event_id, want_deleted=True, tries=60):
    """What is left of a message on hs1 and on hs2, and who deleted it, waiting for both."""
    seen = {}
    for base, token in ((HS1, alice), (HS2, carol)):
        for _ in range(tries):
            shown = event(base, token, room, event_id) or {}
            because = shown.get("unsigned", {}).get("redacted_because", {})
            seen[base] = (shown.get("content"), because.get("sender"))
            if (seen[base][0] == {}) is want_deleted:
                break
            time.sleep(0.5)
    return list(seen.values())


def why(base, token, room, event_id):
    """What the server tells an account that asks why a message was deleted."""
    path = f"/_usir/client/v1/messages/{q(room)}/{q(event_id)}/deletion"
    st, res = req(base, "GET", path, token=token)
    return st, res.get("deletion") or res.get("errcode")


tag = str(time.time_ns())
olga, _ = login(HS1, f"olga{tag}")
alice, _ = login(HS1, f"alice{tag}")
dave, dave_id = login(HS1, f"dave{tag}")
carol, _ = login(HS2, f"carol{tag}")

space, chat = community(HS1, olga, "二手交易")
for base, token in ((HS1, alice), (HS1, dave), (HS2, carol)):
    for room in (space, chat):
        st, res = join(base, token, room, ONE)
        need("join olga's community", st, res)

adverts = [f"低价转让账号 {n} {tag}" for n in range(4)]
first, second, third, fourth = (send(HS1, dave, chat, text) for text in adverts)
sealed_text = f"加密的广告 {tag}"
session = megolm_session(chat, [sealed_text])
sealed = send_encrypted(HS1, dave, chat, session, 0)
photo = secrets.token_bytes(20_000)
photo_uri, claim = upload_for_chat_channel(dave, space, photo)
path = f"/_matrix/client/v3/rooms/{q(chat)}/send/m.room.message/t{time.time_ns()}"
content = {"msgtype": "m.image", "body": "price-list.png", "url": photo_uri}
st, res = req(HS1, "PUT", path, content, dave)
need("dave sends the picture", st, res)
picture = res["event_id"]
confirm_file(HS1, dave, claim, chat, picture)
fine = send(HS1, dave, chat, f"请问怎样发货 {tag}")
from_afar = send(HS2, carol, chat, f"领红包请点这里 {tag}")
need("carol's message reaches hs1", 200 if arrives(HS1, alice, chat, from_afar) else 0, {})
need("dave's messages reach hs2", 200 if arrives(HS2, carol, chat, fine) else 0, {})
need("alice loads the picture", 200 if download(HS1, alice, photo_uri) == photo else 0, {})

target = {"kind": "community", "community": {"server_name": ONE, "space_id": space}}
plain = [first, second, third, fourth, picture, from_afar]
key = session["message_keys"][0]
evidence = [
    {"type": "room", "room_id": chat, "event_ids": plain},
    {"type": "megolm", "room_id": chat, "events": [{"event_id": sealed, "message_key": key}]},
]
res = report(HS1, alice, target=target, reason="scam", evidence=evidence)
need("hs1 finds them all", 200 if {e["status"] for e in res["evidence"]} == {"verified"} else 0, {})
reported = res["report_id"]
cited = [{"type": "room", "room_id": chat, "event_ids": [first]}]
elsewhere = report(HS2, carol, target=target, reason="scam", evidence=cited, forward=False)

# Who can delete what.
st, res = delete(HS2, elsewhere["report_id"], first)
check(
    "hs2's operator can delete nothing in a community of hs1",
    (st, res.get("errcode")) == (409, "USIR_GOVERNANCE_NOT_LOCAL"),
    got(st, res),
)
st, res = delete(HS1, reported, first, fine)
check(
    "hs1's operator cannot delete what nobody reported, nor the rest of such a request",
    (st, res.get("errcode")) == (400, "M_INVALID_PARAM")
    and as_everybody_sees(chat, first, want_deleted=False)
    == [({"msgtype": "m.text", "body": adverts[0]}, None)] * 2,
    got(st, res),
)

# The deletion.
note, words = f"第三次了 {tag}", f"不能转让账号 {tag}"
told = {"reason": "scam", "message": words}
deleted = [first, picture, from_afar, sealed]
st, res = delete(HS1, reported, *deleted, note=note, told=told)
check("hs1's operator deletes four of the messages", (st, res) == (200, {"v": 1, "gone": []}), res)
left = {event_id: as_everybody_sees(chat, event_id) for event_id in deleted}
check(
    "nothing is left of them on either server, by the hand of hs1's service account",
    all(seen == [({}, SERVICE)] * 2 for seen in left.values()),
    left,
)
check(
    "the other messages are there as before",
    [
        as_everybody_sees(chat, event_id, want_deleted=False)[1][0]["body"]
        for event_id in (second, fine)
    ]
    == [adverts[1], f"请问怎样发货 {tag}"],
    "",
)
for _ in range(60):
    loaded = download(HS1, alice, photo_uri)
    if loaded == 404:
        break
    time.sleep(0.5)
check("hs1 gives nobody the picture any more", loaded == 404, "it still does")
kept = look_kept(HS1, cookies[HS1], photo_uri, report_id=reported)
check("its operator still sees it with the report", kept == (photo, reported), kept[1])
st, res = admin(HS1, "POST", f"/reports/{reported}/decrypt")
shown = [e.get("content", {}).get("body") for e in res.get("evidence", [])] if st == 200 else []
check(
    "and what the messages said",
    shown == [*adverts, "price-list.png", f"领红包请点这里 {tag}", sealed_text],
    got(st, res),
)
st, res = admin(HS1, "GET", f"/reports/{reported}")
listed = res.get("report", {}).get("deleted_messages", [])
check(
    "the report lists what was deleted, the note and what the senders are told",
    [m["event_id"] for m in listed] == [e for e in [*plain, sealed] if e in deleted]
    and all(m["note"] == note and m["told"] == told for m in listed),
    listed,
)

# Why, for the sender alone.
st, answer = why(HS1, dave, chat, first)
check(
    "dave learns why, but not the operators' note",
    st == 200 and {**answer, "deleted_ts": 0} == {"deleted_ts": 0, **told},
    (st, answer),
)
answers = [
    why(HS1, alice, chat, first),
    why(HS1, dave, chat, second),
    why(HS2, carol, chat, from_afar),
]
check(
    "nobody else does: not alice, not about another message, and hs2 cannot tell carol",
    answers == [(404, "M_NOT_FOUND")] * 3,
    answers,
)
st, res = delete(HS1, reported, first, note=note, told={"reason": "spam"})
corrected = why(HS1, dave, chat, first)[1]
check(
    "the operator corrects it: dave learns that, too",
    (st, res) == (200, {"v": 1, "gone": []})
    and isinstance(corrected, dict)
    and (corrected.get("reason"), corrected.get("message")) == ("spam", None),
    corrected,
)

# What is gone already, and what can still be deleted.
redact(HS1, dave, chat, second)
st, res = delete(HS1, reported, second, told=told)
check(
    "what dave took back himself was gone before",
    (st, res) == (200, {"v": 1, "gone": [second]})
    and as_everybody_sees(chat, second) == [({}, dave_id)] * 2
    and why(HS1, dave, chat, second)[0] == 404,
    got(st, res),
)
st, res = admin(HS1, "POST", f"/communities/{q(space)}/closure", {"v": 1})
need("hs1's operator closes the community", st, res)
st, res = delete(HS1, reported, third)
check(
    "in a frozen community the operator can still delete",
    (st, res) == (200, {"v": 1, "gone": []})
    and as_everybody_sees(chat, third) == [({}, SERVICE)] * 2,
    got(st, res),
)
now = {"v": 1, "dissolved_ts": time.time_ns() // 1_000_000}
st, res = put_state(HS1, olga, space, "org.usir.community.dissolved", now)
need("olga dissolves it", st, res)
st, res = delete(HS1, reported, fourth)
check(
    "nothing can be deleted in a dissolved community",
    (st, res.get("errcode")) == (410, "USIR_COMMUNITY_DISSOLVED"),
    got(st, res),
)

# The records.
st, res = admin(HS1, "GET", f"/actions?target={q(reported)}")
actions = [(a["action"], a.get("note")) for a in reversed(res.get("items", []))]
check(
    "the governance log has every step",
    [a for a in actions if a[0] != "report.view_evidence"]
    == [
        ("report.delete_messages", note),
        ("report.tell_sender", json.dumps(told, ensure_ascii=False)),
        ("report.tell_sender", '{"reason": "spam"}'),
        ("report.delete_messages", None),
    ],
    actions,
)
rows = psql(
    "hs1-db", "synapse", "synapse", "SELECT m::text FROM usir_governance_deleted_messages m"
)
log = logs("hs1", started)
secret = [*adverts, sealed_text, "price-list.png", key]
check(
    "hs1's database has what was written about them, not what they said",
    rows.count(note) == 4 and not any(text in rows for text in secret),
    "",
)
ours = [line for line in log.splitlines() if " usir_synapse." in line]
check(
    "hs1's log has neither, and the module does not write who wrote the messages",
    not any(text in log for text in [*secret, note, words])
    and any("report.delete_messages" in line for line in ours)
    and not any(dave_id in line for line in ours),
    "",
)
sys.exit(results.finish())
