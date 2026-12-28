# SPDX-License-Identifier: AGPL-3.0-only
"""The daily backup (install.sh --backup-daily): what is written down of it, and what systemd
is given to make it. On a real machine tests/e2e/wp1/two_servers.sh has systemd make one.
"""

from __future__ import annotations

import re
import shutil
import subprocess
from pathlib import Path

import pytest

from tests.deploy.scripts import SUMMARY, bash, configure, summary

ANALYZE = shutil.which("systemd-analyze")


def settings(home: Path, *options: str) -> tuple[str, str]:
    """The time and the number in .env after a run with these options."""
    done = configure(home, *options)
    assert done.returncode == 0, done.stderr
    text = (home / ".env").read_text(encoding="utf-8")
    found = dict(re.findall(r"^USIR_BACKUP_(DAILY|KEEP)='(.*)'$", text, re.M))
    return found["DAILY"], found["KEEP"]


def test_the_time_and_the_number_stay_until_the_operator_changes_them(tmp_path: Path) -> None:
    assert settings(tmp_path) == ("", "")
    assert settings(tmp_path, "--backup-daily", "03:30") == ("03:30", "7")
    assert settings(tmp_path, "--backup-keep", "14") == ("03:30", "14")
    assert settings(tmp_path, "--backup-daily", "23:05") == ("23:05", "14")
    assert settings(tmp_path) == ("23:05", "14")
    assert settings(tmp_path, "--backup-daily", "") == ("", "")
    assert settings(tmp_path, "--backup-daily", "00:00") == ("00:00", "7")


@pytest.mark.parametrize(
    "options",
    [
        ("--backup-daily", "3:30"),
        ("--backup-daily", "24:00"),
        ("--backup-daily", "03:60"),
        ("--backup-daily", "03:30\nOnBootSec=1"),  # it goes into a unit of systemd
        ("--backup-daily", "03:30", "--backup-keep", "0"),
        ("--backup-daily", "03:30", "--backup-keep", "7 --to /tmp"),
        ("--backup-keep", "7"),  # of what?
    ],
)
def test_what_is_no_time_or_no_number_is_refused(tmp_path: Path, options: tuple[str, ...]) -> None:
    done = configure(tmp_path, *options)
    assert done.returncode == 2 and "错误：--backup-" in done.stderr
    assert not (tmp_path / ".env").exists()


class Machine:
    """Where the units go, with a systemctl that only writes down what it is asked."""

    def __init__(self, tmp_path: Path) -> None:
        self.home = tmp_path / "usir"
        self.units = tmp_path / "units"
        self.cron = tmp_path / "cron.d-usir-backup"
        self._bin = tmp_path / "bin"
        self._calls = tmp_path / "calls"
        for directory in (self.home / "bin", self.units, self._bin):
            directory.mkdir(parents=True)
        for program, does in (
            (self.home / "bin/backup", ""),
            (self._bin / "systemctl", f'echo "$*" >>\'{self._calls}\'; exit "$SYSTEMD"'),
        ):
            program.write_text(f"#!/bin/sh\n{does}\n", encoding="utf-8")
            program.chmod(0o755)

    def schedule(self, daily: str, keep: str = "", systemd: str = "0") -> tuple[list[str], str]:
        """What systemctl was asked, and what the operator was told."""
        self._calls.write_text("", encoding="utf-8")
        done = bash(
            "install.sh",
            ("schedule_backup",),
            f"UNITS='{self.units}' BACKUP_CRON='{self.cron}'\nschedule_backup",
            env={
                **{"HOME_DIR": str(self.home), "SYSTEMD": systemd},
                **{"BACKUP_DAILY": daily, "BACKUP_KEEP": keep},
            },
            bin_dir=self._bin,
        )
        # A server without its daily backup is still a server.
        assert done.returncode == 0, done.stderr
        return self._calls.read_text(encoding="utf-8").splitlines(), done.stderr

    def unit(self, kind: str) -> str:
        return (self.units / f"usir-backup.{kind}").read_text(encoding="utf-8")


def test_systemd_makes_a_backup_every_day(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    started = ["daemon-reload", "enable usir-backup.timer", "restart usir-backup.timer"]
    assert machine.schedule("03:30", "7") == (started, "")
    assert f"\nExecStart={machine.home}/bin/backup --keep 7\n" in machine.unit("service")
    # Made later when the machine was off at that time.
    assert "\nOnCalendar=*-*-* 03:30:00\nPersistent=true\n" in machine.unit("timer")
    # Another time and number, for the timer that runs already too.
    assert machine.schedule("22:15", "3") == (started, "")
    assert "--keep 3\n" in machine.unit("service") and " 22:15:00\n" in machine.unit("timer")


@pytest.mark.skipif(ANALYZE is None, reason="systemd is not installed")
def test_systemd_knows_every_word_of_the_units(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    machine.schedule("03:30", "7")
    units = sorted(str(unit) for unit in machine.units.iterdir())
    assert len(units) == 2 and ANALYZE is not None
    done = subprocess.run(  # noqa: S603 - a fixed command with test files
        [ANALYZE, "verify", "--man=no", *units], capture_output=True, text=True, check=False
    )
    assert [line for line in done.stderr.splitlines() if "usir-backup" in line] == []


def test_turned_off_nothing_of_it_is_left(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    assert machine.schedule("") == ([], "")  # systemd is not bothered where there was none
    machine.schedule("03:30", "7")
    calls, said = machine.schedule("")
    assert calls == ["disable --now usir-backup.timer", "daemon-reload"] and said == ""
    assert list(machine.units.iterdir()) == []


def test_the_operator_is_told_what_is_not_as_it_should_be(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    _, said = machine.schedule("03:30", "7", systemd="1")
    assert "没有开起来" in said and "systemctl status usir-backup.timer" in said
    # One from before this option.
    machine.cron.write_text("30 3 * * * root /opt/usir/bin/backup --keep 7\n", encoding="utf-8")
    _, said = machine.schedule("03:30", "7")
    assert "一天会做两次" in said and str(machine.cron) in said
    assert machine.cron.exists()  # theirs to delete


def test_the_closing_notes_say_when_backups_are_made(tmp_path: Path) -> None:
    offer = "sudo usir-admin upgrade --backup-daily 03:30"
    on = summary(BACKUP_DAILY="04:15", BACKUP_KEEP="5")
    assert "每天 04:15 自动做" in on and "留最新的 5 个" in on and offer not in on
    cron = tmp_path / "cron"
    for own in (False, True):
        if own:
            cron.touch()
        done = bash("install.sh", ("summary",), f"BACKUP_CRON='{cron}'\nsummary", env=SUMMARY)
        assert "/opt/usir/bin/backup，服务器不用停" in done.stdout
        assert (offer in done.stdout) is not own
