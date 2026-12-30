# SPDX-License-Identifier: AGPL-3.0-only
"""What is on a server before it is upgraded, and whether all of it is still there and goes
on afterwards: the clients of older_version.sh.

Each of ``SUBJECTS`` is a pair of functions. The first puts something on the server of the
older version, as its users and its operator do. The second looks at it on the newer one, and
goes on with it: a role that can be read but no longer be taken away is no use. ``fill`` runs
the first of each pair, ``look`` the second.

Both run in the Synapse container, whose Python has all they need, and pass on what the next
one has to know as JSON, keys and access tokens included. What passed goes to standard error,
without a token, a code or a phone number. ``look`` goes on after a failure, so that one run
shows them all.

Usage: ``python -I -c "$(cat older_version.py)" "$(cat restore_clients.py)" fill|look CODE
LINK <state >next-state``. CODE: an invite code for ten accounts. LINK: a new login link of
the back office. restore_clients.py has the accounts with key identities and a private chat.
"""

from __future__ import annotations

import http.server
import json
import re
import secrets
import sys
import threading
import time
import types
import urllib.error
import urllib.request
import uuid
from collections.abc import Callable
from typing import Any

#: restore_clients.py, as a module: its own steps do not run.
base: Any = types.ModuleType("restore_clients")
exec(sys.argv[1], base.__dict__)  # noqa: S102
q = base.q

Account = dict[str, str]
State = dict[str, Any]

SYNAPSE = base.SYNAPSE
AUTH = base.AUTH
CLIENT = "/_usir/client/v1"
ADMIN = "/_usir/admin/v1"
#: The community directory of this machine, for its admin API.
DIRECTORY = "http://127.0.0.1:8090"
#: Where the server has its SMS gateway (older_version.sh, --sms-url).
SMS_GATEWAY = ("127.0.0.1", 18990)
DAY_MS = 86_400_000

COMMUNITY = "org.usir.community"
MEMBER, POWER_LEVELS = "m.room.member", "m.room.power_levels"
FAILED: list[str] = []


# -- calls and what they show ----------------------------------------------------------------


def say(text: str) -> None:
    print(text, file=sys.stderr, flush=True)


def expect(good: bool, what: str) -> None:
    say(("  通过  " if good else "  没通过 ") + what)
    if not good:
        FAILED.append(what)


def stop(what: str) -> None:
    sys.exit(f"没通过 {what}")


def api(
    method: str,
    path: str,
    body: Any = None,
    token: str | None = None,
    *,
    server: str = SYNAPSE,
    cookie: str | None = None,
    data: bytes | None = None,
) -> tuple[int, Any]:
    """The status and the answer. It waits out the rate limits, as a client does."""
    kind = "application/octet-stream"
    if data is None and body is not None:
        data, kind = json.dumps(body).encode(), "application/json"
    while True:
        request = urllib.request.Request(server + path, data=data, method=method)  # noqa: S310
        if data is not None:
            request.add_header("Content-Type", kind)
        if token:
            request.add_header("Authorization", f"Bearer {token}")
        if cookie:
            request.add_header("Cookie", cookie)
        try:
            with base._OPENER.open(request, timeout=60) as response:
                return response.status, decoded(response.read())
        except urllib.error.HTTPError as e:
            answer = decoded(e.read())
            if e.code != 429 or "retry_after_ms" not in answer:
                return e.code, answer
        time.sleep(answer["retry_after_ms"] / 1000)


def decoded(answer: bytes) -> Any:
    try:
        return json.loads(answer or b"{}")
    except ValueError:
        return answer


def ok(method: str, path: str, body: Any = None, token: str | None = None, **more: Any) -> Any:
    status, answer = api(method, path, body, token, **more)
    if status != 200:
        stop(f"{method} {path.split('?')[0]}：{status} {str(answer)[:300]}")
    return answer


