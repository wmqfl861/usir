# SPDX-License-Identifier: AGPL-3.0-only
"""An account of a real Synapse 1.167 gets a copy of what that server keeps about it (R10-09).
Every table that has accounts in it is named here: with the section of the copy that has what
is in it, or with why none does. Once Synapse or a sub-package keeps more about an account, the
test fails until somebody has decided which of the two it is."""

from __future__ import annotations

import json
import re
import sqlite3
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from test_dm import dm_body
from test_synapse import (
    SEEDS,
    Server,
    admin_cookie,
    email_login,
    free_port,
    key_login,
    run_synapse,
    token_login,
    write_config,
)

from tests import contracts
from tests.auth.smtp_sink import SmtpSink
from tests.community.wp2_synapse import Synapse, User, create, login, module_errors, q, wait_for
from usir_synapse.common import constants
from usir_synapse.governance.own_data import FIRST_LIMIT, ROUTE, encode_cursor

pytestmark = pytest.mark.integration

BASELINE = Path(__file__).resolve().parents[3] / "deploy" / "dev" / "synapse" / "baseline.yaml"
MATRIX, MODULE = "/_matrix/client/v3", constants.HTTP_CLIENT_V1
PUSH_KEY = "https://push.example.org/the-address-of-this-phone"
SEALED = "c2VhbGVk"
HERE = "hs1.usir.test"

#: The section of the copy, and the tables that it is from or that say the same.
IN_IT = {
    "created_ts": "users",
    "profile": "profiles",
    "logins": "usir_auth_identities",
    "identity_keys": "usir_auth_keys",
    "login_passphrase": "usir_auth_login_guards",
    "suspension": "usir_governance_accounts",
    "devices": "devices",
    "reminders": "pushers",
    "reminder_rules": "push_rules push_rules_enable",
    "settings": "account_data room_account_data ignored_users",
    "key_backups": "e2e_room_keys_versions e2e_room_keys",
    "relay_traffic": "usir_relay_usage",
    "rooms": "local_current_membership room_memberships usir_community_joined",
    "reports": "usir_governance_reports",
    "deleted_messages": "usir_governance_deleted_messages",
    "files": "local_media_repository usir_media_claims",
    "messages": "events event_json",
}

NOT_IN_IT = {
    "It keeps others out, or lasts for minutes": """
        access_tokens login_tokens open_id_tokens refresh_tokens
        usir_auth_login_grants usir_auth_reauth usir_auth_reauth_credentials
        usir_auth_rotations usir_auth_takeovers
    """,
    # Which phone sent a message, how much went up on a day, where our own ingress is.
    "It is gone within a few days, and only there so that something works": """
        event_txn_id_device_id scheduled_tasks user_daily_visits user_ips
        usir_auth_key_devices usir_auth_logouts usir_community_requests
        usir_media_system_usage usir_relay_labels
    """,
    "Encrypted, or the public keys of the phones": """
        dehydrated_devices device_inbox device_lists_changes_in_room
        device_lists_outbound_last_success device_lists_outbound_pokes device_lists_stream
        e2e_cross_signing_keys e2e_cross_signing_signatures e2e_device_keys_json
        e2e_fallback_keys_json e2e_one_time_keys_json user_signature_stream
    """,
    "It belongs to a room and to everybody in it": """
        current_state_delta_stream current_state_events rooms state_events state_groups_state
        usir_community_accepted usir_community_answers usir_community_spaces
    """,
    "It follows from the rest, and makes something faster": """
        deleted_pushers event_push_actions event_push_actions_staging event_push_summary
        profile_updates profile_updates_per_user push_rules_stream room_ban_redactions
        room_tags_revisions sliding_sync_connection_lazy_members sliding_sync_connections
        sliding_sync_membership_snapshots user_directory user_directory_search
        user_directory_search_content user_stats_current users_in_public_rooms
        users_who_share_private_rooms
    """,
    "What operators noted; what they wrote to the account is in the copy": """
        usir_governance_actions
    """,
    "Nobody is left who could ask": """
        erased_users users_pending_deactivation usir_auth_deactivations
    """,
    "Only about operators, this server's own account or accounts of other servers": """
        blocked_rooms device_lists_remote_cache device_lists_remote_extremeties
        device_lists_remote_pending device_lists_remote_resync ratelimit_override
        user_directory_stale_remote_users usir_auth_admin_sessions
    """,
    "Switched off, or the app does not use it, and with no other one can log in": """
        account_validity delayed_events device_auth_providers event_reports event_search
        monthly_active_users per_user_experimental_features presence_stream receipts_graph
        receipts_linearized room_aliases room_reports room_tags sticky_events
        thread_subscriptions user_external_ids user_filters user_reports
        user_threepid_id_server user_threepids users_to_send_full_presence_to
    """,
}
#: Columns that have an account's ID.
OF_AN_ACCOUNT = re.compile(
    r"(.*_)?(user_id|user_name|user_localpart|sender|reporter|owner|creator|actor)"
)


