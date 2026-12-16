# SPDX-License-Identifier: AGPL-3.0-only
"""File claims inside a real Synapse 1.167.0: reserve, declare, upload, confirm, expire.

Pins what the unit tests assume about Synapse: the admin API shows a reserved address
without content (the declaration's check), ``is_user_allowed_to_upload_media_of_size``
is asked for uploads to a reserved address, a refused file is answered with 400 and
can be uploaded again, and a file deleted through the admin API is gone.
"""

from __future__ import annotations

import json
from collections.abc import Iterator
from typing import Any

import pytest
from wp2_synapse import SERVER_NAME, Synapse, User, create, login, module_errors, q, running
from wp2_synapse import wait_for as wait

pytestmark = pytest.mark.integration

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
        tmp_path_factory.mktemp("synapse-media"), tunables=TUNABLES, resources=("client", "media")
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
    return user.call("POST", "/_usir/client/v1/media/declare", body)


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
    assert used(owner, space_id) == (0, 0)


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
