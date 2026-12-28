# SPDX-License-Identifier: AGPL-3.0-only
"""File claims inside a real Synapse 1.167: reserve, declare, upload, confirm, expire.

Pins what the unit tests assume about Synapse: the admin API shows a reserved address
without content (the declaration's check), ``is_user_allowed_to_upload_media_of_size``
is asked for uploads to a reserved address, a refused file is answered with 400 and
can be uploaded again, a file deleted through the admin API is gone, and the
confirmation reads the event (an unknown one, one of another room, a deleted one) and
the profile the way Synapse shows them. A redaction reaches ``on_new_event`` once Synapse
shows its message as deleted, and the module is told when an account is deactivated.
"""

from __future__ import annotations

import itertools
import json
import sqlite3
from collections.abc import Iterator
from contextlib import closing
from typing import Any

import pytest
from wp2_synapse import SERVER_NAME, Synapse, User, create, login, module_errors, q, running
from wp2_synapse import wait_for as wait

pytestmark = pytest.mark.integration

#: What ``declare`` changes for the picture of the account's profile.
PROFILE = {"kind": "profile", "community": None, "channel_key": None}
TUNABLES = {
    "media.claim_ttl_s": 5,
    "media.expiry_interval_s": 5,
    "media.system_max_file_bytes": 1000,
    "media.system_daily_bytes": 1500,
    "common.messages_per_minute": 0,
}


@pytest.fixture(scope="module")
def synapse(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Synapse]:
    with running(
        tmp_path_factory.mktemp("synapse-media"),
        tunables=TUNABLES,
        resources=("client", "media"),
        probes=("deactivations.Deactivations",),
    ) as srv:
        yield srv


def reserve(user: User) -> str:
    status, body = user.call("POST", "/_matrix/media/v1/create", {})
    assert status == 200, body
    return str(body["content_uri"])


def media_id(mxc: str) -> str:
    return mxc.rsplit("/", 1)[1]


def upload(user: User, mxc: str, data: bytes) -> int:
    path = f"/_matrix/media/v3/upload/{SERVER_NAME}/{q(media_id(mxc))}"
    status, _ = user.synapse.raw("PUT", path, data, token=user.token)
    return status


def download(user: User, mxc: str) -> int:
    path = f"/_matrix/client/v1/media/download/{SERVER_NAME}/{q(media_id(mxc))}"
    status, _ = user.synapse.raw("GET", path, None, token=user.token)
    return status


def declare(user: User, space_id: str, mxc: str, size: int, **fields: Any) -> tuple[int, Any]:
    body = {
        "v": 1,
        "mxc_uri": mxc,
        "kind": "community",
        "community": {"space_id": space_id},
        "channel_key": "general",
        "size": size,
        **fields,
    }
    body = {key: value for key, value in body.items() if value is not None}
    return user.call("POST", "/_usir/client/v1/media/declare", body)


_txn = itertools.count()


def send_file(user: User, room_id: str, mxc: str) -> str:
    path = f"/_matrix/client/v3/rooms/{q(room_id)}/send/m.room.message/file{next(_txn)}"
    status, body = user.call("PUT", path, {"msgtype": "m.file", "body": "a.bin", "url": mxc})
    assert status == 200, body
    return str(body["event_id"])


def confirm(user: User, claim_id: str, **fields: str) -> tuple[int, Any]:
    return user.call(
        "POST", "/_usir/client/v1/media/confirm", {"v": 1, "claim_id": claim_id, **fields}
    )


def used(user: User, space_id: str) -> tuple[int, int]:
    status, body = user.call("GET", f"/_usir/client/v1/media/usage?space_id={q(space_id)}")
    assert status == 200, body
    return body["account"]["used_bytes"], body["community"]["used_bytes"]


