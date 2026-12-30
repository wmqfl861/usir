# SPDX-License-Identifier: AGPL-3.0-only
"""The service account and the client of the local Synapse admin API."""

from __future__ import annotations

import logging
import re
from typing import Any
from urllib.parse import parse_qs

import pytest

from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.service import (
    AdminApiError,
    Destination,
    MediaInfo,
    RoomPage,
    RoomSummary,
    ServiceAccount,
    ServiceAccountError,
    SynapseAdminClient,
    set_up_service_account,
)
from usir_synapse.common.testing import START_MS, FakeAdminApi, FakeModuleApi, resolve

SERVICE = "@usir-service:hs1.usir.test"


@pytest.fixture
def api() -> FakeModuleApi:
    api = FakeModuleApi()
    resolve(migrate(api, package_migrations()))
    return api


def service_for(api: FakeModuleApi) -> ServiceAccount:
    return ServiceAccount(api, "usir-service")  # type: ignore[arg-type]


def start(api: FakeModuleApi) -> tuple[ServiceAccount, SynapseAdminClient]:
    """The service account as one start of the module leaves it, and its admin client."""
    service = service_for(api)
    resolve(service.ensure())
    client = SynapseAdminClient(service, "http://127.0.0.1:8008", FakeAdminApi(api))
    resolve(set_up_service_account(client, service, api.sleep))
    return service, client


@pytest.mark.parametrize(
    ("path", "shown"),
    [
        ("/v2/users/%40alice%3Ahs1.usir.test/devices", "/v2/users/<id>/devices"),
        ("/v1/deactivate/%40alice%3Ahs1.usir.test", "/v1/deactivate/<id>"),
        ("/v1/rooms/%21room%3Ahs1.usir.test/context/%24event", "/v1/rooms/<id>/context/<id>"),
        ("/v1/rooms", "/v1/rooms"),
        ("/v1/media/hs1.usir.test/abc", "/v1/media/hs1.usir.test/abc"),
    ],
)
def test_an_error_names_no_account_and_no_room(path: str, shown: str) -> None:
    """Its text ends up in the log."""
    error = AdminApiError(500, "M_UNKNOWN", path)
    assert str(error) == f"Synapse admin API {shown} answered 500 M_UNKNOWN"


def test_ensure_creates_an_admin_account(api: FakeModuleApi) -> None:
    service = service_for(api)
    assert service.user_id == SERVICE and service.is_service(SERVICE)
    assert not service.is_service("@alice:hs1.usir.test")
    resolve(service.ensure())
    assert api.users[SERVICE].admin and api.users[SERVICE].displayname == "U社"
    resolve(service.ensure())  # the second start finds it


def test_ensure_refuses_an_existing_non_admin_account(api: FakeModuleApi) -> None:
    api.login("usir-service")
    with pytest.raises(ServiceAccountError, match="not a server admin"):
        resolve(service_for(api).ensure())


class Unreachable:
    """An ``HttpSender`` that fails like a listener that is not up yet, ``failures`` times."""

    def __init__(self, admin: FakeAdminApi, failures: int) -> None:
        self.admin = admin
        self.failures = failures

    async def send(self, method: str, url: str, headers: dict[str, str], body: bytes | None) -> Any:
        if self.failures:
            self.failures -= 1
            raise ConnectionRefusedError("nobody listening")
        return await self.admin.send(method, url, headers, body)


def test_the_service_account_is_exempt_from_rate_limits(api: FakeModuleApi) -> None:
    service = service_for(api)
    resolve(service.ensure())
    admin = FakeAdminApi(api)
    sender = Unreachable(admin, failures=2)
    client = SynapseAdminClient(service, "http://127.0.0.1:8008", sender)
    before = api.clock.now_ms
    resolve(set_up_service_account(client, service, api.sleep))
    # Synapse's own override, with 0 messages per second: every limiter lets it through.
    assert api.ratelimit_overrides == {SERVICE: (0, 0)}
    call = admin.calls[0]
    assert (call.method, call.path) == (
        "POST",
        "/v1/users/%40usir-service%3Ahs1.usir.test/override_ratelimit",
    )
    assert call.body == {"messages_per_second": 0, "burst_count": 0}
    assert api.clock.now_ms - before == 1500  # waited 0.5 s, then 1 s
    assert api.ratelimit_override_callbacks == []  # the module callback is not used


