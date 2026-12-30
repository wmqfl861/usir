# SPDX-License-Identifier: AGPL-3.0-only
"""Two devices across a restore of their server, for backup_restore.sh.

A device keeps its sync token through a restore, and a token from after the backup is
ahead of the restored server: Synapse then takes it for the end of its streams, so
what others sent before the device came back would be skipped, and the room keys among
it deleted unread. And one-time keys that were in a backup would be handed out twice.
Four steps, each in the Synapse container (its Python has all of it), with what the
next one needs passed on as JSON, keys and access tokens included, never in the
arguments:

``register CODE``  before the backup: two accounts with key identities, a DM between
    them, one-time keys and a fallback key of Alice's device;
``ahead``          after the backup: Bob takes one of her one-time keys and writes to
    her, and her device syncs, so that its token is ahead of the backup;
``check``          after the restore: Bob writes again before her device is back. Then
    it syncs with its old token and must get both the event and the to-device message,
    every stream must have gone on above that token, and Bob must get her fallback key,
    none of the one-time keys from before;
``again``          after bin/logout-all: both tokens are refused, with soft_logout. Both
    accounts log in again, each on a new device that takes over from the one before, and
    Bob's messages reach Alice's.

Usage: ``python -I -c "$(cat restore_clients.py)" STEP [CODE] <state >next-state``;
what passed goes to standard error, without tokens or codes.
"""

from __future__ import annotations

import json
import secrets
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

SYNAPSE = "http://127.0.0.1:8008"
AUTH = "/_usir/client/v1/auth"
MEGOLM = "m.megolm.v1.aes-sha2"
#: The fields of a sync token that are no stream of the database: typing, groups.
NO_STREAM = (2, 8)
ONE_TIME_KEYS = [f"signed_curve25519:OTK{n}" for n in range(3)]
FALLBACK_KEY = "signed_curve25519:FALLBACK"
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def check(condition: bool, message: str) -> None:
    if not condition:
        sys.exit(f"没通过 {message}")


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


def call(
    method: str, path: str, body: Any = None, token: str | None = None, *, refused: bool = False
) -> Any:
    """The answer; with ``refused`` the one of a 401, which it then has to be."""
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(SYNAPSE + path, data=data, method=method)  # noqa: S310
    if data is not None:
        request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    while True:
        try:
            with _OPENER.open(request, timeout=60) as response:
                check(not refused, f"{method} {path.split('?')[0]} 应该答 401")
                return json.loads(response.read() or b"{}")
        except urllib.error.HTTPError as e:
            answer = json.loads(e.read() or b"{}")
            if refused and e.code == 401:
                return answer
            if e.code != 429:
                sys.exit(f"没通过 {method} {path.split('?')[0]}：{e.code} {answer.get('errcode')}")
        # The baseline's rate limits apply here too: wait as a client does.
        time.sleep(answer["retry_after_ms"] / 1000)


def register(code: str) -> dict[str, str]:
    """A new account with a key identity, logged in on its first device."""
    from usir_synapse.auth.pow import PowParams, solve
    from usir_synapse.common import signing

    seed = secrets.token_bytes(32)
    puzzle = call("POST", f"{AUTH}/challenge", {"v": 1, "method": "key"})
    params = puzzle["params"]
    solution = solve(
        signing.b64url_decode(params["salt"]),
        PowParams(params["memory_kib"], params["iterations"], params["difficulty"]),
    )
    challenge = {
        "challenge_id": puzzle["challenge_id"],
        "solution": signing.b64url(solution),
    }
    return log_in(seed, challenge=challenge, invite_code=code)


def log_in(seed: bytes, **registration: Any) -> dict[str, str]:
    """The account of the key identity on a new device; ``registration`` makes it."""
    from usir_synapse.common import signing

    unsigned = {
        "v": 1,
        "ctx": "usir:key-login:v1",
        "server_name": call("GET", "/_usir/client/v1/server_info")["server_name"],
        "challenge": call("POST", f"{AUTH}/key/challenge", {"v": 1})["challenge"],
        "ts": int(time.time() * 1000),
    }
    body = {
        "v": 1,
        "public_key": signing.b64url(signing.public_key_of(seed)),
        "signature": signing.sign(unsigned, seed),
        **registration,
    }
    granted = call("POST", f"{AUTH}/key/verify", body)
    check(granted["takeover_required"] is not bool(registration), "接管的提示不对")
    body = {
        "type": "m.login.token",
        "token": granted["login_token"],
        "device_id": granted["device_id"],
    }
    login = call("POST", "/_matrix/client/v3/login", body)
    account = {k: login[k] for k in ("user_id", "device_id", "access_token")}
    return {**account, "seed": signing.b64url(seed)}


