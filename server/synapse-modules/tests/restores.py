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
