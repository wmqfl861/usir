#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""From a new number in release.json to a signed release of the server
(docs/adr/0022-signed-server-releases.md; who does what is in README.md).

    server_release.py publish            the package of the newest release on a page of GitHub,
                                         and an issue until it is signed
    server_release.py remind             a comment there once that takes longer than a day
                                         (both for .github/workflows/server-release.yml)
    server_release.py check RELEASE      packs the commit again and compares, lists what is new
                                         in the package, and says what to sign
    server_release.py accept FILE        puts the signed line into the repository
    server_release.py verify             checks the one that is there, as CI does
    server_release.py new-keys KEY KEY   says what to sign for a change of the keys

check and accept go by origin/main: fetch it before.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import json
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import zlib
from collections.abc import Iterator
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "testvectors")]

import server_package as package  # noqa: E402
import usir_ref as ref  # noqa: E402
import yaml  # noqa: E402
from wp1 import release_ref  # noqa: E402

REPOSITORY = "wmqfl861/usir"
DOWNLOADS = f"https://github.com/{REPOSITORY}/releases/download/server-v{{release}}/"
SIGNED = "server/deploy/signed-release.json"
CONSTANTS = "contracts/constants.yaml"
NOTES = "server/deploy/RELEASES.md"
#: Many times a package. What is larger is not one.
MAX_BYTES = 64 * 1024 * 1024
#: What is looked through before a release is signed, besides what is in the package: what this
#: check itself runs on, and the keys that it goes by.
REVIEWED = ("tools/release/", "tools/testvectors/", CONSTANTS)
#: Git's name for the tree without files.
NOTHING = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"


class ReleaseError(Exception):
    """Something is not as it has to be; the text says what."""


# ---- What the repository says --------------------------------------------------------


def constants_at(root: Path, commit: str) -> list[dict[str, Any]]:
    """The constants as this commit has them, with what decides each (contracts/constants.yaml)."""
    return yaml.safe_load(package.read(root, commit, CONSTANTS))["constants"]


def trusted_keys(root: Path, commit: str) -> list[bytes]:
    """The pair that a server of this commit starts from, or nothing before there is one."""
    for constant in constants_at(root, commit):
        if constant["name"] == "server_release_keys":
            return [ref.b64url_decode(key) for key in constant["value"]]
    return []


def signed_at(root: Path, commit: str) -> str | None:
    """The signed manifest in a commit."""
    if not package.git(root, "ls-tree", "--full-tree", commit, SIGNED):
        return None
    return package.read(root, commit, SIGNED).decode()


def last_signed(root: Path, tip: str) -> int:
    """The number of the release that servers can install, or 0 before there is one."""
    text = signed_at(root, tip)
    return json.loads(text)["release"] if text else 0


def commit_of(root: Path, tip: str, release: int) -> str:
    """The commit that added a release to main. Later ones may change other parts of the file."""
    found = None
    history = package.git(root, "log", "--first-parent", "--format=%H", tip, "--", package.RELEASE_JSON)
    for commit in history.decode().split():
        number = package.release_at(root, commit)["release"]
        if number < release:
            break
        if number == release:
            found = commit
    if found is None:
        raise ReleaseError(f"there is no release {release} in {package.RELEASE_JSON} up to {tip}")
    return found


# ---- The manifest --------------------------------------------------------------------


def unsigned(root: Path, commit: str, archive: bytes, next_keys: list[Any]) -> dict[str, Any]:
    about = package.release_at(root, commit)
    manifest = {
        "archive_sha256": hashlib.sha256(archive).hexdigest(),
        "archive_size": len(archive),
        "commit": commit,
        "ctx": release_ref.RELEASE_CTX,
        "date": about["date"],
        "install_sha256": hashlib.sha256(package.read(root, commit, package.INSTALL)).hexdigest(),
        "release": about["release"],
        "security": about["security"],
    }
    return {**manifest, "next_keys": next_keys} if next_keys else manifest


def to_sign(value: dict[str, Any]) -> str:
    """The code that the security review writes down, and the line for the project owner."""
    line = ref.canonical_json(value)
    return f"check code: {hashlib.sha256(line).hexdigest()}\nto sign:\n{line.decode()}"


# ---- The package on GitHub -----------------------------------------------------------


