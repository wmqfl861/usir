# SPDX-License-Identifier: AGPL-3.0-only
"""The days on which an account used the server are not kept (``common.visits``). On a real
Synapse: tests/integration/test_baseline.py."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import synapse

from usir_synapse import UsirModule
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi

TABLE = """
    CREATE TABLE user_daily_visits (
        user_id TEXT NOT NULL, device_id TEXT, timestamp BIGINT NOT NULL, user_agent TEXT
    )
"""


def test_they_are_deleted_every_hour() -> None:
    api = FakeModuleApi()
    UsirModule(UsirModule.parse_config({"subpackages": []}), api, http=FakeAdminApi(api))  # type: ignore[arg-type]

    def fill(txn: Any) -> None:
        txn.execute(TABLE)
        for day in (1_700_006_400_000, 1_700_092_800_000):
            row = ("@ann:hs1.usir.test", "PHONE", day, "usir")
            txn.execute("INSERT INTO user_daily_visits VALUES (?, ?, ?, ?)", row)

    def left(txn: Any) -> Any:
        txn.execute("SELECT COUNT(*) FROM user_daily_visits")
        return txn.fetchone()[0]

    api.db.run("fill", fill)
    assert api.db.run("left", left) == 2
    (call,) = [call for call in api.looping_calls if call.desc == "usir_forget_visits"]
    assert call.msec == 3_600_000
    api.run_looping_call("usir_forget_visits")
    assert api.db.run("left", left) == 0


def test_synapse_has_them_for_its_statistics_only() -> None:
    """If this fails after an upgrade, look at what else would miss them."""
    package = Path(synapse.__file__).parent
    files = {
        file.relative_to(package).as_posix()
        for file in package.rglob("*.py")
        if "user_daily_visits" in file.read_text(encoding="utf-8")
    }
    assert files == {"app/phone_stats_home.py", "storage/databases/main/metrics.py"}
