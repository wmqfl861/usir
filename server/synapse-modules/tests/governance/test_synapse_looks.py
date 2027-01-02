# SPDX-License-Identifier: AGPL-3.0-only
"""What a report keeps of names and pictures, on a real Synapse 1.167: which name stood next
to a message is Synapse's to say (``seen.SeenRooms``)."""

from __future__ import annotations

import json
import sqlite3
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from test_synapse import Server, admin_cookie, free_port, run_synapse, write_config

from tests import contracts
from tests.auth.smtp_sink import SmtpSink
from tests.community.wp2_synapse import Synapse, User, create, login, q, wait_for
from usir_synapse.common import constants

pytestmark = pytest.mark.integration

BASELINE = Path(__file__).resolve().parents[3] / "deploy" / "dev" / "synapse" / "baseline.yaml"
MATRIX, MODULE = "/_matrix/client/v3", constants.HTTP_CLIENT_V1
HERE = "hs1.usir.test"


@pytest.fixture
def server(tmp_path: Path) -> Iterator[Server]:
    with SmtpSink() as smtp:
        port = free_port()
        path = write_config(tmp_path, port, smtp.port)
        config = json.loads(path.read_text())
        # Without that test's own probe, which refuses the events of a community.
        del config["modules"][-1]
        path.write_text(json.dumps(config))
        with run_synapse(tmp_path, port, [BASELINE, path]) as running:
            yield running


def ok(answer: tuple[int, Any]) -> Any:
    status, body = answer
    assert status == 200, body
    return body


def test_a_report_knows_who_they_called_themselves(server: Server) -> None:
    synapse, cookie = Synapse(server.base, server.log), admin_cookie(server)
    owner, seller, alice = (login(synapse, name) for name in ("owner", "seller", "alice"))
    space, channels = create(owner, name="官方客服")
    general = channels["general"]
    for user in (seller, alice):
        ok(user.call("POST", f"{MATRIX}/join/{q(space)}", {}))
        wait_for("them in the channel", lambda user=user: general in user.joined_rooms() or None)

    def picture(user: User, content: bytes) -> str:
        upload = "/_matrix/media/v3/upload?filename=me.png"
        status, answer = synapse.raw("POST", upload, content, token=user.token)
        assert status == 200, answer
        return str(json.loads(answer)["content_uri"])

    def looks(user: User, room_id: str, **look: str) -> None:
        ok(user.put_state(room_id, "m.room.member", user.user_id, {"membership": "join", **look}))

    def details(report_id: str) -> dict[str, Any]:
        path = f"/_usir/admin/v1/reports/{q(report_id)}"
        status, _, answer = server.request("GET", path, headers=cookie)
        contracts.check("GET", path, status, answer)
        return ok((status, answer))["report"]  # type: ignore[no-any-return]

    shop, club = picture(seller, b"the logo of a shop"), picture(owner, b"the logo of a club")
    ok(owner.put_state(space, "m.room.avatar", "", {"url": club}))
    looks(seller, general, displayname="客服小王", avatar_url=shop)
    offer = ok(seller.send_text(general, "退款加我"))["event_id"]
    looks(seller, general, displayname="小王")
    bye = ok(seller.send_text(general, "在吗"))["event_id"]
    looks(seller, general, displayname="路人")
    target = {"kind": "community", "community": {"server_name": HERE, "space_id": space}}
    evidence = [{"type": "room", "room_id": general, "event_ids": [offer, bye]}]
    body = {"v": 1, "target": target, "reason": "impersonation", "evidence": evidence}
    report_id = ok(alice.call("POST", f"{MODULE}/reports", body))["report_id"]

    names = [{"name": "小王"}, {"name": "客服小王", "avatar": shop}]
    person = {"user_id": seller.user_id, "name": "路人", "before": names}
    assert details(report_id)["people"] == [person]
    assert "community_before" not in details(report_id)
    ok(owner.put_state(space, "m.room.name", "", {"name": "周末爬山"}))
    ok(owner.put_state(space, "m.room.avatar", "", {}))
    assert details(report_id)["community_before"] == {"name": "官方客服", "avatar": club}
    # Whoever left is shown as they were while they were there.
    ok(seller.call("POST", f"{MATRIX}/rooms/{q(general)}/leave", {}))
    assert details(report_id)["people"] == [person]

    with sqlite3.connect(f"file:{synapse.database}?mode=ro", uri=True) as db:
        rows = db.execute("SELECT server_name, media_id FROM usir_governance_report_files")
        assert {f"mxc://{name}/{media_id}" for name, media_id in rows} == {shop, club}
