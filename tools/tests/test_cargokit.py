# SPDX-License-Identifier: AGPL-3.0-only
"""What builds the core library into the app (app/rust_builder/cargokit) is made of the packages
in its lock file and of no others: whoever could change one of them could change the app."""

import os
import re
import subprocess
from pathlib import Path

import yaml

CARGOKIT = Path(__file__).resolve().parents[2] / "app" / "rust_builder" / "cargokit"
SCRIPT = CARGOKIT / "run_build_tool.sh"


def test_the_lock_file_has_what_the_tool_asks_for() -> None:
    asked = yaml.safe_load((CARGOKIT / "build_tool/pubspec.yaml").read_text(encoding="utf-8"))["dependencies"]
    locked = yaml.safe_load((CARGOKIT / "runner/pubspec.lock").read_text(encoding="utf-8"))["packages"]
    assert locked.pop("build_tool")["source"] == "path"
    assert {name: locked[name]["version"] for name in asked} == asked, (
        "run `dart pub upgrade` in cargokit/runner"
    )
    for name, package in locked.items():
        found = package["description"]
        assert found["url"] == "https://pub.dev" and re.fullmatch("[0-9a-f]{64}", found["sha256"]), name


def test_the_script_takes_these_packages_only(tmp_path: Path) -> None:
    # A Dart that writes down what it is asked for.
    dart = tmp_path / "flutter/bin/cache/dart-sdk/bin/dart"
    dart.parent.mkdir(parents=True)
    dart.write_text('#!/bin/sh\necho "$*" >>"$ASKED"\n[ "$1" != compile ] || touch "${3%.dart}.dill"\n')
    dart.chmod(0o755)
    place, asked = tmp_path / "a & b", tmp_path / "asked"

    def run(order: str) -> list[str]:
        asked.write_text("")
        env = {
            **os.environ,
            "ASKED": str(asked),
            "CARGOKIT_TOOL_TEMP_DIR": str(place),
            "FLUTTER_ROOT": str(tmp_path / "flutter"),
        }
        subprocess.run(["bash", str(SCRIPT), order], env=env, check=True)
        return asked.read_text().splitlines()

    assert run("build-gradle") == [
        "pub get --enforce-lockfile --no-precompile",
        "compile kernel bin/build_tool_runner.dart",
        "bin/build_tool_runner.dill build-gradle",
    ]
    tool = {"path": str(CARGOKIT / "build_tool"), "relative": False}
    locked = yaml.safe_load((place / "pubspec.lock").read_text(encoding="utf-8"))["packages"]
    assert locked["build_tool"]["description"] == tool
    runner = yaml.safe_load((place / "pubspec.yaml").read_text(encoding="utf-8"))
    assert runner["dependencies"] == {"build_tool": {"path": tool["path"]}}

    # The next build has them already.
    assert run("build-pod") == ["bin/build_tool_runner.dill build-pod"]
    # Also when Dart has become another one and they are fetched again.
    fetched = re.findall(r'"\$DART" pub get.*', SCRIPT.read_text(encoding="utf-8"))
    assert len(fetched) == 2 and all("--enforce-lockfile" in line for line in fetched)