def download(release: int, name: str) -> bytes:
    url = DOWNLOADS.format(release=release) + name
    try:
        with urllib.request.urlopen(url, timeout=60) as answer:  # noqa: S310 - https, see DOWNLOADS
            content = answer.read(MAX_BYTES + 1)
    except (urllib.error.URLError, TimeoutError) as error:
        raise ReleaseError(f"{url}: {error}") from None
    if len(content) > MAX_BYTES:
        raise ReleaseError(f"{url}: larger than any package")
    return content


def fetch(root: Path, commit: str) -> bytes:
    """The package that is on GitHub for a commit, once it is known to be what the commit
    packs to; the same for install.sh next to it."""
    release = package.release_at(root, commit)["release"]
    archive = download(release, f"usir-server-{release}.tar.gz")
    expected = package.pack(root, commit)
    try:
        with gzip.open(io.BytesIO(archive)) as file:
            found = file.read(len(expected) + 1)
    except (OSError, EOFError, zlib.error) as error:
        raise ReleaseError(f"the package on GitHub cannot be unpacked: {error}") from None
    if found != expected:
        raise ReleaseError(f"the package on GitHub is not what {commit} packs to")
    if download(release, "install.sh") != package.read(root, commit, package.INSTALL):
        raise ReleaseError(f"install.sh on GitHub is not the one of {commit}")
    return archive


# ---- The commands --------------------------------------------------------------------


def check(root: Path, release: int, tip: str, change: str | None = None) -> str:
    """What the on-call and the security review find out, each for themselves."""
    commit = commit_of(root, tip, release)
    archive = fetch(root, commit)
    text = signed_at(root, tip)
    earlier = json.loads(text) if text else None
    if earlier and earlier["release"] > release:
        raise ReleaseError(f"release {earlier['release']} is signed already: servers no longer take this one")
    next_keys = earlier.get("next_keys", []) if earlier else []
    if change:
        trusted = trusted_keys(root, tip)
        before = release_ref.current_keys(next_keys, trusted)
        next_keys = [*next_keys, ref.parse_json(change)]
        if release_ref.current_keys(next_keys, trusted) == before:
            raise ReleaseError("none of the keys that count now has signed this change of the keys")

    about = package.release_at(root, commit)
    kind = "security update" if about["security"] == release else "no security update"
    lines = [
        f"release {release}, {about['date']}, {kind}, commit {commit}",
        "the package on GitHub is what this commit packs to, and install.sh is its own",
    ]
    if undecided := [constant["name"] for constant in constants_at(root, commit) if constant.get("placeholder")]:
        lines.append(f"not decided yet, still placeholders in {CONSTANTS}: {', '.join(undecided)}")
    if earlier:
        before, now = (dict(package.listed(root, of)) for of in (earlier["commit"], commit))
        named = [name for name, wanted in now.items() if wanted]
        lines += [
            f"look through what has changed since release {earlier['release']}, the last one signed:",
            f"    git diff {earlier['commit']} {commit} -- {' '.join([*named, *REVIEWED])}",
        ]
        # The repository may have had it for long.
        if new := [name for name in {**before, **now} if now.get(name, True) and not before.get(name, False)]:
            lines += [
                "and through all of what was not in the package before:",
                f"    git diff {NOTHING} {commit} -- {' '.join(new)}",
            ]
    else:
        lines.append("no release is signed so far")
    return "\n".join([*lines, to_sign(unsigned(root, commit, archive, next_keys))])


def taken_by(who: str, text: str, keys: list[bytes]) -> dict[str, Any]:
    """The manifest as somebody reads it who starts from these keys."""
    try:
        return release_ref.read(text, keys)
    except release_ref.ManifestError as error:
        raise ReleaseError(f"{who} refuses the manifest: {error} (contracts/formats/server-release.md)") from None


def installed(root: Path, tip: str) -> Iterator[tuple[int, list[bytes]]]:
    """Every release that was signed on main up to ``tip``, and the keys that its servers start from."""
    for commit in package.git(root, "log", "--first-parent", "--format=%H", tip, "--", SIGNED).decode().split():
        try:
            text = signed_at(root, commit) or ""
            keys = trusted_keys(root, ref.parse_json(text)["commit"])
            yield release_ref.read(text, keys)["release"], keys
        except (ValueError, LookupError, TypeError, package.PackageError):
            continue  # Nothing that a server has ever taken.