def test_a_declared_file_goes_up_with_its_size_only(synapse: Synapse) -> None:
    owner = login(synapse, "poster")
    space_id, channels = create(owner)
    mxc = reserve(owner)
    status, claim = declare(owner, space_id, mxc, 11)
    assert status == 200, claim
    assert declare(owner, space_id, mxc, 12)[1]["errcode"] == "USIR_MEDIA_ADDRESS_INVALID"
    # The default of media.max_file_bytes is twice what this Synapse takes.
    status, refusal = declare(owner, space_id, reserve(owner), (50 << 20) + 1)
    assert (status, refusal["errcode"]) == (413, "USIR_MEDIA_TOO_LARGE")
    assert refusal["max_bytes"] == 50 << 20
    assert upload(owner, mxc, b"0123456789") == 400  # one byte short: refused, deleted
    assert upload(owner, mxc, b"0123456789a") == 200
    assert download(owner, mxc) == 200
    content = {"msgtype": "m.file", "body": "a.bin", "url": mxc}
    path = f"/_matrix/client/v3/rooms/{q(channels['general'])}/send/m.room.message/f1"
    status, sent = owner.call("PUT", path, content)
    assert status == 200, sent
    body = {"v": 1, "claim_id": claim["claim_id"], "room_id": channels["general"]}
    status, answer = owner.call("POST", "/_usir/client/v1/media/confirm", {**body, **sent})
    assert status == 200, answer
    assert used(owner, space_id) == (11, 11)
    body = {"v": 1, "claim_id": claim["claim_id"]}
    assert owner.call("POST", "/_usir/client/v1/media/release", body)[0] == 200
    assert download(owner, mxc) == 404
    assert used(owner, space_id) == (0, 0)


def test_a_file_is_confirmed_only_by_the_message_it_was_sent_with(synapse: Synapse) -> None:
    owner, onlooker = login(synapse, "checker"), login(synapse, "onlooker")
    space_id, channels = create(owner)
    general, files = channels["general"], channels["files"]
    assert onlooker.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200
    wait("the onlooker in general", lambda: True if general in onlooker.joined_rooms() else None)
    mxc = reserve(owner)
    status, claim = declare(owner, space_id, mxc, 3)
    assert status == 200, claim
    assert upload(owner, mxc, b"abc") == 200

    def refused(event_id: str) -> None:
        status, body = confirm(owner, claim["claim_id"], room_id=general, event_id=event_id)
        assert (status, body.get("errcode")) == (400, "M_INVALID_PARAM"), body

    refused("$" + "A" * 43)  # no such event: 404 M_NOT_FOUND from the admin API
    refused(send_file(owner, files, mxc))  # another room's event: 404 M_UNKNOWN
    status, text = owner.send_text(general, "图片马上到")
    assert status == 200, text
    refused(text["event_id"])
    refused(send_file(onlooker, general, mxc))
    deleted = send_file(owner, general, mxc)
    path = f"/_matrix/client/v3/rooms/{q(general)}/redact/{q(deleted)}/undo"
    assert owner.call("PUT", path, {})[0] == 200
    refused(deleted)

    sent = send_file(owner, general, mxc)
    for _ in range(2):  # a second confirmation changes nothing
        status, body = confirm(owner, claim["claim_id"], room_id=general, event_id=sent)
        assert status == 200, body
    status, body = owner.call("GET", f"/_usir/client/v1/media/list?space_id={q(space_id)}")
    assert status == 200, body
    assert [(f["claim_id"], f.get("event_id")) for f in body["files"]] == [
        (claim["claim_id"], sent)
    ]


