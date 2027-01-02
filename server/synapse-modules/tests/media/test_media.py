# SPDX-License-Identifier: AGPL-3.0-only
"""File claims, the four limits, the upload callbacks and expiry, on the simulated
servers of ``wp2_fakes`` with compressed days and small limits."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import Codes
from synapse.logging.context import (
    SENTINEL_CONTEXT,
    LoggingContext,
    current_context,
    make_deferred_yieldable,
)
from synapse.module_api import NOT_SPAM
from synapse.module_api.errors import SynapseError
from twisted.internet.defer import Deferred
from wp2_fakes import CLIENT, Server, start_server

from usir_synapse.common import constants
from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import FakeRequest, resolve, started
from usir_synapse.common.usage import refuse
from usir_synapse.community import events as ev
from usir_synapse.media import Media
from usir_synapse.media.claims import _UserLocks
from usir_synapse.media.expiry import ExpiryStats
from usir_synapse.media.store import Usage

DAY = 1000
HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
ANN = f"@ann:{HS1}"
BOB = f"@bob:{HS1}"
CAT = f"@cat:{HS2}"
LIMITS = {
    "media.max_file_bytes": 1000,
    "media.community_bytes": 3000,
    "media.member_bytes": 2000,
    "media.account_bytes": 5000,
    "media.claim_ttl_s": 60,
    "media.system_max_file_bytes": 100,
    "media.system_daily_bytes": 150,
    "media.system_days": 30,
}


def start(server_name: str = HS1, **tunables: Any) -> Server:
    defaults = {"retention.day_ms": DAY, "common.messages_per_minute": 0, **LIMITS}
    return start_server(
        server_name,
        subpackages=("community", "retention", "media"),
        **{**defaults, **tunables},
    )


def media(server: Server) -> Media:
    part: Media = server.part("media")
    return part


class Community:
    """A community of ann on hs1 with bob as a member."""

    def __init__(self, server: Server) -> None:
        self.server = server
        self.space = server.create_community("ann")
        self.tokens = {ANN: server.api.login("ann"), BOB: server.api.login("bob")}
        resolve(server.api.update_room_membership(BOB, BOB, self.space, "join"))
        server.settle()
        self.rooms = {}
        for room_id, space in server.community.reconciler.channel_spaces.items():
            if space == self.space:
                self.rooms[resolve(server.module.ctx.rooms.classify(room_id)).channel_key] = room_id
        self.serial = 0

    def reserve(self, user_id: str) -> str:
        self.serial += 1
        media_id = f"m{self.serial}"
        self.server.api.add_media(media_id, user_id=user_id, media_length=None)
        return media_id

    def declare(
        self, user_id: str, media_id: str, size: int, *, kind: str = "community", **fields: Any
    ) -> dict[str, Any]:
        body: dict[str, Any] = {"v": 1, "mxc_uri": f"mxc://{HS1}/{media_id}", "kind": kind}
        body["size"] = size
        if kind in ("community", "member"):
            body["community"] = {"space_id": self.space}
        if kind == "community":
            if "channel_key" not in fields:
                fields["channel_key"] = "general"
            if fields["channel_key"] is None:
                del fields["channel_key"]
        body.update(fields)
        status, answer = self.server.post("/media/declare", body, self.tokens[user_id])
        assert status == 200, answer
        return answer

    def refused(self, user_id: str, media_id: str, size: int, **fields: Any) -> SynapseError:
        with pytest.raises(SynapseError) as raised:
            self.declare(user_id, media_id, size, **fields)
        return raised.value

    def call(self, method: str, path: str, user_id: str, **query: str) -> dict[str, Any]:
        request = FakeRequest(method, CLIENT + path, query=query, access_token=self.tokens[user_id])
        status, answer = resolve(self.server.module.ctx.router.dispatch(Group.CLIENT, request))
        assert status == 200, answer
        return answer  # type: ignore[no-any-return]

    def post(self, path: str, user_id: str, **body: Any) -> dict[str, Any]:
        status, answer = self.server.post(path, {"v": 1, **body}, self.tokens[user_id])
        assert status == 200, answer
        return answer

    def send_file(self, user_id: str, room_id: str, media_id: str) -> str:
        """The message the app sends a file with in an open community; its event ID."""
        content = {"msgtype": "m.file", "body": "a.bin", "url": f"mxc://{HS1}/{media_id}"}
        event = {"type": "m.room.message", "room_id": room_id, "sender": user_id}
        api = self.server.api
        sent = resolve(api.create_and_send_event_into_room({**event, "content": content}))
        return str(sent.event_id)

    def confirm(self, user_id: str, claim_id: str, room_id: str, event_id: str) -> dict[str, Any]:
        return self.post(
            "/media/confirm", user_id, claim_id=claim_id, room_id=room_id, event_id=event_id
        )

    def show(self, user_id: str, room_id: str, url: str | None) -> str:
        """The app writes the name and picture of the member in one room; the event's ID."""
        content = {"displayname": "书虫", **({"avatar_url": url} if url is not None else {})}
        api = self.server.api
        sent = resolve(api.update_room_membership(user_id, user_id, room_id, "join", content))
        return str(sent.event_id)

    def own_picture(self, user_id: str, tmp_path: Path) -> File:
        """A picture of 100 bytes that the member shows in this community only."""
        media_id = self.reserve(user_id)
        claim_id = self.declare(user_id, media_id, 100, kind="member")["claim_id"]
        assert upload(self.server, user_id, media_id, 100, tmp_path) is NOT_SPAM
        event_id = self.show(user_id, self.space, f"mxc://{HS1}/{media_id}")
        self.confirm(user_id, claim_id, self.space, event_id)
        return File(media_id, claim_id, self.space, event_id)

    def profile_picture(self, user_id: str, tmp_path: Path) -> str:
        """A picture of 100 bytes in the account's profile; its media ID."""
        media_id = self.reserve(user_id)
        claim_id = self.declare(user_id, media_id, 100, kind="profile")["claim_id"]
        assert upload(self.server, user_id, media_id, 100, tmp_path) is NOT_SPAM
        self.server.api.profiles[user_id] = {"avatar_url": f"mxc://{HS1}/{media_id}"}
        self.post("/media/confirm", user_id, claim_id=claim_id)
        return media_id

    def post_file(self, user_id: str, tmp_path: Path, *, channel_key: str = "files") -> File:
        """A file of 100 bytes declared, uploaded, sent and confirmed."""
        media_id, room_id = self.reserve(user_id), self.rooms[channel_key]
        claim_id = self.declare(user_id, media_id, 100, channel_key=channel_key)["claim_id"]
        assert upload(self.server, user_id, media_id, 100, tmp_path) is NOT_SPAM
        event_id = self.send_file(user_id, room_id, media_id)
        self.confirm(user_id, claim_id, room_id, event_id)
        return File(media_id, claim_id, room_id, event_id)

    def member(self, name: str, *, admin: bool = False) -> str:
        """Another account of this server in the community."""
        user_id = f"@{name}:{HS1}"
        self.tokens[user_id] = self.server.api.login(name)
        resolve(self.server.api.update_room_membership(user_id, user_id, self.space, "join"))
        if admin:
            roles = {"type": ev.ROLES, "room_id": self.space, "sender": ANN, "state_key": ""}
            content = {"v": 1, "admins": [user_id]}
            event = {**roles, "content": content}
            resolve(self.server.api.create_and_send_event_into_room(event))
        self.server.settle()
        return user_id


