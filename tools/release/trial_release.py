#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""A signed release for tests: what servers would get if the project had the two keys that are
made here (contracts/formats/server-release.md).

    trial_release.py DIR --keys FILE [--release N] [--security] [--constant NAME=VALUE]...

DIR gets signed-release.json, usir-server-<N>.tar.gz and install.sh, for `install.sh --from`.
They come from HEAD of this repository, with the public keys where the real ones go: in
contracts/constants.yaml, in what is generated from it, and in the line RELEASE_KEYS of
install.sh. That script has no option for other keys, because people could be talked into
using it. So this changes the script, and a test runs all of it, the check of the signature
too.

FILE has the private keys and is made when it is not there. With the same FILE and a higher N
comes a release to upgrade to; --security has servers say that it closes a hole. --constant
is for what depends on a value of constants.yaml that is not decided yet: the release has
this one, and no longer calls it a placeholder. No real server takes any of this.

    pip install -r tools/requirements.txt
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Mapping
from pathlib import Path
from typing import Any

import server_package as package
import server_release as releases  # finds the next two
import usir_ref as ref
import yaml
from wp1 import release_ref

#: Where install.sh has the public keys: this line and no other.
KEYS_LINE = re.compile(r"^RELEASE_KEYS=\(.*\)$", re.MULTILINE)
AUTHOR = ("-c", "user.name=trial", "-c", "user.email=trial@usir.test", "-c", "commit.gpgsign=false")


def private_keys(file: Path) -> list[bytes]:
    """The pair in ``file``, made now if there is none."""
    if not file.exists():
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(json.dumps([ref.b64url(os.urandom(32)) for _ in range(2)]) + "\n", encoding="utf-8")
    return [ref.b64url_decode(key) for key in json.loads(file.read_text(encoding="utf-8"))]


def change(root: Path, keys: list[str], release: int | None, security: bool, decided: Mapping[str, str]) -> None:
    """What the pull requests with the public keys and with the real values change, and the
    number of the release."""
    file = root / releases.CONSTANTS
    source = yaml.safe_load(file.read_text(encoding="utf-8"))
    others = [constant for constant in source["constants"] if constant["name"] != "server_release_keys"]
    if unknown := decided.keys() - {constant["name"] for constant in others}:
        raise releases.ReleaseError(f"{releases.CONSTANTS} has no {', '.join(sorted(unknown))}")
    for constant in others:
        if constant["name"] in decided:
            constant["value"] = decided[constant["name"]]
            constant.pop("placeholder", None)
    added = {"name": "server_release_keys", "value": keys, "doc": "The keys of a trial release."}
    file.write_text(yaml.safe_dump({**source, "constants": [*others, added]}, allow_unicode=True), encoding="utf-8")
    subprocess.run([sys.executable, root / "tools" / "gen_constants.py"], check=True, stdout=subprocess.DEVNULL)

    file = root / package.INSTALL
    script, found = KEYS_LINE.subn(f"RELEASE_KEYS=({' '.join(keys)})", file.read_text(encoding="utf-8"))
    if found != 1:
        raise releases.ReleaseError(f"{package.INSTALL} has {found} lines RELEASE_KEYS=(...), not one")
    file.write_text(script, encoding="utf-8", newline="\n")

    file = root / package.RELEASE_JSON
    about = json.loads(file.read_text(encoding="utf-8"))
    number = about["release"] if release is None else release
    about |= {"release": number, "security": number if security else min(about["security"], number)}
    file.write_text(json.dumps(about, indent=2) + "\n", encoding="utf-8")


def trial(
    root: Path,
    into: Path,
    private: list[bytes],
    release: int | None = None,
    security: bool = False,
    decided: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Writes the three files, and returns what the manifest says."""
    public = [ref.public_key(key) for key in private]
    with tempfile.TemporaryDirectory() as folder:
        copy = Path(folder) / "usir"
        package.git(root, "clone", "-q", "--shared", "--no-checkout", str(root.resolve()), str(copy))
        package.git(copy, "checkout", "-q", "--detach", package.commit_id(root, "HEAD"))
        change(copy, [ref.b64url(key) for key in public], release, security, decided or {})
        package.git(copy, *AUTHOR, "commit", "-q", "--no-verify", "-a", "-m", "a trial release")
        commit = package.commit_id(copy, "HEAD")
        archive, _ = package.write(copy, commit, into)
        text = release_ref.write(releases.unsigned(copy, commit, archive.read_bytes(), []), private[0])
    (into / Path(releases.SIGNED).name).write_text(text, encoding="utf-8", newline="\n")
    return release_ref.read(text, public)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("directory", type=Path, metavar="DIR")
    parser.add_argument("--keys", type=Path, required=True, metavar="FILE", help="the private keys, made if not there")
    parser.add_argument("--release", type=int, metavar="N", help="its number, instead of the one at HEAD")
    parser.add_argument("--security", action="store_true", help="it closes a hole of the releases before it")
    parser.add_argument("--constant", action="append", default=[], metavar="NAME=VALUE", help="a real value")
    args = parser.parse_args(argv)
    decided = dict(constant.partition("=")[::2] for constant in args.constant)
    try:
        private = private_keys(args.keys)
        manifest = trial(package.REPO_ROOT, args.directory, private, args.release, args.security, decided)
    except (package.PackageError, releases.ReleaseError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    print(f"trial release {manifest['release']} is in {args.directory}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