def test_without_the_admin_api_start_up_gives_up(api: FakeModuleApi) -> None:
    service = service_for(api)
    resolve(service.ensure())
    client = SynapseAdminClient(
        service, "http://127.0.0.1:8008", Unreachable(FakeAdminApi(api), 99)
    )
    with pytest.raises(ServiceAccountError, match="admin_api_base_url"):
        resolve(set_up_service_account(client, service, api.sleep, delays=(1.0, 2.0)))
    assert api.ratelimit_overrides == {}


@pytest.mark.parametrize(
    ("status", "body", "error"),
    [
        (403, {"errcode": "M_FORBIDDEN"}, AdminApiError),
        (200, {}, ServiceAccountError),
        (200, {"messages_per_second": 5, "burst_count": 10}, ServiceAccountError),
    ],
)
def test_refusals_of_the_exemption_fail_at_once(
    api: FakeModuleApi, status: int, body: dict[str, Any], error: type[Exception]
) -> None:
    service = service_for(api)
    resolve(service.ensure())
    admin = FakeAdminApi(api)
    admin.respond("POST", r"/v1/users/.*/override_ratelimit", status, body)
    client = SynapseAdminClient(service, "http://127.0.0.1:8008", admin)
    before = api.clock.now_ms
    with pytest.raises(error):
        resolve(set_up_service_account(client, service, api.sleep))
    assert api.clock.now_ms == before  # no retries


@pytest.mark.parametrize(
    ("method", "path"),
    [
        ("POST", r"/v1/users/.*/override_ratelimit"),
        ("GET", r"/v2/users/.*/devices"),
        ("POST", r"/v2/users/.*/delete_devices"),
    ],
)
def test_server_errors_are_tried_again(api: FakeModuleApi, method: str, path: str) -> None:
    api.login("usir-service", admin=True)  # a device of an earlier start
    service = service_for(api)
    admin = FakeAdminApi(api)
    client = SynapseAdminClient(service, "http://127.0.0.1:8008", admin)
    admin.respond(method, path, 502, {})
    with pytest.raises(ServiceAccountError, match="502"):
        resolve(set_up_service_account(client, service, api.sleep, delays=(1.0,)))
    refused = [c for c in admin.calls if c.method == method and re.fullmatch(path, c.path)]
    assert len(refused) == 2
    admin.responses.clear()
    resolve(set_up_service_account(client, service, api.sleep, delays=()))
    assert api.users[SERVICE].devices == {service.device_id}


def test_every_start_takes_a_new_token_and_logs_the_earlier_ones_out(
    api: FakeModuleApi, caplog: pytest.LogCaptureFixture
) -> None:
    caplog.set_level(logging.DEBUG)
    first, _ = start(api)
    old = resolve(first.access_token())
    assert api.access_tokens == {old: (SERVICE, first.device_id)}
    assert resolve(first.access_token()) == old  # the same one while it runs
    # Two more devices, as a renewal and an admin may leave them; nobody else's go.
    api.login("usir-service", admin=True)
    resolve(api.register_device(SERVICE, "USIRSERVICE"))
    alice = api.login("alice")

    second, admin = start(api)
    new = resolve(second.access_token())
    assert new != old and second.device_id != first.device_id
    assert set(api.access_tokens) == {new, alice}
    assert api.users[SERVICE].devices == {second.device_id}
    assert resolve(admin.list_devices("@alice:hs1.usir.test")) != []  # it works
    for token in (old, new):
        assert token not in caplog.text


def test_the_modules_tables_hold_no_token(api: FakeModuleApi) -> None:
    service, _ = start(api)
    token = resolve(service.access_token())
    assert "usir_common_service_account" not in api.db.tables()
    for table in sorted(api.db.tables()):
        rows = api.db.query(f"SELECT * FROM {table}")  # noqa: S608
        assert not any(token in str(value) for row in rows for value in row), table


def test_renew_replaces_a_rejected_token(api: FakeModuleApi) -> None:
    service = service_for(api)
    resolve(service.ensure())
    old = resolve(service.access_token())
    assert service.device_id is not None
    api.delete_device(SERVICE, service.device_id)  # e.g. someone logged the device out
    new = resolve(service.renew(old))
    assert new != old and api.access_tokens == {new: (SERVICE, service.device_id)}
    # A caller that saw the old token being rejected gets the new one, not a third.
    assert resolve(service.renew(old)) == new
    assert len(api.access_tokens) == 1