@dataclass(frozen=True)
class File:
    media_id: str
    claim_id: str
    room_id: str
    event_id: str


def upload(server: Server, user_id: str, media_id: str, size: int, tmp_path: Path) -> Any:
    """Synapse's two upload callbacks; a refused file is deleted, as Synapse does."""
    [allowed] = server.api.module_callbacks["is_user_allowed_to_upload_media_of_size"]
    if not resolve(allowed(user_id, size)):
        return "413"
    path = tmp_path / media_id
    path.write_bytes(b"x" * size)
    [check] = server.api.module_callbacks["check_media_file_for_spam"]
    info = SimpleNamespace(server_name=None, file_id=media_id, thumbnail=None, url_cache=False)
    result = resolve(check(SimpleNamespace(path=str(path)), info))
    key = (server.api.server_name, media_id)
    if result is NOT_SPAM:
        entry = server.api.media.get(key) or server.api.add_media(media_id, user_id=user_id)
        entry.media_length = size
    else:
        server.api.media.pop(key, None)
    return result


def claim_of(server: Server, media_id: str) -> Any:
    return resolve(media(server).store.claim_for_media(media_id))


def usage(c: Community, user_id: str) -> tuple[int, int]:
    answer = c.call("GET", "/media/usage", user_id, space_id=c.space)
    return answer["account"]["used_bytes"], answer["community"]["used_bytes"]


@pytest.fixture
def community() -> Community:
    return Community(start())


# -- declare, upload, confirm ---------------------------------------------------------


def test_a_file_is_declared_uploaded_and_confirmed(community: Community, tmp_path: Path) -> None:
    c = community
    media_id = c.reserve(BOB)
    now = c.server.api.clock.now_ms
    answer = c.declare(BOB, media_id, 500)
    assert answer["expires_ts"] == now + 60_000
    assert usage(c, BOB) == (500, 500)
    assert upload(c.server, BOB, media_id, 500, tmp_path) is NOT_SPAM
    claim = claim_of(c.server, media_id)
    assert (claim.state, claim.category, claim.channel_room_id) == (
        "uploaded",
        "chat",
        c.rooms["general"],
    )
    sent = c.send_file(BOB, c.rooms["general"], media_id)
    c.confirm(BOB, answer["claim_id"], c.rooms["general"], sent)
    confirmed = claim_of(c.server, media_id)
    assert (confirmed.state, confirmed.event_id) == ("confirmed", sent)
    # Declaring again with the same content answers with the same claim.
    assert c.declare(BOB, media_id, 500)["claim_id"] == answer["claim_id"]


def test_the_confirming_event_must_be_the_one_the_file_was_sent_with(
    community: Community, tmp_path: Path
) -> None:
    c = community
    media_id, other = c.reserve(BOB), c.reserve(BOB)
    claim = c.declare(BOB, media_id, 100)["claim_id"]
    upload(c.server, BOB, media_id, 100, tmp_path)
    general, files = c.rooms["general"], c.rooms["files"]
    text = resolve(
        c.server.api.create_and_send_event_into_room(
            {
                "type": "m.room.message",
                "room_id": general,
                "sender": BOB,
                "content": {"msgtype": "m.text", "body": "看这个"},
            }
        )
    ).event_id
    deleted = c.send_file(BOB, general, media_id)
    c.server.api.events[deleted]["unsigned"]["redacted_because"] = {"type": "m.room.redaction"}
    for room_id, event_id in (
        (general, "$nothing"),  # no such event
        (files, c.send_file(BOB, files, media_id)),  # not the claim's channel
        (general, c.send_file(ANN, general, media_id)),  # someone else's message
        (general, text),  # a message without the file
        (general, c.send_file(BOB, general, other)),  # another file
        (general, deleted),
    ):
        with pytest.raises(SynapseError) as raised:
            c.confirm(BOB, claim, room_id, event_id)
        assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)
    assert claim_of(c.server, media_id).state == "uploaded"
    # An encrypted message cannot be read: being there, from the uploader, is enough.
    encrypted = c.server.api.message(BOB, general).event_id
    c.confirm(BOB, claim, general, encrypted)
    assert claim_of(c.server, media_id).state == "confirmed"


def test_a_claim_is_confirmed_by_its_own_account_once_the_file_is_there_and_in_time(
    community: Community, tmp_path: Path
) -> None:
    c = community
    general = c.rooms["general"]

    def refused(user_id: str, claim_id: str, event_id: str) -> tuple[int, str]:
        with pytest.raises(SynapseError) as raised:
            c.confirm(user_id, claim_id, general, event_id)
        return raised.value.code, raised.value.errcode

    media_id = c.reserve(BOB)
    claim_id = c.declare(BOB, media_id, 100)["claim_id"]
    sent, by_ann = (c.send_file(user, general, media_id) for user in (BOB, ANN))
    assert refused(BOB, claim_id, sent) == (404, "USIR_MEDIA_CLAIM_NOT_FOUND")  # no file yet
    upload(c.server, BOB, media_id, 100, tmp_path)
    assert refused(ANN, claim_id, by_ann) == (404, "USIR_MEDIA_CLAIM_NOT_FOUND")
    assert refused(BOB, "c" + claim_id[1:-1] + "-", sent) == (404, "USIR_MEDIA_CLAIM_NOT_FOUND")
    for _ in range(2):  # the answer to the first may have got lost
        assert c.confirm(BOB, claim_id, general, sent) == {"v": 1}
    assert claim_of(c.server, media_id).event_id == sent
    late = c.reserve(BOB)
    claim_id = c.declare(BOB, late, 100)["claim_id"]
    upload(c.server, BOB, late, 100, tmp_path)
    c.server.api.clock.advance(60_000)
    code = refused(BOB, claim_id, c.send_file(BOB, general, late))
    assert code == (410, "USIR_MEDIA_CLAIM_EXPIRED")


def test_a_community_picture_is_confirmed_by_the_spaces_avatar(
    community: Community, tmp_path: Path
) -> None:
    c = community
    media_id = c.reserve(ANN)
    claim = c.declare(ANN, media_id, 100, channel_key=None)["claim_id"]
    upload(c.server, ANN, media_id, 100, tmp_path)

    def set_avatar(url: str) -> str:
        event = {"type": "m.room.avatar", "room_id": c.space, "sender": ANN, "state_key": ""}
        sent = resolve(
            c.server.api.create_and_send_event_into_room({**event, "content": {"url": url}})
        )
        return str(sent.event_id)

    renamed = resolve(
        c.server.api.create_and_send_event_into_room(
            {
                "type": "m.room.name",
                "room_id": c.space,
                "sender": ANN,
                "state_key": "",
                "content": {"name": "读书会"},
            }
        )
    ).event_id
    for event_id in (renamed, set_avatar(f"mxc://{HS1}/another")):
        with pytest.raises(SynapseError) as raised:
            c.confirm(ANN, claim, c.space, event_id)
        assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)
    c.confirm(ANN, claim, c.space, set_avatar(f"mxc://{HS1}/{media_id}"))
    assert claim_of(c.server, media_id).state == "confirmed"


