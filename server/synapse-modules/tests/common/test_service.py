# SPDX-License-Identifier: AGPL-3.0-only
"""The service account and the client of the local Synapse admin API."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.module_api import RatelimitOverride

from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.service import (
    DEVICE_ID,
    AdminApiError,
    Destination,
    ServiceAccount,
    ServiceAccountError,
    SynapseAdminClient,
)
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve

SERVICE = "@usir-service:hs1.usir.test"


@pytest.fixture
def api() -> FakeModuleApi:
    api = FakeModuleApi()
    resolve(migrate(api, package_migrations()))
    return api


def service_for(api: FakeModuleApi) -> ServiceAccount:
    return ServiceAccount(api, "usir-service", api.get_current_time_msec)  # type: ignore[arg-type]


def stored_tokens(api: FakeModuleApi) -> list[tuple[Any, ...]]:
    return api.db.query("SELECT user_id, device_id, access_token FROM usir_common_service_account")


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


def test_rate_limits_do_not_apply_to_the_service_account(api: FakeModuleApi) -> None:
    service = service_for(api)
    service.register_callbacks()
    (callback,) = api.ratelimit_override_callbacks
    override = resolve(callback(SERVICE, "rc_message"))
    assert override == RatelimitOverride(per_second=0.0, burst_count=0)
    assert resolve(callback("@alice:hs1.usir.test", "rc_message")) is None


def test_the_token_is_kept_across_restarts(api: FakeModuleApi) -> None:
    service = service_for(api)
    resolve(service.ensure())
    token = resolve(service.access_token())
    assert api.access_tokens[token] == (SERVICE, DEVICE_ID)
    assert stored_tokens(api) == [(SERVICE, DEVICE_ID, token)]
    assert resolve(service.access_token()) == token

    restarted = service_for(api)
    assert resolve(restarted.access_token()) == token
    assert len(api.access_tokens) == 1  # no new token piled up


def test_renew_replaces_a_rejected_token_on_the_same_device(api: FakeModuleApi) -> None:
    service = service_for(api)
    resolve(service.ensure())
    old = resolve(service.access_token())
    api.delete_device(SERVICE, DEVICE_ID)  # e.g. someone logged the device out
    new = resolve(service.renew(old))
    assert new != old and api.access_tokens[new] == (SERVICE, DEVICE_ID)
    assert stored_tokens(api) == [(SERVICE, DEVICE_ID, new)]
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


def test_a_rejected_token_is_renewed_once(api: FakeModuleApi) -> None:
    admin_client, admin = client(api)
    old = resolve(admin_client._service.access_token())
    api.delete_device(SERVICE, DEVICE_ID)
    admin.respond("GET", "/v1/purge_history_status/p1", 200, {"status": "active"})
    assert resolve(admin_client.purge_status("p1")) == "active"
    first, second = admin.calls
    assert first.token == old and second.token != old
    assert api.access_tokens[second.token] == (SERVICE, DEVICE_ID)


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
