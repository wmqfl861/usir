# SPDX-License-Identifier: AGPL-3.0-only
"""The community package inside a real Synapse 1.167, on SQLite, on one server.

Starts a homeserver in a subprocess with ``UsirModule`` and the development login
module (``wp2_synapse``), creates a community over HTTP and drives it with plain Matrix
requests, the way the app will: the reconciler must build the channels, follow joins,
apply a mute, and layer 1 must refuse what the rules refuse, with the codes of
contracts/errors/. Federation is covered by the two-server tests of the dev environment.
"""

from __future__ import annotations

import hashlib
import time
import urllib.parse
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from typing import Any

import pytest
import queue_places
from canonicaljson import encode_canonical_json
from event_reads import logged
from unpaddedbase64 import encode_base64
from wp2_synapse import (
    NS,
    SERVER_NAME,
    SERVICE,
    Synapse,
    User,
    create,
    login,
    module_errors,
    q,
    running,
    status_of,
    wait_for,
)

from usir_synapse.community import events as ev
from usir_synapse.community import plan, rules

pytestmark = pytest.mark.integration


@pytest.fixture(scope="module")
def synapse(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Synapse]:
    directory = tmp_path_factory.mktemp("synapse-community")
    with running(directory, probes=("queue_places.QueuePlaces",)) as srv:
        yield srv


def test_a_new_community_has_its_space_and_three_channels(synapse: Synapse) -> None:
    owner = login(synapse, "founder")
    space_id, channels = create(owner, description="每周读一本书")
    assert set(channels) == {"general", "announcements", "files"}
    space = owner.state(space_id)
    assert space[("m.room.create", "")]["sender"] == SERVICE
    assert space[("m.room.create", "")]["content"]["type"] == "m.space"
    assert space[("m.room.join_rules", "")]["content"]["join_rule"] == "public"
    assert space[("m.room.member", owner.user_id)]["content"]["membership"] == "join"
    power = space[("m.room.power_levels", "")]["content"]
    assert power["users"] == {owner.user_id: 90}
    assert space[(f"{NS}.community", "")]["content"]["owner"] == owner.user_id
    for key, room_id in channels.items():
        assert ("m.space.child", room_id) in space
        channel = wait_for(
            f"the founder in {key}",
            lambda room_id=room_id: (
                owner.state(room_id) if room_id in owner.joined_rooms() else None
            ),
        )
        assert channel[("m.room.create", "")]["sender"] == SERVICE
        assert channel[(f"{NS}.channel", "")]["content"]["key"] == key
        assert channel[("m.space.parent", space_id)]["content"]["canonical"] is True
        rule = channel[("m.room.join_rules", "")]["content"]
        assert rule["join_rule"] == "restricted"
        assert rule["allow"] == [{"type": "m.room_membership", "room_id": space_id}]
        assert ("m.room.encryption", "") not in channel  # open communities are not encrypted
    general = owner.state(channels["general"])
    assert general[("m.room.retention", "")]["content"] == {"max_lifetime": 90 * 86_400_000}
    assert ("m.room.retention", "") not in owner.state(channels["announcements"])


def test_a_creation_that_is_sent_again_makes_one_community(synapse: Synapse) -> None:
    """The connection breaks before the answer comes, and the app sends the request again,
    here while the first one may still be under way."""
    owner = login(synapse, "impatient")
    body = {"v": 1, "name": "断线", "join_mode": "approval", "request_id": "3f6c0e8a-1"}

    def send() -> tuple[int, Any]:
        return owner.call("POST", "/_usir/client/v1/communities", body)

    with ThreadPoolExecutor(4) as pool:
        answers = [sent.result() for sent in [pool.submit(send) for _ in range(4)]]
    for status, answer in answers:
        assert status == 200 or (status, answer["retry_after_ms"]) == (429, 2000), answer
    status, last = send()
    assert status == 200, last
    assert {answer["space_id"] for status, answer in answers if status == 200} == {last["space_id"]}
    rooms = wait_for(
        "the space and its three channels",
        lambda: rooms if len(rooms := owner.joined_rooms()) >= 4 else None,
    )
    assert len(rooms) == 4 and last["space_id"] in rooms