def test_a_members_picture_is_confirmed_by_their_member_event_in_the_space(
    community: Community, tmp_path: Path
) -> None:
    c = community
    picture, other = c.reserve(ANN), c.reserve(ANN)
    claim = c.declare(ANN, picture, 100, kind="member")["claim_id"]
    upload(c.server, ANN, picture, 100, tmp_path)
    url = f"mxc://{HS1}/{picture}"
    named = {"type": "m.room.name", "room_id": c.space, "sender": ANN, "state_key": ""}
    content = {"name": "读书会", "membership": "join", "avatar_url": url}
    api = c.server.api
    renamed = resolve(api.create_and_send_event_into_room({**named, "content": content})).event_id
    general = c.rooms["general"]
    for room_id, event_id in (
        (c.space, renamed),  # not a member event
        (c.space, c.show(BOB, c.space, url)),  # somebody else's
        (c.space, c.show(ANN, c.space, None)),  # without a picture
        (c.space, c.show(ANN, c.space, f"mxc://{HS1}/{other}")),  # with another one
        (general, c.show(ANN, general, url)),  # in a channel
    ):
        with pytest.raises(SynapseError) as raised:
            c.confirm(ANN, claim, room_id, event_id)
        assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)
    shown = c.show(ANN, c.space, url)
    c.show(ANN, c.space, None)  # the profile changed: Synapse writes it over the picture
    c.confirm(ANN, claim, c.space, shown)
    confirmed = claim_of(c.server, picture)
    assert (confirmed.state, confirmed.event_id) == ("confirmed", shown)


def test_a_profile_picture_is_confirmed_by_the_profile(
    community: Community, tmp_path: Path
) -> None:
    c = community
    media_id = c.reserve(BOB)
    claim = c.declare(BOB, media_id, 100, kind="profile")["claim_id"]
    upload(c.server, BOB, media_id, 100, tmp_path)
    with pytest.raises(SynapseError) as raised:
        c.post("/media/confirm", BOB, claim_id=claim)
    assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)
    c.server.api.profiles[BOB] = {"avatar_url": f"mxc://{HS1}/{media_id}"}
    c.post("/media/confirm", BOB, claim_id=claim)
    confirmed = claim_of(c.server, media_id)
    assert (confirmed.state, confirmed.event_id) == ("confirmed", None)
    # Other claims still need their room and event.
    chat = c.reserve(BOB)
    chat_claim = c.declare(BOB, chat, 100)["claim_id"]
    upload(c.server, BOB, chat, 100, tmp_path)
    with pytest.raises(SynapseError) as raised:
        c.post("/media/confirm", BOB, claim_id=chat_claim)
    assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)


def test_the_address_must_be_this_accounts_reservation_without_a_file(
    community: Community, tmp_path: Path
) -> None:
    c = community
    assert c.refused(BOB, "unknown", 10).errcode == "USIR_MEDIA_ADDRESS_INVALID"
    anns = c.reserve(ANN)
    assert c.refused(BOB, anns, 10).errcode == "USIR_MEDIA_ADDRESS_INVALID"
    uploaded = c.reserve(BOB)
    c.server.api.media[(HS1, uploaded)].media_length = 10
    assert c.refused(BOB, uploaded, 10).errcode == "USIR_MEDIA_ADDRESS_INVALID"
    elsewhere = c.refused(BOB, "x", 10, mxc_uri=f"mxc://{HS2}/x")
    assert elsewhere.errcode == "USIR_MEDIA_ADDRESS_INVALID"
    mine = c.reserve(BOB)
    c.declare(BOB, mine, 10)
    assert c.refused(BOB, mine, 11).errcode == "USIR_MEDIA_ADDRESS_INVALID"
    assert c.refused(BOB, mine, 10, channel_key="files").errcode == "USIR_MEDIA_ADDRESS_INVALID"
    assert c.refused(BOB, mine, 10, kind="member").errcode == "USIR_MEDIA_ADDRESS_INVALID"


@pytest.mark.parametrize(
    "fields",
    [
        {"v": 0},
        {"mxc_uri": None},
        {"mxc_uri": f"mxc://{HS1}/m1\n"},
        {"size": 0},
        {"size": True},
        {"media_type": "x" * 256},
        {"kind": "system"},
        {"kind": "dm", "community": {"space_id": "!s"}},
        {"kind": "member"},  # with a channel_key
        {"community": None},
        {"community": {"space_id": "!s\n"}},
        {"channel_key": "General"},
        {"channel_key": "general\n"},
    ],
)
def test_malformed_declarations_get_400(community: Community, fields: dict[str, Any]) -> None:
    body = {
        "v": 1,
        "mxc_uri": f"mxc://{HS1}/{community.reserve(ANN)}",
        "kind": "community",
        "community": {"space_id": community.space},
        "channel_key": "general",
        "size": 100,
    }
    post = community.server.post
    assert post("/media/declare", body, community.tokens[ANN])[0] == 200
    with pytest.raises(SynapseError) as raised:
        post("/media/declare", {**body, **fields}, community.tokens[ANN])
    assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)


def test_a_declaration_names_the_community_if_its_kind_has_one(community: Community) -> None:
    c = community
    body = {"v": 1, "mxc_uri": f"mxc://{HS1}/{c.reserve(BOB)}", "size": 100}
    where = {"community": {"space_id": c.space}}
    for fields in (
        {"kind": "community"},
        {"kind": "member"},
        {"kind": "dm", **where},
        {"kind": "profile", **where},
        {"kind": "profile", "channel_key": "general"},
    ):
        with pytest.raises(SynapseError) as raised:
            c.server.post("/media/declare", {**body, **fields}, c.tokens[BOB])
        assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)
    assert claim_of(c.server, "m1") is None


def test_the_usage_check_is_asked_before_a_file_is_declared(community: Community) -> None:
    class Refuses:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            assert (user_id, action, params) == (BOB, "media.upload", {"bytes": 100})
            refuse(action)

    community.server.module.ctx.usage.install(Refuses(), owner="test")  # type: ignore[arg-type]
    error = community.refused(BOB, community.reserve(BOB), 100)
    assert (error.code, error.errcode) == (403, "USIR_USAGE_LIMIT_EXCEEDED")


def test_the_four_limits(community: Community) -> None:
    c = community
    too_large = c.refused(BOB, c.reserve(BOB), 1001)
    assert (too_large.errcode, too_large.params) == ("USIR_MEDIA_TOO_LARGE", {"max_bytes": 1000})
    c.declare(BOB, c.reserve(BOB), 900)
    c.declare(BOB, c.reserve(BOB), 900)
    member = c.refused(BOB, c.reserve(BOB), 900)
    assert member.errcode == "USIR_MEDIA_QUOTA_EXCEEDED"
    assert member.params == {"scope": "member", "limit_bytes": 2000, "used_bytes": 1800}
    c.declare(ANN, c.reserve(ANN), 1000)
    community_full = c.refused(ANN, c.reserve(ANN), 300)
    assert community_full.params == {"scope": "community", "limit_bytes": 3000, "used_bytes": 2800}
    for _ in range(3):  # DM files count for the account only
        c.declare(BOB, c.reserve(BOB), 1000, kind="dm")
    account = c.refused(BOB, c.reserve(BOB), 300, kind="dm")
    assert account.params == {"scope": "account", "limit_bytes": 5000, "used_bytes": 4800}
    assert usage(c, BOB) == (4800, 2800)


