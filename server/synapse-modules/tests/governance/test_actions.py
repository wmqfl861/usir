# SPDX-License-Identifier: AGPL-3.0-only
"""Reading the governance log through the admin API: who did what, and when."""

from __future__ import annotations

import ast
import contextlib
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
import yaml
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    SqliteDatabase,
    resolve,
)
from usir_synapse.governance import Governance
from usir_synapse.governance.actions import ACTION_RE, PAGE_SIZE, ActionLog

MODULE = Path(__file__).resolve().parents[2] / "usir_synapse"
CONTRACT = Path(__file__).resolve().parents[4] / "contracts/http/admin-governance.yaml"
COOKIE = "session-of-ak"


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class Log:
    def __init__(self) -> None:
        self.api = FakeModuleApi()
        module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        assert resolve(module.started)
        self.router = module.ctx.router
        part = module.part("governance")
        assert isinstance(part, Governance)
        self.log = part.log

    def record(self, action: str, target: str, note: str | None = None, actor: str = "ak") -> str:
        return resolve(self.log.record(actor, action, target, note)).action_id

    def read(self, cookie: str | None = COOKIE, **query: str) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            "GET",
            constants.HTTP_ADMIN_V1 + "/actions",
            query=query,
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, {"errcode": e.errcode}


@pytest.fixture
def log() -> Log:
    return Log()


def test_the_log_says_who_did_what_and_when_newest_first(log: Log) -> None:
    assert log.read() == (200, {"v": 1, "items": []})
    first = log.record("server.block", "spam.example", "发广告")
    log.api.clock.advance(1_000)
    second = log.record("server.unblock", "spam.example", actor="night-shift")
    status, answer = log.read()
    now = log.api.clock.now_ms
    assert status == 200
    assert answer == {
        "v": 1,
        "items": [
            {
                "action_id": second,
                "ts": now,
                "actor": "night-shift",
                "action": "server.unblock",
                "target": "spam.example",
            },
            {
                "action_id": first,
                "ts": now - 1_000,
                "actor": "ak",
                "action": "server.block",
                "target": "spam.example",
                "note": "发广告",
            },
        ],
    }


def test_an_action_through_the_admin_api_shows_up(log: Log) -> None:
    request = FakeRequest(
        "PUT",
        constants.HTTP_ADMIN_V1 + "/blocked_servers/spam.example",
        json_body={"v": 1, "note": "发广告"},
        headers={"Content-Type": "application/json"},
        cookies={ADMIN_SESSION_COOKIE: COOKIE},
    )
    assert resolve(log.router.dispatch(Group.ADMIN, request))[0] == 200  # type: ignore[arg-type]
    [item] = log.read()[1]["items"]
    assert (item["actor"], item["action"], item["note"]) == ("ak", "server.block", "发广告")


def test_the_log_comes_in_pages(log: Log) -> None:
    # All within one millisecond: the order they were made in still holds.
    made = [log.record("media.delete", f"mxc://hs1.usir.test/{i}") for i in range(PAGE_SIZE + 3)]
    _, first = log.read()
    assert [item["action_id"] for item in first["items"]] == made[:2:-1]
    later = log.record("media.delete", "mxc://hs1.usir.test/later")
    _, second = log.read(cursor=first["next_cursor"])
    assert [item["action_id"] for item in second["items"]] == made[2::-1]
    assert "next_cursor" not in second
    assert later not in {item["action_id"] for item in second["items"]}


def test_a_full_last_page_has_no_next_one(log: Log) -> None:
    for i in range(PAGE_SIZE):
        log.record("media.delete", f"mxc://hs1.usir.test/{i}")
    _, page = log.read()
    assert len(page["items"]) == PAGE_SIZE and "next_cursor" not in page


def test_only_what_was_done_to_one_thing(log: Log) -> None:
    ids = []
    for i in range(PAGE_SIZE + 1):
        ids.append(log.record("account.note", "@a_b:hs1.usir.test", str(i)))
        log.record("account.note", "@axb:hs1.usir.test", str(i))
        log.record("account.note", "@a_b:hs1.usir.test.example", str(i))
    log.record("report.resolve", "@a_b:hs1.usir.test")  # of another kind
    _, first = log.read(target="@a_b:hs1.usir.test", kind="account")
    _, second = log.read(target="@a_b:hs1.usir.test", kind="account", cursor=first["next_cursor"])
    assert [item["action_id"] for item in first["items"] + second["items"]] == ids[::-1]
    assert "next_cursor" not in second
    assert len(log.read(target="@a_b:hs1.usir.test")[1]["items"]) == PAGE_SIZE
    # Exactly that, letter for letter: the ID of a space may differ only in its case.
    log.record("community.block", "!AbC")
    assert log.read(target="!abc")[1]["items"] == []
    assert len(log.read(target="!AbC")[1]["items"]) == 1