def wait(what: str, look: Callable[[], Any], wait_s: float = 120) -> Any:
    """What ``look`` finds, once it finds something."""
    until = time.monotonic() + wait_s
    while not (found := look()):
        if time.monotonic() > until:
            stop(f"等了 {wait_s:.0f} 秒，没有等到{what}")
        time.sleep(0.3)
    return found


def state_of(account: Account, room: str, kind: str, key: str = "") -> Any:
    path = f"/_matrix/client/v3/rooms/{q(room)}/state/{q(kind)}/{q(key)}"
    status, content = api("GET", path, token=account["access_token"])
    return content if status == 200 else {}


def put(account: Account, room: str, kind: str, content: Any, key: str = "") -> None:
    path = f"/_matrix/client/v3/rooms/{q(room)}/state/{q(kind)}/{q(key)}"
    ok("PUT", path, content, account["access_token"])


def write(account: Account, room: str, words: str) -> tuple[int, Any]:
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/{uuid.uuid4().hex}"
    return api("PUT", path, {"msgtype": "m.text", "body": words}, account["access_token"])


def join(account: Account, room: str) -> int:
    return api("POST", f"/_matrix/client/v3/join/{q(room)}", {}, account["access_token"])[0]


def level(viewer: Account, room: str, account: Account) -> int:
    return int(state_of(viewer, room, POWER_LEVELS).get("users", {}).get(account["user_id"], 0))


def membership(viewer: Account, room: str, account: Account) -> str | None:
    found: str | None = state_of(viewer, room, MEMBER, account["user_id"]).get("membership")
    return found


def seed_of(account: Account) -> bytes:
    from usir_synapse.common import signing

    return bytes(signing.b64url_decode(account["seed"]))


# -- accounts, and the private chat of two of them -------------------------------------------

PEOPLE = ("alice", "bob", "quiet", "banned", "late", "bad")


def fill_accounts(state: State, code: str) -> None:
    base.step_register(state, code)  # alice and bob, their private chat, alice's keys
    for name in PEOPLE[2:]:
        state[name] = base.register(code)
    base.write(state, "before the upgrade")


def look_at_accounts(state: State, _: str) -> None:
    whoami = "/_matrix/client/v3/account/whoami"
    for name in PEOPLE:
        status, me = api("GET", whoami, token=state[name]["access_token"])
        expect(
            status == 200 and me["user_id"] == state[name]["user_id"],
            f"{name} 的手机还登录着（{status}）",
        )
    words = f"after the upgrade {uuid.uuid4().hex}"
    base.write(state, words)
    events, to_device = base.received(state)
    waited = "before the upgrade"
    expect(events == [waited, words], f"私聊里以前的和现在的消息都收到了（{len(events)} 条）")
    expect(to_device == [waited, words], f"设备之间的消息也是（{len(to_device)} 条）")
    expect(len(base.claim(state)) == 1, "拿得到对方手机的一次性密钥")
    # A new phone, with the key of the account.
    old, new = state["bob"], base.log_in(seed_of(state["bob"]))
    expect(new["user_id"] == old["user_id"], "用密钥身份在新手机上登录，还是原来的账号")
    ok("POST", f"{AUTH}/takeover/complete", {"v": 1}, new["access_token"])
    state["bob"] = new
    base.write(state, "from the new phone")
    expect(base.received(state)[0] == ["from the new phone"], "新手机接着写私聊")


# -- an account with a phone number and a login passphrase, and a deleted one -------------------


#: The texts of the SMS that the server sent.
SENT: list[str] = []


class Gateway(http.server.BaseHTTPRequestHandler):
    """The SMS gateway of the server."""

    def do_POST(self) -> None:
        length = int(self.headers["Content-Length"])
        SENT.append(json.loads(self.rfile.read(length))["text"])
        self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *_: Any) -> None:
        """It would show the address of the server only, but nobody needs it."""


