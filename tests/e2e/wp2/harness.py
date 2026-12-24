# SPDX-License-Identifier: AGPL-3.0-only
"""What the WP2 end-to-end tests and measurements share: a small Matrix client for the
two development homeservers, and control of the containers they run in.

The tests talk to Synapse's client listener directly (hs1 on 127.0.0.1:8008, hs2 on
127.0.0.1:8009), log in with the development login, and act the way the app will:
every community change is a Matrix request against the space. Federation between the
two servers goes through their ingress proxies, as in production.
"""

from __future__ import annotations

import json
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Iterable, Iterator, Mapping
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[3]
COMPOSE_FILE = ROOT / "server" / "deploy" / "dev" / "compose.yaml"
NS = "org.usir"
SETTINGS = f"{NS}.community"
ROLES = f"{NS}.community.roles"
CHANNELS = f"{NS}.community.channels"
MUTE = f"{NS}.community.mute"
MUTE_ALL = f"{NS}.community.mute_all"
STATUS = f"{NS}.community.status"
PL = "m.room.power_levels"
MEMBER = "m.room.member"
CREATE = "m.room.create"
MEGOLM = "m.megolm.v1.aes-sha2"
DAY_MS = 86_400_000


class RequestFailed(AssertionError):
    def __init__(self, method: str, path: str, status: int, body: Any) -> None:
        super().__init__(f"{method} {path.split('?')[0]}: {status} {body}")
        self.status = status
        self.body = body


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


@dataclass
class Homeserver:
    name: str
    base: str
    #: compose services of the server and its database
    service: str
    db_service: str

    def request(
        self, method: str, path: str, body: Any = None, *, token: str | None = None
    ) -> tuple[int, Any]:
        data = None if body is None else json.dumps(body).encode()
        headers = {"Content-Type": "application/json"} if body is not None else {}
        if token:
            headers["Authorization"] = f"Bearer {token}"
        request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
            self.base + path, data=data, method=method, headers=headers
        )
        try:
            with urllib.request.urlopen(request, timeout=60) as response:  # noqa: S310
                return response.status, json.loads(response.read() or b"{}")
        except urllib.error.HTTPError as e:
            raw = e.read()
            try:
                return e.code, json.loads(raw or b"{}")
            except ValueError:
                return e.code, {"raw": raw[:200].decode(errors="replace")}

    def healthy(self) -> bool:
        try:
            with urllib.request.urlopen(self.base + "/health", timeout=2):  # noqa: S310
                return True
        except OSError:
            return False

    def login(self, localpart: str) -> User:
        """Development login, then the standard Matrix token login."""
        status, issued = self.request(
            "POST", "/_usir/client/v1/auth/dev/login", {"localpart": localpart}
        )
        if status != 200:
            raise RequestFailed("POST", "dev/login", status, issued)
        status, login = self.request(
            "POST",
            "/_matrix/client/v3/login",
            {"type": "m.login.token", "token": issued["login_token"]},
        )
        if status != 200:
            raise RequestFailed("POST", "/login", status, login)
        return User(self, login["user_id"], login["access_token"])


HS1 = Homeserver("hs1.usir.test", "http://127.0.0.1:8008", "hs1", "hs1-db")
HS2 = Homeserver("hs2.usir.test", "http://127.0.0.1:8009", "hs2", "hs2-db")


