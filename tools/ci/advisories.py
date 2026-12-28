#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Is there a security advisory about a package that we lock?

    advisories.py                     where packages are locked (no network)
    advisories.py check               which of them GitHub's advisory database names
    advisories.py check --create --repo OWNER/NAME
                                      and an issue for what no issue names yet
    advisories.py check --gradle TREE about the libraries in the Android app too, of which
                                      tools/ci/gradle-dependencies.sh wrote the tree

upstreams.py asks the authors of the programs that a server runs, and cargo-deny looks
the Rust crates up. This asks about the packages that neither of them sees:

- npm: every package-lock.json.
- Dart: every pubspec.lock.
- Python: what every requirements*.txt pins, without what that needs in turn, and what is
  installed in the images of Synapse and Sygnal, as those say themselves.
- Maven: what Gradle puts into the Android app. No file locks that, Gradle has to say it.

GitHub's database is also where npm and pub.dev take their warnings from. PyPI has a list
of its own, but on 2026-12-23 it still lacked GHSA-rfgq-q3w2-pmv2 about Pillow, two months
old. GitHub answers for the packages and versions that it is asked about, so nothing here
compares versions.

Not covered: what only builds the app, such as the plugins of Gradle. Xcode fetches nothing
of others for the iOS app (app/licenses/swift.yaml).

.github/workflows/advisories.yml runs this every day. An advisory that an issue with the
label names already for the same lock file or image, open or closed, is not reported again.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from collections.abc import Callable, Iterable, Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any, NamedTuple
from urllib.parse import quote

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))

from app_licenses import gradle_libraries  # noqa: E402
from upstreams import (  # noqa: E402
    ADVISORY_RE,
    PINNING,
    REPO_ROOT,
    SEVERITIES,
    UPSTREAMS,
    Create,
    Finding,
    UpstreamError,
    fetch_all,
    issue_bodies,
    labels,
    opener,
    tracked,
)

LOCK_FILES = (":(glob)**/package-lock.json", ":(glob)**/pubspec.lock", ":(glob)**/requirements*.txt")
# The images that run Python. The programs in the others are compiled.
PYTHON_IMAGES = ("matrixdotorg/synapse", "matrixdotorg/sygnal")
REFERENCE_RE = re.compile(rf"\b({'|'.join(map(re.escape, PYTHON_IMAGES))}):[\w.-]+@sha256:[0-9a-f]{{64}}\b")
# upstreams.py asks their authors, who publish sooner.
PROGRAMS = {"matrix-synapse", "matrix-sygnal"}
# As GitHub calls the ecosystems, and as people do.
ECOSYSTEMS = {"npm": "npm", "pub": "Dart", "pip": "Python", "maven": "Android"}
# Packages in one question. GitHub takes 1000, but they stand in the address, and
# com.google.android.gms:play-services-identity-credentials is long.
CHUNK = 50
# Where the libraries of the Android app are asked for.
ANDROID = "app/android"

PINNED_RE = re.compile(r"([A-Za-z0-9][\w.-]*)(?:\[[\w,.-]+\])?==([\w.!+-]+)(?: --hash=sha256:[0-9a-f]{64})*")
FIXED_RE = re.compile(r"\d[\w.+-]*")


class Package(NamedTuple):
    name: str
    version: str


def read_npm(text: str) -> Iterator[Package]:
    for path, entry in json.loads(text)["packages"].items():
        # "" is our own package, and what is linked from a directory has no version. An
        # alias is installed under another name than its own.
        if path and "version" in entry:
            yield Package(entry.get("name") or path.rpartition("node_modules/")[2], entry["version"])


def read_pub(text: str) -> Iterator[Package]:
    for name, entry in yaml.safe_load(text)["packages"].items():
        # The others come with Flutter or are our own.
        if entry["source"] == "hosted":
            yield Package(name, entry["version"])


def read_pip(text: str) -> Iterator[Package]:
    for line in text.splitlines():
        line = line.partition("#")[0].strip()
        # Another file that this one includes is asked about on its own.
        if not line or line.startswith(("-r ", "--only-binary ")) or line == "--require-hashes":
            continue
        pinned = PINNED_RE.fullmatch(line)
        if not pinned:
            raise UpstreamError(f"{line!r} does not pin a version (name==1.2.3)")
        yield Package(pinned[1], pinned[2])


READERS = {"package-lock.json": ("npm", read_npm), "pubspec.lock": ("pub", read_pub)}


@dataclass(frozen=True)
class Place:
    """Where packages are locked: a file, or an image with what is installed in it."""

    name: str
    ecosystem: str
    # Who owns these hears of it.
    files: tuple[str, ...]
    packages: frozenset[Package]


def lock_files(root: Path = REPO_ROOT) -> list[Place]:
    places = []
    for path, text in tracked(root, *LOCK_FILES):
        ecosystem, read = READERS.get(Path(path).name, ("pip", read_pip))
        try:
            packages = frozenset(package for package in read(text) if package.name not in PROGRAMS)
        except UpstreamError as error:
            raise UpstreamError(f"{path}: {error}") from error
        places.append(Place(path, ecosystem, (path,), packages))
    return places


