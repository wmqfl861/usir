# SPDX-License-Identifier: AGPL-3.0-only
"""Tests for tools/ci/gradle-downloads.sh: when CI caches what Gradle has downloaded."""

import os
import subprocess
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[1] / "ci" / "gradle-downloads.sh"
RESTORED = 1000
STORE = "caches/modules-2/files-2.1"
GRADLE = "wrapper/dists/gradle-9.5.0-all/aca6g93cdtcf0oapcfka748qh"


class Runner:
    """A CI job after its last build, with the cache that it started from."""

    def __init__(self, root: Path) -> None:
        self.gradle = root / "home/.gradle"
        self.repository = root / "repository"
        self.output = root / "output"
        self.output.touch()
        self.file("init.d/maven-mirror.init.gradle", RESTORED)
        gradlew = self.repository / "app/android/gradlew"
        gradlew.parent.mkdir(parents=True)
        gradlew.write_text('#!/bin/sh\necho "gradlew $*"\n', encoding="utf-8")
        gradlew.chmod(0o755)

    def file(self, path: str, made: int) -> None:
        file = self.gradle / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.touch()
        os.utime(file, (made, made))

    def files(self) -> set[str]:
        found = (path for path in self.gradle.rglob("*") if path.is_file())
        return {str(path.relative_to(self.gradle)) for path in found}

    def end(self) -> str:
        """Runs the script, and returns what it printed."""
        result = subprocess.run(
            [SCRIPT],
            cwd=self.repository,
            env=os.environ
            | {"HOME": str(self.gradle.parent), "GITHUB_OUTPUT": str(self.output)},
            check=True,
            capture_output=True,
            text=True,
        )
        return result.stdout


@pytest.fixture
def runner(tmp_path: Path) -> Runner:
    return Runner(tmp_path)


def _cached(runner: Runner) -> None:
    runner.file(f"{STORE}/com.google.zxing/core/3.5.4/955fcd/core-3.5.4.jar", RESTORED - 10)
    runner.file(f"{GRADLE}/gradle-9.5.0/bin/gradle", RESTORED - 10)
    runner.file(f"{GRADLE}/gradle-9.5.0-all.zip.ok", RESTORED - 10)
    # What every build writes to.
    runner.file(f"{GRADLE}/gradle-9.5.0-all.zip.lck", RESTORED + 10)
    runner.file("caches/modules-2/modules-2.lock", RESTORED + 10)
    runner.file("caches/modules-2/gc.properties", RESTORED + 10)
    runner.file("caches/modules-2/metadata-2.107/module-metadata.bin", RESTORED + 10)


def test_nothing_is_cached_when_the_cache_had_it_all(runner: Runner) -> None:
    _cached(runner)
    before = runner.files()
    assert "gradlew" not in runner.end()
    assert runner.output.read_text(encoding="utf-8") == ""
    assert runner.files() == before


@pytest.mark.parametrize(
    "new",
    [
        f"{STORE}/org.slf4j/slf4j-api/2.0.17/d9e586/slf4j-api-2.0.17.jar",
        "wrapper/dists/gradle-9.6.0-all/bz1x0v/gradle-9.6.0/bin/gradle",
    ],
)
def test_a_library_or_a_gradle_that_the_cache_did_not_have(runner: Runner, new: str) -> None:
    _cached(runner)
    runner.file(f"{GRADLE}/gradle-9.5.0-all.zip", RESTORED - 10)
    before = runner.files()
    runner.file(new, RESTORED + 10)
    assert "gradlew --stop" in runner.end()
    assert runner.output.read_text(encoding="utf-8") == "new=true\n"
    assert runner.files() == (before | {new}) - {
        "caches/modules-2/modules-2.lock",
        "caches/modules-2/gc.properties",
        f"{GRADLE}/gradle-9.5.0-all.zip",
    }


def test_a_job_that_failed_before_its_first_build(runner: Runner) -> None:
    assert runner.end() == ""
    assert runner.output.read_text(encoding="utf-8") == ""
