# SPDX-License-Identifier: AGPL-3.0-only
"""The module entry: configuration, start-up, and the sub-package shells."""

from __future__ import annotations

import importlib
from ipaddress import ip_network
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

import usir_synapse
from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.context import (
    DEFAULT_ADMIN_API_BASE_URL,
    FEATURE_SUBPACKAGES,
    ModuleContext,
    UsirConfig,
    build_context,
    parse_config,
)
from usir_synapse.common.router import Access, Call, Group, router_for
from usir_synapse.common.testing import (
    START_MS,
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    resolve,
)

SERVICE = "@usir-service:hs1.usir.test"
OWNERS = {
    "auth": "wp1",
    "relay": "wp1",
    "dm": "wp1",
    "community": "wp2",
    "retention": "wp2",
    "media": "wp2",
    "governance": "wp10",
    "directory": "wp10",
}


def load(api: FakeModuleApi, raw: dict[str, Any] | None = None) -> UsirModule:
    return UsirModule(UsirModule.parse_config(raw), api, http=FakeAdminApi(api))  # type: ignore[arg-type]


# -- configuration ---------------------------------------------------------------


@pytest.mark.parametrize(
    "name",
    ["hs1.usir.test", "hs1.usir.test:8448", "192.0.2.1", "[2001:db8::1]:8448", "a" * 220],
)
def test_a_server_name_of_account_id_md(name: str) -> None:
    assert load(FakeModuleApi(server_name=name)).ctx.api.server_name == name


@pytest.mark.parametrize(
    "name",
    [
        "HS1.usir.test",
        "[2001:DB8::1]",
        "hs1_usir.test",
        "hs1.usir.test:",
        "hs1.usir.test:123456",
        "hs1.usir.test/x",
        "hs1.usir.test\n",
        "a" * 221,
        "",
    ],
)
def test_the_module_does_not_start_under_another_name(name: str) -> None:
    with pytest.raises(ValueError, match="in lower case and at most 220 characters"):
        load(FakeModuleApi(server_name=name))


def test_default_config() -> None:
    config = parse_config(None)
    assert config == parse_config({})
    assert config.service_localpart == UsirConfig().service_localpart == "usir-service"
    assert config.subpackages == FEATURE_SUBPACKAGES
    assert config.admin_api_base_url == DEFAULT_ADMIN_API_BASE_URL
    assert config.sections == {sub: {} for sub in FEATURE_SUBPACKAGES}


def test_config_values() -> None:
    config = parse_config(
        {
            "service_localpart": "svc",
            "admin_api_base_url": "http://127.0.0.1:9000",
            "subpackages": ["dm", "auth"],
            "tunables": {"auth.captcha": "high"},
            "admin_origins": ["https://Admin.usir.test:443/"],
            "dm": {"option": 1},
        }
    )
    assert config.service_localpart == "svc"
    assert config.subpackages == ("auth", "dm")  # always in package order
    assert config.tunables == {"auth.captcha": "high"}
    assert config.admin_origins == ("https://admin.usir.test",)
    assert config.sections["dm"] == {"option": 1}
    assert config.client_address_header is None and config.trusted_proxies == ()


def test_client_address_config() -> None:
    config = parse_config(
        {
            "client_address_header": "X-Usir-Client-Address",
            "trusted_proxies": ["172.30.0.10", "fd00::/8", "10.1.2.3/24"],
        }
    )
    assert config.client_address_header == "X-Usir-Client-Address"
    assert config.trusted_proxies == (
        ip_network("172.30.0.10/32"),
        ip_network("fd00::/8"),
        ip_network("10.1.2.0/24"),
    )
    api = FakeModuleApi()
    load(api, {"client_address_header": "X-Usir-Client-Address", "trusted_proxies": ["::1"]})
    policy = router_for(api).address_policy  # type: ignore[arg-type]
    assert policy.header == "X-Usir-Client-Address"
    assert policy.trusted_proxies == (ip_network("::1/128"),)


def test_the_back_end_may_be_served_from_the_configured_origins() -> None:
    api = FakeModuleApi()
    load(api, {"admin_origins": ["https://Admin.usir.test:443/"]})
    assert "https://admin.usir.test" in router_for(api).admin_origins  # type: ignore[arg-type]


