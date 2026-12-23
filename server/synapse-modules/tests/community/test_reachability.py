# SPDX-License-Identifier: AGPL-3.0-only
"""Whether this server reached another server recently: a probe of the other server's
federation ``/version``, kept for a minute, one probe at a time per server."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest
import yaml
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012
from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.module_api.errors import SynapseError
from twisted.internet import defer
from wp2_fakes import CLIENT, Server, assert_read_in_part, start_server

from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakePolicy, FakeRequest, resolve, started
from usir_synapse.community import reachability as rc

HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
CONTRACTS = Path(__file__).resolve().parents[4] / "contracts"
BASE = "https://contracts.invalid/"
PATH = "/_usir/client/v1/servers/{server_name}/reachability"


def operation() -> dict[str, Any]:
    spec = yaml.safe_load((CONTRACTS / "http" / "client-community.yaml").read_text())
    return dict(spec["paths"][PATH]["get"])


def answer_validator() -> Draft202012Validator:
    """The 200 answer of ``getServerReachability``, with the files its references reach."""
    registry: Registry = Registry()
    for name in ("http/client-community.yaml", "http/common.yaml"):
        contents = yaml.safe_load((CONTRACTS / name).read_text())
        registry = registry.with_resource(
            BASE + name, Resource.from_contents(contents, default_specification=DRAFT202012)
        )
    defs = json.loads((CONTRACTS / "events" / "defs.schema.json").read_text())
    registry = registry.with_resource(
        BASE + "events/defs.schema.json",
        Resource.from_contents(defs, default_specification=DRAFT202012),
    )
    schema = operation()["responses"]["200"]["content"]["application/json"]["schema"]
    return Draft202012Validator(
        {"$id": BASE + "http/client-community.yaml", **schema}, registry=registry
    )


VALID = answer_validator()


class Probes:
    """The probe of other servers: answers as told and counts the calls. With
    ``pending`` set, a probe waits for that Deferred."""

    def __init__(self) -> None:
        self.reachable = True
        self.calls: list[str] = []
        self.pending: defer.Deferred[bool] | None = None

    async def __call__(self, server_name: str) -> bool:
        self.calls.append(server_name)
        if self.pending is not None:
            return await self.pending
        return self.reachable


def probed(server_name: str = HS1) -> tuple[Server, Probes]:
    server = start_server(server_name)
    probes = Probes()
    server.community.reachability.probe = probes
    return server, probes


def request(server: Server, server_name: str, localpart: str = "member") -> Any:
    return server.module.ctx.router.dispatch(
        Group.CLIENT,
        FakeRequest(
            "GET",
            f"{CLIENT}/servers/{quote(server_name, safe='')}/reachability",
            access_token=server.api.login(localpart),
        ),
    )


def reach(server: Server, server_name: str, localpart: str = "member") -> dict[str, Any]:
    status, answer = resolve(request(server, server_name, localpart))
    assert status == 200
    VALID.validate(answer)
    return dict(answer)


def refused(server: Server, server_name: str, localpart: str = "member") -> SynapseError:
    with pytest.raises(SynapseError) as raised:
        resolve(request(server, server_name, localpart))
    return raised.value


def test_this_server_is_always_reachable() -> None:
    server, probes = probed()
    now = server.api.clock.now_ms
    assert reach(server, HS1) == {"v": 1, "reachable": True, "last_success_ts": now}
    assert probes.calls == []


def test_another_server_is_probed_at_most_once_a_minute() -> None:
    server, probes = probed()
    first = server.api.clock.now_ms
    assert reach(server, HS2) == {"v": 1, "reachable": True, "last_success_ts": first}
    server.api.clock.advance(rc.FRESH_MS - 1)
    assert reach(server, HS2) == {"v": 1, "reachable": True, "last_success_ts": first}
    assert probes.calls == [HS2]

    server.api.clock.advance(1)
    probes.reachable = False
    failed = server.api.clock.now_ms
    assert reach(server, HS2) == {
        "v": 1,
        "reachable": False,
        "last_success_ts": first,
        "last_failure_ts": failed,
    }
    server.api.clock.advance(rc.FRESH_MS)
    probes.reachable = True
    back = server.api.clock.now_ms
    assert reach(server, HS2) == {
        "v": 1,
        "reachable": True,
        "last_success_ts": back,
        "last_failure_ts": failed,
    }
    assert probes.calls == [HS2, HS2, HS2]


def test_a_server_never_reached_has_no_success_time() -> None:
    server, probes = probed()
    probes.reachable = False
    now = server.api.clock.now_ms
    assert reach(server, HS2) == {"v": 1, "reachable": False, "last_failure_ts": now}


def test_requests_during_a_probe_wait_for_it() -> None:
    server, probes = probed()
    probes.pending = defer.Deferred()
    waiting = [started(request(server, HS2, localpart)) for localpart in ("ann", "bob", "cat")]
    assert probes.calls == [HS2]
    assert not any(d.called for d in waiting)
    probes.pending.callback(False)
    answers = [resolve(d) for d in waiting]
    now = server.api.clock.now_ms
    assert answers == [(200, {"v": 1, "reachable": False, "last_failure_ts": now})] * 3
    assert probes.calls == [HS2]


def test_a_crowd_during_a_probe_is_answered() -> None:
    """The members of a big community when its server is down. With a lock that they took
    in turn, the first hundred were answered and nobody after them until a restart."""
    server, probes = probed()
    probes.pending = defer.Deferred()
    waiting = [started(request(server, HS2, f"member{i}")) for i in range(500)]
    probes.pending.callback(False)
    assert [resolve(d)[0] for d in waiting] == [200] * 500
    assert probes.calls == [HS2]


def test_servers_this_server_does_not_deal_with_are_not_probed() -> None:
    server, probes = probed()
    policy = FakePolicy()
    server.module.ctx.policy.install(policy, owner="test")
    policy.blocked_servers.add(HS2)
    error = refused(server, HS2)
    assert (error.code, error.errcode) == (403, "USIR_GOVERNANCE_SERVER_BLOCKED")
    assert probes.calls == []


@pytest.mark.parametrize("name", ["a b", "a:b", "[::1", "host:123456", "Host", "x" * 256])
def test_malformed_server_names_are_refused(name: str) -> None:
    server, probes = probed()
    error = refused(server, name)
    assert (error.code, error.errcode) == (400, "M_INVALID_PARAM")
    assert probes.calls == []


def test_reachability_is_rate_limited_per_account() -> None:
    server, probes = probed()
    for _ in range(rc.REACHABILITY_LIMIT.burst):
        reach(server, HS2)
    error = refused(server, HS2)
    assert (error.code, error.errcode) == (429, "M_LIMIT_EXCEEDED")
    reach(server, HS2, localpart="someone-else")
    assert probes.calls == [HS2]


def test_reachability_needs_a_login() -> None:
    server, _ = probed()
    call = server.module.ctx.router.dispatch(
        Group.CLIENT, FakeRequest("GET", f"{CLIENT}/servers/{HS2}/reachability")
    )
    with pytest.raises(SynapseError) as raised:
        resolve(call)
    assert raised.value.code == 401


def test_only_so_many_servers_are_kept(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(rc, "MAX_KEPT", 2)
    server, probes = probed()
    for name in ("a.test", "b.test", "c.test"):
        reach(server, name)
        server.api.clock.advance(1)
    reach(server, "b.test")
    reach(server, "c.test")
    assert probes.calls == ["a.test", "b.test", "c.test"]
    reach(server, "a.test")  # the oldest was forgotten
    assert probes.calls == ["a.test", "b.test", "c.test", "a.test"]


# -- the probe on Synapse's federation client ---------------------------------------


class FakeFederationClient:
    def __init__(self, outcome: Any) -> None:
        self.outcome = outcome
        self.calls: list[tuple[str, str, dict[str, Any]]] = []

    async def get_json(self, destination: str, path: str, **kwargs: Any) -> Any:
        self.calls.append((destination, path, kwargs))
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


class FakeHs:
    def __init__(self, client: FakeFederationClient) -> None:
        self.client = client

    def get_federation_http_client(self) -> FakeFederationClient:
        return self.client


class FakeApi:
    def __init__(self, outcome: Any) -> None:
        self._hs = FakeHs(FakeFederationClient(outcome))


def test_the_probe_asks_for_the_federation_version() -> None:
    api = FakeApi({"server": {"name": "Synapse", "version": "1.167.0"}})
    assert resolve(rc.synapse_probe(api)(HS2)) is True
    [(server_name, path, options)] = api._hs.client.calls
    assert (server_name, path) == (HS2, "/_matrix/federation/v1/version")
    assert_read_in_part(options.pop("parser"))
    assert options == {"timeout": rc.PROBE_TIMEOUT_MS, "ignore_backoff": True}


def answered(code: int) -> HttpResponseException:
    return HttpResponseException(code, "answer", b"{}")


@pytest.mark.parametrize(
    ("outcome", "reachable"),
    [
        ({}, True),
        (answered(404), True),
        (answered(401), True),
        (RequestSendFailed(answered(429), can_retry=True), True),
        (RequestSendFailed(answered(502), can_retry=True), False),
        (RequestSendFailed(answered(500), can_retry=True), False),
        (RequestSendFailed(ConnectionRefusedError(), can_retry=True), False),
        (RequestSendFailed(ValueError("not JSON"), can_retry=False), False),
        (TimeoutError(), False),
        (RuntimeError(), False),
    ],
)
def test_any_answer_counts_as_reachable_but_5xx(outcome: Any, reachable: bool) -> None:
    assert resolve(rc.synapse_probe(FakeApi(outcome))(HS2)) is reachable


def test_the_contract_lists_every_code_the_endpoint_answers() -> None:
    listed = set(operation()["x-usir-errors"])
    used = {value for name, value in vars(rc).items() if name.startswith("USIR_")}
    assert listed == used == {"USIR_GOVERNANCE_SERVER_BLOCKED"}
    assert {"400", "401", "403", "429"} <= set(operation()["responses"])
