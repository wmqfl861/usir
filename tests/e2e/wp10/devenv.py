# SPDX-License-Identifier: AGPL-3.0-only
"""What the WP10 checks share: the dev servers, accounts, HTTP, compose and results.

Only the standard library. The checks print one PASS or FAIL line each and never
print a response body that can hold a token.
"""

# A helper for scripts against the local dev servers: fixed URLs, commands and values.
# ruff: noqa: S310, S603

import concurrent.futures
import datetime
import http.client
import json
import pathlib
import re
import secrets
import socket
import ssl
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

HS1, HS2 = "http://127.0.0.1:8008", "http://127.0.0.1:8009"
# The Matrix server without the U社 module. It runs only when named (see third_server).
HS3 = "http://127.0.0.1:8010"
INGRESS = {"hs1.usir.test": 8443, "hs2.usir.test": 8444}
ADMIN = "/_usir/admin/v1"
ADMIN_COOKIE = "usir_admin_session"
# The setting behind interoperate_with_all, off by default.
INTEROPERATE_WITH_ALL = "governance.interoperate_with_all_servers"
DIRECTORY = "http://127.0.0.1:8092"
ROOT = pathlib.Path(__file__).resolve().parents[3]
COMPOSE = ["docker", "compose", "-f", str(ROOT / "server/deploy/dev/compose.yaml")]
#: How often to look, twice a second, for what the sweep after a block does. It goes through
#: every room of the server and has more to do the more the tests before left behind.
SWEEP_TRIES = 120


class Results:
    def __init__(self):
        self.ok = True

    def check(self, name, cond, detail=""):
        print(
            ("PASS " if cond else "FAIL ") + name + ("" if cond else f"  -> {detail}"), flush=True
        )
        self.ok = self.ok and bool(cond)

    def finish(self):
        print("ALL PASS" if self.ok else "SOME FAILED", flush=True)
        return 0 if self.ok else 1


def req(base, method, path, body=None, token=None, raw=False, cookie=None):
    data = None if body is None else json.dumps(body).encode()
    r = urllib.request.Request(base + path, data=data, method=method)
    if body is not None or cookie is not None:
        r.add_header("Content-Type", "application/json")
    if token:
        r.add_header("Authorization", f"Bearer {token}")
    if cookie:
        r.add_header("Cookie", f"{ADMIN_COOKIE}={cookie}")
    try:
        with urllib.request.urlopen(r, timeout=60) as resp:
            content = resp.read()
            return resp.status, (content if raw else json.loads(content or b"{}"))
    except urllib.error.HTTPError as e:
        content = e.read()
        try:
            return e.code, json.loads(content or b"{}")
        except ValueError:
            return e.code, {"raw": content[:200].decode(errors="replace")}


def _answer(request):
    """The status, the headers and the body, whatever the status is."""
    try:
        with urllib.request.urlopen(request, timeout=60) as resp:
            return resp.status, resp.headers, resp.read()
    except urllib.error.HTTPError as e:
        return e.code, e.headers, e.read()


def upload(base, token, content, content_type, to=None):
    """Uploads a file, to an address reserved for it if one is given; its mxc:// address."""
    path = "upload?filename=dot.png" if to is None else f"upload/{to.removeprefix('mxc://')}"
    headers = {"Content-Type": content_type, "Authorization": f"Bearer {token}"}
    st, _, answer = _answer(
        urllib.request.Request(
            f"{base}/_matrix/media/v3/{path}",
            data=content,
            method="POST" if to is None else "PUT",
            headers=headers,
        )
    )
    if st != 200:
        raise SystemExit(f"set-up step failed: upload: http {st}")
    return to or json.loads(answer)["content_uri"]


def upload_for_chat(base, token, content):
    """Uploads a file for a private chat the way the app does, which declares it first; its
    address and its claim. Once that is confirmed, the file goes with its message."""
    st, reserved = req(base, "POST", "/_matrix/media/v1/create", {}, token)
    need("reserve an address", st, reserved)
    uri = reserved["content_uri"]
    body = {"v": 1, "mxc_uri": uri, "kind": "dm", "size": len(content)}
    st, claim = req(base, "POST", "/_usir/client/v1/media/declare", body, token)
    need("declare a file", st, claim)
    return upload(base, token, content, "application/octet-stream", to=uri), claim["claim_id"]


