# SPDX-License-Identifier: AGPL-3.0-only
"""A real Synapse 1.167 writes to another server, which the test makes up, while that is there
and while it is not: it keeps account of it in the tables that governance/reach.py reads, the
back end shows it, and what waits arrives once the server is told to try again. A new version of
Synapse that keeps it otherwise fails here."""

from __future__ import annotations

import http.client
import json
import ssl
import threading
import time
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

import pytest
from signedjson.sign import sign_json
from synapse.api.room_versions import KNOWN_ROOM_VERSIONS
from synapse.crypto.event_signing import add_hashes_and_signatures
from synapse.events import make_event_from_dict
from test_remote_files import KEY, KEY_ID, keys_of, tls
from test_synapse import Server, admin_cookie, free_port, run_synapse, write_config

from tests.auth.smtp_sink import SmtpSink
from tests.community.wp2_synapse import Synapse, create, login, module_errors, q, wait_for

pytestmark = pytest.mark.integration

HERE = "hs1.usir.test"


class OtherServer:
    """Takes what it is sent while it is there, and can have its people join rooms here."""

    def __init__(self, certificate: ssl.SSLContext) -> None:
        self._certificate = certificate
        self.port = free_port()
        self.name = f"127.0.0.1:{self.port}"
        #: What has arrived: the texts written in rooms, and the messages for devices.
        self.texts: list[str] = []
        self.messages: list[dict[str, Any]] = []
        self._server: ThreadingHTTPServer | None = None

    def come(self) -> None:
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def do_GET(self) -> None:
                assert self.path == "/_matrix/key/v2/server"
                self.answer(keys_of(outer.name))

            def do_PUT(self) -> None:
                assert self.path.startswith("/_matrix/federation/v1/send/")
                sent = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                outer.texts += [
                    event["content"]["body"] for event in sent["pdus"] if "body" in event["content"]
                ]
                outer.messages += [
                    edu["content"]["messages"]
                    for edu in sent.get("edus", [])
                    if edu["edu_type"] == "m.direct_to_device"
                ]
                self.answer(b'{"pdus": {}}')

            def answer(self, body: bytes) -> None:
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                # Gone at once with the server, and not only when nobody asks any more.
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_: Any) -> None:
                pass

        self._server = ThreadingHTTPServer(("127.0.0.1", self.port), Handler)
        self._server.daemon_threads = True
        self._server.socket = self._certificate.wrap_socket(self._server.socket, server_side=True)
        threading.Thread(target=self._server.serve_forever, daemon=True).start()

    def leave(self) -> None:
        if self._server is not None:
            self._server.shutdown()
            self._server.server_close()
            self._server = None

    def join(self, base: str, user_id: str, room_id: str) -> None:
        room, version = q(room_id), "&".join(f"ver={v}" for v in KNOWN_ROOM_VERSIONS)
        path = f"/_matrix/federation/v1/make_join/{room}/{q(user_id)}?{version}"
        answer = self._ask(base, "GET", path)
        room_version, event = KNOWN_ROOM_VERSIONS[answer["room_version"]], answer["event"]
        event["origin_server_ts"] = int(time.time() * 1000)
        add_hashes_and_signatures(room_version, event, self.name, KEY)
        event_id = q(make_event_from_dict(event, room_version).event_id)
        self._ask(base, "PUT", f"/_matrix/federation/v2/send_join/{room}/{event_id}", event)

    def _ask(self, base: str, method: str, path: str, content: Any = None) -> dict[str, Any]:
        request = {"method": method, "uri": path, "origin": self.name, "destination": HERE}
        if content is not None:
            request["content"] = content
        signature = sign_json(request, self.name, KEY)["signatures"][self.name][KEY_ID]
        header = f'X-Matrix origin="{self.name}",key="{KEY_ID}",sig="{signature}"'
        connection = http.client.HTTPConnection("127.0.0.1", int(base.rsplit(":", 1)[1]))
        body = None if content is None else json.dumps(content)
        connection.request(method, path, body, headers={"Authorization": header})
        with connection.getresponse() as response:
            answer = json.load(response)
            assert response.status == 200, answer
            return dict(answer)


