# SPDX-License-Identifier: AGPL-3.0-only
"""The test-only switch for Synapse's scheduled sending (MSC4140,
``max_event_delay_duration``). Only a test server that runs the push-arrival measurement
needs it (install.sh --delayed-events); a production server leaves it off. install.sh writes
it at the top level of server.yaml, under Synapse's own config key, and keeps it across runs
through .env."""

from __future__ import annotations

from pathlib import Path

import pytest
import yaml

from tests.deploy.scripts import configure


def delay(home: Path) -> str | None:
    config = yaml.safe_load((home / "config" / "server.yaml").read_text(encoding="utf-8"))
    return config.get("max_event_delay_duration")


def test_a_server_schedules_nothing_unless_a_test_server_asks(tmp_path: Path) -> None:
    # Off by default: the key is absent, so Synapse keeps the feature off.
    assert configure(tmp_path).returncode == 0
    assert delay(tmp_path) is None
    assert "USIR_DELAYED_EVENTS=''" in (tmp_path / ".env").read_text(encoding="utf-8")

    # Turned on with a duration, at the top level where Synapse reads it.
    assert configure(tmp_path, "--delayed-events", "2d").returncode == 0
    assert delay(tmp_path) == "2d"
    # The next run keeps it, with nothing given again.
    assert configure(tmp_path).returncode == 0
    assert delay(tmp_path) == "2d"
    # An empty value takes it away again.
    assert configure(tmp_path, "--delayed-events", "").returncode == 0
    assert delay(tmp_path) is None


@pytest.mark.parametrize("duration", ["2d", "12h", "30m", "90s", "1w", "604800000"])
def test_a_duration_is_written_through(tmp_path: Path, duration: str) -> None:
    assert configure(tmp_path, "--delayed-events", duration).returncode == 0
    assert delay(tmp_path) == duration


@pytest.mark.parametrize("bad", ["soon", "2days", "2 d", "-1", "2d ", "d2", "2.5d"])
def test_a_value_that_is_not_a_duration_is_refused(tmp_path: Path, bad: str) -> None:
    done = configure(tmp_path, "--delayed-events", bad)
    assert done.returncode == 2 and "--delayed-events" in done.stderr
    assert not (tmp_path / "config" / "server.yaml").exists()
