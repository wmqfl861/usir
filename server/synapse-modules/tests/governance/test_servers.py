# SPDX-License-Identifier: AGPL-3.0-only
"""Blocked servers and the interop probe (AC8, AC9): the policy and Synapse's callbacks.

What these keep out of a real pair of federating servers is checked in the dev
environment by tests/e2e/wp10/server_blocking.py; see docs/adr/0004-server-blocking.md.
"""

from __future__ import annotations

import inspect
from dataclasses import dataclass, field
from typing import Any

import pytest
from synapse.api.errors import HttpResponseException, RequestSendFailed
from synapse.http.matrixfederationclient import MatrixFederationHttpClient
from synapse.server import HomeServer
from synapse.util.stringutils import parse_and_validate_server_name
from twisted.internet import defer

from usir_synapse import UsirModule
from usir_synapse.common.error_codes import USIR_GOVERNANCE_SERVER_BLOCKED
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve, started
from usir_synapse.governance import (
    PROBE_TIMEOUT_MS,
    Governance,
    federation_version_fetcher,
    servers,
)
from usir_synapse.governance.causes import CAUSE_FIELD
from usir_synapse.governance.federation import SMALL_ANSWER_BYTES
from usir_synapse.governance.guard import NOT_SPAM, ServerGuard
from usir_synapse.governance.servers import (
    INTEROPERATE_WITH_ALL,
    PROBE_OK_TTL_MS,
    PROBE_OTHER_TTL_MS,
    PROBES,
    BlockedServers,
    InteropProbe,
    ProbeQueue,
    ServerPolicy,
    host_of,
    matches,
    shows_module,
    valid_entry,
    valid_server_name,
)

HERE = "hs1.usir.test"
USIR_ANSWER = {"v": 1, "module_version": "0.0.0", "features": ["listing"]}
JOIN_ID = "$" + "j" * 43


@pytest.mark.parametrize(
    ("server_name", "host"),
    [
        ("spam.example", "spam.example"),
        ("Spam.Example:8448", "spam.example"),
        ("1.2.3.4:80", "1.2.3.4"),
        ("[2001:db8::1]:8448", "[2001:db8::1]"),
        ("[2001:db8::1]", "[2001:db8::1]"),
        ("spam.example:", None),
        ("spam.example:x", None),
        ("::1", None),
        ("spam example", None),
        ("", None),
    ],
)
def test_host_of(server_name: str, host: str | None) -> None:
    assert host_of(server_name) == host


@pytest.mark.parametrize(
    ("entry", "server_name", "blocked"),
    [
        ("spam.example", "spam.example", True),
        ("spam.example", "spam.example:8448", True),
        ("spam.example", "SPAM.example", True),
        ("spam.example", "a.spam.example", False),
        ("spam.example", "notspam.example", False),
        ("*.spam.example", "a.spam.example", True),
        ("*.spam.example", "a.b.spam.example:443", True),
        ("*.spam.example", "spam.example", False),
        ("*.spam.example", "xspam.example", False),
        ("[2001:db8::1]", "[2001:db8::1]:8448", True),
    ],
)
def test_entries_match_as_the_contract_says(entry: str, server_name: str, blocked: bool) -> None:
    assert matches(entry, server_name) is blocked
    servers = BlockedServers(None)
    servers.replace([entry])
    assert servers.blocks(server_name) is blocked


def test_malformed_entries_are_ignored() -> None:
    for entry in ("Spam.example", "*spam.example", "spam.example:8448", "*.", "a" * 256):
        assert not valid_entry(entry), entry
    servers = BlockedServers(None)
    servers.replace(["Spam.example", "*spam.example", "spam.example"])
    assert servers.blocks("spam.example")
    assert not servers.blocks("xspam.example")


def test_the_list_comes_from_the_database() -> None:
    module = load()
    module.ctx.api.db.run(
        "insert",
        lambda txn: txn.execute(
            "INSERT INTO usir_governance_blocked_servers (entry, note, blocked_ts)"
            " VALUES (?, ?, ?)",
            ("*.spam.example", "测试", 1),
        ),
    )
    governance = governance_of(module)
    assert not governance.servers.is_blocked("a.spam.example")
    resolve(governance.blocked.load())
    assert governance.servers.is_blocked("a.spam.example")
    assert not governance.servers.is_blocked(HERE)