def room_id_from(create: dict[str, Any]) -> str:
    """The room ID that a creation event of room version 12 stands for, worked out as an
    app does it: from what the client-server API returns and the fields that never vary."""
    event = {
        "type": "m.room.create",
        "state_key": "",
        "sender": create["sender"],
        "content": create["content"],
        "origin_server_ts": create["origin_server_ts"],
        "auth_events": [],
        "prev_events": [],
        "depth": 1,
    }
    event["hashes"] = {
        "sha256": encode_base64(hashlib.sha256(encode_canonical_json(event)).digest())
    }
    return "!" + encode_base64(hashlib.sha256(encode_canonical_json(event)).digest(), urlsafe=True)


def test_the_room_ids_prove_which_channels_belong_to_a_community(synapse: Synapse) -> None:
    owner = login(synapse, "witness")
    space_id, channels = create(owner, join_mode="approval")
    space = owner.state(space_id)[("m.room.create", "")]
    assert room_id_from(space) == space_id
    assert space["content"][f"{NS}.origin"] == {"v": 1, "encrypted": True}
    kinds = {"general": "chat", "announcements": "announcement", "files": "files"}
    for key, room_id in channels.items():
        created = wait_for(
            f"the witness in {key}",
            lambda room_id=room_id: (
                owner.state(room_id) if room_id in owner.joined_rooms() else None
            ),
        )[("m.room.create", "")]
        assert room_id_from(created) == room_id
        assert created["sender"] == space["sender"]
        origin = created["content"][f"{NS}.origin"]
        assert origin == {
            "v": 1,
            "space_id": space_id,
            "key": key,
            "kind": kinds[key],
            "encrypted": True,
        }
        # A server cannot pass the room off as another community's channel.
        origin["space_id"] = "!another"
        assert room_id_from(created) != room_id


def test_members_follow_the_space_and_a_mute_silences_them(synapse: Synapse) -> None:
    owner = login(synapse, "host")
    space_id, channels = create(owner)
    reader = login(synapse, "reader")
    status, body = reader.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    assert status == 200, body
    wait_for(
        "the reader in every channel",
        lambda: True if set(channels.values()) <= reader.joined_rooms() else None,
    )
    joins = [owner.state(room_id)["m.room.member", reader.user_id] for room_id in channels.values()]
    assert {e["content"]["join_authorised_via_users_server"] for e in joins} == {SERVICE}
    status, body = reader.send_text(channels["general"], "大家好")
    assert status == 200, body
    status, body = reader.send_text(channels["announcements"], "我也想发公告")
    assert status == 403, body

    until = int(time.time() * 1000) + 3_600_000
    mute_key = reader.user_id.removeprefix("@")
    status, body = owner.put_state(
        space_id, f"{NS}.community.mute", mute_key, {"v": 1, "until_ts": until}
    )
    assert status == 200, body

    def muted() -> bool | None:
        power = owner.state(channels["general"])[("m.room.power_levels", "")]["content"]
        return True if power["users"].get(reader.user_id) == -1 else None

    wait_for("the mute in general", muted)
    status, body = reader.send_text(channels["general"], "还能说话吗")
    assert status == 403, body

    # Leaving the space takes the reader out of every channel.
    status, body = reader.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/leave", {})
    assert status == 200, body
    wait_for(
        "the reader out of every channel",
        lambda: True if not set(channels.values()) & reader.joined_rooms() else None,
    )


def test_a_new_name_does_not_undo_that_someone_left_a_channel(synapse: Synapse) -> None:
    """Synapse writes it into every room of the user, as another join event."""
    owner = login(synapse, "curator")
    space_id, channels = create(owner)
    general = channels["general"]

    def let_in(name: str) -> User:
        user = login(synapse, name)
        status, body = user.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
        assert status == 200, body
        everywhere = f"{name} in every channel"
        wait_for(everywhere, lambda: set(channels.values()) <= user.joined_rooms() or None)
        return user

    visitor = let_in("visitor")
    status, body = visitor.call("POST", f"/_matrix/client/v3/rooms/{q(general)}/leave", {})
    assert status == 200, body
    profile = f"/_matrix/client/v3/profile/{q(visitor.user_id)}/displayname"

    def shown() -> str:
        member = owner.state(space_id)[("m.room.member", visitor.user_id)]
        return str(member["content"].get("displayname"))

    for name in ("新名字", "又一个"):
        status, body = visitor.call("PUT", profile, {"displayname": name})
        assert status == 200, body
        wait_for("the new name in the space", lambda name=name: shown() == name or None)
    let_in("neighbour")  # whoever is to come in after a pass does so in turn
    assert visitor.joined_rooms() == {space_id, *channels.values()} - {general}


