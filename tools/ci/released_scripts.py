#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Check that the database scripts of every released version are still as they were.

    released_scripts.py

A server, a community directory and the archive of a phone run each of their scripts
once. When one is changed after a release, those that ran it keep the old tables, new
installations get other ones, and no test that begins with an empty database sees it. So
a script stays as it was released, byte for byte, and what has to change is the next one.

It compares the files here with the tags of the releases, which a checkout of only the
last commit does not have. Before the first release there is nothing to compare with.
"""

from __future__ import annotations

import argparse
import hashlib
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]

#: The tags of a kind of release, and the scripts that such a release brings along.
SERVER_TAG = re.compile(r"server-v\d+")
RELEASES = (
    (
        SERVER_TAG,
        re.compile(r"server/(?:synapse-modules/usir_synapse/\w+|directory)/migrations/[^/]+\.sql"),
    ),
    (re.compile(r"app-v.+"), re.compile(r"core/usir-store/src/schema/[^/]+\.sql")),
)

#: In the repository since the first signed release of the server.
SIGNED = "server/deploy/signed-release.json"


def _git(root: Path, *arguments: str) -> str:
    return subprocess.run(["git", *arguments], cwd=root, check=True, capture_output=True, text=True).stdout


def _scripts(root: Path, tag: str, brings: re.Pattern[str]) -> dict[str, str]:
    """The scripts of a release: the path, and the name of its content in git."""
    found = {}
    for entry in _git(root, "ls-tree", "-r", "-z", tag).split("\0"):
        about, _, path = entry.partition("\t")
        if brings.fullmatch(path):
            found[path] = about.split()[2]
    return found


def _content(path: Path) -> str:
    """The name that git gives to what is in the file."""
    data = path.read_bytes()
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def check(root: Path = REPO_ROOT) -> tuple[list[str], list[str]]:
    """The tags that were looked at, and what is wrong."""
    tags = _git(root, "tag", "--list").split()
    looked_at: list[str] = []
    wrong: dict[str, str] = {}
    for named, brings in RELEASES:
        for tag in filter(named.fullmatch, tags):
            looked_at.append(tag)
            for path, content in _scripts(root, tag, brings).items():
                if not (root / path).is_file():
                    wrong.setdefault(path, f"{path}: is in {tag} and not here any more")
                elif _content(root / path) != content:
                    wrong.setdefault(path, f"{path}: is not what it is in {tag}")
    if (root / SIGNED).is_file() and not any(map(SERVER_TAG.fullmatch, looked_at)):
        wrong[SIGNED] = "there are releases, and none of their tags are here: git fetch --tags"
    return looked_at, list(wrong.values())


def main(argv: list[str] | None = None) -> int:
    argparse.ArgumentParser(description=__doc__.splitlines()[0]).parse_args(argv)
    looked_at, wrong = check()
    for line in wrong:
        print(line)
    if wrong:
        print("whoever ran a released script does not run it again: leave it as it was and add the next one")
    print(f"released database scripts: compared with {len(looked_at)} release(s), {len(wrong)} wrong")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