def test_a_new_account_has_less_space_in_all_but_as_much_in_a_community(
    community: Community,
) -> None:
    class LowTier:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            return None

        async def scale(self, user_id: str, limit: int) -> int:
            return limit // 5

    c = community
    c.server.module.ctx.usage.install(LowTier(), owner="test")
    c.declare(BOB, c.reserve(BOB), 900)  # more than a fifth of the member's 2000
    account = c.refused(BOB, c.reserve(BOB), 200)
    assert account.params == {"scope": "account", "limit_bytes": 1000, "used_bytes": 900}


def test_only_who_may_post_there_declares(community: Community) -> None:
    c = community
    c.declare(ANN, c.reserve(ANN), 10, channel_key="announcements")
    refused = c.refused(BOB, c.reserve(BOB), 10, channel_key="announcements")
    assert refused.errcode == "USIR_MEDIA_NOT_ALLOWED"
    c.declare(ANN, c.reserve(ANN), 10, channel_key=None)  # the community's picture
    assert c.refused(BOB, c.reserve(BOB), 10, channel_key=None).errcode == "USIR_MEDIA_NOT_ALLOWED"
    c.declare(BOB, c.reserve(BOB), 10, channel_key="files")
    assert c.refused(BOB, c.reserve(BOB), 10, channel_key="nope").errcode == (
        "USIR_MEDIA_NOT_ALLOWED"
    )
    c.tokens[f"@dan:{HS1}"] = c.server.api.login("dan")
    refused = c.refused(f"@dan:{HS1}", c.reserve(f"@dan:{HS1}"), 10)
    assert refused.errcode == "USIR_MEDIA_NOT_ALLOWED"  # not a member


def test_whoever_is_in_the_community_may_have_a_picture_there(community: Community) -> None:
    c = community
    c.declare(ANN, c.reserve(ANN), 10, kind="member")
    api = c.server.api
    mute = {"type": ev.MUTE, "sender": ANN, "state_key": ev.mute_state_key(BOB)}
    until = {"v": 1, "until_ts": api.clock.now_ms + 3_600_000}
    resolve(api.create_and_send_event_into_room({**mute, "room_id": c.space, "content": until}))
    c.server.settle()
    assert c.refused(BOB, c.reserve(BOB), 10).errcode == "USIR_MEDIA_NOT_ALLOWED"
    c.declare(BOB, c.reserve(BOB), 10, kind="member")
    assert usage(c, BOB) == (10, 20)
    dan = f"@dan:{HS1}"
    c.tokens[dan] = api.login("dan")
    assert c.refused(dan, c.reserve(dan), 10, kind="member").errcode == "USIR_MEDIA_NOT_ALLOWED"
    channel = {"space_id": c.rooms["general"]}
    refused = c.refused(BOB, c.reserve(BOB), 10, kind="member", community=channel)
    assert refused.errcode == "USIR_MEDIA_NOT_ALLOWED"  # in it, but not a community
    resolve(api.update_room_membership(BOB, BOB, c.space, "leave"))
    assert c.refused(BOB, c.reserve(BOB), 10, kind="member").errcode == "USIR_MEDIA_NOT_ALLOWED"


def test_declarations_that_waited_go_on_in_their_own_log_context() -> None:
    """Otherwise the lines that Synapse logs from then on do not say to which request
    they belong."""
    locks, database = _UserLocks(), [Deferred[None](), Deferred[None]()]
    went_on: list[bool] = []

    async def request(number: int) -> None:
        async def declares() -> None:
            await make_deferred_yieldable(database[number])

        with LoggingContext(name=str(number), server_name=HS1) as own:
            await locks.run(BOB, declares)
            went_on.append(current_context() is own)

    requests = [started(request(number)) for number in range(2)]
    for number, stored in enumerate(database):
        stored.callback(None)
        assert requests[number].called
        assert went_on == [True] * (number + 1)
        assert current_context() is SENTINEL_CONTEXT


def test_uploads_must_match_their_declaration(community: Community, tmp_path: Path) -> None:
    c = community
    media_id = c.reserve(BOB)
    c.declare(BOB, media_id, 500)
    # Synapse asks about the size first: an open claim of that size lets it through.
    assert upload(c.server, BOB, media_id, 400, tmp_path) == "413"
    other = c.reserve(BOB)
    c.declare(BOB, other, 400)
    assert upload(c.server, BOB, media_id, 400, tmp_path) is Codes.FORBIDDEN
    assert claim_of(c.server, media_id).state == "declared"
    assert upload(c.server, BOB, media_id, 500, tmp_path) is NOT_SPAM
    # Once only: Synapse refuses a second upload to an address anyway, the module too.
    assert upload(c.server, BOB, media_id, 500, tmp_path) == "413"
    c.declare(BOB, c.reserve(BOB), 500)
    assert upload(c.server, BOB, media_id, 500, tmp_path) is Codes.FORBIDDEN


def test_uploads_without_a_declaration_are_the_system_category(
    community: Community, tmp_path: Path
) -> None:
    c = community
    assert upload(c.server, BOB, "s1", 101, tmp_path) == "413"
    assert upload(c.server, BOB, "s1", 60, tmp_path) is NOT_SPAM
    assert upload(c.server, BOB, "s2", 60, tmp_path) is NOT_SPAM
    assert upload(c.server, BOB, "s3", 60, tmp_path) == "413"  # 150 bytes a day
    c.server.api.clock.advance(DAY)
    assert upload(c.server, BOB, "s3", 60, tmp_path) is NOT_SPAM
    # Let through on a declaration's size, an undeclared file still has the system maximum.
    c.declare(BOB, c.reserve(BOB), 500)
    assert upload(c.server, BOB, "s4", 500, tmp_path) is Codes.FORBIDDEN
    assert resolve(media(c.server).store.system_files_before(c.server.api.clock.now_ms, 10)) == [
        "s1",
        "s2",
        "s3",
    ]


# -- release, usage, list --------------------------------------------------------------


def test_files_are_released_by_their_uploader_or_the_communitys_admins(
    community: Community, tmp_path: Path
) -> None:
    c = community
    first, second = c.reserve(BOB), c.reserve(BOB)
    claims = [c.declare(BOB, m, 100)["claim_id"] for m in (first, second)]
    upload(c.server, BOB, first, 100, tmp_path)
    c.tokens[f"@dan:{HS1}"] = c.server.api.login("dan")
    with pytest.raises(SynapseError) as raised:
        c.post("/media/release", f"@dan:{HS1}", claim_id=claims[0])
    assert raised.value.errcode == "USIR_MEDIA_CLAIM_NOT_FOUND"
    c.post("/media/release", ANN, claim_id=claims[0])  # the owner
    assert (HS1, first) not in c.server.api.media
    c.post("/media/release", BOB, claim_id=claims[1])
    assert (HS1, second) in c.server.api.media  # never uploaded: nothing to delete
    assert usage(c, BOB) == (0, 0)


def test_a_suspended_owner_deletes_only_files_of_their_own(community: Community) -> None:
    c = community
    of_bob, own = (c.declare(user, c.reserve(user), 100)["claim_id"] for user in (BOB, ANN))

    class Suspended:  # as ``governance`` refuses a suspended account whatever is asked
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            raise SynapseError(403, "suspended", Codes.USER_ACCOUNT_SUSPENDED)

    c.server.module.ctx.usage.install(Suspended(), owner="test")  # type: ignore[arg-type]
    with pytest.raises(SynapseError) as raised:
        c.post("/media/release", ANN, claim_id=of_bob)
    assert (raised.value.code, raised.value.errcode) == (403, "M_USER_SUSPENDED")
    c.post("/media/release", ANN, claim_id=own)
    assert usage(c, BOB) == (100, 100)


