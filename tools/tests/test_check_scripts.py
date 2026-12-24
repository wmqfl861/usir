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
    paths.write_text("app/lib/main.dart\n\ndocs/status/wp3.md\n", encoding="utf-8")
    assert changes.main(["--paths", str(paths), "--list"]) == 0
    assert capsys.readouterr().out.split() == ["app", "bindings"]
    assert changes.main(["--all", "--list"]) == 0
    assert capsys.readouterr().out.split() == list(load_config().pipelines)


def test_somebodys_own_flutter_is_left_alone(tmp_path: Path) -> None:
    """People who build the app from its source run this script as well."""
    own = tmp_path / "flutter"
    (own / "bin").mkdir(parents=True)
    program = own / "bin" / "flutter"
    program.write_text("#!/bin/sh\necho '{\"frameworkVersion\": \"3.0.0\"}'\n", encoding="utf-8")
    program.chmod(0o755)
    # Nor does it download anything first.
    curl = tmp_path / "curl"
    curl.write_text(f"#!/bin/sh\ntouch '{tmp_path}/downloaded'\nexit 1\n", encoding="utf-8")
    curl.chmod(0o755)
    env = {"PATH": f"{tmp_path}:/usr/bin:/bin", "HOME": str(tmp_path), "TMPDIR": str(tmp_path)}
    script = ROOT / "tools" / "ci" / "install-flutter.sh"
    result = subprocess.run([script], env=env, capture_output=True, text=True)
    assert result.returncode == 1
    assert f"{own} is not Flutter" in result.stderr
    assert program.exists() and not (tmp_path / "downloaded").exists()
    # A runner has nothing of anybody's there, only the cache of an older version.
    subprocess.run([script], env={**env, "GITHUB_ACTIONS": "true"}, capture_output=True)
    assert (tmp_path / "downloaded").exists()
