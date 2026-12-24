#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""`cargo test` with several test programs at the same time.

cargo runs one after the other. The tests against the development server wait for its
answers much of the time, so that two programs at once end sooner:

    cd core
    ../tools/ci/cargo_test.py 2 --workspace --features usir-matrix/devserver --test devserver

The first argument says how many at once, the others go to `cargo test`. The programs with
the most tests start first. Each line of the output begins with the crate that it is from.
All programs run, also after one has failed. The examples in the documentation are left out:
cargo makes no programs of them.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Program:
    path: str
    crate: Path

    @property
    def environment(self) -> dict[str, str]:
        return {**os.environ, "CARGO_MANIFEST_DIR": str(self.crate)}

    def tests(self) -> int:
        """How many tests it has."""
        command = [self.path, "--list", "--format", "terse"]
        listed = subprocess.run(
            command, cwd=self.crate, env=self.environment, check=True, stdout=subprocess.PIPE
        )
        return listed.stdout.count(b": test\n")

    def run(self) -> str:
        """Runs it and says how it went. The first word is "ok" when nothing failed."""
        start = time.monotonic()
        with subprocess.Popen(
            [self.path],
            cwd=self.crate,
            env=self.environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
        ) as running:
            for line in running.stdout:
                print(f"{self.crate.name}: {line}", end="", flush=True)
        how = "ok" if running.returncode == 0 else f"FAILED ({running.returncode})"
        return f"{how} {self.crate.name}, {time.monotonic() - start:.0f} s"


def built(arguments: list[str]) -> Iterator[Program]:
    """Has cargo build the test programs, and finds them in what it says."""
    command = ["cargo", "test", "--no-run", "--message-format=json-render-diagnostics"]
    cargo = subprocess.run([*command, *arguments], stdout=subprocess.PIPE, text=True)
    if cargo.returncode:
        sys.exit(cargo.returncode)
    for line in cargo.stdout.splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-artifact" and message["profile"]["test"]:
            if message["executable"]:
                yield Program(message["executable"], Path(message["manifest_path"]).parent)


def main(argv: list[str]) -> int:
    if len(argv) < 2 or not argv[1].isdigit() or argv[1] == "0":
        print("usage: cargo_test.py <how many at once> [arguments of cargo test]", file=sys.stderr)
        return 2
    programs = sorted(built(argv[2:]), key=Program.tests, reverse=True)
    if not programs:
        print("cargo built no test programs", file=sys.stderr)
        return 1
    with ThreadPoolExecutor(int(argv[1])) as at_once:
        results = list(at_once.map(Program.run, programs))
    print("", *results, sep="\n")
    return 0 if all(result.startswith("ok ") for result in results) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