def test_nobody_deletes_the_files_of_others_from_a_frozen_community(
    community: Community, tmp_path: Path
) -> None:
    c = community
    admin = c.member("eve", admin=True)
    posted, own = c.post_file(BOB, tmp_path), c.post_file(BOB, tmp_path)
    hooks = c.server.module.ctx.hooks
    ends = c.server.api.clock.now_ms + 7 * 86_400_000
    resolve(hooks.freeze_community(c.space, ends))
    c.server.settle()
    for someone in (ANN, admin):
        with pytest.raises(SynapseError) as raised:
            c.post("/media/release", someone, claim_id=posted.claim_id)
        assert (raised.value.code, raised.value.errcode) == (403, "M_FORBIDDEN")
        assert len(c.call("GET", "/media/list", someone, space_id=c.space)["files"]) == 2
    for fields in ({"channel_key": "files"}, {"kind": "member"}):
        refused = c.refused(BOB, c.reserve(BOB), 100, **fields)
        assert refused.errcode == "USIR_MEDIA_NOT_ALLOWED"
    c.post("/media/release", BOB, claim_id=own.claim_id)  # it was theirs
    assert (HS1, posted.media_id) in c.server.api.media
    resolve(hooks.unfreeze_community(c.space))
    c.server.settle()
    c.declare(BOB, c.reserve(BOB), 100, kind="member")
    c.post("/media/release", admin, claim_id=posted.claim_id)
    assert (HS1, posted.media_id) not in c.server.api.media


def test_a_full_community_takes_files_again_once_the_owner_deletes_one(
    community: Community, tmp_path: Path
) -> None:
    c = community
    old = c.reserve(BOB)
    claim = c.declare(BOB, old, 1000, channel_key="files")["claim_id"]
    upload(c.server, BOB, old, 1000, tmp_path)
    c.declare(ANN, c.reserve(ANN), 1000)
    c.declare(ANN, c.reserve(ANN), 1000)
    full = c.refused(BOB, c.reserve(BOB), 500)
    assert full.params == {"scope": "community", "limit_bytes": 3000, "used_bytes": 3000}
    c.post("/media/release", ANN, claim_id=claim)  # the owner deletes an old group file
    assert (HS1, old) not in c.server.api.media
    c.declare(BOB, c.reserve(BOB), 500)
    assert usage(c, BOB) == (500, 2500)


def test_the_owner_lists_the_communitys_files(community: Community) -> None:
    c = community
    c.declare(BOB, c.reserve(BOB), 100)
    c.declare(ANN, c.reserve(ANN), 200, channel_key="files")
    answer = c.call("GET", "/media/list", ANN, space_id=c.space)
    assert sorted((f["user_id"], f["size"]) for f in answer["files"]) == [(ANN, 200), (BOB, 100)]
    assert answer["members"] == [
        {"user_id": ANN, "used_bytes": 200},
        {"user_id": BOB, "used_bytes": 100},
    ]
    with pytest.raises(SynapseError) as raised:
        c.call("GET", "/media/list", BOB, space_id=c.space)
    assert raised.value.code == 403


def test_an_admin_lists_and_releases_files_like_the_owner(
    community: Community, tmp_path: Path
) -> None:
    c = community
    admin, other = c.member("eve", admin=True), c.member("fay")
    posted, picture = c.post_file(BOB, tmp_path), c.own_picture(BOB, tmp_path)
    c.declare(ANN, c.reserve(ANN), 50, channel_key=None)  # the community's picture
    answer = c.call("GET", "/media/list", admin, space_id=c.space)
    assert answer == c.call("GET", "/media/list", ANN, space_id=c.space)
    files = {f["claim_id"]: f for f in answer["files"]}
    assert files[posted.claim_id] == {
        "claim_id": posted.claim_id,
        "mxc_uri": f"mxc://{HS1}/{posted.media_id}",
        "kind": "community",
        "size": 100,
        "user_id": BOB,
        "ts": claim_of(c.server, posted.media_id).declared_ts,
        "event_id": posted.event_id,
        "channel_key": "files",
    }
    pictures = {(f["kind"], f["user_id"]) for f in answer["files"] if "channel_key" not in f}
    assert pictures == {("community", ANN), ("member", BOB)}
    assert files[picture.claim_id]["event_id"] == picture.event_id
    assert answer["members"] == [
        {"user_id": ANN, "used_bytes": 50},
        {"user_id": BOB, "used_bytes": 200},
    ]
    # Another member can do neither.
    with pytest.raises(SynapseError) as raised:
        c.call("GET", "/media/list", other, space_id=c.space)
    assert raised.value.code == 403
    with pytest.raises(SynapseError) as raised:
        c.post("/media/release", other, claim_id=posted.claim_id)
    assert raised.value.errcode == "USIR_MEDIA_CLAIM_NOT_FOUND"
    for file in (posted, picture):
        c.post("/media/release", admin, claim_id=file.claim_id)
        assert (HS1, file.media_id) not in c.server.api.media
    assert usage(c, BOB) == (0, 50)


def test_an_admin_who_left_neither_lists_nor_releases_files(
    community: Community, tmp_path: Path
) -> None:
    """Their power level may still stand in the space when they are gone."""
    c = community
    admin, posted = c.member("eve", admin=True), c.post_file(BOB, tmp_path)
    assert c.call("GET", "/media/list", admin, space_id=c.space)["files"] != []
    resolve(c.server.api.update_room_membership(admin, admin, c.space, "leave"))
    with pytest.raises(SynapseError) as raised:
        c.call("GET", "/media/list", admin, space_id=c.space)
    assert raised.value.code == 403
    with pytest.raises(SynapseError) as raised:
        c.post("/media/release", admin, claim_id=posted.claim_id)
    assert raised.value.errcode == "USIR_MEDIA_CLAIM_NOT_FOUND"
    assert (HS1, posted.media_id) in c.server.api.media


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        return (
            AdminSession(session_id="s1", actor="ak", expires_ts=2**50) if token == "ok" else None
        )


def operator_list(server: Server, space_id: str, **query: str) -> tuple[int, dict[str, Any]]:
    request = FakeRequest(
        "GET",
        f"{constants.HTTP_ADMIN_V1}/communities/{space_id}/media",
        query=query,
        cookies={ADMIN_SESSION_COOKIE: "ok"},
    )
    try:
        result: tuple[int, dict[str, Any]] = resolve(
            server.module.ctx.router.dispatch(Group.ADMIN, request)
        )
    except SynapseError as e:
        return e.code, e.error_dict(None)
    return result