def client(api: FakeModuleApi) -> tuple[SynapseAdminClient, FakeAdminApi]:
    service = service_for(api)
    resolve(service.ensure())
    admin = FakeAdminApi(api)
    return SynapseAdminClient(service, "http://127.0.0.1:8008/", admin), admin


@pytest.mark.parametrize(
    ("call", "method", "path", "body"),
    [
        (
            lambda c: c.purge_history("!r:hs1.usir.test", 1000),
            "POST",
            "/v1/purge_history/%21r%3Ahs1.usir.test",
            {"delete_local_events": True, "purge_up_to_ts": 1000},
        ),
        (lambda c: c.purge_status("p1"), "GET", "/v1/purge_history_status/p1", None),
        (
            lambda c: c.delete_media("hs1.usir.test", "abc"),
            "DELETE",
            "/v1/media/hs1.usir.test/abc",
            None,
        ),
        (
            lambda c: c.quarantine_media("hs2.usir.test", "x/y"),
            "POST",
            "/v1/media/quarantine/hs2.usir.test/x%2Fy",
            {},
        ),
        (
            lambda c: c.unquarantine_media("hs2.usir.test", "x/y"),
            "POST",
            "/v1/media/unquarantine/hs2.usir.test/x%2Fy",
            {},
        ),
        (
            lambda c: c.media_info("hs1.usir.test", "abc"),
            "GET",
            "/v1/media/hs1.usir.test/abc",
            None,
        ),
        (
            lambda c: c.logout_devices("@a:hs1.usir.test", ["D1"]),
            "POST",
            "/v2/users/%40a%3Ahs1.usir.test/delete_devices",
            {"devices": ["D1"]},
        ),
        (
            lambda c: c.set_suspended("@a:hs1.usir.test", True),
            "PUT",
            "/v1/suspend/%40a%3Ahs1.usir.test",
            {"suspend": True},
        ),
        (
            lambda c: c.deactivate("@a:hs1.usir.test", erase=True),
            "POST",
            "/v1/deactivate/%40a%3Ahs1.usir.test",
            {"erase": True},
        ),
        (
            lambda c: c.delete_room("!r:hs1.usir.test", block=True),
            "DELETE",
            "/v2/rooms/%21r%3Ahs1.usir.test",
            {"block": True, "purge": True},
        ),
        (lambda c: c.delete_status("d1"), "GET", "/v2/rooms/delete_status/d1", None),
        (lambda c: c.list_rooms(), "GET", "/v1/rooms?from=0&limit=100", None),
        (lambda c: c.list_rooms(200, limit=50), "GET", "/v1/rooms?from=200&limit=50", None),
        (
            lambda c: c.room_members("!r:hs2.usir.test"),
            "GET",
            "/v1/rooms/%21r%3Ahs2.usir.test/members",
            None,
        ),
        (
            lambda c: c.destination("hs2.usir.test"),
            "GET",
            "/v1/federation/destinations/hs2.usir.test",
            None,
        ),
    ],
)
def test_admin_calls(api: FakeModuleApi, call: Any, method: str, path: str, body: Any) -> None:
    admin_client, admin = client(api)
    admin.respond("POST", "/v1/purge_history/.*", 200, {"purge_id": "p1"})
    admin.respond("GET", "/v1/purge_history_status/.*", 200, {"status": "complete"})
    admin.respond("DELETE", "/v2/rooms/[^/]+", 200, {"delete_id": "d1"})
    admin.respond("GET", "/v2/rooms/delete_status/.*", 200, {"status": "active"})
    admin.respond("GET", "/v1/federation/destinations/.*", 200, {"destination": "hs2.usir.test"})
    api.add_media("abc")
    resolve(call(admin_client))
    (sent,) = admin.calls
    assert (sent.method, sent.path, sent.body) == (method, path, body)
    assert sent.token == resolve(admin_client._service.access_token())