def solved(method: str) -> dict[str, str]:
    from usir_synapse.auth.pow import PowParams, solve
    from usir_synapse.common import signing

    puzzle = ok("POST", f"{AUTH}/challenge", {"v": 1, "method": method})
    params = puzzle["params"]
    solution = solve(
        signing.b64url_decode(params["salt"]),
        PowParams(params["memory_kib"], params["iterations"], params["difficulty"]),
    )
    return {"challenge_id": puzzle["challenge_id"], "solution": signing.b64url(solution)}


def code_by_sms(number: str, **more: Any) -> dict[str, Any]:
    """Asks for a code to this number: what logs in with it."""
    gateway = http.server.ThreadingHTTPServer(SMS_GATEWAY, Gateway)
    threading.Thread(target=gateway.serve_forever, daemon=True).start()
    try:
        body = {"v": 1, "address": number, "challenge": solved("phone"), **more}
        sent = ok("POST", f"{AUTH}/phone/start", body)
    finally:
        gateway.shutdown()
        gateway.server_close()
    codes = re.findall(r"\b[0-9]{6}\b", SENT[-1]) if SENT else []
    if len(codes) != 1:
        stop(f"短信里应当有一个验证码，有 {len(codes)} 个")
    return {"v": 1, "session_id": sent["session_id"], "code": codes[0]}


def fill_logins(state: State, code: str) -> None:
    # A number of China Mobile, made up for this run.
    number = "+86138" + "".join(secrets.choice("0123456789") for _ in range(8))
    granted = ok("POST", f"{AUTH}/phone/verify", code_by_sms(number, invite_code=code))
    body = {
        "type": "m.login.token",
        "token": granted["login_token"],
        "device_id": granted["device_id"],
    }
    login = ok("POST", "/_matrix/client/v3/login", body)
    passphrase = secrets.token_urlsafe(16)
    body = {"v": 1, "passphrase": passphrase}
    ok("PUT", f"{AUTH}/login_guard", body, login["access_token"])
    state["phone"] = {
        "number": number,
        "user_id": login["user_id"],
        "access_token": login["access_token"],
        "passphrase": passphrase,
    }
    state["deleted"] = deleted(base.register(code))


def deleted(account: Account) -> Account:
    """Its owner deletes it, with a second signature of the key identity."""
    from usir_synapse.common import signing

    body = {
        "v": 1,
        "purpose": "deactivate",
        "method": "key",
        "user_id": account["user_id"],
    }
    reauth_id = ok("POST", f"{AUTH}/reauth/start", body)["reauth_id"]
    unsigned = {
        "v": 1,
        "ctx": "usir:key-reauth:v1",
        "server_name": ok("GET", f"{CLIENT}/server_info")["server_name"],
        "reauth_id": reauth_id,
        "purpose": "deactivate",
        "ts": int(time.time() * 1000),
    }
    signature = signing.sign(unsigned, seed_of(account))
    body = {"v": 1, "reauth_id": reauth_id, "signature": signature}
    credential = ok("POST", f"{AUTH}/reauth/verify", body)["credential"]
    ok("POST", f"{AUTH}/deactivate", {"v": 1, "credential": credential})
    return account


def look_at_logins(state: State, _: str) -> None:
    phone = state["phone"]
    login = code_by_sms(phone["number"])
    status, answer = api("POST", f"{AUTH}/phone/verify", login)
    expect(
        (status, answer.get("errcode")) == (401, "USIR_AUTH_LOGIN_GUARD_REQUIRED"),
        f"用手机号登录，还要登录保护口令（{status}）",
    )
    login["login_guard"] = phone["passphrase"]
    status, answer = api("POST", f"{AUTH}/phone/verify", login)
    expect(
        status == 200 and answer["user_id"] == phone["user_id"],
        f"有口令就登录得了，还是原来的账号（{status}）",
    )
    try:
        base.log_in(seed_of(state["deleted"]))
        refused = "登录进去了"
    except SystemExit as e:
        refused = str(e)
    expect("M_USER_DEACTIVATED" in refused, "注销了的账号还是注销着")
    status, _ = api("GET", f"{CLIENT}/relay/credentials", token=state["alice"]["access_token"])
    expect(status == 200, f"拿得到中继的凭证（{status}）")