def inspect(root: Path, text: str, tip: str) -> str:
    """Whether main, now at ``tip``, can have this file for its servers."""
    keys = trusted_keys(root, tip)
    if not keys:
        raise ReleaseError(f"there is a signed manifest, but no server_release_keys in {CONSTANTS}")
    manifest = taken_by("install.sh on main", text, keys)
    release = manifest["release"]
    commit = commit_of(root, tip, release)
    if manifest["commit"] != commit:
        raise ReleaseError(f"release {release} was added by {commit}, not by {manifest['commit']}")
    next_keys = manifest.get("next_keys", [])
    expected = unsigned(root, commit, fetch(root, commit), next_keys)
    wrong = [name for name in {**expected, **manifest} if expected.get(name) != manifest.get(name)]
    if wrong:
        raise ReleaseError(f"the manifest says something else about the package: {', '.join(wrong)}")
    pairs = [key for change in next_keys for key in change["keys"]]
    if len(set(pairs)) != len(pairs):
        raise ReleaseError("next_keys: a key is in one pair only")

    taken_by(f"a server with release {release}", text, trusted_keys(root, commit))
    for earlier, keys in installed(root, tip):
        if earlier > release:
            raise ReleaseError(f"release {earlier} was signed before")
        taken_by(f"a server with release {earlier}", text, keys)
    return f"release {release} is signed, and its package is what {commit} packs to"


def verify(root: Path, tip: str) -> str:
    text = signed_at(root, tip)
    return inspect(root, text, tip) if text else "no release is signed so far"


def accept(root: Path, file: Path, tip: str) -> str:
    text = file.read_text(encoding="utf-8").strip() + "\n"
    done = inspect(root, text, tip)
    (root / SIGNED).write_text(text, encoding="utf-8", newline="\n")
    return f"{done}\n{SIGNED} is written; now a PR with it"


def new_keys(root: Path, tip: str, keys: list[str]) -> str:
    text = signed_at(root, tip)
    changes = json.loads(text).get("next_keys", []) if text else []
    used = trusted_keys(root, tip) + [ref.b64url_decode(key) for change in changes for key in change["keys"]]
    wanted = [ref.b64url_decode(key) for key in keys]
    if any(len(key) != 32 for key in wanted) or len({*used, *wanted}) != len(set(used)) + 2:
        raise ReleaseError("this takes two public keys that have not been used before")
    return to_sign({"ctx": release_ref.KEYS_CTX, "keys": keys})


# ---- The page on GitHub --------------------------------------------------------------


def gh(*args: str) -> str:
    done = subprocess.run(["gh", *args], capture_output=True, text=True)
    if done.returncode:
        raise ReleaseError(f"gh {' '.join(args[:2])}: {done.stderr.strip()}")
    return done.stdout


TITLE = "服务器第 {release} 版等签名"
ISSUE = """服务器第 {release} 版的代码包放好了：https://github.com/{repository}/releases/tag/server-v{release}。{hurry}签好的清单进了主干，服务器才装得到它。

1. 集成值守和安全评审各自跑一遍，谁也不抄对方的结果：`git fetch origin main && python3 tools/release/server_release.py check {release}`。安全评审另外看完它列出来的改动，在自己的线程里写下核对码（check code）。
2. 集成值守把最后那一行发给项目方，请项目方签名。
3. 集成值守把签好的一行存成文件，跑 `python3 tools/release/server_release.py accept <文件>`，开 PR。

做法见 [tools/release/README.md](https://github.com/{repository}/blob/main/tools/release/README.md)。签之前又加了一版的，签新的那一版，关掉这一条。"""
REMINDER = """第 {release} 版加进来 {days} 天了，还没有签。它改了什么已经公开，服务器却还装不到它。签不了的，在这里写明在等什么。"""


def issues(release: int, state: str) -> list[int]:
    """The issues that ask for the signature of a release."""
    of_ours = f"repos/{REPOSITORY}/issues?labels=wp0&state={state}&per_page=100"
    listed = gh("api", "--paginate", of_ours, "--jq", ".[] | {number, title}")
    title = TITLE.format(release=release)
    return [issue["number"] for issue in map(json.loads, listed.splitlines()) if issue["title"] == title]


