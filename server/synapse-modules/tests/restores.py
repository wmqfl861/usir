# SPDX-License-Identifier: AGPL-3.0-only
"""What ``after-restore.sql`` of the deployment does to a table of this module, on the SQLite
database of the tests. tests/e2e/wp1/backup_restore.sh runs it on PostgreSQL."""

from __future__ import annotations

import re
from pathlib import Path

from usir_synapse.common.testing import SqliteDatabase

AFTER_RESTORE = Path(__file__).parents[2] / "deploy" / "postgres" / "after-restore.sql"


def after_restore(db: SqliteDatabase, table: str, now_ms: int) -> None:
    script = AFTER_RESTORE.read_text(encoding="utf-8")
    [statement] = re.findall(rf"^ +(UPDATE {table} [^;]+);$", script, re.MULTILINE)
    db.query(statement.replace("now_ms", str(now_ms)))


def forget_the_machine(db: SqliteDatabase) -> None:
    """What the operator was told of the machine that the backup is from."""
    script = AFTER_RESTORE.read_text(encoding="utf-8")
    [statement] = re.findall(r"^ +(DELETE FROM usir_governance_meta [^;]+);$", script, re.M)
    db.query(statement)


def note_a_restore(db: SqliteDatabase, backup_ms: int, now_ms: int) -> None:
    """Of a backup whose last event came at ``backup_ms``."""
    db.query("CREATE TABLE IF NOT EXISTS events (stream_ordering BIGINT, received_ts BIGINT)")
    db.query("DELETE FROM events")
    db.query("INSERT INTO events VALUES (1, 5), (3, ?), (2, 7), (4, NULL)", (backup_ms,))
    script = AFTER_RESTORE.read_text(encoding="utf-8")
    for statement in re.findall(r"^(CREATE TABLE [^;]+|INSERT INTO usir_[^;]+);$", script, re.M):
        now = "(extract(epoch FROM now()) * 1000)::bigint"
        db.query(statement.replace(now, str(now_ms)))