@pytest.mark.parametrize(
    "raw",
    [
        {"unknown": 1},
        {"service_localpart": ""},
        {"service_localpart": "Service"},
        {"service_localpart": "a:b"},
        {"service_localpart": "svc\n"},
        {"service_localpart": 3},
        {"admin_api_base_url": "127.0.0.1:8008"},
        {"subpackages": "auth"},
        {"subpackages": ["common"]},
        {"subpackages": [["auth"]]},
        {"tunables": []},
        {"admin_origins": "https://a.example"},
        {"admin_origins": ["https://a.example/admin"]},
        {"admin_origins": ["null"]},
        {"admin_origins": [1]},
        {"auth": []},
        {"client_address_header": "X-Usir-Client-Address"},
        {"client_address_header": "X-Forwarded-For", "trusted_proxies": ["127.0.0.1"]},
        {"client_address_header": "Forwarded", "trusted_proxies": ["127.0.0.1"]},
        {"client_address_header": "X Usir", "trusted_proxies": ["127.0.0.1"]},
        {"client_address_header": "X-Usir\n", "trusted_proxies": ["127.0.0.1"]},
        {"client_address_header": 1, "trusted_proxies": ["127.0.0.1"]},
        {"trusted_proxies": "127.0.0.1"},
        {"trusted_proxies": ["proxy.internal"]},
    ],
)
def test_bad_config(raw: dict[str, Any]) -> None:
    with pytest.raises(ValueError):
        parse_config(raw)


# -- start-up ------------------------------------------------------------------------


def test_start_up_on_the_main_process() -> None:
    api = FakeModuleApi()
    module = load(api)
    assert resolve(module.started) is True
    ctx = module.ctx
    assert ctx.gate.is_open and ctx.is_main_process
    assert "usir_common_tunables" in api.db.tables()
    assert api.users[SERVICE].admin
    # Exempt from Synapse's rate limits through the admin API, with a token of its own.
    assert api.ratelimit_overrides == {SERVICE: (0, 0)}
    assert api.users[SERVICE].devices == {ctx.service.device_id}
    assert api.ratelimit_override_callbacks == []
    assert sorted(api.resources) == sorted(
        [
            constants.HTTP_CLIENT_V1,
            constants.HTTP_ADMIN_V1,
            constants.HTTP_PUBLIC_V1,
            # Only for the ingress proxy, which does not pass it on from outside (ADR 0004).
            "/_usir/internal/v1/federation_check",
        ]
    )
    assert api.background_processes == ["usir_start"]


def test_workers_skip_migrations_and_the_service_account() -> None:
    main = FakeModuleApi()
    assert resolve(load(main).started)
    worker = FakeModuleApi(worker_name="client1", run_background_tasks=False)
    worker.db = main.db  # the same database
    worker.users = main.users
    interactions = len(main.db.interactions)
    module = load(worker)
    assert resolve(module.started) is True
    assert "usir_migrate" not in main.db.interactions[interactions:]
    assert not module.ctx.is_main_process


def test_failed_start_up_answers_503(caplog: pytest.LogCaptureFixture) -> None:
    api = FakeModuleApi()
    api.login("usir-service")  # exists, but not as an admin
    module = load(api)
    assert resolve(module.started) is False
    assert module.ctx.gate.is_open
    assert "usir_synapse failed to start" in caplog.text

    async def handler(call: Call) -> tuple[int, dict[str, Any]]:
        return 200, {}

    module.ctx.router.add(Group.PUBLIC, "GET", "/info", handler, access=Access.NONE, owner="wp10")
    request = FakeRequest("GET", f"{constants.HTTP_PUBLIC_V1}/info")
    with pytest.raises(SynapseError) as raised:
        resolve(module.ctx.router.dispatch(Group.PUBLIC, request))  # type: ignore[arg-type]
    assert (raised.value.code, raised.value.errcode) == (503, "USIR_SERVICE_UNAVAILABLE")


def test_loading_twice_is_refused() -> None:
    api = FakeModuleApi()
    load(api)
    with pytest.raises(RuntimeError, match="configured twice"):
        load(api)