@pytest.mark.parametrize(
    ("answer", "usir"),
    [
        (USIR_ANSWER, True),
        ({"v": 1, "module_version": "1", "features": []}, True),
        ({"v": 2, "module_version": "1", "features": []}, False),
        ({"v": 1, "features": []}, False),
        ({"v": 1, "module_version": "", "features": []}, False),
        ({"v": 1, "module_version": "1", "features": ["Listing"]}, False),
        ({"v": 1, "module_version": "1"}, False),
        ({"server": {"name": "Synapse"}}, False),
        ([], False),
        (None, False),
    ],
)
def test_what_counts_as_the_usir_module(answer: Any, usir: bool) -> None:
    assert shows_module(answer) is usir


# ---- The policy --------------------------------------------------------------------


@dataclass
class Clock:
    now: int = 1_000_000

    def __call__(self) -> int:
        return self.now


@dataclass
class Fetcher:
    answers: dict[str, Any] = field(default_factory=dict)
    asked: list[str] = field(default_factory=list)

    async def __call__(self, server_name: str) -> Any:
        self.asked.append(server_name)
        answer = self.answers.get(server_name, OSError("unreachable"))
        if isinstance(answer, Exception):
            raise answer
        return answer


def policy(
    entries: list[str] = (),  # type: ignore[assignment]
    *,
    interoperate_with_all: bool = False,
    answers: dict[str, Any] | None = None,
) -> tuple[ServerPolicy, Fetcher, Clock, list[str]]:
    clock, fetcher, scheduled = Clock(), Fetcher(answers or {}), []
    blocked = BlockedServers(None)
    blocked.replace(entries)
    result = ServerPolicy(
        HERE,
        blocked,
        InteropProbe(fetcher, clock),
        lambda: interoperate_with_all,
        scheduled.append,
    )
    return result, fetcher, clock, scheduled


def test_this_server_is_always_allowed() -> None:
    p, *_ = policy([HERE])
    assert p.allowed(HERE)
    assert not p.is_blocked(HERE)


def test_blocked_servers_are_refused_whatever_the_tunable() -> None:
    for everyone in (False, True):
        p, fetcher, _, scheduled = policy(["spam.example"], interoperate_with_all=everyone)
        assert not p.allowed("spam.example:8448")
        assert not resolve(p.allowed_now("spam.example"))
        assert fetcher.asked == [] and scheduled == []


@pytest.mark.parametrize(
    "server_name",
    [
        *("Other.example", "other.example.ORG:8448", "[2001:DB8::1]"),
        *("other_name.example", "other..example", "other.example:99999", "a b", ""),
    ],
)
def test_names_that_no_server_can_have_are_refused_and_never_asked(server_name: str) -> None:
    for everyone in (False, True):
        answers = {server_name: USIR_ANSWER}
        p, fetcher, _, scheduled = policy(interoperate_with_all=everyone, answers=answers)
        assert not p.allowed(server_name)
        assert not resolve(p.allowed_now(server_name))
        assert fetcher.asked == [] and scheduled == []
        assert not p.is_blocked(server_name)  # not on the list, so the sweep leaves it alone


def test_a_name_in_capitals_does_not_get_around_the_block_list() -> None:
    p, *_ = policy(["spam.example"], interoperate_with_all=True)
    assert p.is_blocked("Spam.Example") and not p.allowed("Spam.Example")


PORTS = ("", ":", ":0", ":1", ":8448", ":65535", ":65536", ":99999", ":123456", ":-1")