def confirm_file(base, token, claim_id, room, event_id):
    body = {"v": 1, "claim_id": claim_id, "room_id": room, "event_id": event_id}
    st, res = req(base, "POST", "/_usir/client/v1/media/confirm", body, token)
    need("confirm a file", st, res)


def download(base, token, uri):
    """What a user gets of a file: the bytes, or the status."""
    path = f"/_matrix/client/v1/media/download/{uri.removeprefix('mxc://')}"
    headers = {"Authorization": f"Bearer {token}"}
    st, _, content = _answer(urllib.request.Request(base + path, headers=headers))
    return content if st == 200 else st


def view(base, cookie, uri, **asked):
    """The answer to an operator who looks at a file: status, headers and body."""
    r = urllib.request.Request(
        f"{base}{ADMIN}/media/{uri.removeprefix('mxc://')}/view",
        data=json.dumps({"v": 1, **asked}).encode(),
        method="POST",
        headers={"Content-Type": "application/json"},
    )
    if cookie:
        r.add_header("Cookie", f"{ADMIN_COOKIE}={cookie}")
    return _answer(r)


def look(base, cookie, uri, **asked):
    """What the operator gets to see of it: the bytes, or the status and the error."""
    st, _, content = view(base, cookie, uri, **asked)
    return content if st == 200 else (st, json.loads(content).get("errcode"))


def look_kept(base, cookie, uri, **asked):
    """The same with the report that the file was kept for, None for one that was not."""
    st, headers, content = view(base, cookie, uri, **asked)
    return (content if st == 200 else st), headers.get("Usir-Kept-For-Report")


class _Ingress(http.client.HTTPSConnection):
    """A server's ingress proxy on 127.0.0.1, with the server's name in the TLS handshake."""

    def __init__(self, server_name):
        ca = ROOT / "server/deploy/dev/.local/ca.crt"
        context = ssl.create_default_context(cafile=str(ca))
        super().__init__(server_name, INGRESS[server_name], context=context, timeout=30)
        self._tls = context

    def connect(self):
        sock = socket.create_connection(("127.0.0.1", self.port), self.timeout)
        self.sock = self._tls.wrap_socket(sock, server_hostname=self.host)


def from_outside(server_name, method, path, headers):
    """What a server's ingress proxy answers: status, headers and bytes."""
    conn = _Ingress(server_name)
    try:
        conn.request(method, path, headers={"Host": server_name, **headers})
        resp = conn.getresponse()
        return resp.status, resp.headers, resp.read()
    finally:
        conn.close()


def ingress(server_name, method, path, headers):
    """What another server gets from this one's ingress proxy: status and error code."""
    st, _, raw = from_outside(server_name, method, path, headers)
    try:
        return st, json.loads(raw).get("errcode")
    except ValueError:
        return st, None


def at_once(*calls):
    """The answers to calls made at the same moment, each from a thread of its own."""
    ready = threading.Barrier(len(calls))

    def run(call):
        ready.wait(30)
        return call()

    with concurrent.futures.ThreadPoolExecutor(len(calls)) as pool:
        return list(pool.map(run, calls))


def need(step, st, res):
    """Stops the run when a set-up step fails; prints the status and the error code only,
    never the body (it can hold tokens)."""
    if st != 200:
        errcode = res.get("errcode") if isinstance(res, dict) else None
        raise SystemExit(f"set-up step failed: {step}: http {st} {errcode}")


def login(base, localpart):
    st, issued = req(
        base, "POST", "/_usir/client/v1/auth/dev/login", {"v": 1, "localpart": localpart}
    )
    need("dev login", st, issued)
    st, session = req(
        base,
        "POST",
        "/_matrix/client/v3/login",
        {"type": "m.login.token", "token": issued["login_token"]},
    )
    need("token login", st, session)
    return session["access_token"], session["user_id"]


def register(base, localpart):
    """A new account on hs3, which has no development login; its password is thrown away."""
    body = {
        "username": localpart,
        "password": secrets.token_urlsafe(24),
        "auth": {"type": "m.login.dummy"},
    }
    st, session = req(base, "POST", "/_matrix/client/v3/register", body)
    need("register", st, session)
    return session["access_token"], session["user_id"]


def q(value):
    return urllib.parse.quote(value, safe="")