def test_a_new_name_does_not_bring_back_who_leaves_meanwhile(synapse: Synapse) -> None:
    """Synapse writes it into one room of the user after the other. This one leaves the last
    but one while that goes on."""
    owner = login(synapse, "archivist")
    space_id, _ = create(owner)
    listing = owner.state(space_id)[(f"{NS}.community.channels", "")]["content"]
    extra = [
        {"key": f"room{n}", "name": f"房间 {n}", "kind": "chat", "order": 3 + n} for n in range(8)
    ]
    more = {**listing, "channels": [*listing["channels"], *extra]}
    status, body = owner.put_state(space_id, f"{NS}.community.channels", "", more)
    assert status == 200, body

    def all_channels() -> dict[str, str] | None:
        channels = (status_of(owner, space_id) or {}).get("channels", {})
        return channels if len(channels) == len(more["channels"]) else None

    *_, left, last = sorted(wait_for("all the channels", all_channels).values())
    visitor = login(synapse, "passer")
    status, body = visitor.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    assert status == 200, body
    wait_for("the visitor in every channel", lambda: len(visitor.joined_rooms()) == 12 or None)
    status, body = visitor.call(
        "PUT",
        f"/_matrix/client/v3/profile/{q(visitor.user_id)}/displayname",
        {"displayname": "过客"},
    )
    assert status == 200, body
    status, body = visitor.call("POST", f"/_matrix/client/v3/rooms/{q(left)}/leave", {})
    assert status == 200, body

    def shown() -> bool | None:
        member = visitor.state(last)[("m.room.member", visitor.user_id)]
        return member["content"].get("displayname") == "过客" or None

    wait_for("the new name in the last channel", shown)
    rooms = visitor.joined_rooms()
    assert left not in rooms and len(rooms) == 11


def test_the_reconcilers_joins_and_invites_are_not_rate_limited(synapse: Synapse) -> None:
    # By approval: the service account invites the owner into the space.
    owner = login(synapse, "warden")
    space_id, channels = create(owner, join_mode="approval")
    space = owner.state(space_id)
    assert space[("m.room.join_rules", "")]["content"]["join_rule"] == "knock"
    assert space[("m.room.member", owner.user_id)]["content"]["membership"] == "join"
    wait_for(
        "the owner in every channel",
        lambda: True if set(channels.values()) <= owner.joined_rooms() else None,
    )
    assert all(("m.room.encryption", "") in owner.state(r) for r in channels.values())

    # Open, eight channels: a new member is joined to all eight at once.
    host = login(synapse, "curator")
    space_id, _ = create(host)
    listing = host.state(space_id)[(f"{NS}.community.channels", "")]["content"]
    extra = [
        {"key": f"room{i}", "name": f"分组{i}", "kind": "chat", "order": 3 + i} for i in range(5)
    ]
    status, body = host.put_state(
        space_id,
        f"{NS}.community.channels",
        "",
        {**listing, "v": 1, "channels": [*listing["channels"], *extra]},
    )
    assert status == 200, body

    def eight() -> dict[str, str] | None:
        found = (status_of(host, space_id) or {}).get("channels", {})
        return dict(found) if len(found) == 8 else None

    rooms = wait_for("eight channels", eight)
    guest = login(synapse, "guest")
    status, body = guest.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    assert status == 200, body
    wait_for(
        "the guest in all eight",
        lambda: True if set(rooms.values()) <= guest.joined_rooms() else None,
        timeout_s=10,
    )


def test_layer_one_refuses_with_the_contract_codes(synapse: Synapse) -> None:
    owner = login(synapse, "keeper")
    space_id, channels = create(owner)
    settings = owner.state(space_id)[(f"{NS}.community", "")]["content"]

    status, body = owner.put_state(
        space_id, f"{NS}.community", "", {**settings, "retention_days": 3}
    )
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_LIMIT_EXCEEDED"
    assert body["limit"] == "retention_days"
    assert body["max"] == 365

    status, body = owner.put_state(space_id, f"{NS}.community.roles", "", {"v": 1})
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_INVALID_STATE"

    status, body = owner.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/leave", {})
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"
    assert space_id in owner.joined_rooms()

    # Channel rooms belong to the service account: the owner changes them via the space.
    general = channels["general"]
    wait_for("the owner in general", lambda: True if general in owner.joined_rooms() else None)
    power = owner.state(general)[("m.room.power_levels", "")]["content"]
    status, body = owner.put_state(general, "m.room.power_levels", "", {**power, "users": {}})
    assert status == 403, body
    status, body = owner.put_state(general, "m.room.name", "", {"name": "改名"})
    assert status == 403, body


