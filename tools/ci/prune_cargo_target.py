#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Shrinks a cargo target directory, and cargo's downloads, before CI caches them.

A repository's caches may take 10 GB together. When they take more, GitHub drops the
one that nobody has read for the longest time. That was the one of the iOS builds,
which then compiled every crate again, for more than an hour on a machine that is hard
to get.

Kept are the compiled third-party crates, which take most of a build's time. Dropped is
what no later run can use:

- our own crates, every program made by a build or for a test, and incremental data.
  They change with every commit;
- crates in a version that the lock file does not name. A run whose lock file is new
  starts from the cache of the lock file before it, so they would pile up.

What is dropped by mistake is compiled again, so nothing here can break a build.

    tools/ci/prune_cargo_target.py core/target

The lock file is the one next to the target directory.

It also says whether there is anything to cache: with compiled=true in $GITHUB_OUTPUT,
this build has compiled a third-party crate that was not in the cache it started from.
The lock file would be a bad guide. It changes several times a day, mostly by what our
own crates take from each other, and some changes that it does not show, such as those
of the features and the profiles, have crates compiled again.
"""

from __future__ import annotations

import os
import re
import shutil
import sys
from pathlib import Path

# In the target directory: the units that its cache holds, one a line.
CACHED = ".cached-units"

OWN = re.compile(r"usir(-|$)")
# In a .d file, the sources of a crate from a registry: .../registry/src/<index>/<name>-<version>/
SOURCE = re.compile(r"[/\\]registry[/\\]src[/\\][^/\\]+[/\\]([^/\\]+)[/\\]")
LOCKED = re.compile(r'^name = "([^"]+)"\nversion = "([^"]+)"$', re.MULTILINE)


def size(path: Path) -> int:
    if path.is_symlink() or not path.is_dir():
        return path.lstat().st_size
    return sum(size(Path(entry.path)) for entry in os.scandir(path))


def packages(target: Path) -> list[Path]:
    """The directory of each package, <profile>/build/<package>. The profile is debug, release,
    <target triple>/debug and so on. In it is one for each compiled unit, and in that one

        fingerprint/  what cargo compares to find out whether the unit is up to date
        out/          what the compiler or a build script made
        run/          what a build script said, if the unit is the run of one

    Cargo has them like this since 1.100, and may change them again."""
    units = [
        path.parent for profile in ("*", "*/*") for path in target.glob(f"{profile}/build/*/*/fingerprint")
    ]
    return sorted({unit.parent for unit in units})


def units(target: Path) -> set[str]:
    """Every compiled unit, with cargo's fingerprint of all that went into it."""
    found = set()
    for package in packages(target):
        for path in package.glob("*/fingerprint/*"):
            # <kind>-<name of the target> has the fingerprint, and the files around it what
            # cargo makes it of.
            if "." not in path.name and not path.name.startswith(("dep-", "output-")):
                found.add(f"{path.relative_to(target)} {path.read_text(encoding='utf-8')}")
    return found


class Pruner:
    def __init__(self, locked: set[str]) -> None:
        self.locked = locked
        self.dropped: dict[str, int] = {}

    def drop(self, path: Path, why: str) -> None:
        self.dropped[why] = self.dropped.get(why, 0) + size(path)
        if path.is_dir() and not path.is_symlink():
            shutil.rmtree(path)
        else:
            path.unlink()

    def outdated(self, unit: Path) -> bool:
        """Whether this is a crate of a registry, or the build script of one, in a version that
        the lock file does not name."""
        for dep_info in (unit / "out").glob("*.d"):
            if source := SOURCE.search(dep_info.read_text(encoding="utf-8", errors="replace")):
                return source.group(1) not in self.locked
        return False

    def target(self, target: Path) -> None:
        found = packages(target)
        for profile in sorted({package.parents[1] for package in found}):
            for path in sorted(profile.glob("[!.]*")):
                if path.name in ("incremental", "examples") or path.is_file():
                    self.drop(path, "our own")

        scripts: dict[str, list[float]] = {}  # By package, when each that is in use was made.
        runs: list[Path] = []
        for package in found:
            if OWN.match(package.name):
                self.drop(package, "our own")
                continue
            for unit in sorted(package.iterdir()):
                if (unit / "run").is_dir():
                    runs.append(unit)
                elif self.outdated(unit):
                    self.drop(unit, "outdated")
                else:
                    made = [path.stat().st_mtime for path in (unit / "out").glob("build_script_*.d")]
                    scripts.setdefault(package.name, []).extend(made)
        # The run of a build script does not say of which version it is. In a build for a phone
        # it is in another profile, too: the script is a program for this machine, and what it
        # made is for the phone. It is an old one's when it is older than each script of the
        # package that is still in use.
        for run in runs:
            # Cargo makes the directory first: after a build that failed, some never ran.
            timestamp = run / "run" / "invoked.timestamp"
            ran = timestamp.stat().st_mtime if timestamp.exists() else 0
            if all(ran < made for made in scripts.get(run.parent.name, [])):
                self.drop(run, "outdated")

        for package in found:
            if package.exists() and not any(package.iterdir()):
                package.rmdir()

    def downloads(self, registry: Path) -> None:
        for crate in sorted(registry.glob("cache/*/*.crate")):
            if crate.name.removesuffix(".crate") not in self.locked:
                self.drop(crate, "outdated")


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: tools/ci/prune_cargo_target.py <target directory>", file=sys.stderr)
        return 2
    target = Path(argv[1])
    if not target.is_dir():
        print(f"{target} is not there, nothing to prune")
        return 0
    lock = (target.parent / "Cargo.lock").read_text(encoding="utf-8")
    pruner = Pruner({f"{name}-{version}" for name, version in LOCKED.findall(lock)})
    pruner.target(target)
    pruner.downloads(Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry")
    for why, bytes_ in sorted(pruner.dropped.items()):
        print(f"dropped, {why}: {bytes_ / 2**20:.0f} MB")
    print(f"kept: {size(target) / 2**20:.0f} MB")

    cached = target / CACHED
    before = set(cached.read_text(encoding="utf-8").splitlines()) if cached.exists() else set()
    after = units(target)
    cached.write_text("".join(f"{unit}\n" for unit in sorted(after)), encoding="utf-8")
    compiled = sorted(after - before)
    print(f"compiled in this build: {len(compiled)} of {len(after)} units", *compiled[:20], sep="\n  ")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as file:
            file.write(f"compiled={'true' if compiled else 'false'}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