def send(base, token, room, body):
    st, res = req(
        base,
        "PUT",
        f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.message/t{time.time_ns()}",
        {"msgtype": "m.text", "body": body},
        token,
    )
    need("send", st, res)
    return res["event_id"]


def redact(base, token, room, event_id):
    """Deletes a message."""
    path = f"/_matrix/client/v3/rooms/{q(room)}/redact/{q(event_id)}/t{time.time_ns()}"
    st, res = req(base, "PUT", path, {}, token)
    need("delete a message", st, res)


def create_room(base, token, **extra):
    st, res = req(
        base, "POST", "/_matrix/client/v3/createRoom", {"preset": "public_chat", **extra}, token
    )
    need("create room", st, res)
    return res["room_id"]


def invite(base, token, room, user):
    path = f"/_matrix/client/v3/rooms/{q(room)}/invite"
    return req(base, "POST", path, {"user_id": user}, token)


def profile(base, token, user):
    """Status and error code. Another server's user is asked for there; Synapse keeps no copy."""
    st, res = req(base, "GET", f"/_matrix/client/v3/profile/{q(user)}", token=token)
    return st, res.get("errcode")


def join(base, token, room, via):
    return req(base, "POST", f"/_matrix/client/v3/join/{q(room)}?server_name={via}", {}, token)


def knock(base, token, space, via):
    """An application to a community that takes new members after one."""
    return req(base, "POST", f"/_matrix/client/v3/knock/{q(space)}?via={via}", {}, token)


def membership(base, token, room, user):
    st, ev = req(
        base,
        "GET",
        f"/_matrix/client/v3/rooms/{q(room)}/state/m.room.member/{q(user)}",
        token=token,
    )
    return ev.get("membership") if st == 200 else f"http {st} {ev.get('errcode')}"


def membership_becomes(base, token, room, user, want, tries=20):
    seen = None
    for _ in range(tries):
        seen = membership(base, token, room, user)
        if seen == want:
            break
        time.sleep(0.5)
    return seen


def community(base, token, name, description=None, join_mode="open"):
    """A community through the module, by default an open one; its space and its chat channel."""
    body = {"v": 1, "name": name, "join_mode": join_mode}
    if description is not None:
        body["description"] = description
    st, res = req(base, "POST", "/_usir/client/v1/communities", body, token)
    need("create a community", st, res)
    space = res["space_id"]
    for _ in range(60):
        st, status = req(
            base,
            "GET",
            f"/_matrix/client/v3/rooms/{q(space)}/state/org.usir.community.status",
            token=token,
        )
        if st == 200 and "general" in status.get("channels", {}):
            return space, status["channels"]["general"]
        time.sleep(0.5)
    raise SystemExit("set-up step failed: the community got no chat channel")


def put_state(base, token, room, event_type, content, state_key=""):
    path = f"/_matrix/client/v3/rooms/{q(room)}/state/{q(event_type)}/{q(state_key)}"
    return req(base, "PUT", path, content, token)


def directory_said(base, token, space_id, want, tries=60):
    """What the server tells the owner of a community that the directory answered, once
    that comes to ``want``, or in the end."""
    path = f"/_usir/client/v1/directory/communities/{q(space_id)}"
    for _ in range(tries):
        st, body = req(base, "GET", path, token=token)
        if st == 200 and body.get("state") == want:
            break
        time.sleep(0.5)
    return body


def wait_healthy(base):
    for _ in range(120):
        try:
            urllib.request.urlopen(base + "/health", timeout=2)
            return
        except OSError:
            time.sleep(1)
    raise RuntimeError(base + " not healthy")


def compose(*args, check=True):
    return subprocess.run([*COMPOSE, *args], check=check, capture_output=True, text=True).stdout


def third_server():
    """Starts hs3 and its proxy unless hs3 runs. Returns what stops them again, or what does
    nothing when it ran already. Stopped, they keep their logs until env.sh down."""
    if "hs3" in compose("--profile", "hs3", "ps", "--services", "--status", "running").split():
        return lambda: None
    up = ("up", "-d", "--wait", "--pull", "never", "--no-deps")
    compose("--profile", "hs3", *up, "hs3-ingress", "hs3")
    return lambda: compose("--profile", "hs3", "stop", "hs3", "hs3-ingress")