# -- a community with everything -------------------------------------------------------------


def make_community(owner: Account, name: str, **settings: Any) -> str:
    body = {"v": 1, "name": name, **settings}
    return str(ok("POST", f"{CLIENT}/communities", body, owner["access_token"])["space_id"])


def channels(viewer: Account, space: str, count: int) -> dict[str, str]:
    """The rooms of its channels, once there are so many."""

    def there() -> dict[str, str] | None:
        found = state_of(viewer, space, f"{COMMUNITY}.status").get("channels", {})
        return dict(found) if len(found) >= count else None

    return dict(wait(f"第 {count} 个频道", there))


def add_channel(owner: Account, space: str, key: str, name: str) -> None:
    listed = state_of(owner, space, f"{COMMUNITY}.channels")
    listed["channels"].append({"key": key, "name": name, "kind": "chat", "order": 20})
    put(owner, space, f"{COMMUNITY}.channels", listed)


def mute(administrator: Account, space: str, member: Account, until_ts: int | None) -> None:
    content = {} if until_ts is None else {"v": 1, "until_ts": until_ts}
    key = member["user_id"].removeprefix("@")
    put(administrator, space, f"{COMMUNITY}.mute", content, key)


def upload(account: Account, data: bytes, **claim: Any) -> tuple[str, Any]:
    """Its address, and what the server knows of it."""
    token = account["access_token"]
    uri = str(ok("POST", "/_matrix/media/v1/create", {}, token)["content_uri"])
    body = {"v": 1, "mxc_uri": uri, "size": len(data), **claim}
    known = ok("POST", f"{CLIENT}/media/declare", body, token)
    ok("PUT", f"/_matrix/media/v3/upload/{uri.removeprefix('mxc://')}", token=token, data=data)
    return uri, known


def download(account: Account, uri: str) -> tuple[int, Any]:
    path = f"/_matrix/client/v1/media/download/{uri.removeprefix('mxc://')}"
    return api("GET", path, token=account["access_token"])


def used_space(account: Account, space: str) -> list[int]:
    path = f"{CLIENT}/media/usage?space_id={q(space)}"
    answer = ok("GET", path, token=account["access_token"])
    return [answer["account"]["used_bytes"], answer["community"]["used_bytes"]]


def in_community(space: str, channel: str) -> dict[str, Any]:
    return {"kind": "community", "community": {"space_id": space}, "channel_key": channel}


