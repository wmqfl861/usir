# SPDX-License-Identifier: AGPL-3.0-only
"""An operator closes a community on a real Synapse 1.167, with days of one second
(``quick_closures``): it is Synapse that refuses what nobody may do while the community is
frozen, and that lets everybody do again what they could once the closing is taken back.
Between two servers, tests/e2e/wp10/closure.py checks the same in the dev environment."""

from __future__ import annotations

import json
import time
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from test_synapse import Server, admin_cookie, free_port, run_synapse, write_config

from tests.auth.smtp_sink import SmtpSink
from tests.community.wp2_synapse import (
    SERVER_NAME,
    Synapse,
    User,
    create,
    login,
    module_errors,
    q,
    wait_for,
)

pytestmark = pytest.mark.integration

PROBE = {"module": "tests.governance.quick_closures.QuickClosures", "config": {}}


@pytest.fixture
def server(tmp_path: Path) -> Iterator[Server]:
    port = free_port()
    with SmtpSink() as smtp:
        path = write_config(tmp_path, port, smtp.port)
        config = json.loads(path.read_text())
        # In place of that test's own probe, which refuses the events of a community.
        config["modules"][-1] = PROBE
        path.write_text(json.dumps(config))
        with run_synapse(tmp_path, port, [path]) as running:
            yield running


def enter(user: User, room_id: str) -> int:
    return user.call("POST", f"/_matrix/client/v3/join/{q(room_id)}", {})[0]


def test_a_community_is_frozen_given_back_and_at_last_dissolved(server: Server) -> None:
    synapse, cookie = Synapse(server.base, server.log), admin_cookie(server)
    names = ("owner", "member", "leaver", "latecomer")
    owner, member, leaver, latecomer = (login(synapse, name) for name in names)
    space_id, channels = create(owner, description="每周读一本")
    general = channels["general"]
    for user in (member, leaver):
        assert enter(user, space_id) == 200
        wait_for("them in the channel", lambda user=user: general in user.joined_rooms() or None)

    def admin(method: str, path: str, body: Any = None) -> tuple[int, Any]:
        status, _, answer = server.request(method, f"/_usir/admin/v1{path}", body, headers=cookie)
        return status, answer

    def closing() -> list[str]:
        status, answer = admin("GET", "/closing_communities")
        assert status == 200, answer
        return [item["space_id"] for item in answer["items"]]

    def known(room_id: str = space_id) -> dict[str, Any]:
        """What the operator sees of the community before doing anything about it."""
        status, answer = admin("GET", f"/communities/{q(room_id)}")
        return answer["community"] if status == 200 else {"status": status, **answer}

    def days(number: int) -> None:
        body = {"v": 1, "values": {"governance.closure_days": number}}
        status, answer = admin("PATCH", "/config", body)
        assert status == 200, answer

    def why(user: User) -> dict[str, Any] | int:
        """What the server says when their app asks why the community is being closed."""
        status, answer = user.call("GET", f"/_usir/client/v1{closure}")
        return answer["closure"] if status == 200 else status

    def redact(user: User, event_id: str) -> int:
        path = f"/_matrix/client/v3/rooms/{q(general)}/redact/{q(event_id)}/{user.user_id[1:4]}"
        return user.call("PUT", path, {})[0]

    def rights() -> list[dict[str, Any]]:
        """Who may do what in the space and in the channel, and who may come in."""
        kinds = ("m.room.power_levels", "m.room.join_rules")
        states = [owner.state(room_id) for room_id in (space_id, general)]
        contents = [state[(kind, "")]["content"] for state in states for kind in kinds]
        return [{k: v for k, v in c.items() if k != "org.usir.cause"} for c in contents]

    community = known()
    assert abs(community.pop("created_ts") - time.time() * 1000) < 10 * 60_000
    assert community == {
        "space_id": space_id,
        "server_name": SERVER_NAME,
        "local": True,
        "state": "active",
        "listed": False,
        "blocked": False,
        "name": "读书会",
        "description": "每周读一本",
        "owner": owner.user_id,
        "join_mode": "open",
        "member_count": 3,  # and the service account
        "local_member_count": 3,
    }
    assert known(general)["errcode"] == "USIR_COMMUNITY_NOT_FOUND"
    for user, spaces in ((owner, [space_id]), (member, [])):
        status, answer = admin("GET", f"/accounts/{q(user.user_id)}/communities")
        assert status == 200 and [item["space_id"] for item in answer["items"]] == spaces

    before = rights()
    messages = [member.send_text(general, text)[1]["event_id"] for text in ("一", "二")]
    closure = f"/communities/{q(space_id)}/closure"

    days(60)
    told = {"reason": "spam", "message": "全是广告。\n申诉请写信来"}
    status, answer = admin("POST", closure, {"v": 1, "note": "测试", "told": told})
    assert status == 200, answer
    community = answer["community"]
    assert community["dissolves_ts"] - community["closed_ts"] == 60_000
    assert closing() == [space_id]
    times = {key: community[key] for key in ("closed_ts", "dissolves_ts")}
    assert (why(owner), why(member)) == ({**times, **told}, 404)
    # The operator corrects it. The owner can still ask when suspended too.
    assert admin("PUT", closure, {"v": 1, "told": {"reason": "scam"}})[0] == 200
    suspension = f"/accounts/{q(owner.user_id)}/suspension"
    assert admin("PUT", suspension, {"v": 1})[0] == 200
    assert why(owner) == {**times, "reason": "scam"}
    assert admin("DELETE", suspension)[0] == 200
    assert (known()["state"], known()["dissolves_ts"]) == ("closing", community["dissolves_ts"])
    wait_for("the channel frozen", lambda: owner.send_text(general, "还在吗")[0] == 403 or None)
    assert member.send_text(general, "还在吗")[0] == 403
    assert owner.put_state(space_id, "m.room.name", "", {"name": "换个名字"})[0] == 403
    kick = {"user_id": member.user_id}
    assert owner.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/kick", kick)[0] == 403
    assert enter(latecomer, space_id) == 403
    assert (redact(owner, messages[0]), redact(member, messages[0])) == (403, 200)
    assert leaver.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/leave", {})[0] == 200
    wait_for("the leaver out of the channel", lambda: general not in leaver.joined_rooms() or None)
    event = f"/_matrix/client/v3/rooms/{q(general)}/event"
    status, answer = member.call("GET", f"{event}/{q(messages[1])}")
    assert status == 200 and answer["content"]["body"] == "二"

    assert admin("DELETE", closure)[0] == 200
    wait_for("everybody's rights as they were", lambda: rights() == before or None)
    assert member.send_text(general, "又能说话了")[0] == 200
    assert enter(latecomer, space_id) == 200
    assert closing() == []
    assert (known()["state"], known()["member_count"]) == ("active", 3)
    assert (why(owner), admin("PUT", closure, {"v": 1})[0]) == (404, 404)

    days(3)
    assert admin("POST", closure, {"v": 1})[0] == 200
    for user in (member, latecomer):
        wait_for("them out", lambda user=user: space_id not in user.joined_rooms() or None)

    def forgotten() -> dict[str, Any] | None:
        """The owner goes last. Until the server is through with it the community is known,
        as a dissolved one."""
        status, answer = admin("POST", closure, {"v": 1})
        if (status, answer.get("errcode")) == (410, "USIR_COMMUNITY_DISSOLVED"):
            return None
        assert (status, answer.get("errcode")) == (404, "USIR_COMMUNITY_NOT_FOUND")
        return answer

    wait_for("the community forgotten", forgotten)
    assert closing() == []
    errors = module_errors(synapse)
    assert not errors, errors
