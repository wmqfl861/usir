# SPDX-License-Identifier: AGPL-3.0-only
"""tools/check.sh and tools/gen.sh: every pipeline has a local check, bad arguments fail."""

import re
import subprocess
import sys
from pathlib import Path

import pytest

import changes
from changes import load_config

ROOT = Path(__file__).resolve().parents[2]
CHECK = ROOT / "tools" / "check.sh"
GEN = ROOT / "tools" / "gen.sh"


def test_every_pipeline_has_a_local_check() -> None:
    defined = set(re.findall(r"^check_([a-z0-9_]+)\(\)", CHECK.read_text(encoding="utf-8"), re.M))
    assert set(load_config().pipelines) <= defined


@pytest.mark.parametrize("script", [CHECK, GEN])
def test_scripts_parse(script: Path) -> None:
    subprocess.run(["bash", "-n", str(script)], check=True)


def test_unknown_arguments_are_refused() -> None:
    env = {"PATH": str(Path(sys.executable).parent) + ":/usr/bin:/bin"}
    check = subprocess.run(
        ["bash", str(CHECK), "no-such-pipeline"], cwd=ROOT, env=env, capture_output=True, text=True
    )
    assert check.returncode == 2
    assert "unknown pipeline" in check.stderr
    gen = subprocess.run(["bash", str(GEN), "--force"], cwd=ROOT, capture_output=True, text=True)
    assert gen.returncode == 2


def test_changes_reads_paths_and_lists_pipelines(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    paths = tmp_path / "paths.txt"
    paths.write_text("server/directory/src/api.rs\n\ndocs/status/wp3.md\n", encoding="utf-8")
    assert changes.main(["--paths", str(paths), "--list"]) == 0
    assert capsys.readouterr().out.split() == ["directory"]
    assert changes.main(["--all", "--list"]) == 0
    assert capsys.readouterr().out.split() == list(load_config().pipelines)