def pinned_images(files: Iterable[tuple[str, str]]) -> dict[str, dict[str, list[str]]]:
    """Image -> what the files (path and text) pin of it, by version and digest -> the files."""
    images: dict[str, dict[str, list[str]]] = {}
    for path, text in files:
        for match in REFERENCE_RE.finditer(text):
            names = images.setdefault(match[1], {}).setdefault(match[0], [])
            if path not in names:
                names.append(path)
    return images


LIST_INSTALLED = """
import importlib.metadata, json
print(json.dumps([[d.metadata["Name"], d.version] for d in importlib.metadata.distributions()]))
"""
Installed = Callable[[str], Iterable[Package]]


def installed(reference: str) -> list[Package]:
    """The Python packages in an image. Nothing else in it runs."""
    command = ["docker", "run", "--rm", "--quiet", "--network", "none", "--entrypoint", "python3", reference]
    done = subprocess.run([*command, "-c", LIST_INSTALLED], stdout=subprocess.PIPE, text=True)
    if done.returncode != 0:
        raise UpstreamError(f"docker run {reference}: exit status {done.returncode}")
    return [Package(name, version) for name, version in json.loads(done.stdout)]


def image_place(image: str, pinned: dict[str, list[str]], read: Installed = installed) -> Place:
    packages = {package for reference in pinned for package in read(reference) if package.name not in PROGRAMS}
    files = sorted({path for paths in pinned.values() for path in paths})
    return Place(image, "pip", tuple(files), frozenset(packages))


def android_place(tree: Path) -> Place:
    libraries, unknown = gradle_libraries(tree)
    if unknown:
        raise UpstreamError("; ".join(unknown))
    # Flutter's own: upstreams.py asks its authors.
    packages = {Package(*library) for library in libraries if not library.name.startswith("io.flutter:")}
    return Place(ANDROID, "maven", (f"{ANDROID}/app/build.gradle.kts",), frozenset(packages))


def canonical(ecosystem: str, name: str) -> str:
    """To PyPI, Pillow and pillow or typing_extensions and typing-extensions are the same."""
    return re.sub(r"[-_.]+", "-", name).lower() if ecosystem == "pip" else name


def spellings(ecosystem: str, name: str) -> set[str]:
    """The database finds a package only as the editor of the advisory wrote its name: 20
    about Pillow 10.2.0 under "pillow", and 33 others under "Pillow"."""
    if ecosystem != "pip":
        return {name}
    lower = name.lower()
    return {name, lower, lower.capitalize(), *(re.sub(r"[-_.]+", separator, lower) for separator in "-_.")}


GetAll = Callable[[str], list[dict[str, Any]]]


def ask(ecosystem: str, packages: Iterable[Package], get: GetAll) -> list[dict[str, Any]]:
    """The advisories about these versions."""
    spelled = sorted({f"{name}@{version}" for p, version in packages for name in spellings(ecosystem, p)})
    found = {}
    for start in range(0, len(spelled), CHUNK):
        affects = quote(",".join(spelled[start : start + CHUNK]), safe="")
        for kind in ("reviewed", "malware"):
            for entry in get(f"advisories?type={kind}&ecosystem={ecosystem}&per_page=100&affects={affects}"):
                if not entry["withdrawn_at"] and ADVISORY_RE.fullmatch(entry["ghsa_id"]):
                    found[entry["ghsa_id"]] = entry
    return sorted(found.values(), key=rank)


def rank(entry: dict[str, Any]) -> tuple[bool, int, str]:
    """The worst first."""
    severities = [*SEVERITIES, entry["severity"]]
    return entry["type"] != "malware", severities.index(entry["severity"]), entry["ghsa_id"]


def finding(ecosystem: str, package: Package, entry: dict[str, Any]) -> Finding:
    fixed = [
        v["first_patched_version"] or ""
        for v in entry["vulnerabilities"]
        if v["package"]["ecosystem"] == ecosystem
        and canonical(ecosystem, v["package"]["name"]) == canonical(ecosystem, package.name)
    ]
    versions = "、".join(v for v in dict.fromkeys(fixed) if FIXED_RE.fullmatch(v))
    severity = "恶意代码" if entry["type"] == "malware" else SEVERITIES.get(entry["severity"], "没有定级")
    note = f"{severity}，修好的版本 {versions}" if versions else f"{severity}，还没有修好的版本"
    return Finding(f"https://github.com/advisories/{entry['ghsa_id']}", entry["ghsa_id"], note)


Findings = dict[Package, list[Finding]]


def check(place: Place, get: GetAll) -> Findings:
    named = {
        canonical(place.ecosystem, v["package"]["name"])
        for entry in ask(place.ecosystem, place.packages, get)
        for v in entry["vulnerabilities"]
        if v["package"]["ecosystem"] == place.ecosystem
    }
    result = {}
    for package in sorted(place.packages):
        if canonical(place.ecosystem, package.name) in named:
            # An advisory may name several packages of ours, of which one is new enough.
            # Asked about each alone, the database says which it means.
            entries = ask(place.ecosystem, [package], get)
            if entries:
                result[package] = [finding(place.ecosystem, package, entry) for entry in entries]
    return result