def notes(text: str, release: int) -> str:
    """What RELEASES.md says about a release."""
    found = re.search(rf"^## 第 {release} 版.*?\n(.*?)(?=^## |\Z)", text, re.MULTILINE | re.DOTALL)
    if not found:
        raise ReleaseError(f"{NOTES} says nothing about release {release}")
    return found[1].strip() + "\n"


def publish(root: Path, tip: str = "HEAD") -> str:
    """Brings GitHub's pages in line with main."""
    if not trusted_keys(root, tip):
        return f"no server_release_keys in {CONSTANTS} yet: servers install main, there is nothing to sign"
    listed = gh("api", "--paginate", f"repos/{REPOSITORY}/releases?per_page=100", "--jq", ".[] | {tag_name, draft, prerelease}")
    pages = {page["tag_name"]: page for page in map(json.loads, listed.splitlines()) if not page["draft"]}
    done = []

    about = package.release_at(root, tip)
    release, tag = about["release"], f"server-v{about['release']}"
    if tag not in pages:
        commit = commit_of(root, tip, release)
        if not trusted_keys(root, commit):
            raise ReleaseError(f"release {release} was added before the keys: add one more, whose install.sh knows them")
        with tempfile.TemporaryDirectory() as folder:
            files = package.write(root, commit, Path(folder) / "files")
            text = Path(folder) / "notes.md"
            text.write_text(notes(package.read(root, tip, NOTES).decode(), release), encoding="utf-8")
            gh("release", "create", tag, "--repo", REPOSITORY, "--target", commit, "--title", f"服务器第 {release} 版",
               "--notes-file", str(text), "--prerelease", *map(str, files))  # fmt: skip
        done.append(f"{tag} is there, from {commit}")
    # On its own, so that a run that got no further than the page is made up for by the next.
    signed = last_signed(root, tip)
    if release > signed and not issues(release, "all"):
        hurry = "**里面有安全更新，当天签完。**" if about["security"] > signed else ""
        title, body = TITLE.format(release=release), ISSUE.format(release=release, repository=REPOSITORY, hurry=hurry)
        gh("api", f"repos/{REPOSITORY}/issues", "-f", f"title={title}", "-f", f"body={body}", "-f", "labels[]=wp0")
        done.append(f"release {release} waits for a signature")

    if pages.get(f"server-v{signed}", {}).get("prerelease"):
        gh("release", "edit", f"server-v{signed}", "--repo", REPOSITORY, "--prerelease=false", "--latest=false")
        done.append(f"server-v{signed} is signed, no longer a pre-release")
    return "\n".join(done) or "nothing to do"


def remind(root: Path, tip: str = "HEAD", now: float | None = None) -> str:
    """What is fixed in a release is public, and no server can install it before it is signed."""
    release = package.release_at(root, tip)["release"]
    if not trusted_keys(root, tip) or release <= last_signed(root, tip):
        return "no release waits for a signature"
    added = int(package.git(root, "show", "--no-patch", "--format=%ct", commit_of(root, tip, release)))
    days = int((now or time.time()) - added) // (24 * 60 * 60)
    if days:
        for number in issues(release, "open"):
            body = REMINDER.format(release=release, days=days)
            gh("api", f"repos/{REPOSITORY}/issues/{number}/comments", "-f", f"body={body}")
    return f"release {release} has waited for a signature for {days} days"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=package.REPO_ROOT, help=argparse.SUPPRESS)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("publish")
    commands.add_parser("remind")
    command = commands.add_parser("check")
    command.add_argument("release", type=int)
    command.add_argument("--changed-keys", type=Path, metavar="FILE", help="a signed change of the keys, to go with it")
    command = commands.add_parser("accept")
    command.add_argument("file", type=Path)
    commands.add_parser("verify")
    command = commands.add_parser("new-keys")
    command.add_argument("keys", nargs=2, metavar="KEY")
    args = parser.parse_args(argv)
    main_branch = "origin/main"
    try:
        match args.command:
            case "publish":
                print(publish(args.root))
            case "remind":
                print(remind(args.root))
            case "check":
                change = args.changed_keys.read_text(encoding="utf-8") if args.changed_keys else None
                print(check(args.root, args.release, main_branch, change))
            case "accept":
                print(accept(args.root, args.file, main_branch))
            case "verify":
                print(verify(args.root, "HEAD"))
            case "new-keys":
                print(new_keys(args.root, main_branch, args.keys))
    except (ReleaseError, package.PackageError, OSError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
