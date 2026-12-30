# SPDX-License-Identifier: AGPL-3.0-only
"""A real Synapse 1.167 wakes a phone by way of a push gateway that the test makes up
(``own_gateway``): it keeps account of that in the table which governance/pushes.py reads, and
the back end shows it. A new version of Synapse that keeps it otherwise fails here."""

from __future__ import annotations

import json
import threading
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

import pytest
from test_synapse import Server, admin_cookie, free_port, run_synapse, write_config

from tests.auth.smtp_sink import SmtpSink
from tests.community.wp2_synapse import Synapse, create, login, module_errors, q, wait_for
from usir_synapse.common.constants import APP_ID

pytestmark = pytest.mark.integration


class Gateway:
    """Answers as Sygnal does (docs/adr/0012-push-gateway.md): 502 when Apple refuses its key,
    but only where there is something for Apple. A signal without a message goes nowhere."""

    def __init__(self) -> None:
        self.refused = False
        self.woken: list[str] = []
        self.signals = 0
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self) -> None:
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                notification = body["notification"]
                message = bool(notification.get("event_id"))
                refused = message and outer.refused
                if not message:
                    outer.signals += 1
                elif not refused:
                    outer.woken += [device["pushkey"] for device in notification["devices"]]
                answer = b"{}" if refused else b'{"rejected": []}'
                self.send_response(502 if refused else 200)
                self.send_header("Content-Length", str(len(answer)))
                self.end_headers()
                self.wfile.write(answer)

            def log_message(self, format: str, *args: Any) -> None:
                pass

        self._server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self._server.server_port}/_matrix/push/v1/notify"
        threading.Thread(target=self._server.serve_forever, daemon=True).start()

    def close(self) -> None:
        self._server.shutdown()
        self._server.server_close()


@pytest.fixture
def gateway() -> Iterator[Gateway]:
    gateway = Gateway()
    yield gateway
    gateway.close()


@pytest.fixture
def server(tmp_path: Path, gateway: Gateway) -> Iterator[Server]:
    port = free_port()
    with SmtpSink() as smtp:
        path = write_config(tmp_path, port, smtp.port)
        config = json.loads(path.read_text())
        # In place of that test's own probe, which refuses the events of a community.
        config["modules"][-1] = {
            "module": "tests.governance.own_gateway.OwnGateway",
            "config": {"url": gateway.url},
        }
        # Synapse posts to no private address, but for this one.
        config["ip_range_whitelist"] = ["127.0.0.1"]
        path.write_text(json.dumps(config))
        with run_synapse(tmp_path, port, [path]) as running:
            yield running


def test_the_back_end_shows_whether_a_phone_is_woken(server: Server, gateway: Gateway) -> None:
    synapse, cookie = Synapse(server.base, server.log), admin_cookie(server)
    owner, member = login(synapse, "owner"), login(synapse, "member")
    space_id, channels = create(owner)
    general = channels["general"]
    assert member.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200
    wait_for("them in the channel", lambda: general in member.joined_rooms() or None)

    def shown() -> dict[str, Any]:
        status, _, answer = server.request("GET", "/_usir/admin/v1/condition", headers=cookie)
        assert status == 200, answer
        return dict(answer)

    def iphones() -> dict[str, Any]:
        [phones] = shown()["push"]["phones"]
        return dict(phones)

    assert "push" not in shown()
    pusher = {
        "kind": "http",
        "app_id": f"{APP_ID}.ios",
        "pushkey": "a phone",
        "app_display_name": "U社",
        "device_display_name": "iPhone",
        "lang": "zh",
        "data": {"url": gateway.url, "format": "event_id_only"},
    }
    assert member.call("POST", "/_matrix/client/v3/pushers/set", pusher)[0] == 200
    assert iphones() == {"kind": "ios", "people": 1, "waiting": 0, "failing": False}

    owner.send_text(general, "一")
    first = wait_for("the phone woken", lambda: iphones().get("worked_ts"))
    assert gateway.woken == ["a phone"]

    gateway.refused = True
    owner.send_text(general, "二")
    asleep = wait_for("nothing going out", lambda: p if "since_ts" in (p := iphones()) else None)
    assert asleep["since_ts"] > first == asleep["worked_ts"]
    assert (asleep["people"], asleep["waiting"], asleep["failing"]) == (1, 1, False)
    # Asked with a signal of the server's own, it says that it is there.
    assert asleep["answer"] == {"said": "taken"}
    assert gateway.signals == 1

    # Synapse tries again by itself, later and later.
    gateway.refused = False
    awake = wait_for("the phone woken", lambda: p if "since_ts" not in (p := iphones()) else None)
    assert awake["worked_ts"] > asleep["since_ts"]
    assert gateway.woken == ["a phone"] * 2
    assert gateway.signals == 1  # not asked anew within a minute, nor once it works
    assert module_errors(synapse) == []