def fill_community(state: State, _: str) -> None:
    """An administrator, a member who may not write, one who is banned, a channel that was
    added, messages, a file and a picture."""
    alice, bob, quiet, banned, bad = (state[n] for n in ("alice", "bob", "quiet", "banned", "bad"))
    picture = b"\x89PNG\r\n\x1a\n" + secrets.token_bytes(3000)
    state["picture"], _ = upload(alice, picture, kind="profile")
    space = make_community(alice, "升级以前的社群", join_mode="open", description="简介")
    channels(alice, space, 3)
    add_channel(alice, space, "extra", "以前加的")
    rooms = channels(alice, space, 4)
    for account in (bob, quiet, banned, bad):
        for room in (space, *rooms.values()):
            if join(account, room) != 200:
                stop("旧版上加入社群")
    put(alice, space, f"{COMMUNITY}.roles", {"v": 1, "admins": [bob["user_id"]]})
    everywhere = (space, *rooms.values())
    wait("管理员上任", lambda: all(level(alice, room, bob) == 50 for room in everywhere))
    mute(bob, space, quiet, int(time.time() * 1000) + 30 * DAY_MS)
    wait("禁言生效", lambda: all(level(alice, room, quiet) == -1 for room in rooms.values()))
    ban = {"user_id": banned["user_id"]}
    ok("POST", f"/_matrix/client/v3/rooms/{q(space)}/ban", ban, alice["access_token"])
    wait("拉黑生效", lambda: all(membership(alice, r, banned) == "ban" for r in everywhere))
    messages = []
    for n, account in enumerate((alice, bob, bad), 1):
        status, sent = write(account, rooms["general"], f"升级以前的第 {n} 条")
        if status != 200:
            stop(f"旧版上在频道里发消息：{status}")
        messages.append(sent["event_id"])

    data = secrets.token_bytes(5000)
    uri, claim = upload(alice, data, **in_community(space, "general"))
    room = rooms["general"]
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/{uuid.uuid4().hex}"
    body = {"msgtype": "m.file", "body": "以前的.bin", "url": uri}
    sent = ok("PUT", path, body, alice["access_token"])
    body = {"v": 1, "claim_id": claim["claim_id"], "room_id": room, **sent}
    ok("POST", f"{CLIENT}/media/confirm", body, alice["access_token"])
    state["community"] = {
        "space": space,
        "channels": rooms,
        "messages": messages,
        "file": uri,
        "file_size": len(data),
        "used": used_space(alice, space),
    }


def look_at_community(state: State, code: str) -> None:
    alice, bob, quiet, banned = (state[n] for n in ("alice", "bob", "quiet", "banned"))
    old = state["community"]
    space, rooms, general = old["space"], old["channels"], old["channels"]["general"]
    everywhere = (space, *rooms.values())
    expect(channels(alice, space, 4) == rooms, "社群的四个频道都是原来的")
    expect(all(level(alice, r, bob) == 50 for r in everywhere), "管理员还是管理员")
    expect(all(level(alice, r, quiet) == -1 for r in rooms.values()), "禁言的人还禁言着")
    expect(all(membership(alice, r, banned) == "ban" for r in everywhere), "拉黑的人还拉黑着")
    status, _ = write(quiet, general, "禁言的时候")
    expect(status == 403, f"禁言的人发不出消息（{status}）")
    status = join(banned, space)
    expect(status == 403, f"拉黑的人进不来（{status}）")

    # Somebody new, with an invite code from before.
    new = base.register(code)
    joined = [join(new, room) for room in everywhere]
    expect(set(joined) == {200}, "以前发的邀请码还能用，新来的人进得了社群和各个频道")
    path = f"/_matrix/client/v3/rooms/{q(general)}/messages?dir=b&limit=100"
    seen = [e["event_id"] for e in ok("GET", path, token=new["access_token"])["chunk"]]
    there = [m for m in old["messages"] if m in seen]
    expect(there == old["messages"], f"新来的人看得到升级以前的消息（{len(there)} 条）")
    status, data = download(new, old["file"])
    expect(status == 200 and len(data) == old["file_size"], f"也下载得了以前的文件（{status}）")
    status, _ = download(new, state["picture"])
    expect(status == 200, f"以前的头像还在（{status}）")
    used = used_space(alice, space)
    expect(used == old["used"], f"占的空间没有变（{old['used']}、{used}）")

    # And it goes on.
    mute(bob, space, quiet, None)
    wait("解除禁言生效", lambda: all(level(alice, r, quiet) == 0 for r in rooms.values()))
    status, _ = write(quiet, general, "解除禁言以后")
    expect(status == 200, f"解除禁言以后发得出消息（{status}）")
    add_channel(alice, space, "newer", "以后加的")
    more = channels(alice, space, 5)
    expect(join(new, more["newer"]) == 200, "又加了一个频道，进得去")
    rejected = state_of(alice, space, f"{COMMUNITY}.status").get("rejected")
    expect(not rejected, f"社群的设置没有哪一样被退回（{rejected}）")
    upload(new, secrets.token_bytes(2000), **in_community(space, "general"))
    expect(used_space(new, space)[1] == used[1] + 2000, "又传了一个文件")