def psql(db_service, user, database, statement):
    return compose("exec", "-T", db_service, "psql", "-U", user, "-d", database, "-c", statement)


def end_appeal_period(server, user):
    """As if the appeal period of an account suspended on hs1 or hs2 were over. It lasts a week
    at least, whatever the back end sets, so a check has to write this on the server."""
    psql(
        f"{server}-db",
        "synapse",
        "synapse",
        "UPDATE usir_governance_accounts SET appeal_until_ts = suspended_ts"  # noqa: S608
        f" WHERE user_id = '{user}'",
    )


def end_closure(server, space):
    """As if the days were over in which a community that hs1 or hs2 closed can be given back:
    three at least, so a check has to write this on the server too. The server looks once a
    minute."""
    psql(
        f"{server}-db",
        "synapse",
        "synapse",
        "UPDATE usir_governance_closures SET dissolves_ts = closed_ts"  # noqa: S608
        f" WHERE space_id = '{space}'",
    )


def closed_earlier(server, space, ms):
    """As if a community had been closed that much earlier: with all its days, of which so much
    is over."""
    psql(
        f"{server}-db",
        "synapse",
        "synapse",
        "UPDATE usir_governance_closures SET closed_ts = closed_ts - "  # noqa: S608
        f"{ms}, dissolves_ts = dissolves_ts - {ms} WHERE space_id = '{space}'",
    )