def test_the_longest_target_there_is_can_be_asked_for(log: Log) -> None:
    uri = f"mxc://{'a' * 255}/{'b' * 255}"
    log.record("media.view", uri)
    assert [item["target"] for item in log.read(target=uri)[1]["items"]] == [uri]


@pytest.mark.parametrize("target", ["", "x" * 601, "a\x00b"])
def test_a_target_that_is_none_is_refused(log: Log, target: str) -> None:
    status, answer = log.read(target=target)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")


def test_only_the_actions_on_one_kind_of_thing(log: Log) -> None:
    for i in range(PAGE_SIZE + 1):
        log.record("account.suspend", f"@a{i}:hs1.usir.test")
        log.record("announcement.publish", f"a{i}")
    _, first = log.read(kind="account")
    _, second = log.read(kind="account", cursor=first["next_cursor"])
    targets = [item["target"] for item in first["items"] + second["items"]]
    assert targets == [f"@a{i}:hs1.usir.test" for i in range(PAGE_SIZE, -1, -1)]
    assert log.read(kind="acc") == (200, {"v": 1, "items": []})


@pytest.mark.parametrize(
    "query",
    [
        {"kind": ""},
        {"kind": "account.suspend"},
        {"kind": "a%"},
        {"kind": "_ccount"},
        {"kind": "a" * 33},
        {"cursor": ""},
        {"cursor": "5"},
        {"cursor": "000001797941494.000000.0123456789AB"},
        {"cursor": "' OR 1=1"},
    ],
)
def test_what_the_server_did_not_give_out_is_refused(log: Log, query: dict[str, str]) -> None:
    log.record("account.suspend", "@a:hs1.usir.test")
    assert log.read(**query) == (400, {"errcode": "M_INVALID_PARAM"})


class Repeating:
    """The database when another transaction is in the way: as Synapse does, it undoes the
    first try and runs it again."""

    def __init__(self, db: SqliteDatabase) -> None:
        self.db = db

    async def run_db_interaction(self, desc: str, func: Any, *args: Any) -> Any:
        def undone(txn: Any) -> None:
            func(txn, *args)
            raise LookupError

        with contextlib.suppress(LookupError):
            self.db.run(desc, undone)
        return self.db.run(desc, func, *args)


def test_a_change_that_is_run_twice_is_logged_once(
    log: Log, caplog: pytest.LogCaptureFixture
) -> None:
    actions = ActionLog(Repeating(log.api.db), lambda: 5)
    log.api.db.conn.execute("CREATE TABLE things (name TEXT)")
    tries: list[str] = []

    def add(txn: Any, name: str) -> str:
        tries.append(name)
        txn.execute("INSERT INTO things VALUES (?)", (name,))
        return f"{name}{len(tries)}.example"

    along = actions.along("ak", lambda made: [("server.block", made, "why")])
    with caplog.at_level("INFO"):
        assert resolve(along.run_db_interaction("add", add, "a")) == "a2.example"
    assert log.api.db.query("SELECT name FROM things") == [("a",)]
    [item] = log.read()[1]["items"]
    assert (item["ts"], item["actor"], item["note"]) == (5, "ak", "why")
    assert (item["action"], item["target"]) == ("server.block", "a2.example")
    said = [r.getMessage() for r in caplog.records if "server.block" in r.getMessage()]
    assert said == ["admin ak: server.block a2.example"]


def test_the_log_needs_a_session(log: Log) -> None:
    log.record("account.suspend", "@a:hs1.usir.test")
    assert log.read(cookie=None) == (401, {"errcode": "USIR_ADMIN_SESSION_REQUIRED"})
    assert log.read(cookie="made-up") == (401, {"errcode": "USIR_ADMIN_SESSION_INVALID"})


def names_in(code: str) -> Iterator[str]:
    """What the code calls an action: in the calls of ``record``, and first in an ``Entry``."""
    for node in ast.walk(ast.parse(code)):
        parts: list[ast.expr] = []
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute):
            parts = node.args if node.func.attr in ("record", "_record") else []
        elif isinstance(node, ast.Tuple) and len(node.elts) == 3:
            parts = node.elts[:1]
        for part in parts:
            for leaf in ast.walk(part):
                if isinstance(leaf, ast.Constant) and ACTION_RE.fullmatch(str(leaf.value)):
                    yield str(leaf.value)


def test_the_contract_names_every_action_of_governance() -> None:
    """Every name the code records is in the contract, where the backend's page and other
    clients take them from, and the contract names no other. Those of ``auth`` come through
    a hook and are WP1's."""
    recorded: set[str] = set()
    for part in ("governance", "auth"):
        for path in (MODULE / part).glob("*.py"):
            recorded.update(names_in(path.read_text("utf-8")))
    assert len(recorded) >= 25 and {"server.block", "community.note", "config.set"} <= recorded
    schema = yaml.safe_load(CONTRACT.read_text("utf-8"))["components"]["schemas"]["Action"]
    assert recorded == set(schema["properties"]["action"]["examples"])