@pytest.fixture
def other(tmp_path: Path) -> Iterator[OtherServer]:
    other = OtherServer(tls(tmp_path))
    other.come()
    yield other
    other.leave()


@pytest.fixture
def server(tmp_path: Path) -> Iterator[Server]:
    port = free_port()
    with SmtpSink() as smtp:
        path = write_config(tmp_path, port, smtp.port)
        config = json.loads(path.read_text()) | {
            "ip_range_blacklist": [],  # the other server is on this machine
            "federation_verify_certificates": False,
            # On a server ten tries within some minutes are one that has failed.
            "federation": {"max_long_retries": 0},
        }
        config["listeners"][0]["resources"][0]["names"] = ["client", "federation"]
        del config["modules"][-1]  # that test's own probe, which refuses events of a community
        [usir] = [m["config"] for m in config["modules"] if "UsirModule" in m["module"]]
        # The other server does not say that it runs the U社 module.
        usir["tunables"]["governance.interoperate_with_all_servers"] = True
        path.write_text(json.dumps(config))
        with run_synapse(tmp_path, port, [path]) as running:
            yield running


def test_what_waits_for_another_server(server: Server, other: OtherServer) -> None:
    synapse, cookie = Synapse(server.base, server.log), admin_cookie(server)
    owner = login(synapse, "owner")
    friend = f"@friend:{other.name}"
    space_id, channels = create(owner)
    general = channels["general"]

    def shown() -> Any:
        status, _, answer = server.request("GET", "/_usir/admin/v1/condition", headers=cookie)
        assert status == 200, answer
        return answer.get("servers")

    def retry() -> int:
        path = "/_usir/admin/v1/waiting_servers/retry"
        status, _, answer = server.request("POST", path, {"v": 1}, headers=cookie)
        assert status == 200, answer
        return int(answer["tried"])

    def waiting() -> Any:
        """The entry of the other server, once it is there."""
        servers = shown()
        assert len(servers["waiting"]) <= 1 and servers["more"] == 0
        return servers["waiting"][0] if servers["waiting"] else None

    def nothing_waits() -> Any:
        return True if waiting() is None else None

    # Nobody elsewhere has anything to do with this server yet.
    assert shown() is None
    other.join(server.base, friend, space_id)
    other.join(server.base, friend, general)
    owner.send_text(general, "一")
    wait_for("the first text there", lambda: "一" in other.texts or None)
    wait_for("nothing on its way", nothing_waits)
    arrived_ts = shown()["arrived_ts"]
    assert arrived_ts <= int(time.time() * 1000)

    other.leave()
    owner.send_text(general, "二")
    first = wait_for("a server that waits", waiting)
    assert first["server_name"] == other.name
    assert arrived_ts <= first["since_ts"] < first["next_ts"]
    owner.send_text(general, "三")
    assert waiting() == first
    # A try in vain: Synapse counts anew from then on, but since when nothing arrives is known.
    assert retry() == 1
    wait_for("a later try", lambda: True if waiting()["next_ts"] > first["next_ts"] else None)
    assert waiting()["since_ts"] == first["since_ts"]
    assert shown()["arrived_ts"] == arrived_ts

    # Synapse itself would wait for ten minutes.
    other.come()
    assert retry() == 1
    wait_for("what was written last", lambda: "三" in other.texts or None)
    wait_for("nothing waiting any more", nothing_waits)
    assert shown()["arrived_ts"] > arrived_ts
    assert retry() == 0

    # A key for one phone there is in no room.
    other.leave()
    message = {"messages": {friend: {"PHONE": {"key": "value"}}}}
    path = "/_matrix/client/v3/sendToDevice/org.example.test/1"
    assert owner.call("PUT", path, message)[0] == 200
    second = wait_for("a server that waits", waiting)
    assert second["since_ts"] > first["since_ts"]
    assert other.messages == []
    other.come()
    assert retry() == 1
    wait_for("the message for the phone", lambda: other.messages or None)
    wait_for("nothing waiting any more", nothing_waits)
    assert other.messages == [message["messages"]]
    assert module_errors(synapse) == []
