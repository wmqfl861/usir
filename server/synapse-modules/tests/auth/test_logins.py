# SPDX-License-Identifier: AGPL-3.0-only
"""The login check: only grants of the module log in, each once, with its device."""

from __future__ import annotations

import re
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode
from usir_synapse.common.testing import resolve

REFUSED = "USIR_AUTH_LOGIN_NOT_ALLOWED"


def granted(server: Server, localpart: str = "alice", **kwargs: Any) -> dict[str, Any]:
    """An account verified by some method, and its login result."""
    user_id = server.api.get_qualified_user_id(localpart)
    if user_id not in server.api.users:
        resolve(server.api.register_user(localpart))
    kwargs.setdefault("kind", "email")
    kwargs.setdefault("new_account", True)
    return resolve(server.auth.logins.issue(user_id, **kwargs)).body()


def refused(server: Server, *args: Any, **kwargs: Any) -> str:
    with pytest.raises(SynapseError) as raised:
        resolve(server.api.matrix_login(*args, **kwargs))
    assert raised.value.code == 403
    return errcode(raised.value)


def grants(server: Server) -> int:
    return len(server.api.db.query("SELECT grant_id FROM usir_auth_login_grants"))


def test_the_login_result_has_the_shape_of_the_contract(server: Server) -> None:
    result = granted(server)
    assert set(result) == {
        "v",
        "login_token",
        "user_id",
        "device_id",
        "new_account",
        "takeover_required",
        "expires_in_ms",
    }
    assert re.fullmatch(r"[A-Z2-7]{16}", result["device_id"])
    assert result["expires_in_ms"] == server.auth.logins.token_lifetime_ms == 120_000
    token = server.api.login_token_info[result["login_token"]]
    assert token.auth_provider_id == "usir"


def test_the_granted_device_logs_in_once(server: Server) -> None:
    result = granted(server)
    server.matrix_login(result)
    assert server.api.devices("@alice:hs1.usir.test") == {result["device_id"]}
    assert grants(server) == 0
    # Another token for the same account and device, e.g. leaked from somewhere else:
    # the grant is gone, so the login check refuses it.
    other = resolve(server.api.create_login_token("@alice:hs1.usir.test", auth_provider_id="usir"))
    assert refused(server, other, result["device_id"]) == REFUSED


def test_the_device_id_must_be_the_granted_one(server: Server) -> None:
    result = granted(server)
    assert refused(server, result["login_token"], None) == REFUSED
    result = granted(server)
    assert refused(server, result["login_token"], "SOMEOTHERDEVICE1") == REFUSED
    assert server.api.devices("@alice:hs1.usir.test") == set()


@pytest.mark.parametrize("device_id", [["A"], {"A": 1}, 1, True, 1.5, "A\x00", "A\ud800"])
def test_what_names_no_device_is_refused(server: Server, device_id: Any) -> None:
    """Synapse hands on what the client wrote as its ``device_id``."""
    for kind in ("email", "dev"):
        result = granted(server, kind=kind)
        assert refused(server, result["login_token"], device_id) == REFUSED
    assert grants(server) == 2, "the check used a grant up"


def test_grants_are_per_account(server: Server) -> None:
    alice = granted(server, "alice")
    bob = resolve(server.api.register_user("bob"))
    bob_token = resolve(server.api.create_login_token(bob, auth_provider_id="usir"))
    assert refused(server, bob_token, alice["device_id"]) == REFUSED


@pytest.mark.parametrize("provider", [None, "oidc", "saml", "jwt", "USIR", ""])
def test_every_other_login_is_refused(server: Server, provider: str | None) -> None:
    """Passwords, other auth checkers (org.usir.reauth too), SSO, JWT, appservices."""
    result = granted(server)  # an unused grant exists, and does not help
    assert (
        refused(server, user_id="@alice:hs1.usir.test", auth_provider_id=provider, device_id=None)
        == REFUSED
    )
    assert (
        refused(
            server,
            user_id="@alice:hs1.usir.test",
            auth_provider_id=provider,
            device_id=result["device_id"],
        )
        == REFUSED
    )
    assert grants(server) == 1


def test_tokens_issued_by_others_are_refused(server: Server) -> None:
    result = granted(server)
    token = resolve(server.api.create_login_token("@alice:hs1.usir.test"))
    assert refused(server, token, result["device_id"]) == REFUSED


def test_the_service_account_never_logs_in(server: Server) -> None:
    service = server.module.ctx.service.user_id
    result = resolve(server.auth.logins.issue(service, kind="email", new_account=False)).body()
    assert refused(server, result["login_token"], result["device_id"]) == REFUSED


def test_grants_expire_with_their_token(server: Server) -> None:
    result = granted(server, lifetime_ms=10_000)
    longer = resolve(
        server.api.create_login_token(
            "@alice:hs1.usir.test", duration_in_ms=60_000, auth_provider_id="usir"
        )
    )
    server.api.clock.advance(10_000)
    assert refused(server, longer, result["device_id"]) == REFUSED


def test_the_sweep_removes_expired_grants(server: Server) -> None:
    granted(server, lifetime_ms=10_000)
    granted(server, lifetime_ms=60_000)
    server.api.clock.advance(30_000)
    server.run_sweep()
    assert grants(server) == 1


def test_development_grants_leave_the_device_open(server: Server) -> None:
    first = granted(server, kind="dev")
    second = granted(server, kind="dev", new_account=False)
    server.matrix_login(first, device_id=None)
    server.matrix_login(second, device_id="ANYTHING")
    assert len(server.api.devices("@alice:hs1.usir.test")) == 2
    assert second["takeover_required"] is False
    assert resolve(server.auth.takeovers.status("@alice:hs1.usir.test"))["state"] == "none"


def test_a_device_grant_is_preferred_over_an_open_one(server: Server) -> None:
    dev = granted(server, kind="dev")
    real = granted(server, kind="email", new_account=False)
    server.matrix_login(real)
    # The open development grant is still there for its own token.
    server.matrix_login(dev, device_id=None)
    assert grants(server) == 0


def test_unknown_kinds_are_a_bug(server: Server) -> None:
    with pytest.raises(ValueError):
        granted(server, kind="password")