def test_a_deleted_message_takes_its_file_with_it(synapse: Synapse) -> None:
    owner, poster, onlooker = (login(synapse, n) for n in ("remover", "sharer", "bystander"))
    space_id, channels = create(owner)
    files = channels["files"]
    for member in (poster, onlooker):
        assert member.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200
        wait("a member in group files", lambda m=member: files in m.joined_rooms() or None)
    mxc = reserve(poster)
    status, claim = declare(poster, space_id, mxc, 3, channel_key="files")
    assert status == 200, claim
    assert upload(poster, mxc, b"abc") == 200
    sent = send_file(poster, files, mxc)
    assert confirm(poster, claim["claim_id"], room_id=files, event_id=sent)[0] == 200
    path = f"/_matrix/client/v3/rooms/{q(files)}/redact/{q(sent)}"
    status, body = onlooker.call("PUT", f"{path}/1", {})
    assert (status, body.get("errcode")) == (403, "M_FORBIDDEN"), body
    assert download(poster, mxc) == 200
    assert used(poster, space_id) == (3, 3)
    status, body = owner.call("PUT", f"{path}/2", {})
    assert status == 200, body
    wait("the file to go", lambda: True if download(poster, mxc) == 404 else None)
    wait("the quota to come back", lambda: True if used(poster, space_id) == (0, 0) else None)


def test_pictures_are_confirmed_by_the_event_that_shows_them_and_the_profile(
    synapse: Synapse,
) -> None:
    owner = login(synapse, "painter")
    space_id, _ = create(owner)
    picture, portrait, own = reserve(owner), reserve(owner), reserve(owner)
    status, community = declare(owner, space_id, picture, 3, channel_key=None)
    assert status == 200, community
    status, member = declare(owner, space_id, own, 3, kind="member", channel_key=None)
    assert status == 200, member
    status, profile = declare(owner, space_id, portrait, 3, **PROFILE)
    assert status == 200, profile
    for mxc, data in ((picture, b"abc"), (own, b"own"), (portrait, b"xyz")):
        assert upload(owner, mxc, data) == 200

    status, renamed = owner.put_state(space_id, "m.room.name", "", {"name": "画室"})
    assert status == 200, renamed
    status, body = confirm(owner, community["claim_id"], room_id=space_id, **renamed)
    assert (status, body.get("errcode")) == (400, "M_INVALID_PARAM"), body
    status, avatar = owner.put_state(space_id, "m.room.avatar", "", {"url": picture})
    assert status == 200, avatar
    status, body = confirm(owner, community["claim_id"], room_id=space_id, **avatar)
    assert status == 200, body

    # How the owner is shown in this community only, until their profile changes: then
    # Synapse writes the picture of the profile into every room.
    shown = {"membership": "join", "displayname": "画家", "avatar_url": own}
    status, sent = owner.put_state(space_id, "m.room.member", owner.user_id, shown)
    assert status == 200, sent
    status, body = confirm(owner, profile["claim_id"])
    assert (status, body.get("errcode")) == (400, "M_INVALID_PARAM"), body
    path = f"/_matrix/client/v3/profile/{q(owner.user_id)}/avatar_url"
    assert owner.call("PUT", path, {"avatar_url": portrait})[0] == 200
    status, body = confirm(owner, profile["claim_id"])
    assert status == 200, body

    def in_the_space() -> Any:
        return owner.state(space_id)["m.room.member", owner.user_id]["content"].get("avatar_url")

    wait("the profile's picture in the space", lambda: in_the_space() == portrait or None)
    status, body = confirm(owner, member["claim_id"], room_id=space_id, **avatar)
    assert (status, body.get("errcode")) == (400, "M_INVALID_PARAM"), body
    status, body = confirm(owner, member["claim_id"], room_id=space_id, **sent)
    assert status == 200, body