def test_server_info_names_the_community_limits(synapse: Synapse) -> None:
    status, info = synapse.request("GET", "/_usir/client/v1/server_info")
    assert status == 200, info
    assert info["limits"] == {
        "owned_communities": 10,
        "joined_communities": 200,
        "members": 5000,
        "channels": 30,
        "muted_members": 200,
        "max_file_bytes": 50 << 20,  # the max_upload_size of this Synapse, below our default
    }
    assert info["retention"] == {
        "community_days_default": 90,
        "community_days_min": 7,
        "community_days_max": 365,
        "dm_days": 3,
    }


def test_what_a_limit_on_joining_refuses_fails_with_its_code(
    tmp_path_factory: pytest.TempPathFactory,
) -> None:
    def refused(answer: tuple[int, Any]) -> tuple[str, int]:
        status, body = answer
        assert (status, body["errcode"]) == (403, "USIR_COMMUNITY_LIMIT_EXCEEDED"), body
        return body["limit"], body["max"]

    def join(user: User, space_id: str) -> tuple[int, Any]:
        return user.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})

    tunables = {"community.max_members": 2, "community.max_joined": 2}
    with running(tmp_path_factory.mktemp("synapse-limits"), tunables=tunables) as srv:
        owner, reader, late = (login(srv, name) for name in ("host", "reader", "late"))
        first, _ = create(owner)
        status, body = join(reader, first)
        assert status == 200, body
        assert refused(join(late, first)) == ("members", 2)
        invite = {"user_id": late.user_id}
        path = f"/_matrix/client/v3/rooms/{q(first)}/invite"
        assert refused(owner.call("POST", path, invite)) == ("members", 2)

        create(reader)  # the second community the reader is in
        third, _ = create(late)
        assert refused(join(reader, third)) == ("joined_communities", 2)
        body = {"v": 1, "name": "第三个", "join_mode": "open"}
        created = reader.call("POST", "/_usir/client/v1/communities", body)
        assert refused(created) == ("joined_communities", 2)
        assert module_errors(srv) == []


def test_synapse_takes_the_levels_of_a_channel_with_as_many_muted_as_fit(
    synapse: Synapse,
) -> None:
    """Every channel lists who is muted in one event, and Matrix allows an event 64 KiB:
    ``rules.LEVELS_BYTES`` leaves enough of them for the rest of it."""
    creator = login(synapse, "chair")
    status, body = creator.call("POST", "/_matrix/client/v3/createRoom", {"room_version": "12"})
    assert status == 200, body
    room_id = body["room_id"]
    now = int(time.time() * 1000)
    longest = [f"@{n:0{254 - len(SERVER_NAME) - 1}d}:{SERVER_NAME}" for n in range(300)]
    desired = rules.Desired(
        # Not the room's creator, whom power levels must not list.
        settings=ev.Settings(longest[0], "open", 90, True, "all"),
        mutes={user: ev.Mute(now + 3_600_000) for user in longest[1:]},
    )
    levels = plan.channel_power_levels(desired, "announcement", now)
    listed = len(levels["users"])
    assert 200 < listed < 300
    status, body = creator.put_state(room_id, "m.room.power_levels", "", levels)
    assert status == 200, body
    # Not much more would fit.
    levels["users"].update(dict.fromkeys(longest[: listed + 20], -1))
    status, body = creator.put_state(room_id, "m.room.power_levels", "", levels)
    assert (status, body["errcode"]) == (413, "M_TOO_LARGE")


