# SPDX-License-Identifier: AGPL-3.0-only
"""How install.sh has the machine send, so that lines that lose packets do not slow it down.
What the kernel makes of it is looked at where a server is installed (server.yml, install).
"""

from __future__ import annotations

from pathlib import Path

import pytest

from tests.deploy.scripts import bash

NAME = "net.ipv4.tcp_congestion_control"


class Machine:
    """What a machine has under /etc, and the one file of /proc that matters."""

    def __init__(self, tmp_path: Path, sends_with: str = "cubic") -> None:
        self.etc = tmp_path / "sysctl.d"
        self.etc.mkdir()
        self.own = self.etc / "60-usir.conf"
        self.now = tmp_path / "tcp_congestion_control"
        self.now.write_text(f"{sends_with}\n", encoding="utf-8")

    def install(self, now: Path | None = None, bin_dir: Path | None = None) -> str:
        """Runs the step, and gives what the operator was told."""
        done = bash(
            "install.sh",
            ("send_at_full_speed",),
            f"SYSCTL='{self.etc}' CONGESTION='{now or self.now}'\nsend_at_full_speed",
            bin_dir=bin_dir,
        )
        assert done.returncode == 0 and done.stderr == "", done.stderr
        return done.stdout

    def sends_with(self) -> str:
        return self.now.read_text(encoding="utf-8").strip()


def test_lost_packets_do_not_slow_a_server_down(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    assert "BBR" in machine.install() and machine.sends_with() == "bbr"
    # Also after the machine was restarted.
    assert f"\n{NAME} = bbr\n" in machine.own.read_text(encoding="utf-8")
    # The next version has nothing to say about it.
    assert machine.install() == ""
    # The module was not there yet when the machine started.
    machine.now.write_text("cubic\n", encoding="utf-8")
    assert "BBR" in machine.install() and machine.sends_with() == "bbr"


@pytest.mark.parametrize(
    ("file", "line"),
    [
        ("sysctl.conf", f"{NAME}=cubic"),
        ("sysctl.d/99-own.conf", "  net/ipv4/tcp_congestion_control = cubic"),
        ("sysctl.d/60-usir.conf", f"{NAME} = cubic"),
    ],
)
def test_what_the_operator_has_chosen_stays(tmp_path: Path, file: str, line: str) -> None:
    machine = Machine(tmp_path)
    (tmp_path / file).write_text(f"# mine\n{line}\n", encoding="utf-8")
    assert machine.install() == "" and machine.sends_with() == "cubic"
    assert (tmp_path / file).read_text(encoding="utf-8") == f"# mine\n{line}\n"


def test_another_way_of_sending_stays(tmp_path: Path) -> None:
    machine = Machine(tmp_path, sends_with="htcp")
    assert machine.install() == "" and machine.sends_with() == "htcp"
    assert not machine.own.exists()


def test_a_machine_without_bbr_is_a_server_too(tmp_path: Path) -> None:
    machine = Machine(tmp_path)
    assert machine.install(now=tmp_path / "nothing") == ""
    # Nobody may write to this one, not even root; what it says now comes from a stand-in.
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    (bin_dir / "cat").write_text("#!/bin/sh\necho cubic\n", encoding="utf-8")
    (bin_dir / "cat").chmod(0o755)
    assert machine.install(now=Path("/proc/sys/kernel/ostype"), bin_dir=bin_dir) == ""
    assert not machine.own.exists()