def issue(place: Place, found: Findings, run_url: str) -> tuple[str, str]:
    """Title and body. Of what others wrote, only names, numbers and identifiers go in."""
    image = place.name in PYTHON_IMAGES
    where = f"{UPSTREAMS[place.name][0]} 镜像" if image else f"{place.name} "
    first = next(iter(found))
    more = f" 等 {len(found)} 个包" if len(found) > 1 else ""
    title = f"安全公告：{where}里的 {first.name} {first.version}{more}"
    kind = ECOSYSTEMS[place.ecosystem]
    if image:
        lines = [f"镜像 `{place.name}` 里装的 {kind} 包有新的安全公告。", ""]
        lines.append("- 镜像钉在：" + "、".join(f"`{path}`" for path in place.files))
        upgrade = "等作者出新的镜像，或者在我们自己的镜像里换掉这个包；照 `server/deploy/RELEASES.md` 加一版"
    elif place.name == ANDROID:
        lines = [f"安卓安装包里有的 {kind} 库有新的安全公告，它们由 Gradle 照 `{ANDROID}` 和各个插件的要求下载。", ""]
        upgrade = f"在 `{place.files[0]}` 里写明要修好的版本，或者升级把它带来的插件"
    else:
        lines = [f"`{place.name}` 锁定的 {kind} 包有新的安全公告。", ""]
        upgrade = "在锁文件里换成修好的版本"
    for package, findings in found.items():
        advisories = "；".join(f"[{f.name}]({f.url})（{f.note}）" for f in findings)
        lines.append(f"- `{package.name}` {package.version}：{advisories}")
    lines += [
        "",
        "看过以后二选一：",
        "",
        f"- 升级：{upgrade}。",
        "- 不受影响：写明理由，关掉这一条。",
        "",
        "上面列出的，关掉以后不会再提醒；以后有新的会另开一条。",
        "",
        f"由 `tools/ci/advisories.py` 每天检查。运行记录：{run_url}",
    ]
    return title, "\n".join(lines)


def report(results: list[tuple[Place, Findings]], repo: str, run_url: str, get: GetAll, create: Create) -> None:
    """Open an issue for every place with an advisory that no issue about it names yet."""
    if not any(found for _, found in results):
        return
    bodies = issue_bodies(repo, get)
    for place, found in results:
        named = {name for body in bodies if f"`{place.name}`" in body for name in ADVISORY_RE.findall(body)}
        new = {package: [f for f in findings if f.name not in named] for package, findings in found.items()}
        new = {package: findings for package, findings in new.items() if findings}
        if new:
            create(*issue(place, new, run_url), labels(place.files))
        elif found:
            print(f"{place.name}: an issue names all of it already")


def print_result(place: Place, found: Findings) -> None:
    print(f"{place.name}: {len(place.packages)} packages of {ECOSYSTEMS[place.ecosystem]}")
    for package, findings in found.items():
        print(f"  {package.name} {package.version}: {', '.join(f'{f.name} ({f.note})' for f in findings)}")
    if not found:
        print("  no advisory")


def main(argv: list[str] | None = None, get: GetAll = fetch_all, read_image: Installed = installed) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command")
    p = sub.add_parser("check", help="ask the advisory database")
    p.add_argument("--create", action="store_true", help="open the issues (default: print them)")
    p.add_argument("--repo", help="OWNER/NAME, needed with --create")
    p.add_argument("--gradle", type=Path, metavar="TREE", help="about the libraries in the Android app too")
    args = parser.parse_args(argv)
    if args.command and args.create and not args.repo:
        parser.error("--create needs --repo")

    try:
        places = lock_files()
    except UpstreamError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    images = pinned_images(tracked(REPO_ROOT, *PINNING))
    if not args.command:
        for place in places:
            print(f"{place.name}: {len(place.packages)} packages of {ECOSYSTEMS[place.ecosystem]}")
        for image, pinned in images.items():
            print(f"{image}: {', '.join(pinned)}")
        return 0

    results: list[tuple[Place, Findings]] = []
    # One that cannot be asked about does not keep the others from it.
    errors: list[str] = []
    for image, pinned in images.items():
        try:
            places.append(image_place(image, pinned, read_image))
        except (UpstreamError, ValueError) as error:
            errors.append(f"{image}: {type(error).__name__}: {error}")
    if args.gradle:
        try:
            places.append(android_place(args.gradle))
        except (UpstreamError, OSError) as error:
            errors.append(f"{ANDROID}: {type(error).__name__}: {error}")
    for place in places:
        try:
            found = check(place, get)
        except (UpstreamError, KeyError, TypeError, ValueError) as error:
            errors.append(f"{place.name}: {type(error).__name__}: {error}")
            continue
        results.append((place, found))
        print_result(place, found)

    if args.repo:
        report(results, args.repo, os.environ.get("RUN_URL", "没有"), get, opener(args.repo, args.create))
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