@dataclass
class User:
    server: Homeserver
    user_id: str
    token: str
    _txn: int = field(default=0, repr=False)

    def call(self, method: str, path: str, body: Any = None) -> tuple[int, Any]:
        return self.server.request(method, path, body, token=self.token)

    def ok(self, method: str, path: str, body: Any = None) -> Any:
        status, answer = self.call(method, path, body)
        if status != 200:
            raise RequestFailed(method, path, status, answer)
        return answer

    @property
    def state_key(self) -> str:
        """The user ID without its sigil: the state key of a mute aimed at this user."""
        return self.user_id.removeprefix("@")

    # -- rooms ----------------------------------------------------------------

    def state(self, room_id: str) -> dict[tuple[str, str], dict[str, Any]]:
        events = self.ok("GET", f"/_matrix/client/v3/rooms/{q(room_id)}/state")
        return {(e["type"], e["state_key"]): e for e in events}

    def content(self, room_id: str, event_type: str, state_key: str = "") -> Any:
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/state/{q(event_type)}/{q(state_key)}"
        status, answer = self.call("GET", path)
        return answer if status == 200 else None

    def put_state(
        self, room_id: str, event_type: str, state_key: str, content: dict[str, Any]
    ) -> tuple[int, Any]:
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/state/{q(event_type)}/{q(state_key)}"
        return self.call("PUT", path, content)

    def join(self, room_id: str, via: str | None = None) -> tuple[int, Any]:
        suffix = f"?via={q(via)}" if via else ""
        return self.call("POST", f"/_matrix/client/v3/join/{q(room_id)}{suffix}", {})

    def knock(self, room_id: str, via: str, reason: str | None = None) -> tuple[int, Any]:
        """Knock; ``reason`` carries the answer to the join question."""
        body = {} if reason is None else {"reason": reason}
        return self.call("POST", f"/_matrix/client/v3/knock/{q(room_id)}?via={q(via)}", body)

    def leave(self, room_id: str) -> tuple[int, Any]:
        return self.call("POST", f"/_matrix/client/v3/rooms/{q(room_id)}/leave", {})

    def act(self, room_id: str, action: str, target: str) -> tuple[int, Any]:
        """invite, kick, ban or unban ``target``."""
        return self.call(
            "POST", f"/_matrix/client/v3/rooms/{q(room_id)}/{action}", {"user_id": target}
        )

    def send_text(self, room_id: str, text: str) -> tuple[int, Any]:
        self._txn += 1
        path = (
            f"/_matrix/client/v3/rooms/{q(room_id)}/send/m.room.message/"
            f"e2e{time.monotonic_ns()}-{self._txn}"
        )
        return self.call("PUT", path, {"msgtype": "m.text", "body": text})

    def redact(self, room_id: str, event_id: str) -> tuple[int, Any]:
        """Delete a message."""
        self._txn += 1
        txn = f"e2e{time.monotonic_ns()}-{self._txn}"
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/redact/{q(event_id)}/{txn}"
        return self.call("PUT", path, {})

    def sync(self, since: str | None = None) -> dict[str, Any]:
        """One sync that does not wait; ``since``: the ``next_batch`` of an earlier one."""
        suffix = f"&since={q(since)}" if since is not None else ""
        return dict(self.ok("GET", f"/_matrix/client/v3/sync?timeout=0{suffix}"))

    def joined_rooms(self) -> set[str]:
        return set(self.ok("GET", "/_matrix/client/v3/joined_rooms")["joined_rooms"])

    def membership(self, room_id: str, user_id: str) -> str | None:
        content = self.content(room_id, MEMBER, user_id)
        return None if content is None else content.get("membership")

    # -- communities ----------------------------------------------------------

    def create_community(self, **fields: Any) -> str:
        body = {"v": 1, "name": "端到端", "join_mode": "open", **fields}
        answer = self.ok("POST", "/_usir/client/v1/communities", body)
        assert answer["server_name"] == self.server.name
        return str(answer["space_id"])

    def status(self, space_id: str) -> dict[str, Any] | None:
        content = self.content(space_id, STATUS)
        return None if content is None else dict(content)

    def channels(self, space_id: str, count: int = 3, timeout_s: float = 60) -> dict[str, str]:
        """The space's channels, once the reconciler reports at least ``count``."""

        def listed() -> dict[str, str] | None:
            status = self.status(space_id)
            if status is None or len(status.get("channels", {})) < count:
                return None
            return dict(status["channels"])

        return wait_for(f"{count} channels", listed, timeout_s)


def wait_for[T](what: str, probe: Callable[[], T | None], timeout_s: float = 60) -> T:
    deadline = time.monotonic() + timeout_s
    while True:
        value = probe()
        if value is not None and value is not False:
            return value
        if time.monotonic() > deadline:
            raise AssertionError(f"timed out after {timeout_s} s waiting for {what}")
        time.sleep(0.2)


def timed[T](what: str, probe: Callable[[], T | None], timeout_s: float = 600) -> float:
    """Seconds until ``probe`` gives a value."""
    start = time.monotonic()
    wait_for(what, probe, timeout_s)
    return time.monotonic() - start


def now_ms() -> int:
    return int(time.time() * 1000)


# ---------------------------------------------------------------------------
# Files


@dataclass(frozen=True)
class SentFile:
    mxc: str
    event_id: str


def media_call(user: User, method: str, path: str, data: bytes | None = None) -> tuple[int, bytes]:
    headers = {"Authorization": f"Bearer {user.token}"}
    if data is not None:
        headers["Content-Type"] = "application/octet-stream"
    request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
        user.server.base + path, data=data, method=method, headers=headers
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:  # noqa: S310
            return response.status, response.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()