def sync(account: dict[str, str]) -> Any:
    path = "/_matrix/client/v3/sync?timeout=0"
    if "since" in account:
        path += f"&since={q(account['since'])}"
    answer = call("GET", path, token=account["access_token"])
    account["since"] = answer["next_batch"]
    return answer


def write(state: dict[str, Any], text: str) -> None:
    """Bob sends Alice an event in their DM and a to-device message, as a room key is."""
    alice, bob = state["alice"], state["bob"]
    content = {"algorithm": MEGOLM, "ciphertext": text}
    path = f"/_matrix/client/v3/rooms/{q(state['room'])}/send/m.room.encrypted/{q(text)}"
    call("PUT", path, content, bob["access_token"])
    body = {"messages": {alice["user_id"]: {alice["device_id"]: content}}}
    path = f"/_matrix/client/v3/sendToDevice/m.room.encrypted/{q(text)}"
    call("PUT", path, body, bob["access_token"])


def received(state: dict[str, Any]) -> tuple[list[str], list[str]]:
    """The texts of Bob's events and to-device messages in Alice's next sync."""
    answer = sync(state["alice"])
    room = answer.get("rooms", {}).get("join", {}).get(state["room"], {})
    events = room.get("timeline", {}).get("events", [])
    to_device = answer.get("to_device", {}).get("events", [])
    return (
        [e["content"]["ciphertext"] for e in events if e["type"] == "m.room.encrypted"],
        [e["content"]["ciphertext"] for e in to_device],
    )


def positions(token: str) -> list[int]:
    """The stream positions of a sync token: ``s29_1_0_…``, ``m29~1.31_1_0_…``."""
    return [int(part.lstrip("sm").split("~")[0]) for part in token.split("_")]


def claim(state: dict[str, Any]) -> list[str]:
    """The ID of the key that Bob gets to write to Alice's device."""
    alice = state["alice"]
    body = {"one_time_keys": {alice["user_id"]: {alice["device_id"]: "signed_curve25519"}}}
    answer = call("POST", "/_matrix/client/v3/keys/claim", body, state["bob"]["access_token"])
    return list(answer["one_time_keys"].get(alice["user_id"], {}).get(alice["device_id"], {}))