# -- others: where somebody waits to be let in, and one that is dissolved ------------------------


def fill_others(state: State, _: str) -> None:
    bob, late = state["bob"], state["late"]
    space = make_community(bob, "要批准的社群", join_mode="approval", retention_days=30)
    channels(bob, space, 3)
    put(bob, space, f"{COMMUNITY}.join_question", {"v": 1, "question": "从哪里来？"})
    body = {"reason": "升级以前申请的"}
    ok("POST", f"/_matrix/client/v3/knock/{q(space)}", body, late["access_token"])
    dissolved = make_community(bob, "解散了的社群", join_mode="invite")
    rooms = channels(bob, dissolved, 3)
    body = {"v": 1, "dissolved_ts": int(time.time() * 1000)}
    put(bob, dissolved, f"{COMMUNITY}.dissolved", body)
    state["others"] = {
        "approval": space,
        "dissolved": dissolved,
        "dissolved_room": rooms["general"],
        "dissolved_ts": body["dissolved_ts"],
    }


def look_at_others(state: State, _: str) -> None:
    bob, late, old = state["bob"], state["late"], state["others"]
    space = old["approval"]
    expect(membership(bob, space, late) == "knock", "以前申请加入的人还在等")
    body = {"user_id": late["user_id"]}
    ok("POST", f"/_matrix/client/v3/rooms/{q(space)}/invite", body, bob["access_token"])
    wait("批准以后进得去", lambda: join(late, space) == 200)
    expect(membership(bob, space, late) == "join", "批准以后，申请的人进来了")
    settings = state_of(bob, space, COMMUNITY)
    kept = (settings.get("join_mode"), settings.get("retention_days"))
    expect(kept == ("approval", 30), f"社群的设置没有变（{kept}）")
    marked = state_of(bob, old["dissolved"], f"{COMMUNITY}.dissolved").get("dissolved_ts")
    status, _ = write(bob, old["dissolved_room"], "解散以后")
    expect(status == 403, f"解散了的社群还是解散着，里面发不出消息（{status}）")
    # Once everybody is out nobody can read it any more.
    expect(marked in (old["dissolved_ts"], None), "解散的时间没有变")


# -- what the operator has done ----------------------------------------------------------------


def back_office(link: str) -> str:
    """The session that a login link begins, as the header a browser sends."""
    body = json.dumps({"v": 1, "link_token": link.split("#link=", 1)[1]}).encode()
    request = urllib.request.Request(  # noqa: S310
        f"{SYNAPSE}{ADMIN}/session", data=body, method="POST"
    )
    request.add_header("Content-Type", "application/json")
    with base._OPENER.open(request, timeout=60) as response:
        return str(response.headers["Set-Cookie"]).split(";", 1)[0]


def actions(cookie: str) -> list[str]:
    """The governance log, an entry a line."""
    items = ok("GET", f"{ADMIN}/actions?limit=100", cookie=cookie)["items"]
    return [json.dumps(item, sort_keys=True) for item in items]


