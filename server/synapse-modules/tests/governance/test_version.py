# SPDX-License-Identifier: AGPL-3.0-only
"""GET /_usir/public/v1/version: the module and its public features (AC9, C6)."""

from __future__ import annotations

from typing import Any

from usir_synapse import UsirModule
from usir_synapse.common.router import Access, Call, Group
from usir_synapse.common.server_info import module_version
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance.version import VERSION_LIMIT


def load(raw: dict[str, Any]) -> UsirModule:
    api = FakeModuleApi()
    module = UsirModule(UsirModule.parse_config(raw), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(module.started)
    return module


def version(module: UsirModule, address: str = "203.0.113.7") -> tuple[int, Any]:
    request = FakeRequest("GET", Group.PUBLIC.value + "/version", client_address=address)
    try:
        return resolve(module.ctx.router.dispatch(Group.PUBLIC, request))  # type: ignore[arg-type]
    except Exception as e:
        return e.code, e.error_dict(None)  # type: ignore[attr-defined]


def test_version_without_public_features() -> None:
    status, body = version(load({"subpackages": ["governance"]}))
    assert status == 200
    assert body == {"v": 1, "module_version": module_version(), "features": []}


def test_features_are_the_public_routes_of_the_enabled_subpackages() -> None:
    module = load(
        {
            "subpackages": ["governance", "directory"],
            "directory": {"url": "https://directory.usir.test"},
        }
    )
    assert version(module)[1]["features"] == ["listing"]

    async def handler(call: Call) -> tuple[int, dict[str, Any]]:
        return 200, {}

    # Added later, by sub-packages that set up after governance.
    router = module.ctx.router
    router.add(Group.PUBLIC, "GET", "/join_info/{space_id}", handler, access=Access.NONE, owner="x")
    router.add(Group.PUBLIC, "POST", "/reports/inbound", handler, access=Access.NONE, owner="x")
    router.add(Group.PUBLIC, "GET", "/reports/{report_id}", handler, access=Access.NONE, owner="x")
    router.add(Group.PUBLIC, "GET", "/Odd", handler, access=Access.NONE, owner="x")
    router.add(Group.CLIENT, "GET", "/private_thing", handler, access=Access.USER, owner="x")
    assert version(module)[1]["features"] == ["join_info", "listing", "reports"]


def test_no_listing_feature_without_a_directory() -> None:
    module = load({"subpackages": ["governance", "directory"]})
    assert version(module)[1]["features"] == []


def test_version_is_rate_limited_by_address() -> None:
    module = load({"subpackages": ["governance"]})
    for _ in range(VERSION_LIMIT.burst):
        assert version(module)[0] == 200
    status, body = version(module)
    assert (status, body["errcode"]) == (429, "M_LIMIT_EXCEEDED")
    assert version(module, "198.51.100.3")[0] == 200
