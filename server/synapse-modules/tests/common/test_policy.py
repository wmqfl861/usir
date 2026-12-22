# SPDX-License-Identifier: AGPL-3.0-only
"""The policy that governance installs: which servers and communities to deal with."""

from __future__ import annotations

import pytest

from usir_synapse import UsirModule
from usir_synapse.common.policy import Policy, server_of
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakePolicy, resolve


def test_without_governance_everything_is_allowed() -> None:
    policy = Policy()
    assert policy.server_allowed("hs2.usir.test")
    assert resolve(policy.server_allowed_now("hs2.usir.test"))
    assert not policy.community_blocked("!space:hs2.usir.test")


def test_an_installed_policy_decides() -> None:
    policy = Policy()
    fake = FakePolicy()
    policy.install(fake, owner="wp10")
    fake.blocked_servers.add("bad.example")
    fake.blocked_communities.add("!space:hs2.usir.test")
    assert not policy.server_allowed("bad.example")
    assert policy.server_allowed("hs2.usir.test")
    assert policy.community_blocked("!space:hs2.usir.test")
    assert not policy.community_blocked("!other:hs2.usir.test")


def test_a_server_not_met_yet_is_allowed_until_it_is_asked() -> None:
    policy = Policy()
    fake = FakePolicy()
    policy.install(fake, owner="wp10")
    fake.strange_servers.add("matrix.example")
    assert policy.server_allowed("matrix.example")
    assert not resolve(policy.server_allowed_now("matrix.example"))
    assert not policy.server_allowed("matrix.example")
    assert resolve(policy.server_allowed_now("hs2.usir.test"))


def test_only_one_policy() -> None:
    policy = Policy()
    policy.install(FakePolicy(), owner="wp10")
    with pytest.raises(RuntimeError, match="already installed by wp10"):
        policy.install(FakePolicy(), owner="wp2")


def test_answers_are_booleans() -> None:
    class Loose:
        def server_allowed(self, server_name: str) -> bool:
            return 1  # type: ignore[return-value]

        async def server_allowed_now(self, server_name: str) -> bool:
            return 0  # type: ignore[return-value]

        def community_blocked(self, space_id: str) -> bool:
            return None  # type: ignore[return-value]

    policy = Policy()
    policy.install(Loose(), owner="test")
    assert policy.server_allowed("x") is True
    assert resolve(policy.server_allowed_now("x")) is False
    assert policy.community_blocked("!s:x") is False


@pytest.mark.parametrize(
    ("matrix_id", "server_name"),
    [
        ("@alice:hs1.usir.test", "hs1.usir.test"),
        ("!room:hs2.usir.test", "hs2.usir.test"),
        ("@bob:example.org:8448", "example.org:8448"),
        ("@carol:[2001:db8::1]:8448", "[2001:db8::1]:8448"),
    ],
)
def test_server_of(matrix_id: str, server_name: str) -> None:
    assert server_of(matrix_id) == server_name


@pytest.mark.parametrize("bad", ["alice", "@alice:", ""])
def test_server_of_needs_a_server_name(bad: str) -> None:
    with pytest.raises(ValueError):
        server_of(bad)


def test_the_module_context_has_one() -> None:
    # Without governance, which installs its own policy (tests/governance/).
    api = FakeModuleApi()
    config = UsirModule.parse_config({"subpackages": ["auth", "relay"]})
    module = UsirModule(config, api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert module.ctx.policy.server_allowed("hs2.usir.test")
    assert module.ctx.policy.community_blocked("!s:hs2.usir.test") is False
    policy = FakePolicy()
    policy.blocked_servers.add("hs2.usir.test")
    module.ctx.policy.install(policy, owner="test")
    assert module.ctx.policy.server_allowed("hs2.usir.test") is False
