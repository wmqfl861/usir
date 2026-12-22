# SPDX-License-Identifier: AGPL-3.0-only
"""The purge round inside a real Synapse 1.167.0, with days of one second.

Pins what the unit tests assume about Synapse's purge: ``purge_up_to_ts`` with
``delete_local_events`` takes this server's own messages, the last event before the
cut stays, announcements are left alone, DMs go by ``retention.dm_days`` once WP1's
``dm`` package knows them as DMs, and the round's log line holds numbers only. And of its
deletion: the rooms of a dissolved community go with the members still in them.
"""

from __future__ import annotations

import time
from collections.abc import Iterator
from typing import Any

import pytest
from wp2_synapse import Synapse, User, create, login, module_errors, q, running, wait_for

pytestmark = pytest.mark.integration

MEGOLM = "m.megolm.v1.aes-sha2"

TUNABLES = {
    "retention.day_ms": 1000,
    "retention.interval_s": 5,
    "community.retention_min_days": 1,
    "community.dissolved_days": 8,
    "common.messages_per_minute": 0,
    # Far from the DM days (3 by default): a DM taken for another room would stay.
    "retention.other_days": 60,
}


@pytest.fixture(scope="module")
def synapse(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Synapse]:
    with running(tmp_path_factory.mktemp("synapse-retention"), tunables=TUNABLES) as srv:
        yield srv


def page(user: User, room_id: str) -> tuple[int, dict[str, Any]]:
    path = f"/_matrix/client/v3/rooms/{q(room_id)}/messages?dir=b&limit=100"
    return user.call("GET", path)


def bodies(answer: dict[str, Any]) -> list[str]:
    chunk: list[dict[str, Any]] = answer["chunk"]
    return [e["content"]["body"] for e in reversed(chunk) if e["type"] == "m.room.message"]


def texts(user: User, room_id: str) -> list[str]:
    status, body = page(user, room_id)
    assert status == 200, body
    return bodies(body)


def after_the_purge(user: User, room_id: str) -> list[str]:
    """The messages left once the purge took "one".

    Synapse answers 500 when the purge deletes an event after it read the page and before
    it looked up who may see it (``get_messages`` takes no lock against purges). A client
    asks again, and so does this.
    """

    def purged() -> list[str] | None:
        status, body = page(user, room_id)
        if status == 500:
            return None
        assert status == 200, body
        now = bodies(body)
        return now if "one" not in now else None

    return wait_for("the purge", purged, timeout_s=30)


def test_chat_channels_are_purged_by_the_communitys_days(synapse: Synapse) -> None:
    owner = login(synapse, "keeper")
    _, channels = create(owner, retention_days=3)
    general, announcements = channels["general"], channels["announcements"]
    for room_id in (general, announcements):
        for text in ("one", "two"):
            status, body = owner.send_text(room_id, text)
            assert status == 200, body
    time.sleep(3.5)
    assert owner.send_text(general, "three")[0] == 200
    # The last message before the cut stays until a later message lies before it.
    assert after_the_purge(owner, general) in (["two", "three"], ["three"])
    assert texts(owner, announcements) == ["one", "two"]


def test_dms_are_purged_by_the_dm_days(synapse: Synapse) -> None:
    alice, bob = login(synapse, "alice"), login(synapse, "bob")
    template = {
        "preset": "trusted_private_chat",
        "is_direct": True,
        "invite": [bob.user_id],
        "room_version": "12",
        "initial_state": [
            {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": MEGOLM}},
            {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
        ],
    }
    status, body = alice.call("POST", "/_matrix/client/v3/createRoom", template)
    assert status == 200, body
    dm = str(body["room_id"])
    for text in ("one", "two"):
        status, body = alice.send_text(dm, text)
        assert status == 200, body
    time.sleep(3.5)  # past the 3 DM days
    assert alice.send_text(dm, "three")[0] == 200
    assert after_the_purge(alice, dm) in (["two", "three"], ["three"])


def test_the_rooms_of_a_dissolved_community_go_with_the_members_in_them(
    synapse: Synapse,
) -> None:
    owner, member = login(synapse, "closer"), login(synapse, "remains")
    space_id, channels = create(owner)
    rooms = {space_id, *channels.values()}
    assert member.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200
    wait_for("the member in every channel", lambda: rooms <= member.joined_rooms() or None)

    def sync(since: str = "") -> dict[str, Any]:
        status, body = member.call("GET", f"/_matrix/client/v3/sync?timeout=0{since}")
        assert status == 200, body
        answer: dict[str, Any] = body
        return answer

    since = f"&since={sync()['next_batch']}"
    dissolved = {"v": 1, "dissolved_ts": int(time.time() * 1000)}
    assert owner.put_state(space_id, "org.usir.community.dissolved", "", dissolved)[0] == 200
    wait_for("the channels gone", lambda: not rooms & member.joined_rooms() or None)
    assert member.call("GET", f"/_matrix/client/v3/rooms/{q(channels['general'])}/state")[0] == 403
    assert set(sync(since)["rooms"]["leave"]) == {space_id}
    # The space goes last: until then, those who were in it can read how it ended.
    state = f"/_matrix/client/v3/rooms/{q(space_id)}/state"
    assert member.call("GET", state)[0] == 200
    wait_for("the space gone", lambda: member.call("GET", state)[0] == 403 or None)


def test_the_round_logs_numbers_and_no_errors(synapse: Synapse) -> None:
    def logged() -> list[str] | None:
        # The round logs once every room is done, which may be after the test above
        # saw its own channel purged.
        text = synapse.log.read_text(encoding="utf-8", errors="replace")
        rounds = [line for line in text.splitlines() if "purge round over" in line]
        return rounds or None

    rounds = wait_for("the purge round's log line", logged, timeout_s=30)
    assert "!" not in rounds[-1] and "@" not in rounds[-1]  # no rooms, no accounts
    errors = module_errors(synapse)
    assert not errors, errors