def log_time():
    """The time for ``logs``, finer than a second: in the one in which a script starts, the
    script before it may still have been at work."""
    return datetime.datetime.now(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def logs(service, since):
    """The service's log since a time (RFC 3339 or a duration such as 5m)."""
    return compose("logs", "--no-color", "--since", since, service)


def sweeps(service, since):
    """What the service's log says about its sweeps after a block, once the first one is
    through: the rooms left, the members removed and the failures of each."""
    line = (
        r"block sweep: left (\d+) rooms, "
        r"removed (\d+) members of communities here, (\d+) failures"
    )
    for _ in range(SWEEP_TRIES):
        found = re.findall(line, logs(service, since))
        if found:
            break
        time.sleep(0.5)
    return [tuple(int(count) for count in counts) for counts in found]


def unique_word():
    """Letters only, so the directory indexes it as one word: a search finds this run's
    community and nothing older."""
    return "zq" + "".join(chr(ord("a") + int(d)) for d in str(time.time_ns())[-10:])


def interoperate_with_all(base, cookie, value):
    """Whether hs1 or hs2 deals with every Matrix server, or only with U社 servers."""
    body = {"v": 1, "values": {INTEROPERATE_WITH_ALL: value}}
    return req(base, "PATCH", ADMIN + "/config", body, cookie=cookie)


def admin_session(server, base):
    """An admin session on hs1 or hs2: a login link from the dev env's command line,
    exchanged for the session cookie. Neither the link nor the cookie is printed."""
    out = subprocess.run(
        [str(ROOT / "tools/dev/env.sh"), "admin", server, "link", "--name", "e2e"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    token = out.split("#link=", 1)[1].split()[0] if "#link=" in out else ""
    if not token:
        raise SystemExit(f"set-up step failed: no admin login link from {server}")
    r = urllib.request.Request(
        base + ADMIN + "/session",
        data=json.dumps({"v": 1, "link_token": token}).encode(),
        method="POST",
        headers={"Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(r, timeout=30) as resp:
            cookies = resp.headers.get_all("Set-Cookie") or []
    except urllib.error.HTTPError as e:
        raise SystemExit(f"set-up step failed: admin session: http {e.code}") from None
    for cookie in cookies:
        name, _, rest = cookie.partition("=")
        if name.strip() == ADMIN_COOKIE:
            return rest.split(";", 1)[0]
    raise SystemExit("set-up step failed: admin session: no cookie")


def handed_to(base, cookie, source_report_id, tries=60):
    """The copy that a server has of another one's report, waiting for the hand-over; None
    when none came."""
    for _ in range(tries):
        st, res = req(base, "GET", ADMIN + "/reports?origin=inbound", cookie=cookie)
        for item in res.get("items", []) if st == 200 else []:
            path = f"{ADMIN}/reports/{item['report_id']}"
            st2, res2 = req(base, "GET", path, cookie=cookie)
            if st2 == 200 and res2["report"].get("source_report_id") == source_report_id:
                return res2["report"]
        time.sleep(0.5)
    return None


def directory_rows(table):
    """The rows of a table of the directory's database, one JSON object a line."""
    return psql(
        "directory-db",
        "directory",
        "directory",
        f"SELECT row_to_json(t)::text FROM {table} t",  # noqa: S608
    )


def in_directory_queue(source_report_ids, tries=60):
    """The directory's queued reports with these IDs on the servers they come from, once
    all are there."""
    found = {}
    for _ in range(tries):
        found = {}
        for line in directory_rows("reports").splitlines():
            line = line.strip()
            if line.startswith("{"):
                row = json.loads(line)
                if row["source_report_id"] in source_report_ids:
                    found[row["source_report_id"]] = row
        if len(found) == len(source_report_ids):
            break
        time.sleep(0.5)
    return found


def megolm_session(room_id, contents):
    """A new Megolm session with one message per content, a plain text for a string,
    made in the hs1 container (megolm_sender.py; the container has ``cryptography``).
    Never print its ``message_keys``: each opens one message."""
    request = {
        "events": [
            {
                "type": "m.room.message",
                "content": {"msgtype": "m.text", "body": c} if isinstance(c, str) else c,
                "room_id": room_id,
            }
            for c in contents
        ],
    }
    out = subprocess.run(
        [
            *COMPOSE,
            "exec",
            "-T",
            "hs1",
            "python3",
            "-c",
            (ROOT / "tests/e2e/wp10/megolm_sender.py").read_text(encoding="utf-8"),
        ],
        input=json.dumps(request),
        capture_output=True,
        text=True,
        check=False,
    )
    if out.returncode != 0:
        raise SystemExit("set-up step failed: the Megolm messages could not be made")
    return json.loads(out.stdout)


def send_encrypted(base, token, room, session, index, relates_to=None):
    """Sends message ``index`` of the session. What it relates to stays in the clear,
    outside the ciphertext, as the Matrix specification says."""
    content = {
        "algorithm": "m.megolm.v1.aes-sha2",
        "ciphertext": session["ciphertexts"][index],
        "session_id": session["session_id"],
        "device_id": "BOBPHONE",
        "sender_key": "Ym9iJ3MgY3VydmUga2V5IGZvciB0ZXN0aW5n",
    }
    if relates_to is not None:
        content["m.relates_to"] = relates_to
    path = f"/_matrix/client/v3/rooms/{q(room)}/send/m.room.encrypted/t{time.time_ns()}"
    st, res = req(base, "PUT", path, content, token)
    need("send an encrypted message", st, res)
    return res["event_id"]


def event(base, token, room, event_id, tries=20):
    """The event as the server of ``base`` shows it to this account; None if it does not."""
    for _ in range(tries):
        st, ev = req(
            base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/event/{q(event_id)}", token=token
        )
        if st == 200:
            return ev
        time.sleep(0.5)
    return None


def member_event(base, token, room, user):
    """The whole member event of ``user``; who left the room still sees the one that says so."""
    path = f"/_matrix/client/v3/rooms/{q(room)}/state/m.room.member/{q(user)}?format=event"
    st, ev = req(base, "GET", path, token=token)
    need("read a member event", st, ev)
    return ev


def undone_because(base, token, room, user):
    """Why a server undid the user's join, as their app learns it (C4, ``org.usir.cause``):
    the error code in their leave event, provided that the join it names is theirs."""
    content = member_event(base, token, room, user)["content"]
    cause = content.get("org.usir.cause", {})
    if content["membership"] != "leave" or "error" not in cause:
        return None
    joined = event(base, token, room, cause["event_id"], tries=1) or {}
    if joined.get("state_key") != user or joined["content"].get("membership") != "join":
        return "not for a join of theirs"
    return cause["error"]["errcode"]


def visible(base, token, room, event_id, body):
    """The status for the event by its ID, and whether the room's messages show the text."""
    st, _ = req(base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/event/{q(event_id)}", token=token)
    _st2, msgs = req(
        base, "GET", f"/_matrix/client/v3/rooms/{q(room)}/messages?dir=b&limit=20", token=token
    )
    bodies = [e.get("content", {}).get("body") for e in msgs.get("chunk", [])]
    return st, body in bodies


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