def fill_operator(state: State, _: str) -> None:
    alice, bob, bad, cookie = (state[n] for n in ("alice", "bob", "bad", "cookie"))
    space, rooms = state["community"]["space"], state["community"]["channels"]
    for server in ("blocked.example", "*.bad.example"):
        body = {"v": 1, "note": "以前屏蔽的"}
        ok("PUT", f"{ADMIN}/blocked_servers/{q(server)}", body, cookie=cookie)
    # In one of the messages is what the account is suspended for.
    server = alice["user_id"].split(":", 1)[1]
    target = {"kind": "community", "community": {"space_id": space, "server_name": server}}
    evidence = {
        "type": "room",
        "room_id": rooms["general"],
        "event_ids": [state["community"]["messages"][2]],
    }
    body = {
        "v": 1,
        "target": target,
        "reason": "spam",
        "comment": "以前举报的",
        "evidence": [evidence],
    }
    report = ok("POST", f"{CLIENT}/reports", body, bob["access_token"])["report_id"]
    body = {"v": 1, "note": "以前停用的"}
    ok("PUT", f"{ADMIN}/accounts/{q(bad['user_id'])}/suspension", body, cookie=cookie)
    body = {"v": 1, "title": "公告", "body": "以前发的公告"}
    ok("POST", f"{ADMIN}/announcements", body, cookie=cookie)
    closed = make_community(alice, "被关闭的社群", join_mode="open")
    room = channels(alice, closed, 3)["general"]
    body = {"v": 1, "note": "以前关闭的"}
    ok("POST", f"{ADMIN}/communities/{q(closed)}/closure", body, cookie=cookie)
    state["operator"] = {
        "report": report,
        "announcements": ok("GET", f"{CLIENT}/server_info")["announcements"],
        "closed": closed,
        "closed_room": room,
        # Before version 9 it was dissolved at once.
        "frozen": state_of(alice, closed, f"{COMMUNITY}.frozen"),
        "log": actions(cookie),
    }


def look_at_operator(state: State, _: str) -> None:
    alice, bad, cookie = state["alice"], state["bad"], state["cookie"]
    old, general = state["operator"], state["community"]["channels"]["general"]
    log = set(actions(cookie))
    lost = [entry for entry in old["log"] if entry not in log]
    expect(not lost, f"治理日志一条也没有少、没有变（{len(old['log'])} 条）{str(lost)[:300]}")

    servers = json.dumps(ok("GET", f"{ADMIN}/blocked_servers", cookie=cookie))
    expect("blocked.example" in servers and "*.bad.example" in servers, "屏蔽的服务器还屏蔽着")
    status, _ = api("DELETE", f"{ADMIN}/blocked_servers/blocked.example", cookie=cookie)
    expect(status == 200, f"屏蔽解除得了（{status}）")

    status, answer = write(bad, general, "停用的时候")
    expect(
        (status, answer.get("errcode")) == (403, "M_USER_SUSPENDED"),
        f"停用的账号还停用着（{status}）",
    )
    path = f"{ADMIN}/accounts/{q(bad['user_id'])}/suspension"
    status, _ = api("DELETE", path, cookie=cookie)
    expect(status == 200, f"停用解除得了（{status}）")
    status, _ = write(bad, general, "解除停用以后")
    expect(status == 200, f"解除停用以后发得出消息（{status}）")

    now = ok("GET", f"{CLIENT}/server_info").get("announcements")
    expect(now == old["announcements"], "公告还在")

    path = f"{ADMIN}/reports/{old['report']}"
    shown = json.dumps(ok("GET", path, cookie=cookie), ensure_ascii=False)
    expect("以前举报的" in shown, "以前的举报还在")
    status, evidence = api("POST", f"{path}/decrypt", {"v": 1}, cookie=cookie)
    read = json.dumps(evidence, ensure_ascii=False)
    expect(status == 200 and "升级以前的第 3 条" in read, f"举报里的消息解得开（{status}）")
    body = {"v": 1, "outcome": "action_taken", "note": "以后处理的"}
    status, _ = api("PUT", f"{path}/resolution", body, cookie=cookie)
    expect(status == 200, f"举报处理得了（{status}）")

    closed, room = old["closed"], old["closed_room"]
    frozen = state_of(alice, closed, f"{COMMUNITY}.frozen")
    expect(frozen == old["frozen"], "关闭的社群还是原来的样子")
    if old["frozen"]:
        status, _ = write(alice, room, "关闭以后")
        expect(status == 403, f"里面发不出消息（{status}）")
        path = f"{ADMIN}/communities/{q(closed)}/closure"
        status, _ = api("DELETE", path, cookie=cookie)
        expect(status == 200, f"关闭撤销得了（{status}）")
        wait("撤销以后发得出消息", lambda: write(alice, room, "撤销以后")[0] == 200)
    status, _ = api("GET", f"{ADMIN}/condition", cookie=cookie)
    expect(status == 200, f"后台的概况打得开（{status}）")