def test_joins_and_messages_read_few_members(tmp_path_factory: pytest.TempPathFactory) -> None:
    """In a community of thousands, reading every member for each event takes most of the
    time (``common/room_state.py``, ``community/restricted_joins.py``)."""
    directory = tmp_path_factory.mktemp("synapse-reads")
    with running(directory, probes=("event_reads.EventReads",)) as srv:
        owner = login(srv, "owner")
        space_id, channels = create(owner)

        def enter(localpart: str) -> User:
            user = login(srv, localpart)
            status, body = user.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
            assert status == 200, body
            wait_for(
                f"{localpart} in every channel",
                lambda: True if set(channels.values()) <= user.joined_rooms() else None,
            )
            return user

        members = [enter(f"member{i}") for i in range(10)]
        text = srv.log.read_text(encoding="utf-8")
        reader = enter("reader")
        status, body = reader.send_text(channels["general"], "大家好")
        assert status == 200, body
        status, body = members[0].send_text(channels["general"], "欢迎")
        assert status == 200, body
        reads = logged(srv.log.read_text(encoding="utf-8").removeprefix(text))
        assert reads and max(reads) <= 3, reads


def test_the_preview_and_join_info_show_what_is_in_effect(synapse: Synapse) -> None:
    owner = login(synapse, "previewer")
    space_id, _ = create(owner, name="预览会", join_mode="approval")
    question = {"v": 1, "question": "你是怎么知道这个社群的？"}
    status, body = owner.put_state(space_id, f"{NS}.community.join_question", "", question)
    assert status == 200, body
    reader = login(synapse, "reader")

    def preview(server_name: str) -> tuple[int, dict]:
        query = urllib.parse.urlencode({"server_name": server_name, "space_id": space_id})
        status, answer = reader.call("GET", f"/_usir/client/v1/communities/preview?{query}")
        return status, dict(answer)

    def accepted() -> dict | None:
        status, answer = preview(SERVER_NAME)
        assert status == 200, answer
        return answer if "join_question" in answer else None

    shown = wait_for("the accepted join question", accepted)
    assert shown == {
        "v": 1,
        "name": "预览会",
        "member_count": 1,
        "max_members": 5000,
        "join_mode": "approval",
        "join_question": "你是怎么知道这个社群的？",
    }
    # Other servers' modules fetch the same without logging in.
    assert synapse.request("GET", f"/_usir/public/v1/join_info/{q(space_id)}") == (200, shown)
    status, missing = synapse.request("GET", f"/_usir/public/v1/join_info/{q('!nothing')}")
    assert (status, missing["errcode"]) == (404, "USIR_COMMUNITY_NOT_FOUND")
    # Synapse's federation client refuses addresses in ip_range_blocklist at once.
    status, answer = preview("127.0.0.1:9")
    assert (status, answer["errcode"]) == (502, "USIR_COMMUNITY_REMOTE_UNREACHABLE")
    status, answer = preview("not a server")
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def test_reachability_comes_from_a_probe_through_the_federation_client(synapse: Synapse) -> None:
    member = login(synapse, "prober")

    def reachability(server_name: str) -> tuple[int, dict]:
        path = f"/_usir/client/v1/servers/{q(server_name)}/reachability"
        status, answer = member.call("GET", path)
        return status, dict(answer)

    status, here = reachability(SERVER_NAME)
    assert (status, here["reachable"]) == (200, True), here
    # Synapse's federation client refuses addresses in ip_range_blocklist at once.
    status, there = reachability("127.0.0.1:9")
    assert status == 200, there
    assert there["reachable"] is False and "last_success_ts" not in there
    assert reachability("127.0.0.1:9") == (200, there)  # the same result for a minute
    status, answer = reachability("not a server")
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def sync(user: User, since: str | None, timeout_ms: int = 0) -> dict[str, Any]:
    path = f"/_matrix/client/v3/sync?timeout={timeout_ms}"
    if since is not None:
        path += f"&since={q(since)}"
    status, body = user.call("GET", path)
    assert status == 200, body
    return dict(body)