def test_admin_call_results(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    admin.respond("POST", "/v1/purge_history/.*", 200, {"purge_id": "p1"})
    admin.respond("GET", "/v1/purge_history_status/p1", 200, {"status": "complete"})
    admin.respond("GET", "/v2/users/.*/devices", 200, {"devices": [{"device_id": "A"}]})
    assert resolve(admin_client.purge_history("!r:hs1.usir.test", 5)) == "p1"
    assert resolve(admin_client.purge_status("p1")) == "complete"
    assert resolve(admin_client.list_devices("@a:hs1.usir.test")) == ["A"]


def test_rooms_page_by_page(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    first = {
        "offset": 0,
        "total_rooms": 3,
        "next_batch": 2,
        "rooms": [
            {
                "room_id": "!a:hs2.usir.test",
                "creator": "@usir-service:hs2.usir.test",
                "joined_local_members": 4,
                "name": "x",
            },
            # Only invited so far: Synapse does not know the creator yet.
            {"room_id": "!b:hs2.usir.test", "creator": "", "joined_local_members": 0},
        ],
    }
    last = {
        "offset": 2,
        "total_rooms": 3,
        "prev_batch": 0,
        "rooms": [
            {"room_id": "!c:hs1.usir.test", "creator": None, "joined_local_members": None},
        ],
    }
    admin.respond("GET", r"/v1/rooms\?from=0&limit=2", 200, first)
    admin.respond("GET", r"/v1/rooms\?from=2&limit=2", 200, last)
    page = resolve(admin_client.list_rooms(0, 2))
    assert page == RoomPage(
        (
            RoomSummary("!a:hs2.usir.test", "@usir-service:hs2.usir.test", 4),
            RoomSummary("!b:hs2.usir.test", "", 0),
        ),
        2,
    )
    assert page.next_start is not None
    page = resolve(admin_client.list_rooms(page.next_start, 2))
    assert page == RoomPage((RoomSummary("!c:hs1.usir.test", "", 0),), None)
    for start, limit in ((-1, 10), (0, 0), (0, 1001)):
        with pytest.raises(ValueError):
            resolve(admin_client.list_rooms(start, limit))


def test_room_members(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    members = ["@a:hs1.usir.test", "@b:hs2.usir.test"]
    admin.respond("GET", "/v1/rooms/[^/]+/members", 200, {"members": members, "total": 2})
    assert resolve(admin_client.room_members("!r:hs1.usir.test")) == members
    admin.respond("GET", "/v1/rooms/[^/]+/members", 404, {"errcode": "M_NOT_FOUND"})
    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.room_members("!gone:hs1.usir.test"))
    assert raised.value.code == 404


def test_the_fake_admin_api_suspends_accounts(api: FakeModuleApi) -> None:
    admin_client, _ = client(api)
    api.clock.advance(5000)
    user_id = resolve(api.register_user("dora"))
    info = resolve(api.get_userinfo_by_id(user_id))
    assert info is not None and not info.suspended
    assert info.creation_ts == START_MS // 1000 + 5  # seconds, as in Synapse
    resolve(admin_client.set_suspended(user_id, True))
    assert api.users[user_id].suspended
    info = resolve(api.get_userinfo_by_id(user_id))
    assert info is not None and info.suspended
    resolve(admin_client.set_suspended(user_id, False))
    assert not api.users[user_id].suspended


#: Synapse 1.167's answer for media uploaded here, field for field.
LOCAL_MEDIA_INFO = {
    "media_origin": None,
    "user_id": "@a:hs1.usir.test",
    "media_id": "abc",
    "media_type": "image/jpeg",
    "media_length": 2048,
    "upload_name": "holiday.jpg",
    "created_ts": 1700000000000,
    "filesystem_id": None,
    "url_cache": None,
    "last_access_ts": 1700000001000,
    "quarantined_by": None,
    "authenticated": True,
    "safe_from_quarantine": False,
    "sha256": "00" * 32,
}


def test_media_info(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    admin.respond("GET", "/v1/media/hs1.usir.test/abc", 200, {"media_info": LOCAL_MEDIA_INFO})
    assert resolve(admin_client.media_info("hs1.usir.test", "abc")) == MediaInfo(
        server_name="hs1.usir.test",
        media_id="abc",
        user_id="@a:hs1.usir.test",
        media_type="image/jpeg",
        media_length=2048,
        created_ts=1700000000000,
        quarantined=False,
    )
    remote = {
        **LOCAL_MEDIA_INFO,
        "media_origin": "hs2.usir.test",
        "user_id": None,
        "filesystem_id": "f1",
        "quarantined_by": "@admin:hs1.usir.test",
    }
    admin.respond("GET", "/v1/media/hs2.usir.test/abc", 200, {"media_info": remote})
    info = resolve(admin_client.media_info("hs2.usir.test", "abc"))
    assert info is not None and info.user_id is None and info.quarantined
    # An upload created ahead of its content has no length yet.
    pending = {**LOCAL_MEDIA_INFO, "media_id": "new", "media_length": None}
    admin.respond("GET", "/v1/media/hs1.usir.test/new", 200, {"media_info": pending})
    info = resolve(admin_client.media_info("hs1.usir.test", "new"))
    assert info is not None and info.media_length is None


def test_unknown_media_is_none_but_an_unknown_route_is_an_error(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    assert resolve(admin_client.media_info("hs1.usir.test", "gone")) is None
    admin.respond("GET", "/v1/media/.*", 404, {"errcode": "M_UNRECOGNIZED"})
    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.media_info("hs1.usir.test", "gone"))
    assert raised.value.code == 404


def test_the_fake_admin_api_keeps_media(api: FakeModuleApi) -> None:
    admin_client, _ = client(api)
    api.clock.advance(5000)
    api.add_media("abc", user_id="@a:hs1.usir.test", media_type="video/mp4", media_length=9)
    api.add_media("xyz", server_name="hs2.usir.test", user_id="@b:hs2.usir.test")
    local = resolve(admin_client.media_info("hs1.usir.test", "abc"))
    assert local == MediaInfo(
        "hs1.usir.test", "abc", "@a:hs1.usir.test", "video/mp4", 9, START_MS + 5000, False
    )
    remote = resolve(admin_client.media_info("hs2.usir.test", "xyz"))
    assert remote is not None and remote.user_id is None  # as Synapse shows remote media

    resolve(admin_client.quarantine_media("hs2.usir.test", "xyz"))
    assert api.media[("hs2.usir.test", "xyz")].quarantined_by == SERVICE
    remote = resolve(admin_client.media_info("hs2.usir.test", "xyz"))
    assert remote is not None and remote.quarantined
    resolve(admin_client.unquarantine_media("hs2.usir.test", "xyz"))
    assert api.media[("hs2.usir.test", "xyz")].quarantined_by is None
    resolve(admin_client.quarantine_media("hs1.usir.test", "unknown"))  # no-op, like Synapse

    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.delete_media("hs2.usir.test", "xyz"))
    assert raised.value.code == 400  # only this server's media
    resolve(admin_client.delete_media("hs1.usir.test", "abc"))
    assert ("hs1.usir.test", "abc") not in api.media
    assert resolve(admin_client.media_info("hs1.usir.test", "abc")) is None
    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.delete_media("hs1.usir.test", "abc"))
    assert raised.value.code == 404


def test_logout_of_every_device(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    admin.respond("GET", "/v2/users/.*/devices", 200, {"devices": [{"device_id": "A"}]})
    resolve(admin_client.logout_devices("@a:hs1.usir.test"))
    assert [(c.method, c.body) for c in admin.calls] == [
        ("GET", None),
        ("POST", {"devices": ["A"]}),
    ]
    admin.respond("GET", "/v2/users/.*/devices", 200, {"devices": []})
    resolve(admin_client.logout_devices("@b:hs1.usir.test"))
    assert len(admin.calls) == 3  # nothing to delete: no second call


def test_destinations(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    admin.respond("GET", "/v1/federation/destinations/up.example", 200, {"failure_ts": None})
    admin.respond(
        "GET",
        "/v1/federation/destinations/down.example",
        200,
        {"failure_ts": 10, "retry_last_ts": 20, "retry_interval": 30},
    )
    admin.respond("GET", "/v1/federation/destinations/new.example", 404, {"errcode": "M_NOT_FOUND"})
    assert resolve(admin_client.destination("up.example")) == Destination(
        "up.example", False, None, None
    )
    assert resolve(admin_client.destination("down.example")) == Destination(
        "down.example", True, 20, 30
    )
    assert resolve(admin_client.destination("new.example")) is None


def test_a_destination_is_tried_again_at_once(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    path = "/v1/federation/destinations/{}/reset_connection"
    admin.respond("POST", path.format("down.example"), 200, {})
    admin.respond("POST", path.format("up.example"), 400, {"errcode": "M_UNKNOWN"})
    admin.respond("POST", path.format("new.example"), 404, {"errcode": "M_NOT_FOUND"})
    admin.respond("POST", path.format("odd.example"), 500, {"errcode": "M_UNKNOWN"})
    assert resolve(admin_client.retry_destination("down.example")) is True
    assert resolve(admin_client.retry_destination("up.example")) is False
    assert resolve(admin_client.retry_destination("new.example")) is False
    with pytest.raises(AdminApiError):
        resolve(admin_client.retry_destination("odd.example"))


def test_a_rejected_token_is_renewed_once(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    service = admin_client._service
    old = resolve(service.access_token())
    assert service.device_id is not None
    api.delete_device(SERVICE, service.device_id)
    admin.respond("GET", "/v1/purge_history_status/p1", 200, {"status": "active"})
    assert resolve(admin_client.purge_status("p1")) == "active"
    first, second = admin.calls
    assert first.token == old and second.token != old
    assert api.access_tokens == {second.token: (SERVICE, service.device_id)}


ROOM = "!room:hs1.usir.test"
MESSAGE = {
    "type": "m.room.message",
    "room_id": ROOM,
    "sender": "@a:hs1.usir.test",
    "event_id": "$message",
    "origin_server_ts": 1700000000000,
    "content": {"msgtype": "m.text", "body": "reported"},
    "unsigned": {"age": 5},
}


def test_an_event_by_its_id(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    api.events["$message"] = MESSAGE
    assert resolve(admin_client.event(ROOM, "$message")) == MESSAGE
    call = admin.calls[-1]
    path, query = call.path.split("?", 1)
    assert (call.method, path) == ("GET", "/v1/rooms/%21room%3Ahs1.usir.test/context/%24message")
    # Nothing around the event, and of the state only the sender's membership, which the
    # filter drops as well.
    assert parse_qs(query) == {
        "limit": ["0"],
        "filter": ['{"lazy_load_members":true,"types":["org.usir.none"]}'],
    }


def test_an_event_this_server_does_not_have_in_the_room_is_none(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    api.events["$message"] = MESSAGE
    assert resolve(admin_client.event(ROOM, "$unknown")) is None  # 404 M_NOT_FOUND
    assert resolve(admin_client.event("!other:hs1.usir.test", "$message")) is None  # M_UNKNOWN
    # An answer for another room than asked for is not taken either.
    admin.respond("GET", "/v1/rooms/.*/context/.*", 200, {"event": MESSAGE})
    assert resolve(admin_client.event("!other:hs1.usir.test", "$message")) is None


@pytest.mark.parametrize(
    ("status", "errcode"), [(404, "M_UNRECOGNIZED"), (500, "M_UNKNOWN"), (403, "M_FORBIDDEN")]
)
def test_other_failures_to_read_an_event_are_errors(
    api: FakeModuleApi, status: int, errcode: str
) -> None:
    admin_client, admin = client(api)
    admin.respond("GET", "/v1/rooms/.*/context/.*", status, {"errcode": errcode})
    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.event(ROOM, "$message"))
    assert (raised.value.code, raised.value.errcode) == (status, errcode)
    assert "filter" not in str(raised.value)  # the query stays out of the message


def test_errors(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    admin.respond("GET", "/v1/purge_history_status/gone", 404, {"errcode": "M_NOT_FOUND"})
    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.purge_status("gone"))
    assert (raised.value.code, raised.value.errcode) == (404, "M_NOT_FOUND")
    assert "/v1/purge_history_status/gone" in str(raised.value)

    api.users[SERVICE].admin = False  # someone demoted the service account
    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.purge_status("p1"))
    assert raised.value.code == 403


def test_a_token_that_keeps_failing_is_an_error(api: FakeModuleApi) -> None:
    admin_client, _ = client(api)

    class AlwaysRejected(FakeAdminApi):
        async def send(self, method: str, url: str, headers: dict[str, str], body: bytes | None):  # type: ignore[no-untyped-def]
            api.access_tokens.clear()
            return await super().send(method, url, headers, body)

    admin_client._sender = AlwaysRejected(api)
    with pytest.raises(AdminApiError) as raised:
        resolve(admin_client.purge_status("p1"))
    assert (raised.value.code, raised.value.errcode) == (401, "M_UNKNOWN_TOKEN")