# -- the community directory -----------------------------------------------------------------


def manage(cookie: str, method: str, path: str, body: Any = None) -> Any:
    """The directory's admin API, with what the back office shows it."""
    signed = ok("POST", f"{ADMIN}/directory_assertion", {"v": 1}, cookie=cookie)
    return ok(method, f"/admin/v1{path}", body, signed["assertion"], server=DIRECTORY)


def found(account: Account) -> set[str]:
    """The communities that a search finds. Without words it finds all."""
    answer = ok("POST", f"{CLIENT}/directory/search", {"v": 1}, account["access_token"])
    return {item["space_id"] for item in answer["items"]}


def listing(space: str, account: Account) -> str:
    return f"/listings/{q(account['user_id'].split(':', 1)[1])}/{q(space)}"


def fill_directory(state: State, _: str) -> None:
    """Two communities in it, one of them taken down again, and what it does not take."""
    alice, bob, cookie = state["alice"], state["bob"], state["cookie"]
    kept, removed = state["community"]["space"], state["others"]["approval"]
    listed = {"v": 1, "listed": True, "category": "games", "tags": ["以前"], "lang": "zh-Hans"}
    for account, space in ((alice, kept), (bob, removed)):
        put(account, space, f"{COMMUNITY}.listing", listed)
    wait("目录里有两个社群", lambda: found(alice) == {kept, removed})
    body = {"v": 1, "listed": False, "note": "以前下架的"}
    manage(cookie, "PATCH", listing(removed, bob), body)
    manage(cookie, "PUT", "/rejected_servers", {"v": 1, "items": ["refused.example"]})
    manage(cookie, "PUT", "/keywords", {"v": 1, "items": ["不收的词"]})
    wait("下架一个以后只剩一个", lambda: found(alice) == {kept})


def look_at_directory(state: State, _: str) -> None:
    alice, bob, cookie = state["alice"], state["bob"], state["cookie"]
    kept, removed = state["community"]["space"], state["others"]["approval"]
    there = found(alice)
    expect(there == {kept}, f"在目录里还搜得到上架的社群，搜不到下架的（{len(there)} 个）")
    entries = {item["space_id"]: item for item in manage(cookie, "GET", "/listings")["items"]}
    entry = entries.get(removed, {})
    expect(
        (entry.get("status"), entry.get("note")) == ("removed", "以前下架的"),
        "目录还记得下架的是哪一个、为什么",
    )
    servers = manage(cookie, "GET", "/rejected_servers")["items"]
    words = manage(cookie, "GET", "/keywords")["items"]
    expect((servers, words) == (["refused.example"], ["不收的词"]), "也记得不收哪些")
    manage(cookie, "PATCH", listing(removed, bob), {"v": 1, "listed": True})
    wait("恢复上架以后又搜得到", lambda: found(alice) == {kept, removed})
    expect(True, "恢复上架以后又搜得到")


# -- the steps -------------------------------------------------------------------------------

SUBJECTS: list[tuple[Callable[[State, str], None], Callable[[State, str], None]]] = [
    (fill_accounts, look_at_accounts),
    (fill_logins, look_at_logins),
    (fill_community, look_at_community),
    (fill_others, look_at_others),
    (fill_directory, look_at_directory),
    (fill_operator, look_at_operator),
]


def main(step: str, code: str, link: str) -> None:
    state: State = json.loads(sys.stdin.read() or "{}")
    state["cookie"] = back_office(link)
    for fill, look in SUBJECTS:
        (fill if step == "fill" else look)(state, code)
    print(json.dumps(state))
    if FAILED:
        stop(f"{len(FAILED)} 处：" + "；".join(FAILED))


main(*sys.argv[2:])
