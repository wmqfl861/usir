#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The package that a server is installed and upgraded from
(contracts/formats/server-release.md, docs/adr/0022-signed-server-releases.md).

    server_package.py DIR [COMMIT]   usir-server-<release>.tar.gz and install.sh, in DIR

Whoever packs a commit gets the same tar, byte for byte. Before the project owner signs a
release, two people make the package again and compare (server_release.py check), and that is
worth something only because of this. So nothing here depends on the machine: the files come
from Git's objects, not from a checkout or from `git archive`, whose result the attributes in
the repository can change, and what a commit does not say is fixed. How gzip packs the tar
depends on its version, so that is not compared.

Only the standard library, so that it runs everywhere.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import json
import subprocess
import sys
import tarfile
from collections.abc import Iterator
from pathlib import Path, PurePosixPath
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
RELEASE_JSON = "server/synapse-modules/usir_synapse/release.json"
INSTALL = "server/deploy/install.sh"

#: Names what is in the package, which has it where the repository has it.
LIST = "tools/release/server_package.txt"

MODES = {b"100644": 0o644, b"100755": 0o755}


class PackageError(Exception):
    """This commit cannot be packed."""


def git(root: Path, *args: str, given: bytes = b"") -> bytes:
    done = subprocess.run(["git", "-C", str(root), *args], input=given, capture_output=True)
    if done.returncode:
        raise PackageError(f"git {args[0]}: {done.stderr.decode(errors='replace').strip()}")
    return done.stdout


def commit_id(root: Path, name: str) -> str:
    return git(root, "rev-parse", "--verify", "--end-of-options", f"{name}^{{commit}}").decode().strip()


def read(root: Path, commit: str, path: str) -> bytes:
    """A file as the commit has it."""
    return git(root, "cat-file", "blob", f"{commit}:{path}")


def release_at(root: Path, commit: str) -> dict[str, Any]:
    return json.loads(read(root, commit, RELEASE_JSON))


def listed(root: Path, commit: str) -> list[tuple[str, bool]]:
    """What the list of a commit names, and whether that is in the package or left out."""
    lines = read(root, commit, LIST).decode().splitlines()
    return [(line.removeprefix("!"), not line.startswith("!")) for line in lines if line and not line.startswith("#")]


def contents(root: Path, commit: str) -> Iterator[tuple[str, int, bytes]]:
    """Path, mode and content of every file of the package."""
    names = listed(root, commit)
    missing = {name for name, _ in names}
    chosen: list[tuple[str, int, bytes]] = []
    for entry in git(root, "ls-tree", "-r", "-z", "--full-tree", commit).split(b"\0")[:-1]:
        about, _, raw = entry.partition(b"\t")
        path = raw.decode()
        fitting = [(name, wanted) for name, wanted in names if path == name or (name[-1] == "/" and path.startswith(name))]
        missing -= {name for name, _ in fitting}
        if not fitting or not fitting[-1][1]:
            continue
        mode, _, blob = about.split()
        if mode not in MODES:
            raise PackageError(f"{path}: only files can be in the package, not links or other repositories")
        chosen.append((path, MODES[mode], blob))
    if missing:
        raise PackageError(f"{LIST} names what is not there: {', '.join(sorted(missing))}")
    answers = io.BytesIO(git(root, "cat-file", "--batch", given=b"".join(blob + b"\n" for *_, blob in chosen)))
    for path, permissions, _ in chosen:
        size = int(answers.readline().split()[2])
        yield path, permissions, answers.read(size)
        answers.read(1)


def pack(root: Path, commit: str) -> bytes:
    """The tar of a commit, not compressed."""
    top = PurePosixPath(f"usir-server-{release_at(root, commit)['release']}")
    when = int(git(root, "show", "--no-patch", "--format=%ct", commit))
    entries: dict[str, tuple[int, bytes | None]] = {}
    for path, permissions, content in contents(root, commit):
        name = top / path
        entries.update({str(directory): (0o755, None) for directory in name.parents if directory.name})
        entries[str(name)] = permissions, content

    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w", format=tarfile.USTAR_FORMAT, encoding="utf-8", errors="strict") as tar:
        for name, (permissions, content) in sorted(entries.items()):
            entry = tarfile.TarInfo(name)
            entry.mode, entry.mtime = permissions, when
            entry.uid = entry.gid = 0
            entry.uname = entry.gname = "root"
            if content is None:
                entry.type = tarfile.DIRTYPE
                tar.addfile(entry)
            else:
                entry.size = len(content)
                tar.addfile(entry, io.BytesIO(content))
    return out.getvalue()


def write(root: Path, commit: str, into: Path) -> list[Path]:
    """The two files of a release, for its page on GitHub."""
    into.mkdir(parents=True, exist_ok=True)
    package = into / f"usir-server-{release_at(root, commit)['release']}.tar.gz"
    package.write_bytes(gzip.compress(pack(root, commit), mtime=0))
    install = into / "install.sh"
    install.write_bytes(read(root, commit, INSTALL))
    return [package, install]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("directory", type=Path, metavar="DIR")
    parser.add_argument("commit", nargs="?", default="HEAD", metavar="COMMIT")
    args = parser.parse_args(argv)
    try:
        commit = commit_id(REPO_ROOT, args.commit)
        for file in write(REPO_ROOT, commit, args.directory):
            content = file.read_bytes()
            print(f"{hashlib.sha256(content).hexdigest()}  {file} ({len(content)} bytes)")
    except PackageError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