@pytest.mark.parametrize(
    ("value", "valid"),
    [
        ("hs1.usir.test", True),
        ("hs1.usir.test:8448", True),
        ("1.2.3.4:80", True),
        ("[2001:db8::1]:8448", True),
        ("a" * 255, True),
        ("a" * 256, False),
        ("Hs1.usir.test", False),
        ("[2001:DB8::1]", False),
        ("hs1.usir.test\n", False),
        ("hs1.usir.test:", False),
        ("hs1.usir.test:123456", False),
        ("hs1.usir.test:65535", True),
        ("hs1.usir.test:65536", False),
        ("hs1.usir.test:0", False),
        ("hs1..usir.test", False),
        (".hs1.usir.test", False),
        ("hs1.usir.test.", False),
        ("...", False),
        ("[2001:db8::1::2]", False),
        ("[1.2.3.4]", False),
        ("[]", False),
        ("hs1/usir", False),
        ("", False),
        (None, False),
        (7, False),
    ],
)
def test_valid_server_name(value: Any, valid: bool) -> None:
    assert valid_server_name(value) is valid


def test_synapse_takes_every_name_that_counts_as_valid() -> None:
    """Otherwise it would log an error with a traceback for each request to such a name."""
    parts = (
        "a",
        "a-1",
        "",
        "-",
        "1",
        "1.2",
        "[::1]",
        "[::]",
        "[1::2::3]",
        "[g]",
        "[::ffff:1.2.3.4]",
    )
    names = {
        f"{a}{dot}{b}{port}" for a in parts for dot in ("", ".") for b in parts for port in PORTS
    }
    valid = {name for name in names if valid_server_name(name)}
    assert len(valid) > 50
    for name in valid:
        parse_and_validate_server_name(name)  # raises for a name it does not take


def test_unprobed_servers_pass_and_are_probed_in_the_background() -> None:
    p, _, _, scheduled = policy(answers={"other.example": {"server": "x"}})
    assert p.allowed("other.example")
    assert scheduled == ["other.example"]
    assert resolve(p.probe.probe("other.example")) is False
    assert not p.allowed("other.example")
    assert scheduled == ["other.example"]


def test_answers_are_kept_a_day_or_an_hour() -> None:
    p, fetcher, clock, scheduled = policy(answers={"u.example": USIR_ANSWER, "o.example": {}})
    assert resolve(p.allowed_now("u.example"))
    assert not resolve(p.allowed_now("o.example"))
    # Asked once each, while the caller waits; nothing left for the background.
    assert scheduled == []
    clock.now += PROBE_OTHER_TTL_MS
    assert p.probe.known("o.example") is None
    assert p.probe.known("u.example") is True
    clock.now += PROBE_OK_TTL_MS
    assert p.probe.known("u.example") is None
    assert fetcher.asked == ["u.example", "o.example"]


def test_unreachable_servers_are_not_remembered_and_count_as_allowed() -> None:
    p, fetcher, _, _ = policy()
    assert resolve(p.allowed_now("down.example"))
    assert p.probe.known("down.example") is None
    assert resolve(p.allowed_now("down.example"))
    assert fetcher.asked == ["down.example", "down.example"]


def test_interoperating_with_all_servers_skips_the_probe() -> None:
    p, fetcher, _, scheduled = policy(interoperate_with_all=True, answers={"o.example": {}})
    assert p.allowed("o.example")
    assert resolve(p.allowed_now("o.example"))
    assert fetcher.asked == [] and scheduled == []


def test_names_that_anyone_can_make_up_set_off_no_probe() -> None:
    answers = {"o.example": {}, "u.example": USIR_ANSWER}
    p, fetcher, clock, scheduled = policy(["spam.example"], answers=answers)
    assert p.refuses("spam.example") and p.refuses("Upper.example")
    assert not p.refuses(HERE) and not p.refuses("o.example") and not p.refuses("u.example")
    assert fetcher.asked == [] and scheduled == []
    for name in answers:
        resolve(p.probe.probe(name))
    assert p.refuses("o.example") and not p.refuses("u.example")
    clock.now += PROBE_OTHER_TTL_MS
    assert not p.refuses("o.example")


class Started:
    """Tasks that start at once."""

    def later(self, name: str, delay_ms: int, task: Any) -> None:
        started(task())