def test_a_picture_goes_once_the_profile_does_not_show_it(synapse: Synapse) -> None:
    owner = login(synapse, "poser")
    path = f"/_matrix/client/v3/profile/{q(owner.user_id)}/avatar_url"

    def picture() -> str:
        mxc = reserve(owner)
        status, claim = declare(owner, "", mxc, 3, **PROFILE)
        assert status == 200, claim
        assert upload(owner, mxc, b"xyz") == 200
        assert owner.call("PUT", path, {"avatar_url": mxc})[0] == 200
        assert confirm(owner, claim["claim_id"])[0] == 200
        return mxc

    def a_day_later() -> None:
        with closing(sqlite3.connect(synapse.database, timeout=30)) as db, db:
            db.execute("UPDATE usir_media_claims SET checked_ts = 0 WHERE category = 'profile'")

    first, second = picture(), picture()
    a_day_later()
    wait("the first picture to go", lambda: True if download(owner, first) == 404 else None)
    assert download(owner, second) == 200
    assert owner.call("PUT", path, {"avatar_url": ""})[0] == 200
    a_day_later()
    wait("the second to go too", lambda: True if download(owner, second) == 404 else None)


def test_the_pictures_of_a_deleted_account_go_with_it(synapse: Synapse) -> None:
    owner, user = login(synapse, "keeper"), login(synapse, "leaver")
    space_id, _ = create(owner)
    assert user.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})[0] == 200
    portrait, own = reserve(user), reserve(user)
    claims = [
        declare(user, space_id, portrait, 3, **PROFILE)[1]["claim_id"],
        declare(user, space_id, own, 3, kind="member", channel_key=None)[1]["claim_id"],
    ]
    assert upload(user, portrait, b"xyz") == upload(user, own, b"own") == 200
    path = f"/_matrix/client/v3/profile/{q(user.user_id)}/avatar_url"
    assert user.call("PUT", path, {"avatar_url": portrait})[0] == 200
    shown = {"membership": "join", "avatar_url": own}
    status, sent = user.put_state(space_id, "m.room.member", user.user_id, shown)
    assert status == 200, sent
    assert confirm(user, claims[0])[0] == 200
    assert confirm(user, claims[1], room_id=space_id, **sent)[0] == 200
    assert used(user, space_id) == (6, 3)
    assert synapse.request("POST", "/_test/deactivate", {"user_id": user.user_id})[0] == 200
    for mxc in (portrait, own):
        wait("a picture to go", lambda m=mxc: True if download(owner, m) == 404 else None)
    wait("the quota to come back", lambda: True if used(owner, space_id)[1] == 0 else None)


def test_someone_elses_address_cannot_be_declared(synapse: Synapse) -> None:
    owner, other = login(synapse, "holder"), login(synapse, "taker")
    space_id, _ = create(owner)
    mxc = reserve(other)
    status, body = declare(owner, space_id, mxc, 5)
    assert (status, body["errcode"]) == (400, "USIR_MEDIA_ADDRESS_INVALID")


def test_an_unconfirmed_claim_expires_with_its_file(synapse: Synapse) -> None:
    owner = login(synapse, "forgetter")
    space_id, _ = create(owner)
    mxc = reserve(owner)
    assert declare(owner, space_id, mxc, 5, channel_key="files")[0] == 200
    assert upload(owner, mxc, b"12345") == 200
    assert used(owner, space_id) == (5, 5)
    wait("the claim to expire", lambda: True if download(owner, mxc) == 404 else None)
    # The file goes first, then the claim with its quota: wait for that second step too.
    wait("the quota to come back", lambda: True if used(owner, space_id) == (0, 0) else None)


def test_uploads_without_a_declaration_are_the_system_category(synapse: Synapse) -> None:
    user = login(synapse, "sender")

    def plain(size: int) -> tuple[int, Any]:
        status, body = synapse.raw(
            "POST", "/_matrix/media/v3/upload", b"x" * size, token=user.token
        )
        return status, json.loads(body or b"{}")

    assert plain(500)[0] == 200
    status, body = plain(1001)
    assert (status, body.get("errcode")) == (413, "M_TOO_LARGE")
    assert plain(600)[0] == 200
    assert plain(500)[0] == 413  # 1500 bytes a day


def test_the_log_holds_no_module_errors(synapse: Synapse) -> None:
    errors = module_errors(synapse)
    assert not errors, errors