def test_the_operator_lists_the_files_this_server_holds_for_a_community(
    community: Community, tmp_path: Path
) -> None:
    c = community
    c.server.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
    assert operator_list(c.server, c.space) == (200, {"v": 1, "items": []})
    shown, waiting = c.reserve(BOB), c.reserve(ANN)
    claim = c.declare(BOB, shown, 100)["claim_id"]
    upload(c.server, BOB, shown, 100, tmp_path)
    sent = c.send_file(BOB, c.rooms["general"], shown)
    c.confirm(BOB, claim, c.rooms["general"], sent)
    c.server.api.media[(HS1, shown)].quarantined_by = "@ops:hs1.usir.test"
    c.declare(ANN, waiting, 50, channel_key=None)
    status, answer = operator_list(c.server, c.space)
    assert status == 200 and "next_cursor" not in answer
    items = {item["mxc_uri"]: item for item in answer["items"]}
    assert items[f"mxc://{HS1}/{shown}"] == {
        "claim_id": claim,
        "mxc_uri": f"mxc://{HS1}/{shown}",
        "size": 100,
        "user_id": BOB,
        "ts": claim_of(c.server, shown).declared_ts,
        "quarantined": True,
        "media_type": "image/png",
        "room_id": c.rooms["general"],
        "event_id": sent,
        "channel_key": "general",
    }
    assert set(items[f"mxc://{HS1}/{waiting}"]) == {
        "claim_id",
        "mxc_uri",
        "size",
        "user_id",
        "ts",
        "quarantined",
        "media_type",
    }
    status, answer = operator_list(c.server, "!nothing-hs1")
    assert (status, answer["errcode"]) == (404, "USIR_COMMUNITY_NOT_FOUND")
    request = FakeRequest("GET", f"{constants.HTTP_ADMIN_V1}/communities/{c.space}/media")
    with pytest.raises(SynapseError) as raised:  # no admin session
        resolve(c.server.module.ctx.router.dispatch(Group.ADMIN, request))
    assert raised.value.code == 401


# -- files of deleted messages ------------------------------------------------------------


def run(server: Server) -> Any:
    return resolve(media(server).run())


@pytest.mark.parametrize("who", ["the sender", "the owner", "an admin"])
def test_a_deleted_message_takes_its_files_with_it(
    community: Community, tmp_path: Path, who: str
) -> None:
    c = community
    deleter = {"the sender": BOB, "the owner": ANN}.get(who) or c.member("eve", admin=True)
    kept = c.post_file(BOB, tmp_path)
    picture, thumbnail = c.reserve(BOB), c.reserve(BOB)  # one message, two files
    claims = [c.declare(BOB, m, 100, channel_key="files")["claim_id"] for m in (picture, thumbnail)]
    for media_id in (picture, thumbnail):
        upload(c.server, BOB, media_id, 100, tmp_path)
    content = {"msgtype": "m.image", "body": "a.png", "url": f"mxc://{HS1}/{picture}"}
    content["info"] = {"thumbnail_url": f"mxc://{HS1}/{thumbnail}"}
    event = {"type": "m.room.message", "room_id": kept.room_id, "sender": BOB, "content": content}
    sent = resolve(c.server.api.create_and_send_event_into_room(event)).event_id
    for claim_id in claims:
        c.confirm(BOB, claim_id, kept.room_id, sent)
    text = c.server.api.message(BOB, kept.room_id).event_id
    assert usage(c, BOB) == (300, 300)
    c.server.api.redact(deleter, kept.room_id, text)  # a message without a file
    c.server.api.redact(deleter, kept.room_id, sent)
    c.server.settle()
    assert claim_of(c.server, picture) is claim_of(c.server, thumbnail) is None
    assert {m for _, m in c.server.api.media} == {kept.media_id}
    assert usage(c, BOB) == (100, 100)


def test_only_a_deletion_that_counts_takes_the_file(community: Community, tmp_path: Path) -> None:
    c = community
    posted = c.post_file(BOB, tmp_path)
    api = c.server.api
    with pytest.raises(SynapseError) as raised:
        api.redact(c.member("fay"), posted.room_id, posted.event_id)
    assert raised.value.code == 403
    # Another server lets its user send one all the same: it is stored, and changes nothing.
    api.redact(CAT, posted.room_id, posted.event_id)
    c.server.settle()
    assert claim_of(c.server, posted.media_id).state == "confirmed"
    assert (HS1, posted.media_id) in api.media


def test_a_deleted_dm_message_and_picture_take_their_file_too(
    community: Community, tmp_path: Path
) -> None:
    c = community
    api = c.server.api
    dm, picture = c.reserve(BOB), c.reserve(ANN)
    claims = {
        dm: c.declare(BOB, dm, 100, kind="dm")["claim_id"],
        picture: c.declare(ANN, picture, 100, channel_key=None)["claim_id"],
    }
    upload(c.server, BOB, dm, 100, tmp_path)
    upload(c.server, ANN, picture, 100, tmp_path)
    room = c.rooms["general"]  # any room: a DM's is not in the claim
    message = api.message(BOB, room).event_id
    c.confirm(BOB, claims[dm], room, message)
    avatar = {"type": "m.room.avatar", "room_id": c.space, "sender": ANN, "state_key": ""}
    content = {"url": f"mxc://{HS1}/{picture}"}
    shown = resolve(api.create_and_send_event_into_room({**avatar, "content": content})).event_id
    c.confirm(ANN, claims[picture], c.space, shown)
    api.redact(BOB, room, message)
    api.redact(ANN, c.space, shown)
    c.server.settle()
    assert claim_of(c.server, dm) is claim_of(c.server, picture) is None
    assert not api.media


def test_a_deletion_that_went_unnoticed_is_found_within_a_day(
    community: Community, tmp_path: Path
) -> None:
    c = community
    api = c.server.api
    deleted, kept, purged = (c.post_file(BOB, tmp_path) for _ in range(3))
    picture = c.own_picture(ANN, tmp_path)  # nobody can delete its event
    # Fetched later, with the history of a time in which this server was offline.
    api.events[deleted.event_id]["unsigned"]["redacted_because"] = {"type": "m.room.redaction"}
    del api.events[purged.event_id]
    assert run(c.server).deleted == 0  # just confirmed
    api.clock.advance(DAY)
    asked = len(c.server.admin.calls)
    assert run(c.server).deleted == 1
    assert claim_of(c.server, deleted.media_id) is None
    assert {m for _, m in api.media} == {kept.media_id, purged.media_id, picture.media_id}
    assert usage(c, BOB) == (200, 300)
    looked = [call for call in c.server.admin.calls[asked:] if "/context/" in call.path]
    assert len(looked) == 3
    assert run(c.server).deleted == 0
    assert len([call for call in c.server.admin.calls[asked:] if "/context/" in call.path]) == 3


def test_an_event_that_cannot_be_read_keeps_its_file_and_holds_up_no_other(
    community: Community, tmp_path: Path
) -> None:
    c = community
    api = c.server.api
    unreadable, deleted = c.post_file(BOB, tmp_path), c.post_file(BOB, tmp_path)
    api.events[deleted.event_id]["unsigned"]["redacted_because"] = {"type": "m.room.redaction"}
    path = rf"/v1/rooms/[^/]+/context/{quote(unreadable.event_id, safe='')}\?.*"
    c.server.admin.respond(
        "GET", path, 500, {"errcode": "M_UNKNOWN", "error": "Internal server error"}
    )
    api.clock.advance(DAY)
    assert run(c.server).deleted == 1
    assert {m for _, m in api.media} == {unreadable.media_id}


# -- expiry -----------------------------------------------------------------------------


