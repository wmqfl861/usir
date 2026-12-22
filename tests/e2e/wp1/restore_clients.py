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


if __name__ == "__main__":
    main(sys.argv[1:])