def step_register(state: dict[str, Any], code: str) -> None:
    alice, bob = register(code), register(code)
    state.update(alice=alice, bob=bob)
    body = {
        "invite": [bob["user_id"]],
        "is_direct": True,
        "initial_state": [
            {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": MEGOLM}},
            {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
        ],
    }
    room = call("POST", "/_matrix/client/v3/createRoom", body, alice["access_token"])
    state["room"] = room["room_id"]
    call("POST", f"/_matrix/client/v3/join/{q(state['room'])}", {}, bob["access_token"])
    # The server passes keys on without looking into them.
    keys = {
        "one_time_keys": {name: {"key": name, "signatures": {}} for name in ONE_TIME_KEYS},
        "fallback_keys": {FALLBACK_KEY: {"key": FALLBACK_KEY, "fallback": True, "signatures": {}}},
    }
    call("POST", "/_matrix/client/v3/keys/upload", keys, alice["access_token"])
    sync(alice)


def step_ahead(state: dict[str, Any], _: str) -> None:
    (claimed,) = claim(state)
    check(claimed in ONE_TIME_KEYS, "备份之后还有一次性密钥可用，却给了别的")
    # Two: a new key identity may send that many at once, then one every 25 seconds.
    texts = [f"after the backup {n}" for n in range(2)]
    for text in texts:
        write(state, text)
    check(received(state) == (texts, texts), "备份之后的消息没有全部送到")


def step_check(state: dict[str, Any], _: str) -> None:
    text = "after the restore"
    write(state, text)
    before = positions(state["alice"]["since"])
    events, to_device = received(state)
    after = positions(state["alice"]["since"])
    key = claim(state)
    lost = []
    if events != [text]:
        lost.append(f"恢复之后发的消息收到 {len(events)} 条，应该 1 条")
    if to_device != [text]:
        lost.append(f"恢复之后发的设备间消息收到 {len(to_device)} 条，应该 1 条")
    check(not lost, "设备带着备份之后的同步位置回来：" + "；".join(lost))
    behind = [n for n in range(len(after)) if after[n] <= before[n] and n not in NO_STREAM]
    check(not behind, f"同步位置的第 {behind} 项没有越过备份之后的位置（after-restore.sql）")
    check(key == [FALLBACK_KEY], "恢复之后给出的不是备用密钥，是备份以前的一次性密钥")


def step_again(state: dict[str, Any], _: str) -> None:
    from usir_synapse.common import signing

    for name in ("alice", "bob"):
        before = state[name]
        whoami = "/_matrix/client/v3/account/whoami"
        answer = call("GET", whoami, token=before["access_token"], refused=True)
        # The app learns that its device is still there and that it only has to log in.
        check(answer.get("errcode") == "M_UNKNOWN_TOKEN", f"旧令牌答的是 {answer.get('errcode')}")
        check(answer.get("soft_logout") is True, "旧令牌的应答没有 soft_logout")
        account = log_in(signing.b64url_decode(before["seed"]))
        check(account["user_id"] == before["user_id"], "重新登录到了另一个账号")
        token = account["access_token"]
        call("POST", f"{AUTH}/takeover/complete", {"v": 1}, token)
        devices = call("GET", "/_matrix/client/v3/devices", token=token)["devices"]
        left = [d["device_id"] for d in devices]
        check(left == [account["device_id"]], "接管之后，原来的设备还在")
        state[name] = account
    sync(state["alice"])
    text = "after logging in again"
    write(state, text)
    check(received(state) == ([text], [text]), "重新登录以后的消息没有全部送到")


def main(argv: list[str]) -> None:
    steps = {
        "register": step_register,
        "ahead": step_ahead,
        "check": step_check,
        "again": step_again,
    }
    state = json.loads(sys.stdin.read() or "{}")
    steps[argv[0]](state, argv[1] if len(argv) > 1 else "")
    print(json.dumps(state))


# ---- Added to restore_clients.py (its register, sync, write, received and claim) ----
"""What a server holds before it is upgraded, and whether all of it works afterwards.

Steps, each in the Synapse container, with what the next one needs as JSON on standard
input and output: ``before CODE LINK`` in the old version, ``after CODE LINK [again]`` in
the new one. CODE: an invite code for at least eight accounts. LINK: a fresh login link of
the back office. What passed and what is not there in the old version goes to standard error.
"""

import uuid
from collections.abc import Callable

NS = "org.usir"
ROLES, CHANNELS = f"{NS}.community.roles", f"{NS}.community.channels"
MUTE, STATUS = f"{NS}.community.mute", f"{NS}.community.status"
QUESTION, SETTINGS = f"{NS}.community.join_question", f"{NS}.community"
PL, MEMBER = "m.room.power_levels", "m.room.member"
DAY = 86_400_000
FAILED: list[str] = []


def say(text: str) -> None:
    print(text, file=sys.stderr, flush=True)


def expect(good: bool, what: str) -> None:
    """Notes a failure and goes on, so that one run shows them all."""
    say(("  通过  " if good else "  没通过 ") + what)
    if not good:
        FAILED.append(what)


def api(
    method: str, path: str, body: Any = None, token: str | None = None, cookie: str | None = None,
    raw: bytes | None = None,
) -> tuple[int, Any]:
    """Status and answer; waits out the rate limits as a client does."""
    data = raw if raw is not None else None if body is None else json.dumps(body).encode()
    while True:
        request = urllib.request.Request(SYNAPSE + path, data=data, method=method)
        if raw is not None:
            request.add_header("Content-Type", "application/octet-stream")
        elif data is not None:
            request.add_header("Content-Type", "application/json")
        if token:
            request.add_header("Authorization", f"Bearer {token}")
        if cookie:
            request.add_header("Cookie", cookie)
        try:
            with _OPENER.open(request, timeout=60) as response:
                data_back = response.read()
                try:
                    return response.status, json.loads(data_back or b"{}")
                except ValueError:
                    return response.status, data_back
        except urllib.error.HTTPError as e:
            back = e.read()
            try:
                answer = json.loads(back or b"{}")
            except ValueError:
                answer = {"raw": back[:100].decode(errors="replace")}
            if e.code != 429 or "retry_after_ms" not in answer:
                return e.code, answer
        time.sleep(answer["retry_after_ms"] / 1000)


def ok(method: str, path: str, body: Any = None, token: str | None = None, **more: Any) -> Any:
    status, answer = api(method, path, body, token, **more)
    if status != 200:
        sys.exit(f"没通过 {method} {path.split('?')[0]}：{status} {str(answer)[:300]}")
    return answer


def wait(what: str, probe: Callable[[], Any], timeout_s: float = 60) -> Any:
    until = time.monotonic() + timeout_s
    while True:
        value = probe()
        if value is not None and value is not False:
            return value
        if time.monotonic() > until:
            FAILED.append(what)
            say(f"  没通过 等了 {timeout_s:.0f} 秒没有等到：{what}")
            return None
        time.sleep(0.3)


def content(account: dict[str, str], room: str, kind: str, key: str = "") -> Any:
    path = f"/_matrix/client/v3/rooms/{q(room)}/state/{q(kind)}/{q(key)}"
    status, answer = api("GET", path, token=account["access_token"])
    return answer if status == 200 else None


def put(account: dict[str, str], room: str, kind: str, key: str, body: Any) -> tuple[int, Any]:
    path = f"/_matrix/client/v3/rooms/{q(room)}/state/{q(kind)}/{q(key)}"
    return api("PUT", path, body, account["access_token"])


def put_ok(account: dict[str, str], room: str, kind: str, key: str, body: Any) -> str:
    status, answer = put(account, room, kind, key, body)
    if status != 200:
        sys.exit(f"没通过 写 {kind}：{status} {str(answer)[:300]}")
    return str(answer["event_id"])


def text(account: dict[str, str], room: str, words: str) -> tuple[int, Any]:
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/{uuid.uuid4().hex}"
    return api("PUT", path, {"msgtype": "m.text", "body": words}, account["access_token"])


def level(viewer: dict[str, str], room: str, user_id: str) -> int:
    return int((content(viewer, room, PL) or {}).get("users", {}).get(user_id, 0))


def membership(viewer: dict[str, str], room: str, user_id: str) -> str | None:
    return (content(viewer, room, MEMBER, user_id) or {}).get("membership")


def join(account: dict[str, str], room: str) -> tuple[int, Any]:
    return api("POST", f"/_matrix/client/v3/join/{q(room)}", {}, account["access_token"])


def channels_of(viewer: dict[str, str], space: str, count: int) -> dict[str, str]:
    def listed() -> Any:
        status = content(viewer, space, STATUS)
        there = (status or {}).get("channels", {})
        return dict(there) if len(there) >= count else None

    return wait(f"{count} 个频道", listed, 120) or {}


def join_all(account: dict[str, str], space: str, channels: dict[str, str]) -> None:
    for room in (space, *channels.values()):
        status, answer = join(account, room)
        if status != 200:
            sys.exit(f"没通过 加入：{status} {str(answer)[:300]}")


def upload(account: dict[str, str], declared: dict[str, Any], data: bytes) -> tuple[str, Any]:
    """Reserves, declares and uploads a file; its address and the claim."""
    token = account["access_token"]
    mxc = str(ok("POST", "/_matrix/media/v1/create", {}, token)["content_uri"])
    claim = ok(
        "POST", "/_usir/client/v1/media/declare",
        {"v": 1, "mxc_uri": mxc, "size": len(data), **declared}, token,
    )
    server, media = mxc.removeprefix("mxc://").split("/", 1)
    ok("PUT", f"/_matrix/media/v3/upload/{server}/{q(media)}", token=token, raw=data)
    return mxc, claim


def download(account: dict[str, str], mxc: str) -> tuple[int, Any]:
    server, media = mxc.removeprefix("mxc://").split("/", 1)
    path = f"/_matrix/client/v1/media/download/{server}/{q(media)}"
    return api("GET", path, token=account["access_token"])


def back_office(link: str) -> str:
    """The session that a login link starts, as the header a browser sends."""
    body = json.dumps({"v": 1, "link_token": link.split("#link=", 1)[1]}).encode()
    request = urllib.request.Request(SYNAPSE + "/_usir/admin/v1/session", data=body, method="POST")
    request.add_header("Content-Type", "application/json")
    with _OPENER.open(request, timeout=60) as response:
        return str(response.headers["Set-Cookie"]).split(";", 1)[0]


def usage(account: dict[str, str], space: str) -> Any:
    path = f"/_usir/client/v1/media/usage?space_id={q(space)}"
    status, answer = api("GET", path, token=account["access_token"])
    if status != 200:
        return status
    return [answer["account"]["used_bytes"], answer["community"]["used_bytes"]]


def log_ids(cookie: str) -> list[str]:
    status, answer = api("GET", "/_usir/admin/v1/actions?limit=100", cookie=cookie)
    return [json.dumps(i, sort_keys=True) for i in answer.get("items", [])] if status == 200 else []


def step_before(state: dict[str, Any], code: str, link: str) -> None:
    missing: list[str] = []
    step_register(state, code)  # alice and bob, their DM and alice's keys
    alice, bob = state["alice"], state["bob"]
    for name in ("quiet", "out", "late", "bad"):
        state[name] = register(code)
    quiet, out, late, bad = (state[n] for n in ("quiet", "out", "late", "bad"))
    write(state, "before the upgrade 1")

    # A community with everything: an admin, a muted and a banned member, one more
    # channel, messages, a file, a picture.
    mxc, _ = upload(alice, {"kind": "profile"}, b"\x89PNG\r\n\x1a\n" + secrets.token_bytes(3000))
    state["picture"] = mxc
    body = {"v": 1, "name": "升级前的社群", "join_mode": "open", "description": "简介"}
    space = ok("POST", "/_usir/client/v1/communities", body, alice["access_token"])["space_id"]
    state["space"] = space
    channels = channels_of(alice, space, 3)
    listed = content(alice, space, CHANNELS)
    listed["channels"].append({"key": "extra", "name": "旧版加的", "kind": "chat", "order": 9})
    put_ok(alice, space, CHANNELS, "", listed)
    channels = state["channels"] = channels_of(alice, space, 4)
    for who in (bob, quiet, out, bad):
        join_all(who, space, channels)
    put_ok(alice, space, ROLES, "", {"v": 1, "admins": [bob["user_id"]]})
    rooms = [space, *channels.values()]
    wait("管理员到位", lambda: all(level(alice, r, bob["user_id"]) == 50 for r in rooms))
    until = int(time.time() * 1000) + 30 * DAY
    key = quiet["user_id"].removeprefix("@")
    put_ok(bob, space, MUTE, key, {"v": 1, "until_ts": until})
    wait("禁言到位", lambda: all(level(alice, r, quiet["user_id"]) == -1 for r in channels.values()))
    ok("POST", f"/_matrix/client/v3/rooms/{q(space)}/ban", {"user_id": out["user_id"]},
       alice["access_token"])
    wait("封禁到位", lambda: all(membership(alice, r, out["user_id"]) == "ban" for r in rooms))
    general = channels["general"]
    state["old_messages"] = []
    for n, who in enumerate((alice, bob, bad)):
        status, answer = text(who, general, f"升级以前的第 {n + 1} 条")
        if status != 200:
            sys.exit(f"没通过 在频道里发消息：{status} {str(answer)[:300]}")
        state["old_messages"].append(answer["event_id"])
    data = secrets.token_bytes(5000)
    declared = {"kind": "community", "community": {"space_id": space}, "channel_key": "files"}
    if "files" not in channels:
        declared["channel_key"] = "general"
    mxc, claim = upload(alice, declared, data)
    room = channels[declared["channel_key"]]
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/{uuid.uuid4().hex}"
    sent = ok("PUT", path, {"msgtype": "m.file", "body": "旧.bin", "url": mxc}, alice["access_token"])
    body = {"v": 1, "claim_id": claim["claim_id"], "room_id": room, **sent}
    ok("POST", "/_usir/client/v1/media/confirm", body, alice["access_token"])
    state["file"] = {"mxc": mxc, "size": len(data), "room": room}
    state["usage"] = usage(alice, space)

    # A second one: approval, a question, a limited retention, and an application that waits.
    body = {"v": 1, "name": "要审批的", "join_mode": "approval", "retention_days": 30}
    second = ok("POST", "/_usir/client/v1/communities", body, bob["access_token"])["space_id"]
    state["second"] = second
    state["second_channels"] = channels_of(bob, second, 3)
    put_ok(bob, second, QUESTION, "", {"v": 1, "question": "从哪里来？"})
    status, answer = api("POST", f"/_matrix/client/v3/knock/{q(second)}", {"reason": "升级以前申请的"},
                         late["access_token"])
    if status != 200:
        sys.exit(f"没通过 申请加入：{status} {str(answer)[:300]}")
    # A third one that is dissolved before the upgrade.
    body = {"v": 1, "name": "解散的", "join_mode": "invite"}
    third = ok("POST", "/_usir/client/v1/communities", body, bob["access_token"])["space_id"]
    channels_of(bob, third, 3)
    put_ok(bob, third, f"{NS}.community.dissolved", "", {"v": 1, "dissolved_ts": int(time.time() * 1000)})
    state["third"] = third
    # A fourth one that the operator closes: older versions dissolve it at once.
    body = {"v": 1, "name": "被关闭的", "join_mode": "open"}
    fourth = ok("POST", "/_usir/client/v1/communities", body, alice["access_token"])["space_id"]
    state["fourth"] = [fourth, channels_of(alice, fourth, 3).get("general")]

    # What the operator has done.
    cookie = back_office(link)
    admin = "/_usir/admin/v1"
    ok("PUT", f"{admin}/blocked_servers/blocked.example", {"v": 1, "note": "旧版屏蔽的"}, cookie=cookie)
    ok("PUT", f"{admin}/blocked_servers/{q('*.bad.example')}", {"v": 1}, cookie=cookie)
    ok("PUT", f"{admin}/accounts/{q(bad['user_id'])}/suspension", {"v": 1, "note": "旧版停用的"},
       cookie=cookie)
    ok("POST", f"{admin}/communities/{q(state['fourth'][0])}/closure", {"v": 1, "note": "旧版关闭的"},
       cookie=cookie)
    state["frozen"] = content(alice, state["fourth"][0], f"{NS}.community.frozen")
    state["dissolved"] = content(alice, state["fourth"][0], f"{NS}.community.dissolved")
    say(f"  关闭社群：{'冻结' if state['frozen'] else '马上解散'}")
    said = ok("POST", f"{admin}/announcements", {"v": 1, "title": "公告", "body": "旧版发的公告"},
              cookie=cookie)
    state["announced"] = ok("GET", "/_usir/client/v1/server_info").get("announcements")
    expect(bool(state["announced"]), f"公告发出去了（{len(str(said))} 字）")
    target = {"kind": "community", "community": {"space_id": space,
              "server_name": alice["user_id"].split(":", 1)[1]}}
    body = {"v": 1, "target": target, "reason": "spam", "comment": "旧版举报的", "evidence": [
        {"type": "room", "room_id": general, "event_ids": [state["old_messages"][2]]}]}
    status, answer = api("POST", "/_usir/client/v1/reports", body, bob["access_token"])
    if status == 200:
        state["report"] = answer["report_id"]
    else:
        missing.append(f"举报：{status} {str(answer)[:200]}")
    state["actions"] = log_ids(cookie)
    expect(len(state["actions"]) >= 4, f"治理日志有 {len(state['actions'])} 条")
    sync(alice)
    for name in missing:
        say(f"  旧版没有  {name}")


def step_after(state: dict[str, Any], code: str, link: str, again: str = "") -> None:
    alice, bob, quiet, out, late, bad = (
        state[n] for n in ("alice", "bob", "quiet", "out", "late", "bad")
    )
    tag = "恢复以后" if again else "升级以后"
    for name in ("alice", "bob", "quiet", "out", "late", "bad"):
        status, who = api("GET", "/_matrix/client/v3/account/whoami", token=state[name]["access_token"])
        expect(status == 200 and who["user_id"] == state[name]["user_id"], f"{name} 原来的令牌还能用")
    # The DM: what waited, and what is written now.
    words = f"{tag} {uuid.uuid4().hex[:6]}"
    write(state, words)
    events, to_device = received(state)
    expect(words in events, f"私聊的消息收到了（{len(events)} 条）")
    expect(words in to_device, f"设备间的消息收到了（{len(to_device)} 条）")
    expect(len(claim(state)) == 1, "对方的一次性密钥或者备用密钥拿得到")

    space, channels = state["space"], state["channels"]
    rooms = [space, *channels.values()]
    now = channels_of(alice, space, 4)
    expect(now == channels, f"频道还是原来的 4 个（{len(now)}）")
    expect(all(level(alice, r, bob["user_id"]) == 50 for r in rooms), "管理员还是管理员")
    expect(all(level(alice, r, quiet["user_id"]) == -1 for r in channels.values()), "禁言还在")
    expect(all(membership(alice, r, out["user_id"]) == "ban" for r in rooms), "封禁还在")
    status, answer = text(quiet, channels["general"], "禁言的人发的")
    expect(status == 403, f"禁言的人发不出（{status}）")
    status, answer = join(out, space)
    expect(status == 403, f"封禁的人进不来（{status}）")
    status, answer = text(bad, channels["general"], "停用的人发的")
    expect(status == 403 and answer.get("errcode") == "M_USER_SUSPENDED", f"停用的账号发不出（{status}）")

    # Somebody new, with the invite code from before.
    new = register(code)
    join_all(new, space, channels)
    path = f"/_matrix/client/v3/rooms/{q(channels['general'])}/messages?dir=b&limit=100"
    seen = [e["event_id"] for e in ok("GET", path, token=new["access_token"])["chunk"]]
    there = [m for m in state["old_messages"] if m in seen]
    expect(len(there) == 3, f"新成员看得到升级以前的消息（{len(there)} 条）")
    status, data = download(new, state["file"]["mxc"])
    expect(status == 200 and len(data) == state["file"]["size"], f"新成员下载得了以前的文件（{status}）")
    status, data = download(new, state["picture"])
    expect(status == 200, f"头像的图还在（{status}）")
    expect(usage(alice, space) == state["usage"], f"占用的空间没有变（{state['usage']} → {usage(alice, space)}）")

    # The community goes on: unmuting, renaming, another channel, another file.
    key = quiet["user_id"].removeprefix("@")
    put_ok(bob, space, MUTE, key, {})
    wait("解除禁言生效", lambda: all(level(alice, r, quiet["user_id"]) == 0 for r in channels.values()))
    expect(text(quiet, channels["general"], "又能说话了")[0] == 200, "解除禁言以后发得出")
    put_ok(alice, space, "m.room.name", "", {"name": f"改过的名字 {words}"})
    listed = content(alice, space, CHANNELS)
    listed["channels"].append({"key": "newer", "name": "新版加的", "kind": "chat", "order": 10})
    put_ok(alice, space, CHANNELS, "", listed)
    more = channels_of(alice, space, 5)
    expect(len(more) == 5, f"加得了频道（{len(more)}）")
    if len(more) == 5:
        expect(join(new, more["newer"])[0] == 200, "进得了新的频道")
    status = content(alice, space, STATUS) or {}
    expect(not status.get("rejected"), f"对账没有退回什么（{str(status.get('rejected'))[:200]}）")
    mxc, _ = upload(new, {"kind": "community", "community": {"space_id": space},
                          "channel_key": "general"}, secrets.token_bytes(2000))
    expect(bool(mxc), "新成员传得了文件")

    second = state["second"]
    expect(membership(bob, second, late["user_id"]) == "knock", "申请还在等")
    ok("POST", f"/_matrix/client/v3/rooms/{q(second)}/invite", {"user_id": late["user_id"]},
       bob["access_token"])
    joined = wait("申请通过以后进得去", lambda: join(late, second)[0] == 200)
    expect(bool(joined), "以前申请的人通过以后进来了")
    settings = content(bob, second, SETTINGS) or {}
    expect(settings.get("join_mode") == "approval" and settings.get("retention_days") == 30,
           f"第二个社群的设置没有变（{settings.get('join_mode')}、{settings.get('retention_days')}）")

    cookie = back_office(link)
    admin = "/_usir/admin/v1"
    servers = ok("GET", f"{admin}/blocked_servers", cookie=cookie)
    names = json.dumps(servers)
    expect("blocked.example" in names and "*.bad.example" in names, "屏蔽的服务器还在")
    account = ok("GET", f"{admin}/accounts/{q(bad['user_id'])}", cookie=cookie)
    expect("suspen" in json.dumps(account), "后台看得到停用的账号")
    expect(ok("GET", "/_usir/client/v1/server_info").get("announcements") == state["announced"],
           "公告没有变")
    if "report" in state:
        reports = json.dumps(ok("GET", f"{admin}/reports", cookie=cookie))
        expect(state["report"] in reports, "举报还在")
        one = ok("GET", f"{admin}/reports/{state['report']}", cookie=cookie)
        shown = json.dumps(one, ensure_ascii=False)
        expect("旧版举报的" in shown, "举报打得开")
        status, opened = api("POST", f"{admin}/reports/{state['report']}/decrypt", {"v": 1}, cookie=cookie)
        expect(status == 200 and "升级以前的第 3 条" in json.dumps(opened, ensure_ascii=False),
               f"举报的证据读得出（{status}）")
        body = {"v": 1, "outcome": "action_taken", "note": "新版处理的"}
        status, answer = api("PUT", f"{admin}/reports/{state['report']}/resolution", body, cookie=cookie)
        expect(status == 200, f"举报处理得了（{status}）")
    fourth, chat = state["fourth"]
    frozen = content(alice, fourth, f"{NS}.community.frozen")
    expect(frozen == state["frozen"], f"关闭的社群和以前一样冻结着（{frozen}）")
    expect(content(alice, fourth, f"{NS}.community.dissolved") == state["dissolved"], "解散的样子没有变")
    if state["frozen"]:
        closing = json.dumps(ok("GET", f"{admin}/closing_communities", cookie=cookie))
        expect(fourth in closing, "后台看得到它正在关闭")
        expect(text(alice, chat, "冻结时发的")[0] == 403, "冻结时发不出")
        status, answer = api("DELETE", f"{admin}/communities/{q(fourth)}/closure", cookie=cookie)
        expect(status == 200, f"撤销得了关闭（{status}）")
        wait("撤销关闭以后发得出", lambda: text(alice, chat, "又开放了")[0] == 200)
    log = set(log_ids(cookie))
    lost = [a for a in state["actions"] if a not in log]
    expect(not lost, f"治理日志一条没少（少了或者变了 {len(lost)} 条）{str(lost[:1])[:300]}")
    status, answer = api("DELETE", f"{admin}/accounts/{q(bad['user_id'])}/suspension", cookie=cookie)
    expect(status == 200, f"解除得了停用（{status}）")
    expect(text(bad, channels["general"], "又启用了")[0] == 200, "解除停用以后发得出")
    status, answer = api("DELETE", f"{admin}/blocked_servers/blocked.example", cookie=cookie)
    expect(status == 200, f"解除得了屏蔽（{status}）")
    status, answer = api("GET", f"{admin}/condition", cookie=cookie)
    expect(status == 200, f"后台的概况打得开（{status}）")
    say(f"  概况 {json.dumps(answer, ensure_ascii=False)[:1500]}")


def main2(argv: list[str]) -> None:
    state = json.loads(sys.stdin.read() or "{}")
    {"before": step_before, "after": step_after}[argv[0]](state, *argv[1:])
    print(json.dumps(state))
    if FAILED:
        sys.exit(f"没通过 {len(FAILED)} 处：" + "；".join(FAILED))


if __name__ == "__main__":
    main2(sys.argv[1:])