def test_a_message_waits_for_its_turn_and_no_longer(synapse: Synapse) -> None:
    """Something else that is under way and ends without an event of its own must not keep
    it from the others until the next event on this server (``community/held_back.py``)."""
    writer, reader = login(synapse, "writer"), login(synapse, "waiting")
    space_id, channels = create(writer)
    assert reader.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200
    room_id = channels["general"]
    wait_for("the reader in the channel", lambda: room_id in reader.joined_rooms() or None)
    since = sync(reader, None)["next_batch"]

    asked = time.monotonic()
    assert synapse.request("POST", queue_places.PATH, {"seconds": 2})[0] == 200
    assert writer.send_text(room_id, "轮到我了吗")[0] == 200
    received: list[str | None] = []
    while "轮到我了吗" not in received:
        # A sync that nobody wakes looks for news by itself when its time is up.
        body = sync(reader, since, timeout_ms=20_000)
        since = body["next_batch"]
        news = body.get("rooms", {}).get("join", {}).get(room_id, {})
        events = news.get("timeline", {}).get("events", [])
        received += [event["content"].get("body") for event in events]
    assert 2 <= time.monotonic() - asked < 10


def test_a_phone_that_was_off_learns_that_the_community_is_over(synapse: Synapse) -> None:
    owner, member = login(synapse, "founder"), login(synapse, "sleeper")
    space_id, channels = create(owner)
    rooms = {space_id, *channels.values()}
    assert member.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200
    wait_for("the member in every channel", lambda: rooms <= member.joined_rooms() or None)
    since = sync(member, None)["next_batch"]

    dissolved = {"v": 1, "dissolved_ts": int(time.time() * 1000)}
    assert owner.put_state(space_id, f"{NS}.community.dissolved", "", dissolved)[0] == 200
    wait_for(
        "everyone out of the space",
        lambda: space_id not in owner.joined_rooms() | member.joined_rooms() or None,
    )
    for user in (owner, member):
        assert user.send_text(channels["general"], "还有人吗")[0] == 403
    # Synapse 1.167 tells of a removal only as long as it has the room.
    left = sync(member, since)["rooms"]["leave"]
    assert set(left) == {space_id}
    events = left[space_id]["state"]["events"] + left[space_id]["timeline"]["events"]
    now = {(e["type"], e["state_key"]): e for e in events}
    assert now[(f"{NS}.community.dissolved", "")]["content"] == dissolved
    removal = now[("m.room.member", member.user_id)]
    assert (removal["content"]["membership"], removal["sender"]) == ("leave", SERVICE)
    # The space was open to everyone; nobody comes back into it.
    status, body = member.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    assert status == 403, body


class Inbox:
    """The to-device messages of one device, from incremental syncs."""

    def __init__(self, user: User) -> None:
        self.user = user
        self.since: str | None = None
        self.events: list[dict[str, Any]] = []

    def read(self) -> list[dict[str, Any]]:
        body = sync(self.user, self.since)
        self.since = body["next_batch"]
        self.events += body.get("to_device", {}).get("events", [])
        return self.events

    def closed(self, count: int) -> list[dict[str, Any]]:
        def enough() -> list[dict[str, Any]] | None:
            found = [e for e in self.read() if e["type"] == f"{NS}.community.application_closed"]
            return found if len(found) >= count else None

        return wait_for(f"{count} application_closed messages", enough)


def test_refused_banned_and_dissolved_applications_are_told_to_the_applicant(
    synapse: Synapse,
) -> None:
    owner = login(synapse, "gatekeeper")
    space_id, _ = create(owner, name="审核会", join_mode="approval")
    applicant, other = login(synapse, "hopeful"), login(synapse, "patient")
    inbox, other_inbox = Inbox(applicant), Inbox(other)
    knock = f"/_matrix/client/v3/knock/{q(space_id)}"

    def membership_event(user: User) -> dict[str, Any]:
        return owner.state(space_id)[("m.room.member", user.user_id)]

    # Let in, and withdrawn: nothing to tell.
    assert other.call("POST", knock, {"reason": "答案"})[0] == 200
    invite = {"user_id": other.user_id}
    assert owner.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/invite", invite)[0] == 200
    assert applicant.call("POST", knock, {"reason": "我喜欢读书"})[0] == 200
    assert applicant.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/leave", {})[0] == 200
    # Refused with a reason, then banned on applying again.
    assert applicant.call("POST", knock, {"reason": "我喜欢读书"})[0] == 200
    kick = {"user_id": applicant.user_id, "reason": "名额已满"}
    assert owner.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/kick", kick)[0] == 200
    refused = membership_event(applicant)
    assert applicant.call("POST", knock, {"reason": "再试一次"})[0] == 200
    ban = {"user_id": applicant.user_id}
    assert owner.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/ban", ban)[0] == 200
    banned = membership_event(applicant)
    community = {"server_name": SERVER_NAME, "space_id": space_id}
    messages = inbox.closed(2)
    assert all(m["sender"] == SERVICE for m in messages)
    assert [m["content"] for m in messages] == [
        {
            "v": 1,
            "community": community,
            "outcome": "refused",
            "event_id": refused["event_id"],
            "ts": refused["origin_server_ts"],
            "reason": "名额已满",
        },
        {
            "v": 1,
            "community": community,
            "outcome": "banned",
            "event_id": banned["event_id"],
            "ts": banned["origin_server_ts"],
        },
    ]
    # Nothing for the withdrawal (the two above are all) nor for the one let in.
    assert [e for e in other_inbox.read() if e["type"].startswith(f"{NS}.community.")] == []
    # Dissolved while waiting: the reconciler takes the applicant out like the members.
    later, _ = create(owner, name="解散会", join_mode="approval")
    waiting = login(synapse, "waiting")
    assert waiting.call("POST", f"/_matrix/client/v3/knock/{q(later)}", {})[0] == 200
    dissolved = {"v": 1, "dissolved_ts": int(time.time() * 1000)}
    assert owner.put_state(later, f"{NS}.community.dissolved", "", dissolved)[0] == 200
    [message] = Inbox(waiting).closed(1)
    assert message["sender"] == SERVICE
    assert message["content"]["community"] == {"server_name": SERVER_NAME, "space_id": later}
    assert message["content"]["outcome"] == "dissolved"
    assert "reason" not in message["content"]


