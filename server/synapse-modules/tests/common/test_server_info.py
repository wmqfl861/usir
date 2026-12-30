# SPDX-License-Identifier: AGPL-3.0-only
"""GET /_usir/client/v1/server_info: defaults, contributions, and the route."""

from __future__ import annotations

from typing import Any

import pytest

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import Group
from usir_synapse.common.server_info import ServerInfo
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve

PATH = constants.HTTP_CLIENT_V1 + "/server_info"


def build(info: ServerInfo) -> dict[str, Any]:
    return resolve(info.build())


def test_defaults_when_nobody_contributes() -> None:
    assert build(ServerInfo("hs1.usir.test", "1.2.3")) == {
        "v": 1,
        "server_name": "hs1.usir.test",
        "module_version": "1.2.3",
        "registration": {"methods": [], "login_methods": [], "invite_code_required": False},
        "retention": {},
        "limits": {},
        "relay": {"available": False},
        "directory": False,
        "announcements": [],
        "contact": {},
    }


def test_contributions_sync_and_async() -> None:
    info = ServerInfo("hs1.usir.test", "1")

    async def relay() -> dict[str, Any]:
        return {"available": True, "max_file_bytes": 10}

    info.provide("relay", relay, owner="wp1")
    info.provide("directory", lambda: True, owner="wp10")
    info.provide("limits", lambda: {"channels_per_community": 50}, owner="wp2")
    info.provide("limits", lambda: {"communities_per_account": 5}, owner="wp10")
    body = build(info)
    assert body["relay"] == {"available": True, "max_file_bytes": 10}
    assert body["directory"] is True
    assert body["limits"] == {"channels_per_community": 50, "communities_per_account": 5}


def test_providers_run_on_every_request() -> None:
    info = ServerInfo("hs1.usir.test", "1")
    value = {"announcements": [{"id": "a", "ts": 1, "body": "x"}]}
    info.provide("announcements", lambda: value["announcements"], owner="wp10")
    assert build(info)["announcements"][0]["id"] == "a"
    value["announcements"] = []
    assert build(info)["announcements"] == []


def test_mistakes_of_providers() -> None:
    info = ServerInfo("hs1.usir.test", "1")
    info.provide("relay", lambda: {"available": False}, owner="wp1")
    with pytest.raises(ValueError, match="provided by wp1"):
        info.provide("relay", lambda: {}, owner="wp2")
    with pytest.raises(ValueError, match="no section"):
        info.provide("weather", lambda: {}, owner="wp2")
    info.provide("limits", lambda: {"a": 1}, owner="wp2")
    info.provide("limits", lambda: {"a": 2}, owner="wp10")
    with pytest.raises(ValueError, match="provides"):
        build(info)
    other = ServerInfo("hs1.usir.test", "1")
    other.provide("retention", lambda: [], owner="wp2")
    with pytest.raises(TypeError):
        build(other)


def test_the_route_is_public() -> None:
    api = FakeModuleApi()
    module = UsirModule(UsirModule.parse_config({"subpackages": []}), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(module.started)
    status, body = resolve(
        module.ctx.router.dispatch(Group.CLIENT, FakeRequest("GET", PATH))  # type: ignore[arg-type]
    )
    assert status == 200
    assert body["server_name"] == "hs1.usir.test" and body["registration"]["methods"] == []
    assert isinstance(body["module_version"], str) and body["module_version"]