def test_subpackages_get_setup_and_start(monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[tuple[str, Any]] = []
    dm = importlib.import_module("usir_synapse.dm")
    auth = importlib.import_module("usir_synapse.auth")

    def setup(ctx: ModuleContext, config: dict[str, Any]) -> None:
        calls.append(("setup", dict(config)))
        ctx.tunables.define("dm.request_limit", 5, doc="requests per day", minimum=0)

    async def start(ctx: ModuleContext) -> None:
        calls.append(("start", ctx.tunables.get("dm.request_limit")))

    monkeypatch.setattr(dm, "setup", setup)
    monkeypatch.setattr(dm, "start", start, raising=False)
    monkeypatch.setattr(auth, "setup", lambda ctx, config: calls.append(("auth", config)))
    api = FakeModuleApi()
    module = load(api, {"subpackages": ["dm"], "dm": {"x": 1}, "tunables": {"dm.request_limit": 9}})
    assert resolve(module.started) is True
    assert calls == [("setup", {"x": 1}), ("start", 9)]  # auth is not enabled


def test_a_failing_subpackage_start_fails_the_start(monkeypatch: pytest.MonkeyPatch) -> None:
    media = importlib.import_module("usir_synapse.media")

    async def start(ctx: ModuleContext) -> None:
        raise RuntimeError("boom")

    # A shell, whatever media's own setup returns: its module-level start is the one.
    monkeypatch.setattr(media, "setup", lambda ctx, config: None)
    monkeypatch.setattr(media, "start", start, raising=False)
    module = load(FakeModuleApi(), {"subpackages": ["media"]})
    assert resolve(module.started) is False


def test_unknown_tunables_in_the_config_fail_the_start() -> None:
    module = load(FakeModuleApi(), {"tunables": {"auth.nothing": 1}})
    assert resolve(module.started) is False


# -- the shells ----------------------------------------------------------------------


#: Sub-packages that are filled in; the others are still empty shells.
FILLED = ("auth", "relay")


@pytest.mark.parametrize("name", FEATURE_SUBPACKAGES)
def test_subpackage_owners(name: str) -> None:
    sub = importlib.import_module(f"usir_synapse.{name}")
    assert OWNERS[name] == sub.OWNER
    assert sub.__doc__ and f"({OWNERS[name].upper()})" in sub.__doc__


@pytest.mark.parametrize("name", [n for n in FEATURE_SUBPACKAGES if n not in FILLED])
def test_subpackage_shells(name: str) -> None:
    """The shells set up on a context of their own and take no options."""
    sub = importlib.import_module(f"usir_synapse.{name}")
    sub.setup(build_context(FakeModuleApi(), parse_config({})), {})  # type: ignore[arg-type]
    with pytest.raises(ValueError, match="no options"):
        sub.setup(build_context(FakeModuleApi(), parse_config({})), {"option": 1})  # type: ignore[arg-type]


def test_the_fake_module_api_records_module_callbacks() -> None:
    api = FakeModuleApi()

    async def callback(*args: Any) -> None:
        return None

    api.register_third_party_rules_callbacks(check_event_allowed=callback, on_new_event=None)
    api.register_spam_checker_callbacks(user_may_join_room=callback)
    api.register_media_repository_callbacks(get_media_upload_limits_for_user=callback)
    assert api.module_callbacks == {
        "check_event_allowed": [callback],
        "user_may_join_room": [callback],
        "get_media_upload_limits_for_user": [callback],
    }
    with pytest.raises(TypeError, match="no such callbacks"):
        api.register_spam_checker_callbacks(check_event_allowed=callback)
    api.register_spam_checker_callbacks(user_may_send_3pid_invite=callback)
    api.register_account_validity_callbacks(on_user_login=callback)
    api.register_password_auth_provider_callbacks(
        auth_checkers={("org.example.login", ("token",)): callback}, on_logged_out=callback
    )
    assert api.auth_checkers == {"org.example.login": (("token",), callback)}
    assert api.module_callbacks["on_logged_out"] == [callback]
    with pytest.raises(TypeError, match="no such callbacks"):
        api.register_password_auth_provider_callbacks(check_auth=callback)
    assert api.is_mine("@a:hs1.usir.test") and not api.is_mine("@a:hs2.usir.test")
    resolve(api.sleep(1.5))
    assert api.clock.now_ms == START_MS + 1500


@pytest.mark.parametrize("name", FILLED)
def test_filled_subpackages_refuse_unknown_options(name: str) -> None:
    with pytest.raises(ValueError, match="unknown options"):
        load(FakeModuleApi(), {"subpackages": [name], name: {"option": 1}})


def test_package_exports_the_module() -> None:
    assert usir_synapse.__all__ == ["UsirModule"]
    assert set(OWNERS) == set(FEATURE_SUBPACKAGES)
