# SPDX-License-Identifier: AGPL-3.0-only
"""``common.unstored`` on two real servers (``two_synapses``): what somebody writes while the
database of the other one fails arrives there, although nobody writes anything else."""

from __future__ import annotations

import sqlite3
from collections.abc import Iterator
from contextlib import closing, contextmanager
from pathlib import Path
from types import SimpleNamespace

import pytest
from test_synapse_two_servers import comes_in, is_sent, writes
from two_synapses import HS1, HS2, Server, servers
from wp2_synapse import create, login, wait_for

pytestmark = pytest.mark.integration


@pytest.fixture(scope="module")
def pair(tmp_path_factory: pytest.TempPathFactory) -> Iterator[SimpleNamespace]:
    """bob of the other server is in a channel of ann."""
    with servers(tmp_path_factory.mktemp("unstored"), HS1, HS2) as (here, there):
        ann, bob = login(here.api, "ann"), login(there.api, "bob")
        space_id, channels = create(ann)
        comes_in(bob, space_id)
        comes_in(bob, channels["general"])
        is_sent(ann, channels["general"], writes(bob, channels["general"]))
        yield SimpleNamespace(here=here, ann=ann, bob=bob, room_id=channels["general"])


def log(server: Server) -> str:
    return Path(server.api.log).read_text()


@contextmanager
def without(server: Server, table: str) -> Iterator[None]:
    """SQLite says the same kind of error about this as about a full disk."""

    def rename(one: str, other: str) -> None:
        [file] = [path for path in server._database() if path.name == "homeserver.db"]
        with closing(sqlite3.connect(file, timeout=30)) as db:
            db.execute(f"ALTER TABLE {one} RENAME TO {other}")

    rename(table, f"{table}_away")
    try:
        yield
    finally:
        rename(f"{table}_away", table)


@pytest.mark.parametrize(
    ("table", "fails"),
    [
        ("federation_inbound_events_staging", "The database failed here"),
        ("event_edges", "the database failed at an event of another server"),
    ],
)
def test_what_comes_while_the_database_fails_arrives(
    pair: SimpleNamespace, table: str, fails: str
) -> None:
    before = log(pair.here).count(fails)
    with without(pair.here, table):
        written = writes(pair.bob, pair.room_id)
        wait_for("the failure", lambda: log(pair.here).count(fails) > before or None)
    is_sent(pair.ann, pair.room_id, written)