def test_the_answer_of_an_applicant_is_gone_once_the_application_is_over(
    synapse: Synapse,
) -> None:
    owner = login(synapse, "questioner")
    space_id, _ = create(owner, name="问答会", join_mode="approval")
    room = f"/_matrix/client/v3/rooms/{q(space_id)}"
    knock = f"/_matrix/client/v3/knock/{q(space_id)}"

    def lets_in(user: User) -> None:
        assert owner.call("POST", f"{room}/invite", {"user_id": user.user_id})[0] == 200
        assert user.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200

    member = login(synapse, "bystander")
    lets_in(member)

    def everything(user: User) -> str:
        """All that somebody in the space can see of it."""
        paths = ("state", "members", "messages?dir=b&limit=100")
        answers = [user.call("GET", f"{room}/{path}") for path in paths]
        assert all(status == 200 for status, _ in answers), answers
        return repr([body for _, body in answers])

    def gone(answer: str) -> None:
        for user in (owner, member):
            wait_for("an answer to go", lambda user=user: answer not in everything(user) or None)

    applicant = login(synapse, "outspoken")
    ends = {"我是老张的同学": "kick", "我写错了": "knock", "我是老李的同学": "ban"}
    for answer, end in ends.items():
        assert applicant.call("POST", knock, {"reason": answer})[0] == 200
        assert answer in everything(member)
        time.sleep(1)  # the reconciler looks at the application
        assert answer in everything(member)
        if end == "knock":
            assert applicant.call("POST", knock, {"reason": "老张让我来的"})[0] == 200
        else:
            assert owner.call("POST", f"{room}/{end}", {"user_id": applicant.user_id})[0] == 200
        assert answer in everything(member)  # with what came after it, and in memory now
        gone(answer)
    # Whoever comes in later finds that somebody applied, and no more.
    newcomer = login(synapse, "latecomer")
    assert newcomer.call("POST", knock, {"reason": "我也来听听"})[0] == 200
    lets_in(newcomer)
    gone("我也来听听")
    timeline = sync(newcomer, None)["rooms"]["join"][space_id]["timeline"]["events"]
    assert not any("reason" in event["unsigned"].get("prev_content", {}) for event in timeline)
    status, body = newcomer.call("GET", f"{room}/messages?dir=b&limit=100")
    assert status == 200, body
    knocks = [
        event["content"]
        for event in body["chunk"]
        if event["type"] == "m.room.member" and event["content"]["membership"] == "knock"
    ]
    assert knocks == [{"membership": "knock"}] * 5


def test_the_log_holds_no_message_text_and_no_module_errors(synapse: Synapse) -> None:
    text = synapse.log.read_text(encoding="utf-8", errors="replace")
    assert "大家好" not in text
    assert "同学" not in text
    assert "还能说话吗" not in text
    errors = module_errors(synapse)
    assert not errors, errors