def test_servers_that_answer_slowly_hold_up_no_other_probe(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(servers, "PROBES_WAITING_MAX", 2)
    asked: dict[str, defer.Deferred[Any]] = {}

    async def fetch(server_name: str) -> Any:
        asked[server_name] = defer.Deferred()
        return await asked[server_name]

    probe = InteropProbe(fetch, Clock())
    queue = ProbeQueue(probe, Started())  # type: ignore[arg-type]
    slow = [f"s{i}.evil.example" for i in range(PROBES - 1)]
    for name in [*slow, "u.example"]:
        queue.add(name)
    asked["u.example"].callback(USIR_ANSWER)
    assert probe.known("u.example") is True
    # Then so many at once, each only once, and so many waiting; any more come up again.
    for name in ["a.example", "b.example", "b.example", "c.example", "d.example"]:
        queue.add(name)
    assert list(asked) == [*slow, "u.example", "a.example"]
    for name in slow[:3]:
        asked[name].errback(OSError("timeout"))
    assert list(asked) == [*slow, "u.example", "a.example", "b.example", "c.example"]


# ---- The probe through Synapse's federation client ---------------------------------------


@dataclass
class FederationClient:
    outcome: Any
    calls: list[tuple[str, str, dict[str, Any]]] = field(default_factory=list)

    async def get_json(self, destination: str, path: str, **kwargs: Any) -> Any:
        self.calls.append((destination, path, kwargs))
        if isinstance(self.outcome, Exception):
            raise self.outcome
        return self.outcome


@dataclass
class HomeServerStub:
    client: FederationClient

    def get_federation_http_client(self) -> FederationClient:
        return self.client


def probe_through(outcome: Any) -> tuple[InteropProbe, FederationClient]:
    client = FederationClient(outcome)
    api = type("Api", (), {"_hs": HomeServerStub(client)})()
    return InteropProbe(federation_version_fetcher(api), Clock()), client


def test_other_sub_packages_ask_from_memory_or_find_out_first() -> None:
    module = load()
    client = FederationClient(HttpResponseException(404, "Not Found", b"<html></html>"))
    module.ctx.api._hs = HomeServerStub(client)
    policy = module.ctx.policy
    assert policy.server_allowed("matrix.example")  # not met yet
    assert not resolve(policy.server_allowed_now("matrix.example"))
    assert not policy.server_allowed("matrix.example")
    asked = len(client.calls)
    assert asked >= 1
    # Known for an hour, so nobody is asked again; a blocked server is never asked.
    assert not resolve(policy.server_allowed_now("matrix.example"))
    resolve(governance_of(module).blocked.put("spam.example", None, 1))
    assert not resolve(policy.server_allowed_now("spam.example"))
    assert len(client.calls) == asked
    resolve(module.ctx.tunables.update({INTEROPERATE_WITH_ALL: True}))
    assert resolve(policy.server_allowed_now("matrix.example"))


def test_the_probe_asks_version_over_federation_without_waiting_for_backoff() -> None:
    probe, client = probe_through(USIR_ANSWER)
    assert resolve(probe.probe("u.example")) is True
    assert len(client.calls) == 1
    destination, path, kwargs = client.calls[0]
    assert (destination, path) == ("u.example", "/_usir/public/v1/version")
    assert kwargs["timeout"] == PROBE_TIMEOUT_MS and kwargs["ignore_backoff"] is True
    # Read with a size limit: a server cannot answer /version with a huge body.
    assert kwargs["parser"].MAX_RESPONSE_SIZE == SMALL_ANSWER_BYTES


@pytest.mark.parametrize("code", [400, 401, 403, 404, 405])
def test_a_server_without_the_module_answers_with_an_error_and_is_remembered(code: int) -> None:
    # A plain Matrix server answers the unknown path with 404; Synapse 1.167 with a web page.
    probe, _ = probe_through(HttpResponseException(code, "x", b"{}"))
    assert resolve(probe.probe("plain.example")) is False
    assert probe.known("plain.example") is False


@pytest.mark.parametrize(
    "failure",
    [
        HttpResponseException(429, "x", b"{}"),
        RequestSendFailed(OSError("down"), can_retry=True),
        TimeoutError(),
    ],
)
def test_no_answer_is_not_remembered(failure: Exception) -> None:
    probe, _ = probe_through(failure)
    assert resolve(probe.probe("down.example")) is None
    assert probe.known("down.example") is None


def test_the_private_federation_client_still_looks_as_expected() -> None:
    # Not part of the module API: fails here first when an upgrade of Synapse changes it.
    assert callable(HomeServer.get_federation_http_client)
    parameters = inspect.signature(MatrixFederationHttpClient.get_json).parameters
    # ``parser`` is how governance.federation caps the read (see its test for POST).
    assert {"destination", "path", "timeout", "ignore_backoff", "parser"} <= parameters.keys()


# ---- Synapse's callbacks ----------------------------------------------------------------


@dataclass
class Event:
    sender: str
    type: str = "m.room.message"
    state_key: str | None = None
    content: dict[str, Any] = field(default_factory=dict)
    room_id: str = "!" + "r" * 43
    event_id: str = JOIN_ID

    def is_state(self) -> bool:
        return self.state_key is not None


class GuardApi:
    def __init__(self, creators: dict[str, str]) -> None:
        self.creators = creators
        self.callbacks: dict[str, Any] = {}
        self.left: list[tuple[str, str, Any]] = []

    def register_spam_checker_callbacks(self, **callbacks: Any) -> None:
        self.callbacks.update(callbacks)

    def register_third_party_rules_callbacks(self, **callbacks: Any) -> None:
        self.callbacks.update(callbacks)

    async def get_room_state(self, room_id: str, types: Any) -> dict[Any, Any]:
        creator = self.creators.get(room_id)
        if creator is None:
            return {}
        ((event_type, state_key),) = types
        if event_type == "m.room.create":
            return {(event_type, ""): Event(creator, event_type, "")}
        joined = Event(state_key, event_type, state_key, {"membership": "join"}, room_id)
        return {(event_type, state_key): joined}

    async def update_room_membership(
        self, sender: str, target: str, room_id: str, membership: str, content: dict[str, Any]
    ) -> None:
        assert (sender, membership) == (target, "leave")
        self.left.append((target, room_id, content.get(CAUSE_FIELD)))


class Tasks:
    def __init__(self) -> None:
        self.pending: dict[str, Any] = {}

    def later(self, name: str, delay_ms: int, task: Any) -> None:
        self.pending[name] = task

    def run(self) -> None:
        while self.pending:
            resolve(self.pending.pop(next(iter(self.pending)))())


def guard(creators: dict[str, str] | None = None) -> tuple[ServerGuard, GuardApi, Tasks]:
    p, *_ = policy(["spam.example"], answers={"other.example": {}})
    resolve(p.probe.probe("other.example"))
    api, tasks = GuardApi(creators or {}), Tasks()
    g = ServerGuard(api, p, tasks)  # type: ignore[arg-type]
    g.register()
    return g, api, tasks


REFUSED = ("M_FORBIDDEN", {"errcode": USIR_GOVERNANCE_SERVER_BLOCKED})


def refused(answer: Any) -> bool:
    return isinstance(answer, tuple) and answer[0] == REFUSED[0] and answer[1] == REFUSED[1]


@pytest.mark.parametrize(
    ("event", "shown"),
    [
        (Event("@a:hs1.usir.test"), True),
        (Event("@b:ok.example"), True),
        (Event("@s:spam.example"), False),
        (Event("@s:spam.example:8448"), False),
        (Event("@o:other.example"), False),
        (
            Event("@s:spam.example", "m.room.member", "@s:spam.example", {"membership": "join"}),
            False,
        ),
        (
            Event("@s:spam.example", "m.room.member", "@a:hs1.usir.test", {"membership": "invite"}),
            False,
        ),
        (
            Event("@s:spam.example", "m.room.member", "@s:spam.example", {"membership": "knock"}),
            False,
        ),
        (
            Event("@s:spam.example", "m.room.member", "@s:spam.example", {"membership": "leave"}),
            True,
        ),
        (
            Event("@s:spam.example", "m.room.member", "@a:hs1.usir.test", {"membership": "ban"}),
            True,
        ),
        (Event("@s:spam.example", "m.room.power_levels", ""), True),
        (Event("@b:Ok.example"), False),
        (
            Event("@b:Ok.example", "m.room.member", "@b:Ok.example", {"membership": "join"}),
            False,
        ),
        (
            Event("@b:Ok.example", "m.room.member", "@b:Ok.example", {"membership": "leave"}),
            True,
        ),
    ],
)
def test_events_of_blocked_servers_are_soft_failed_except_state(event: Event, shown: bool) -> None:
    g, *_ = guard()
    answer = resolve(g.check_event_for_spam(event))
    assert (answer == NOT_SPAM) is shown


@pytest.mark.parametrize(
    ("inviter", "invitee", "ok"),
    [
        ("@a:hs1.usir.test", "@b:ok.example", True),
        ("@a:hs1.usir.test", "@s:spam.example", False),
        ("@s:spam.example", "@a:hs1.usir.test", False),
        ("@o:other.example", "@a:hs1.usir.test", False),
        ("@a:hs1.usir.test", "@b:Ok.example", False),
        ("@b:Ok.example", "@a:hs1.usir.test", False),
    ],
)
def test_invites_to_and_from_blocked_servers_are_refused(
    inviter: str, invitee: str, ok: bool
) -> None:
    g, *_ = guard()
    answer = resolve(g.user_may_invite(inviter, invitee, "!" + "r" * 43))
    assert (answer == NOT_SPAM) if ok else refused(answer)
    federated = Event(inviter, "m.room.member", invitee, {"membership": "invite"})
    answer = resolve(g.federated_user_may_invite(federated))
    assert (answer == NOT_SPAM) if ok else refused(answer)


def test_joins_are_refused_when_the_room_is_known_and_undone_otherwise() -> None:
    known, unknown = "!" + "k" * 43, "!" + "u" * 43
    g, api, tasks = guard({known: "@s:spam.example"})
    assert refused(resolve(g.user_may_join_room("@a:hs1.usir.test", known, False)))
    assert resolve(g.user_may_join_room("@a:hs1.usir.test", unknown, True)) == NOT_SPAM

    api.creators[unknown] = "@s:spam.example"
    join = Event(
        "@a:hs1.usir.test", "m.room.member", "@a:hs1.usir.test", {"membership": "join"}, unknown
    )
    resolve(g.on_new_event(join, {}))
    assert api.left == []  # nothing inline: Synapse waits for on_new_event
    tasks.run()
    cause = {"v": 1, "event_id": JOIN_ID, "error": {"errcode": USIR_GOVERNANCE_SERVER_BLOCKED}}
    assert api.left == [("@a:hs1.usir.test", unknown, cause)]


def test_other_joins_are_left_alone() -> None:
    room = "!" + "o" * 43
    g, api, tasks = guard({room: "@b:ok.example"})
    for event in (
        Event(
            "@a:hs1.usir.test", "m.room.member", "@a:hs1.usir.test", {"membership": "join"}, room
        ),
        Event("@x:ok.example", "m.room.member", "@x:ok.example", {"membership": "join"}, room),
        Event(
            "@a:hs1.usir.test", "m.room.member", "@a:hs1.usir.test", {"membership": "leave"}, room
        ),
        Event("@a:hs1.usir.test", "m.room.message", None, {}, room),
    ):
        resolve(g.on_new_event(event, {}))
    tasks.run()
    assert api.left == []


# ---- In the module -----------------------------------------------------------------------


def load() -> UsirModule:
    api = FakeModuleApi()
    module = UsirModule(  # type: ignore[arg-type]
        UsirModule.parse_config({"subpackages": ["governance"]}), api, http=FakeAdminApi(api)
    )
    assert resolve(module.started)
    return module


def governance_of(module: UsirModule) -> Governance:
    part = module.part("governance")
    assert isinstance(part, Governance)
    return part


def test_the_module_registers_the_callbacks_and_the_tunable() -> None:
    module = load()
    callbacks = module.ctx.api.module_callbacks  # type: ignore[attr-defined]
    for name in (
        "check_event_for_spam",
        "user_may_invite",
        "federated_user_may_invite",
        "user_may_join_room",
    ):
        assert callbacks.get(name), name
    assert module.ctx.tunables.get(INTEROPERATE_WITH_ALL) is False