def post_file(user: User, space_id: str, room_id: str, key: str, data: bytes) -> SentFile:
    """Reserve, declare, upload, send and confirm a file."""
    mxc = str(user.ok("POST", "/_matrix/media/v1/create", {})["content_uri"])
    claim = user.ok(
        "POST",
        "/_usir/client/v1/media/declare",
        {
            "v": 1,
            "mxc_uri": mxc,
            "kind": "community",
            "community": {"space_id": space_id},
            "channel_key": key,
            "size": len(data),
        },
    )
    media_id = mxc.rsplit("/", 1)[1]
    path = f"/_matrix/media/v3/upload/{user.server.name}/{q(media_id)}"
    status, answer = media_call(user, "PUT", path, data)
    assert status == 200, answer
    sent = user.ok(
        "PUT",
        f"/_matrix/client/v3/rooms/{q(room_id)}/send/m.room.message/f{time.monotonic_ns()}",
        {"msgtype": "m.file", "body": "file.bin", "url": mxc},
    )
    body = {"v": 1, "claim_id": claim["claim_id"], "room_id": room_id, **sent}
    user.ok("POST", "/_usir/client/v1/media/confirm", body)
    return SentFile(mxc, str(sent["event_id"]))


def downloadable(user: User, mxc: str) -> bool:
    server_name, media_id = mxc.removeprefix("mxc://").split("/", 1)
    path = f"/_matrix/client/v1/media/download/{server_name}/{q(media_id)}"
    return media_call(user, "GET", path)[0] == 200


def usage(user: User, space_id: str) -> tuple[int, int]:
    """Bytes the account holds on its server, and the community's members there."""
    answer = user.ok("GET", f"/_usir/client/v1/media/usage?space_id={q(space_id)}")
    return answer["account"]["used_bytes"], answer["community"]["used_bytes"]


# ---------------------------------------------------------------------------
# The containers


#: The account on each server that the checks after a restart use.
BEACON = "federation-beacon"
#: Where ``back_up`` puts the database, in its container.
BACKUP = "/tmp/usir-e2e.dump"  # noqa: S108 - the container is the test's own


