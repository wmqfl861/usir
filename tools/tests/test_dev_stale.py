# SPDX-License-Identifier: AGPL-3.0-only
"""Which services of the dev environment env.sh restarts (tools/dev/stale.py)."""

import importlib.util
import os
from pathlib import Path
from typing import Any

import pytest

ROOT = Path(__file__).resolve().parents[2]
_spec = importlib.util.spec_from_file_location("dev_stale", ROOT / "tools" / "dev" / "stale.py")
assert _spec and _spec.loader
stale = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(stale)

STARTED = "2026-12-22T15:00:00.123456789Z"
START = 1797951600.123


@pytest.fixture
def tree(tmp_path: Path) -> Path:
    """The mounted files, all from before the start."""
    for name in (
        "modules/usir_synapse/governance/servers.py",
        "modules/usir_synapse/__pycache__/servers.pyc",
        "modules/tests/governance/test_servers.py",
        "synapse/common.yaml",
        "Caddyfile",
    ):
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("x")
        os.utime(path, (START - 60, START - 60))
    return tmp_path


def _container(
    service: str, *binds: Path, running: bool = True, started: str = STARTED
) -> dict[str, Any]:
    mounts = [{"Type": "bind", "Source": str(path)} for path in binds]
    # A named volume holds what the services write themselves.
    mounts.append({"Type": "volume", "Source": "/nowhere"})
    return {
        "State": {"Running": running, "StartedAt": started},
        "Config": {"Labels": {"com.docker.compose.service": service}},
        "Mounts": mounts,
    }


def _stale_after(tree: Path, name: str, seconds: float = 60) -> list[str]:
    os.utime(tree / name, (START + seconds, START + seconds))
    return stale.stale_services(
        [
            _container("hs2", tree / "modules", tree / "synapse"),
            _container("hs1", tree / "modules", tree / "synapse"),
            _container("hs1-ingress", tree / "Caddyfile"),
            _container("mail"),
        ]
    )


@pytest.mark.parametrize(
    ("changed", "services"),
    [
        ("modules/usir_synapse/governance/servers.py", ["hs1", "hs2"]),
        ("synapse/common.yaml", ["hs1", "hs2"]),
        ("Caddyfile", ["hs1-ingress"]),
        ("modules/tests/governance/test_servers.py", []),
        ("modules/usir_synapse/__pycache__/servers.pyc", []),
    ],
)
def test_who_reads_a_changed_file_is_restarted(
    tree: Path, changed: str, services: list[str]
) -> None:
    assert _stale_after(tree, changed) == services


def test_a_file_from_before_the_start_restarts_nothing(tree: Path) -> None:
    assert _stale_after(tree, "Caddyfile", -0.5) == []
    assert _stale_after(tree, "Caddyfile", 0.5) == ["hs1-ingress"]


def test_only_running_services_count(tree: Path) -> None:
    os.utime(tree / "Caddyfile", (START + 60, START + 60))
    stopped = _container("hs1-ingress", tree / "Caddyfile", running=False)
    # Docker leaves trailing zeros of the fraction out.
    whole = _container("hs2-ingress", tree / "Caddyfile", started="2026-12-22T15:00:00Z")
    assert stale.stale_services([stopped, whole]) == ["hs2-ingress"]