def test_unconfirmed_claims_expire_and_give_the_quota_back(
    community: Community, tmp_path: Path
) -> None:
    c = community
    uploaded, waiting = c.reserve(BOB), c.reserve(BOB)
    c.declare(BOB, uploaded, 100)
    c.declare(BOB, waiting, 100)
    upload(c.server, BOB, uploaded, 100, tmp_path)
    c.server.api.clock.advance(59_000)
    assert run(c.server).unconfirmed == 0
    c.server.api.clock.advance(1_000)
    assert run(c.server).unconfirmed == 2
    assert (HS1, uploaded) not in c.server.api.media
    assert usage(c, BOB) == (0, 0)


def test_chat_and_dm_files_expire_with_their_messages(community: Community, tmp_path: Path) -> None:
    c = community
    files: dict[str, str] = {}
    for name, fields in {
        "chat": {},
        "dm": {"kind": "dm"},
        "files": {"channel_key": "files"},
        "profile": {"kind": "profile"},
    }.items():
        files[name] = c.reserve(BOB)
        claim = c.declare(BOB, files[name], 10, **fields)["claim_id"]
        upload(c.server, BOB, files[name], 10, tmp_path)
        if name == "profile":
            c.server.api.profiles[BOB] = {"avatar_url": f"mxc://{HS1}/{files[name]}"}
            c.post("/media/confirm", BOB, claim_id=claim)
            continue
        room = c.rooms["files" if name == "files" else "general"]
        c.confirm(BOB, claim, room, c.send_file(BOB, room, files[name]))
    c.server.api.clock.advance(3 * DAY)
    assert run(c.server).expired == 1  # the DM file, after retention.dm_days
    c.server.api.clock.advance(87 * DAY)
    assert run(c.server).expired == 1  # the chat file, with the channel's 90 days
    gone = {name for name, m in files.items() if (HS1, m) not in c.server.api.media}
    assert gone == {"chat", "dm"}


def test_a_file_in_a_chat_goes_after_the_days_that_its_community_chose(
    community: Community, tmp_path: Path
) -> None:
    c = community
    chosen = {**c.server.api.room(c.space).content(ev.SETTINGS), "retention_days": 30}
    event = {"type": ev.SETTINGS, "room_id": c.space, "sender": ANN, "state_key": ""}
    resolve(c.server.api.create_and_send_event_into_room({**event, "content": chosen}))
    c.server.settle()
    posted = c.post_file(BOB, tmp_path, channel_key="general")
    c.server.api.clock.advance(30 * DAY - 1)
    assert run(c.server).expired == 0
    c.server.api.clock.advance(1)
    assert run(c.server).expired == 1
    assert (HS1, posted.media_id) not in c.server.api.media


def test_a_members_picture_waits_for_them_when_they_leave(
    community: Community, tmp_path: Path
) -> None:
    c = community
    api = c.server.api
    own = c.own_picture(BOB, tmp_path)
    later = c.reserve(BOB)
    claim = c.declare(BOB, later, 100, kind="member")["claim_id"]
    upload(c.server, BOB, later, 100, tmp_path)
    url = {"avatar_url": f"mxc://{HS1}/{later}"}
    left = resolve(api.update_room_membership(BOB, BOB, c.space, "leave", url)).event_id
    with pytest.raises(SynapseError) as raised:  # nobody shows a picture while not in it
        c.confirm(BOB, claim, c.space, left)
    assert (raised.value.code, raised.value.errcode) == (400, Codes.INVALID_PARAM)
    api.clock.advance(400 * DAY)
    assert run(c.server) == ExpiryStats(unconfirmed=1)
    assert {m for _, m in api.media} == {own.media_id}
    resolve(c.server.module.ctx.hooks.community_dissolved(c.space))
    assert not api.media


@pytest.mark.parametrize("told_by", ["Synapse", "auth"])
def test_the_pictures_of_a_deleted_account_go_within_a_day(
    community: Community, tmp_path: Path, told_by: str
) -> None:
    c = community
    api = c.server.api
    pictures = {c.own_picture(BOB, tmp_path).media_id, c.profile_picture(BOB, tmp_path)}
    others = {c.own_picture(ANN, tmp_path).media_id, c.profile_picture(ANN, tmp_path)}
    others.add(c.post_file(BOB, tmp_path).media_id)  # a group file, the community's
    resolve(api.reactivate_account(ANN))  # nothing goes when the operator brings one back
    if told_by == "Synapse":  # whether its owner deletes it or the operator deactivates it
        resolve(api.deactivate_account(BOB, by_admin=True))
    else:  # finishes the deletion that a stop interrupted
        resolve(c.server.module.ctx.hooks.account_deactivated(BOB))
    assert {m for _, m in api.media} == pictures | others
    api.clock.advance(60_000)
    assert run(c.server).unconfirmed == 2
    assert {m for _, m in api.media} == others
    assert resolve(media(c.server).store.usage(BOB, c.space)) == Usage(100, 100, 200)


def test_a_picture_that_its_profile_no_longer_shows_goes_within_a_day(
    community: Community, tmp_path: Path
) -> None:
    """Also when the phone that knew its claim is gone."""
    c = community
    api = c.server.api
    pictures = {user: c.profile_picture(user, tmp_path) for user in (ANN, BOB)}
    kept = c.post_file(BOB, tmp_path).media_id

    def after_a_day() -> set[str]:
        api.clock.advance(DAY)
        run(c.server)
        return {media_id for _, media_id in api.media}

    assert after_a_day() == {*pictures.values(), kept}
    messages = resolve(media(c.server).store.checked_before(api.clock.now_ms, 10))
    assert [claim.media_id for claim in messages] == [kept]  # those have no event to look at
    first, pictures[BOB] = pictures[BOB], c.profile_picture(BOB, tmp_path)
    assert run(c.server).replaced == 0  # looked at once a day
    assert after_a_day() == {*pictures.values(), kept}
    assert claim_of(c.server, first) is None
    api.profiles[BOB] = {"avatar_url": None}
    assert after_a_day() == {pictures[ANN], kept}
    api.profiles[ANN] = {"avatar_url": f"mxc://{HS2}/{pictures[ANN]}"}
    assert after_a_day() == {kept}


def test_a_picture_stays_until_the_one_that_replaces_it_is_confirmed(
    community: Community, tmp_path: Path
) -> None:
    """The phone that is offline for a day after the upload has to go back to it."""
    c = community
    api = c.server.api
    before, late = c.profile_picture(BOB, tmp_path), c.reserve(BOB)
    c.declare(BOB, late, 100, kind="profile")
    assert upload(c.server, BOB, late, 100, tmp_path) is NOT_SPAM
    api.profiles[BOB] = {"avatar_url": f"mxc://{HS1}/{late}"}
    api.clock.advance(DAY)
    assert run(c.server) == ExpiryStats()
    api.clock.advance(60_000)  # nobody has confirmed it: what the profile shows is gone
    assert run(c.server) == ExpiryStats(unconfirmed=1)
    api.profiles[BOB] = {"avatar_url": f"mxc://{HS1}/{before}"}
    api.clock.advance(DAY)
    assert run(c.server) == ExpiryStats()
    assert {media_id for _, media_id in api.media} == {before}