@pytest.fixture
def smtp() -> Iterator[SmtpSink]:
    with SmtpSink() as sink:
        yield sink


@pytest.fixture
def server(tmp_path: Path, smtp: SmtpSink) -> Iterator[Server]:
    port = free_port()
    path = write_config(tmp_path, port, smtp.port)
    config = json.loads(path.read_text())
    # In place of that test's own probe, which refuses the events of a community.
    config["modules"][-1] = {"module": "tests.governance.small_pages.SmallPages", "config": {}}
    path.write_text(json.dumps(config))
    with run_synapse(tmp_path, port, [BASELINE, path]) as running:
        yield running


def ok(answer: tuple[int, Any]) -> Any:
    status, body = answer
    assert status == 200, body
    return body


def page_of(user: User, cursor: str | None = None) -> tuple[int, Any]:
    path = MODULE + ROUTE
    status, page = user.call("GET", path + ("" if cursor is None else f"?cursor={q(cursor)}"))
    contracts.check("GET", path, status, page)
    return status, page


def copy_of(user: User) -> dict[str, Any]:
    """The pages put together as the app does it."""
    copy: dict[str, Any] = {}
    page = ok(page_of(user))
    for _ in range(100):
        for section, value in page["data"].items():
            if isinstance(value, list):
                copy.setdefault(section, []).extend(value)
            else:
                assert section not in copy
                copy[section] = value
        if "next_cursor" not in page:
            return copy
        page = ok(page_of(user, page["next_cursor"]))
    raise AssertionError("the copy has no end")


def tables(database: Path, user_id: str) -> tuple[set[str], set[str]]:
    """Those that could have an account's ID, and those that have this one."""
    could, have = set(), set()
    with sqlite3.connect(f"file:{database}?mode=ro", uri=True) as db:
        for (table,) in db.execute("SELECT name FROM sqlite_master WHERE type = 'table'"):
            columns = [row[1] for row in db.execute(f'PRAGMA table_info("{table}")')]
            if any(OF_AN_ACCOUNT.fullmatch(column) for column in columns):
                could.add(table)
            where = " OR ".join(f'"{column}" LIKE ?' for column in columns)
            sql = f'SELECT 1 FROM "{table}" WHERE {where} LIMIT 1'  # noqa: S608
            if db.execute(sql, [f"%{user_id}%"] * len(columns)).fetchone() is not None:
                have.add(table)
    return could, have