def compose(*args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
    return subprocess.run(  # noqa: S603
        ["docker", "compose", "-f", str(COMPOSE_FILE), *args],  # noqa: S607
        check=check,
        capture_output=True,
        text=True,
    )


def wait_healthy(server: Homeserver, timeout_s: float = 120) -> None:
    wait_for(f"{server.name} to answer", server.healthy, timeout_s)
    # /health answers before the module opened its gate: wait for /_usir as well.
    wait_for(
        f"the module of {server.name}",
        lambda: server.request("GET", "/_usir/client/v1/server_info")[0] == 200,
        timeout_s,
    )


def other_than(server: Homeserver) -> Homeserver:
    return HS2 if server.name == HS1.name else HS1


def clear_backoff(restarted: Homeserver) -> None:
    """Undo what the restart did to federation between the two servers.

    While a server is down, the other one may fail to reach it (its ingress answers
    502) and then backs off from it for ten minutes, Synapse's
    ``destination_min_retry_interval``: joins over federation fail at once in that
    time. A request that ignores the backoff and succeeds clears it, as a profile
    lookup does; both ways round, in case the restarted server had failed too."""
    other = other_than(restarted)
    for asking, answering in ((other, restarted), (restarted, other)):
        target = answering.login(BEACON)
        viewer = asking.login(BEACON)
        status, body = viewer.call("GET", f"/_matrix/client/v3/profile/{q(target.user_id)}")
        if status != 200:
            raise RequestFailed("GET", "profile", status, body)


def wait_for_deliveries(restarted: Homeserver) -> None:
    """Wait until what the other server sends arrives here without delay again.

    Synapse sends one transaction after another, and does not give one up that failed: it
    sends it again after about 4 seconds, then after 16. If the other server had something
    to say while this one was down, everything else waits behind that, and a message
    written now would be here only 20 seconds later. A message to a device goes the same way
    as events do, and needs no room."""
    sender = other_than(restarted).login(BEACON)
    receiver = restarted.login(BEACON)
    marker = f"beacon{time.monotonic_ns()}"
    path = f"/_matrix/client/v3/sendToDevice/org.usir.e2e.beacon/{marker}"
    sender.ok("PUT", path, {"messages": {receiver.user_id: {"*": {"marker": marker}}}})
    arrived = (
        f"SELECT count(*) FROM device_inbox WHERE user_id = '{receiver.user_id}'"
        f" AND message_json LIKE '%{marker}%'"
    )
    wait_for("the other server's messages", lambda: int(sql(restarted, arrived)) > 0, 120)


def restart(server: Homeserver) -> None:
    compose("restart", server.service)
    wait_healthy(server)
    clear_backoff(server)
    wait_for_deliveries(server)


def kill(server: Homeserver) -> None:
    """SIGKILL: no shutdown, whatever the process was doing stops mid-way."""
    compose("kill", "-s", "SIGKILL", server.service)


def start(server: Homeserver) -> None:
    compose("start", server.service)
    wait_healthy(server)
    clear_backoff(server)


@contextmanager
def unanswering(server: Homeserver) -> Iterator[None]:
    """The server takes requests and answers none, as one could do on purpose."""
    compose("pause", server.service)
    try:
        yield
    finally:
        compose("unpause", server.service)
        wait_healthy(server)


def fill(server: Homeserver, prefix: str, count: int, rooms: list[str]) -> str:
    """Join the accounts ``<prefix>0``, ``<prefix>1``... of the server to the rooms at once
    (``fill_rooms.py``, whose progress is returned). Stops the server and starts it again."""
    arguments = compose("exec", "-T", server.service, "cat", "/proc/1/cmdline").stdout
    config = arguments.strip("\0").split("\0")
    config = config[config.index("--config-path") :]
    job = json.dumps({"prefix": prefix, "count": count, "rooms": rooms})
    compose("stop", server.service)
    try:
        with (Path(__file__).parent / "fill_rooms.py").open("rb") as script:
            done = subprocess.run(  # noqa: S603
                [  # noqa: S607
                    "docker", "compose", "-f", str(COMPOSE_FILE), "run", "--rm", "-T",
                    "--no-deps", "--entrypoint", "python", server.service, "-", job, *config,
                ],
                stdin=script,
                capture_output=True,
                text=True,
                check=False,
            )  # fmt: skip
        assert done.returncode == 0, done.stderr[-4000:]
    finally:
        start(server)
    return done.stdout


def sql(server: Homeserver, statement: str) -> str:
    done = compose(
        "exec", "-T", server.db_service, "psql", "-U", "synapse", "-d", "synapse",
        "-At", "-c", statement,
    )  # fmt: skip
    return done.stdout.strip()


def tables_with(server: Homeserver, texts: Mapping[str, Iterable[str]]) -> dict[str, set[str]]:
    """For each name, the tables of the server's database that have a row with all its texts."""
    wanted = {name: tuple(together) for name, together in texts.items()}
    found: dict[str, set[str]] = {name: set() for name in wanted}
    dump = compose(
        "exec", "-T", server.db_service, "pg_dump", "-U", "synapse", "-d", "synapse",
        "--data-only",
    )  # fmt: skip
    table = ""
    for line in dump.stdout.splitlines():
        if line.startswith("COPY "):
            table = line.split()[1].removeprefix("public.")
        for name, together in wanted.items():
            if all(text in line for text in together):
                found[name].add(table)
    return found


def ask_as(
    asking: Homeserver, asked: Homeserver, *requests: tuple[str, str, Any]
) -> list[tuple[int, Any]]:
    """What a server answers to requests (method, path, body) that the other one signs."""
    with (Path(__file__).parent / "signed_requests.py").open("rb") as script:
        done = subprocess.run(  # noqa: S603
            [  # noqa: S607
                "docker", "compose", "-f", str(COMPOSE_FILE), "exec", "-T", "--user", "991",
                asking.service, "python", "-", asked.name, json.dumps(requests),
            ],
            stdin=script,
            capture_output=True,
            text=True,
            check=False,
        )  # fmt: skip
    assert done.returncode == 0, done.stderr[-4000:]
    return [(status, answer) for status, answer in json.loads(done.stdout)]


def back_up(server: Homeserver) -> None:
    """Export the server's database, as ``server/deploy/backup.sh`` does."""
    compose(
        "exec", "-T", server.db_service, "pg_dump", "-U", "synapse", "-d", "synapse",
        "--format=custom", f"--file={BACKUP}",
    )  # fmt: skip


def bring_back(server: Homeserver, *, alone: bool = False) -> None:
    """Start the server on its database as ``back_up`` exported it, prepared as ``install.sh
    --restore`` does. What happened on it since then, it does not know. ``alone``: the other
    server is down."""

    def on_the_database(*command: str, script: str | None = None) -> None:
        subprocess.run(  # noqa: S603
            [  # noqa: S607
                "docker", "compose", "-f", str(COMPOSE_FILE), "exec", "-T", server.db_service,
                *command,
            ],
            check=True,
            capture_output=True,
            text=True,
            input=script,
        )  # fmt: skip

    compose("stop", server.service)
    on_the_database("dropdb", "-U", "synapse", "--force", "synapse")
    on_the_database(
        "createdb", "-U", "synapse", "--template=template0", "--encoding=UTF8",
        "--lc-collate=C", "--lc-ctype=C", "synapse",
    )  # fmt: skip
    on_the_database(
        "pg_restore", "-U", "synapse", "-d", "synapse", "--exit-on-error",
        "--single-transaction", BACKUP,
    )  # fmt: skip
    prepare = ROOT / "server" / "deploy" / "postgres" / "after-restore.sql"
    on_the_database(
        "psql", "-U", "synapse", "-d", "synapse", "-q", "-v", "ON_ERROR_STOP=1",
        script=prepare.read_text(encoding="utf-8"),
    )  # fmt: skip
    if not alone:
        start(server)
        return
    compose("start", server.service)
    wait_healthy(server)


class WriteLock:
    """Nobody writes into the table of the server's database until ``release``. Who wants to
    waits, and keeps meanwhile what they have taken; reading goes on."""

    def __init__(self, server: Homeserver, table: str) -> None:
        self._server, self._table = server, table
        self._psql = subprocess.Popen(  # noqa: S603
            [  # noqa: S607
                "docker", "compose", "-f", str(COMPOSE_FILE), "exec", "-T", server.db_service,
                "psql", "-U", "synapse", "-d", "synapse", "-qAt",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
        )  # fmt: skip
        assert self._psql.stdin is not None and self._psql.stdout is not None
        self._psql.stdin.write(f"BEGIN; LOCK TABLE {table} IN SHARE MODE; SELECT 'locked';\n")
        self._psql.stdin.flush()
        assert self._psql.stdout.readline().strip() == "locked"

    def __enter__(self) -> WriteLock:
        return self

    def __exit__(self, *_: object) -> None:
        self.release()

    def release(self) -> None:
        if self._psql.returncode is None:
            self._psql.communicate("ROLLBACK;\n")

    def awaited(self) -> bool:
        query = f"SELECT count(*) FROM pg_locks WHERE relation = '{self._table}'::regclass"
        return int(sql(self._server, f"{query} AND NOT granted")) > 0


def invitations(user: User) -> set[str]:
    """The rooms the user is invited to, on their own server. Not asked by ``sync``: for two
    minutes Synapse answers the same request with what it answered before."""
    query = "SELECT room_id FROM local_current_membership WHERE membership = 'invite'"
    return set(sql(user.server, f"{query} AND user_id = '{user.user_id}'").splitlines())


def new_device(user: User) -> str:
    """The keys of the device the user just signed in on, for others to encrypt for it; the
    servers pass them on without looking into them. Returns the device's ID."""
    device_id = str(user.ok("GET", "/_matrix/client/v3/account/whoami")["device_id"])
    keys = {f"{kind}:{device_id}": "A" * 43 for kind in ("curve25519", "ed25519")}
    device = {"user_id": user.user_id, "device_id": device_id, "algorithms": [MEGOLM]}
    body = {"device_keys": {**device, "keys": keys, "signatures": {}}}
    user.ok("POST", "/_matrix/client/v3/keys/upload", body)
    return device_id


def devices(viewer: User, of: User) -> set[str]:
    """The devices that the viewer's app would encrypt for."""
    body = {"device_keys": {of.user_id: []}}
    answer = viewer.ok("POST", "/_matrix/client/v3/keys/query", body)
    return set(answer["device_keys"].get(of.user_id, {}))


def set_tunable(server: Homeserver, key: str, value: Any) -> None:
    """Store a tunable and restart the server so that it reads it (no admin API yet)."""
    set_tunables(server, {key: value})


def set_tunables(server: Homeserver, values: dict[str, Any]) -> None:
    """Store tunables (None: back to the default) and restart the server once."""
    store_tunables(server, values)
    restart(server)


def store_tunables(server: Homeserver, values: dict[str, Any]) -> None:
    """Store tunables (None: back to the default). The server reads them when it starts."""
    for key, value in values.items():
        if value is None:
            sql(server, f"DELETE FROM usir_common_tunables WHERE name = '{key}'")
        else:
            encoded = json.dumps(value).replace("'", "''")
            sql(
                server,
                "INSERT INTO usir_common_tunables (name, value, updated_ts)"
                f" VALUES ('{key}', '{encoded}', {now_ms()})"
                " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
            )
