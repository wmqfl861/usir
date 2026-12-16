# SPDX-License-Identifier: AGPL-3.0-only
"""File claims, the four limits, the upload callbacks and expiry, on the simulated
servers of ``wp2_fakes`` with compressed days and small limits."""

from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import Codes
from synapse.module_api import NOT_SPAM
from synapse.module_api.errors import SynapseError
from wp2_fakes import CLIENT, Server, start_server

from usir_synapse.common import constants
from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import FakeRequest, resolve
from usir_synapse.media import Media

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
        if kind == "community":
            body["community"] = {"space_id": self.space}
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
    c.post(
        "/media/confirm",
        BOB,
        claim_id=answer["claim_id"],
        room_id=c.rooms["general"],
        event_id="$sent",
    )
    assert claim_of(c.server, media_id).state == "confirmed"
    # Declaring again with the same content answers with the same claim.
    assert c.declare(BOB, media_id, 500)["claim_id"] == answer["claim_id"]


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
    c.post("/media/confirm", BOB, claim_id=claim, room_id=c.rooms["general"], event_id="$m")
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
        "event_id": "$m",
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


# -- expiry -----------------------------------------------------------------------------


def run(server: Server) -> Any:
    return resolve(media(server).run())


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
        room = c.rooms["files" if name == "files" else "general"]
        c.post("/media/confirm", BOB, claim_id=claim, room_id=room, event_id=f"${name}")
    c.server.api.clock.advance(3 * DAY)
    assert run(c.server).expired == 1  # the DM file, after retention.dm_days
    c.server.api.clock.advance(87 * DAY)
    assert run(c.server).expired == 1  # the chat file, with the channel's 90 days
    gone = {name for name, m in files.items() if (HS1, m) not in c.server.api.media}
    assert gone == {"chat", "dm"}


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


def test_files_in_another_servers_community_count_and_go_with_its_copy(tmp_path: Path) -> None:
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
    confirm = {"v": 1, "claim_id": answer["claim_id"], "room_id": claim.channel_room_id}
    assert hs2.post("/media/confirm", {**confirm, "event_id": "$f"}, token)[0] == 200
    kinds = {resolve(hs2.module.ctx.rooms.classify(r, remote=True)).kind for r in room_ids}
    assert RoomKind.FILES in kinds
    assert run(hs2).released == 0
    service = hs1.module.ctx.service.user_id
    for room_id in room_ids:  # removed from the community: Synapse drops the state here
        hs2.api.remote(service, CAT, room_id, "kick")
    assert run(hs2).released == 0  # group files stay until the community deletes them
    for room_id in room_ids:  # the copies are deleted after the community's dissolution
        hs2.api.rooms.pop(room_id)
    assert run(hs2).released == 1
    assert (HS2, "c1") not in hs2.api.media