def test_a_copy_has_what_the_server_keeps(server: Server, smtp: SmtpSink) -> None:
    synapse, cookie = Synapse(server.base, server.log), admin_cookie(server)
    logged_in = ok(token_login(server, email_login(server, smtp, "own.data@example.org")))
    me = User(synapse, logged_in["user_id"], logged_in["access_token"])
    friend, owner = login(synapse, "friend"), login(synapse, "owner")

    def admin(method: str, path: str, body: dict[str, Any]) -> Any:
        status, _, answer = server.request(method, "/_usir/admin/v1" + path, body, headers=cookie)
        return ok((status, answer))

    # Who they are, and what their phone keeps here.
    mine = f"{MATRIX}/user/{q(me.user_id)}"
    upload = "/_matrix/media/v3/upload?filename={}.png"
    pictures = []
    for name in ("one", "two", "three"):
        status, answer = synapse.raw("POST", upload.format(name), b"a picture", token=me.token)
        assert status == 200, answer
        pictures.append(json.loads(answer)["content_uri"])
    ok(me.call("PUT", f"{MATRIX}/profile/{q(me.user_id)}/displayname", {"displayname": "小明"}))
    ok(me.call("PUT", f"{MATRIX}/profile/{q(me.user_id)}/avatar_url", {"avatar_url": pictures[0]}))
    ok(me.call("PUT", f"{MODULE}/auth/login_guard", {"v": 1, "passphrase": "一句很长的登录口令"}))
    secret = {"encrypted": {"key": {"iv": SEALED, "ciphertext": SEALED, "mac": SEALED}}}
    ok(me.call("PUT", f"{mine}/account_data/org.usir.record_key", secret))
    ok(me.call("PUT", f"{mine}/account_data/m.secret_storage.key.k", {"mac": SEALED}))
    ok(me.call("PUT", f"{mine}/account_data/org.usir.note", {"color": "blue"}))
    backup = {"algorithm": "m.megolm_backup.v1.curve25519-aes-sha2", "auth_data": {}}
    ok(me.call("POST", f"{MATRIX}/room_keys/version", backup))
    rule = {"conditions": [], "actions": []}
    ok(me.call("PUT", f"{MATRIX}/pushrules/global/override/quiet", rule))
    phone = {
        "kind": "http",
        "app_id": constants.APP_ID + ".android",
        "pushkey": PUSH_KEY,
        "app_display_name": "U社",
        "device_display_name": "Pixel",
        "lang": "zh",
        "data": {"url": constants.PUSH_GATEWAY_URL, "format": "event_id_only"},
    }
    ok(me.call("POST", f"{MATRIX}/pushers/set", phone))
    ok(me.call("GET", f"{MODULE}/relay/credentials"))
    with sqlite3.connect(synapse.database, timeout=30) as db:  # as coturn would have it
        db.execute("INSERT INTO usir_relay_usage VALUES (?, ?, ?)", (me.user_id, 20_000, 1234))

    # Whom they know.
    chat = ok(me.call("POST", f"{MATRIX}/createRoom", dm_body(friend.user_id)))["room_id"]
    ok(friend.call("POST", f"{MATRIX}/join/{q(chat)}", {}))
    ok(me.call("PUT", f"{mine}/account_data/m.direct", {friend.user_id: [chat]}))
    peer = {"v": 1, "format": "usir-sealed-v1", "ciphertext": SEALED}
    ok(me.call("PUT", f"{mine}/rooms/{q(chat)}/account_data/org.usir.dm.peer", peer))
    message = {"algorithm": "m.megolm.v1.aes-sha2", "ciphertext": SEALED}
    ok(me.call("PUT", f"{MATRIX}/rooms/{q(chat)}/send/m.room.encrypted/s1", message))
    asked = ok(owner.call("POST", f"{MATRIX}/createRoom", dm_body(me.user_id)))["room_id"]

    # What they did in communities.
    create(me, name="我的社群")
    space, channels = create(owner, name="读书会")
    ok(me.call("POST", f"{MATRIX}/join/{q(space)}", {}))
    general = channels["general"]
    wait_for("them in the channel", lambda: general in me.joined_rooms() or None)
    said = [ok(me.send_text(general, text))["event_id"] for text in "一二三四五"]
    for text in ("别人说的", "别人又说", "别人还说"):
        ok(owner.send_text(general, text))
    ok(me.call("PUT", f"{MATRIX}/rooms/{q(general)}/redact/{q(said[1])}/r1", {}))
    left, _ = create(owner, name="以前的名字")
    ok(me.call("POST", f"{MATRIX}/join/{q(left)}", {}))
    ok(me.call("POST", f"{MATRIX}/rooms/{q(left)}/leave", {}))
    ok(owner.put_state(left, "m.room.name", "", {"name": "后来的名字"}))

    # What they reported, what others reported about them, and what came of it.
    community = {"kind": "community", "community": {"server_name": HERE, "space_id": space}}
    report = {"v": 1, "target": community, "reason": "spam", "evidence": []}
    ok(me.call("POST", f"{MODULE}/reports", report | {"comment": "到处发广告"}))
    cited = {"type": "room", "room_id": general, "event_ids": [said[2]]}
    report |= {"comment": "他说了三", "evidence": [cited]}
    report_id = ok(owner.call("POST", f"{MODULE}/reports", report))["report_id"]
    told = {"reason": "spam", "message": "这是广告"}
    deletion = {"v": 1, "event_ids": [said[2]], "note": "第二次了", "told": told}
    admin("POST", f"/reports/{q(report_id)}/deletions", deletion)
    admin(
        "PUT", f"/accounts/{q(me.user_id)}/suspension", {"v": 1, "note": "第三次了", "told": told}
    )

    copy = copy_of(me)
    assert (copy["user_id"], copy["profile"]) == (
        me.user_id,
        {"name": "小明", "avatar_url": pictures[0]},
    )
    assert [login["kind"] for login in copy["logins"]] == ["email"]
    assert copy["login_passphrase"]["wrong_attempts"] == 0
    assert [device["device_id"] for device in copy["devices"]] == [logged_in["device_id"]]
    [reminded] = copy["reminders"]
    assert (reminded["device"], reminded["gateway"]) == ("Pixel", constants.PUSH_GATEWAY_URL)
    assert [rule["rule_id"] for rule in copy["reminder_rules"]] == ["global/override/quiet"]
    assert copy["settings"] == [
        {"type": "m.direct", "content": {friend.user_id: [chat]}},
        {"type": "m.secret_storage.key.k", "encrypted": True},
        {"type": "org.usir.note", "content": {"color": "blue"}},
        {"type": "org.usir.record_key", "encrypted": True},
        {"type": "org.usir.dm.peer", "room_id": chat, "encrypted": True},
    ]
    assert copy["key_backups"] == [{"version": "1", "keys": 0}]
    assert copy["relay_traffic"] == [{"day_ts": 20_000 * 86_400_000, "bytes": 1234}]
    assert (copy["suspension"]["reason"], copy["suspension"]["message"]) == ("spam", "这是广告")

    chats = {room["room_id"]: room for room in copy["rooms"][:2]}
    assert (chats[chat]["membership"], chats[chat]["with"]) == ("join", [friend.user_id])
    assert (chats[asked]["membership"], chats[asked]["with"]) == ("invite", [owner.user_id])
    communities = {
        room["name"]: (room["membership"], room.get("role"))
        for room in copy["rooms"]
        if room["kind"] == "space"
    }
    # Of one that they left they hear no more than they knew then.
    assert communities == {
        "我的社群": ("join", "owner"),
        "读书会": ("join", None),
        "以前的名字": ("leave", None),
    }
    channel = next(room for room in copy["rooms"] if room["room_id"] == general)
    assert (channel["kind"], channel["space_id"], channel["name"]) == ("chat", space, "综合聊天")

    assert [report["comment"] for report in copy["reports"]] == ["到处发广告"]
    [deleted] = copy["deleted_messages"]
    assert (deleted["event_id"], deleted["message"]) == (said[2], "这是广告")
    assert [file["url"] for file in copy["files"]] == pictures[::-1]
    # Not the two that were deleted, nor what others said; and from pages that hold two each.
    assert [(m["event_id"], m["content"]["body"]) for m in copy["messages"]] == [
        (said[4], "五"),
        (said[3], "四"),
        (said[0], "一"),
    ]
    text = json.dumps(copy, ensure_ascii=False)
    for secret in (me.token, PUSH_KEY, SEALED, "次了", "他说了三", "别人", "后来的名字"):
        assert secret not in text

    # Every table is accounted for, and every section has been seen with something in it.
    could, have = tables(synapse.database, me.user_id)
    listed = " ".join([*IN_IT.values(), *NOT_IN_IT.values()]).split()
    assert could | have == set(listed)
    assert len(listed) == len(set(listed))
    assert {section for section in IN_IT if not copy[section]} == {"identity_keys"}
    key = ok(token_login(server, key_login(server, SEEDS["key1"], register=True)))
    keys = copy_of(User(synapse, key["user_id"], key["access_token"]))
    assert (len(keys["identity_keys"]), keys["logins"]) == (1, [])
    assert "suspension" not in keys

    for cursor in ("", "x", "ZmlsZXN8", encode_cursor(("rooms", 1, ""))):
        assert page_of(me, cursor)[1]["errcode"] == "M_INVALID_PARAM"
    for _ in range(FIRST_LIMIT.burst - 1):
        ok(page_of(me))
    assert page_of(me)[0] == 429
    assert module_errors(synapse) == []