def test_the_files_of_a_channel_go_when_the_channel_is_deleted(
    community: Community, tmp_path: Path
) -> None:
    c = community
    for name, key in (("chat", "general"), ("group", "files")):
        media_id = c.reserve(BOB)
        claim = c.declare(BOB, media_id, 10, channel_key=key)["claim_id"]
        upload(c.server, BOB, media_id, 10, tmp_path)
        c.confirm(BOB, claim, c.rooms[key], c.send_file(BOB, c.rooms[key], media_id))
        if name == "chat":
            chat_file = media_id
    # This server's last member leaves the channel: Synapse forgets its state, not the room.
    general = c.server.api.room(c.rooms["general"])
    state, general.state = general.state, {}
    assert run(c.server).expired == 0
    general.state = state
    resolve(c.server.module.ctx.api._hs.get_pagination_handler().purge_room(general.room_id, True))
    assert run(c.server).expired == 1
    assert claim_of(c.server, chat_file) is None
    assert (HS1, chat_file) not in c.server.api.media
    assert usage(c, BOB) == (10, 10)


def test_system_files_go_after_their_days(community: Community, tmp_path: Path) -> None:
    c = community
    upload(c.server, BOB, "s1", 50, tmp_path)
    c.server.api.clock.advance(30 * DAY - 1)
    assert run(c.server).system == 0
    c.server.api.clock.advance(1)
    assert run(c.server).system == 1
    assert (HS1, "s1") not in c.server.api.media


def test_a_dissolved_community_releases_its_files(community: Community, tmp_path: Path) -> None:
    c = community
    media_id = c.reserve(BOB)
    c.declare(BOB, media_id, 100, channel_key="files")
    upload(c.server, BOB, media_id, 100, tmp_path)
    resolve(c.server.module.ctx.hooks.community_dissolved(c.space))
    assert claim_of(c.server, media_id) is None
    assert (HS1, media_id) not in c.server.api.media


def test_files_deleted_by_governance_give_the_quota_back(
    community: Community, tmp_path: Path
) -> None:
    c = community
    media_id = c.reserve(BOB)
    c.declare(BOB, media_id, 100)
    upload(c.server, BOB, media_id, 100, tmp_path)
    upload(c.server, BOB, "s1", 50, tmp_path)
    hooks = c.server.module.ctx.hooks
    resolve(hooks.media_deleted(HS2, media_id))  # another server's file: not ours
    assert claim_of(c.server, media_id) is not None
    resolve(hooks.media_deleted(HS1, media_id))
    resolve(hooks.media_deleted(HS1, "s1"))
    assert claim_of(c.server, media_id) is None
    assert resolve(media(c.server).store.system_files_before(c.server.api.clock.now_ms, 10)) == []
    assert usage(c, BOB) == (0, 0)


# -- files of another server's community ------------------------------------------------


@dataclass
class Copy:
    """hs2 with cat in ann's community of hs1, and a group file of cat's on it."""

    server: Server
    space: str
    room_ids: list[str]
    channel: str
    event_id: str


@pytest.fixture
def copy_on_hs2(tmp_path: Path) -> Copy:
    hs1 = start_server(HS1)
    space = hs1.create_community("ann")
    room_ids = [space] + [
        r for r, s in hs1.community.reconciler.channel_spaces.items() if s == space
    ]
    hs2 = start(HS2)
    hs2.api.copy_rooms(hs1.api, room_ids)
    for room_id in room_ids:
        hs2.api.join_copy(CAT, room_id)
    token = hs2.api.login("cat")
    hs2.api.add_media("c1", user_id=CAT, media_length=None)
    body = {
        "v": 1,
        "mxc_uri": f"mxc://{HS2}/c1",
        "kind": "community",
        "community": {"space_id": space},
        "channel_key": "files",
        "size": 100,
    }
    status, answer = hs2.post("/media/declare", body, token)
    assert status == 200
    upload(hs2, CAT, "c1", 100, tmp_path)
    claim = claim_of(hs2, "c1")
    assert claim.category == "files"
    sent = hs2.api.message(CAT, claim.channel_room_id).event_id
    confirm = {"v": 1, "claim_id": answer["claim_id"], "room_id": claim.channel_room_id}
    assert hs2.post("/media/confirm", {**confirm, "event_id": sent}, token)[0] == 200
    return Copy(hs2, space, room_ids, claim.channel_room_id, sent)


def test_files_in_another_servers_community_count_and_go_with_its_copy(copy_on_hs2: Copy) -> None:
    hs2, room_ids = copy_on_hs2.server, copy_on_hs2.room_ids
    kinds = {resolve(hs2.module.ctx.rooms.classify(r, remote=True)).kind for r in room_ids}
    assert RoomKind.FILES in kinds
    assert run(hs2).released == 0
    creator = hs2.api.room(copy_on_hs2.space).creator
    for room_id in room_ids:  # removed from the community: Synapse drops the state here
        hs2.api.remote(creator, CAT, room_id, "kick")
    assert run(hs2).released == 0  # group files stay until the community deletes them
    for room_id in room_ids:  # the copies are deleted after the community's dissolution
        hs2.api.rooms.pop(room_id)
    assert run(hs2).released == 1
    assert (HS2, "c1") not in hs2.api.media


def test_a_member_has_a_picture_in_another_servers_community_too(
    copy_on_hs2: Copy, tmp_path: Path
) -> None:
    hs2, space = copy_on_hs2.server, copy_on_hs2.space
    token = hs2.api.login("cat")
    hs2.api.add_media("p1", user_id=CAT, media_length=None)
    body = {"v": 1, "mxc_uri": f"mxc://{HS2}/p1", "kind": "member", "size": 100}
    status, claim = hs2.post("/media/declare", {**body, "community": {"space_id": space}}, token)
    assert status == 200, claim
    upload(hs2, CAT, "p1", 100, tmp_path)
    url = {"avatar_url": f"mxc://{HS2}/p1"}
    shown = resolve(hs2.api.update_room_membership(CAT, CAT, space, "join", url)).event_id
    confirm = {"v": 1, "claim_id": claim["claim_id"], "room_id": space, "event_id": shown}
    assert hs2.post("/media/confirm", confirm, token)[0] == 200
    assert resolve(media(hs2).store.usage(CAT, space)) == Usage(200, 200, 200)


def test_files_in_another_servers_community_go_once_it_is_known_to_be_dissolved(
    copy_on_hs2: Copy,
) -> None:
    hs2 = copy_on_hs2.server
    resolve(hs2.module.ctx.hooks.community_dissolved(copy_on_hs2.space))  # by retention
    assert claim_of(hs2, "c1") is None
    assert (HS2, "c1") not in hs2.api.media
    assert copy_on_hs2.space in hs2.api.rooms  # the copy of the space stays for months


def test_a_group_file_goes_when_the_communitys_owner_on_another_server_deletes_its_message(
    copy_on_hs2: Copy,
) -> None:
    hs2, space = copy_on_hs2.server, copy_on_hs2.space
    hs2.api.redact(BOB, copy_on_hs2.channel, copy_on_hs2.event_id)  # not an admin
    hs2.settle()
    assert resolve(media(hs2).store.usage(CAT, space)).community == 100
    hs2.api.redact(ANN, copy_on_hs2.channel, copy_on_hs2.event_id)
    hs2.settle()
    assert claim_of(hs2, "c1") is None
    assert (HS2, "c1") not in hs2.api.media
    assert resolve(media(hs2).store.usage(CAT, space)) == Usage(0, 0, 0)
