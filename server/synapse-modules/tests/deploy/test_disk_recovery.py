# SPDX-License-Identifier: AGPL-3.0-only
"""Getting back on its feet after the disk filled: the self-check says how to start the
containers again when they are all down, and a systemd timer starts again, on its own, only the
containers that Docker stopped on an error (restart-crashed.sh). On a real machine
tests/e2e/wp1/two_servers.sh installs and self-checks the whole thing.
"""

from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

import pytest

from tests.deploy.scripts import bash

ANALYZE = shutil.which("systemd-analyze")


# ---- selfcheck.sh: the checks cannot run while the Synapse container is down -----------------


def guard(running: str) -> subprocess.CompletedProcess[str]:
    """need_containers_running with ``running`` the services `docker compose ps` reports up."""
    body = (
        "compose=(docker compose -f /x)\n"
        "home=/opt/usir\n"
        f"docker() {{ printf '%s\\n' {running}; }}\n"
        "need_containers_running && echo UP"
    )
    return bash("selfcheck.sh", ("need_containers_running",), body)


def test_the_self_check_runs_when_synapse_is_up() -> None:
    done = guard("synapse db ingress")
    assert done.returncode == 0 and done.stdout.strip() == "UP" and done.stderr == ""


def test_when_the_containers_are_down_it_prints_the_one_command() -> None:
    done = guard("db ingress")  # synapse not among them
    assert done.returncode == 2 and "UP" not in done.stdout
    assert "cd /opt/usir && sudo docker compose up -d" in done.stderr
    assert "自检跑不了" in done.stderr


def test_nothing_running_at_all_is_the_same() -> None:
    done = guard("")
    assert done.returncode == 2 and "sudo docker compose up -d" in done.stderr


# ---- restart-crashed.sh: only the containers that crashed are started, each on its own --------


def restart(ids: str, crashed: str) -> subprocess.CompletedProcess[str]:
    """restart_crashed with ``ids`` the stopped containers and ``crashed`` the subset whose
    State.Error is not empty. The fake docker answers ps, inspect and start."""
    body = (
        "compose=(docker compose -f /x)\n"
        "docker() {\n"
        '  case "$1" in\n'
        f"    compose) printf '%s\\n' {ids} ;;\n"
        "    inspect)\n"
        "      id=${@: -1}\n"
        '      case "$3" in\n'
        "        *State.Error*)\n"
        f'          case " {crashed} " in\n'
        '            *" $id "*) echo "no space left on device" ;;\n'
        '            *) echo "" ;;\n'
        "          esac ;;\n"
        '        *Name*) echo "/usir-$id-1" ;;\n'
        "      esac ;;\n"
        "    start) : ;;\n"
        "  esac\n"
        "}\n"
        "restart_crashed"
    )
    return bash("restart-crashed.sh", ("restart_crashed",), body)


def test_only_the_crashed_containers_are_started() -> None:
    done = restart("synapse db ingress", crashed="synapse db")
    assert done.returncode == 0
    # The two that crashed are named; the one that exited cleanly is left alone.
    assert "usir-synapse-1" in done.stdout and "usir-db-1" in done.stdout
    assert "ingress" not in done.stdout


def test_when_nothing_crashed_it_says_nothing() -> None:
    done = restart("synapse db", crashed="")  # all exited cleanly (operator stop, restore)
    assert done.returncode == 0 and done.stdout.strip() == ""


def test_when_none_are_stopped_it_says_nothing() -> None:
    done = restart("", crashed="")  # docker compose ps lists no stopped container
    assert done.returncode == 0 and done.stdout.strip() == ""


# ---- install.sh: the systemd timer that runs restart-crashed every few minutes ---------------


class Machine:
    """Where the units go, with a systemctl that only writes down what it is asked."""

    def __init__(self, tmp_path: Path) -> None:
        self.home = tmp_path / "usir"
        self.units = tmp_path / "units"
        self._bin = tmp_path / "bin"
        self._calls = tmp_path / "calls"
        for directory in (self.home / "bin", self.units, self._bin):
            directory.mkdir(parents=True)
        for program, does in (
            (self.home / "bin/restart-crashed", ""),
            (self._bin / "systemctl", f'echo "$*" >>\'{self._calls}\'; exit "$SYSTEMD"'),
        ):
            program.write_text(f"#!/bin/sh\n{does}\n", encoding="utf-8")
            program.chmod(0o755)

    def schedule(self, systemd: str = "0") -> tuple[list[str], str]:
        """What systemctl was asked, and what the operator was told."""
        self._calls.write_text("", encoding="utf-8")
        done = bash(
            "install.sh",
            ("schedule_restart",),
            f"UNITS='{self.units}'\nschedule_restart",
            env={"HOME_DIR": str(self.home), "SYSTEMD": systemd},
            bin_dir=self._bin,
        )
        assert done.returncode == 0, done.stderr  # a server without the watchdog is still a server
        return self._calls.read_text(encoding="utf-8").splitlines(), done.stderr

    def unit(self, kind: str) -> str:
        return (self.units / f"usir-restart.{kind}").read_text(encoding="utf-8")


def test_systemd_watches_for_crashed_containers(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    started = ["daemon-reload", "enable usir-restart.timer", "restart usir-restart.timer"]
    assert machine.schedule() == (started, "")
    assert f"\nExecStart={machine.home}/bin/restart-crashed\n" in machine.unit("service")
    assert "\nType=oneshot\n" in machine.unit("service")
    # A few minutes after boot, and a few minutes after each run.
    assert "\nOnBootSec=3min\nOnUnitActiveSec=3min\n" in machine.unit("timer")
    assert "\nWantedBy=timers.target\n" in machine.unit("timer")


def test_the_operator_is_told_when_it_does_not_start(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    _, said = machine.schedule(systemd="1")
    assert "没有开起来" in said and "systemctl status usir-restart.timer" in said


@pytest.mark.skipif(ANALYZE is None, reason="systemd is not installed")
def test_systemd_knows_every_word_of_the_units(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    machine.schedule()
    units = sorted(str(unit) for unit in machine.units.iterdir())
    assert len(units) == 2 and ANALYZE is not None
    done = subprocess.run(  # noqa: S603 - a fixed command with test files
        [ANALYZE, "verify", "--man=no", *units], capture_output=True, text=True, check=False
    )
    assert [line for line in done.stderr.splitlines() if "usir-restart" in line] == []
