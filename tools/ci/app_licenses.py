#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""License checks of the app's third-party dependencies. Any GPL, LGPL or
AGPL dependency fails, and so does one whose license is not known.

    app_licenses.py dart                 the packages of app/pubspec.lock, from
                                         the license files in the pub cache
                                         (run `flutter pub get` first)
    app_licenses.py swift                the Swift packages that the Xcode
                                         project and the plugins name (run
                                         `flutter pub get` first), and after a
                                         build what Xcode has fetched for them,
                                         against app/licenses/swift.yaml
    app_licenses.py gradle [--store] DEPS_TXT
                                         what tools/ci/gradle-dependencies.sh wrote,
                                         against app/licenses/gradle.yaml. With
                                         --store it is the app of the stores, which
                                         may have the closed parts that the file
                                         lists as well

The Dart packages carry their license text, so their license is read from
it. Swift packages and Gradle dependencies are listed by hand with their
license in app/licenses/; WP9 keeps the lists up to date. Nothing may come in
through CocoaPods.
"""

from __future__ import annotations

import argparse
import fnmatch
import json
import os
import re
import sys
from pathlib import Path
from typing import NamedTuple

import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
PUBSPEC_LOCK = REPO_ROOT / "app/pubspec.lock"
SWIFT_LIST = REPO_ROOT / "app/licenses/swift.yaml"
GRADLE_LIST = REPO_ROOT / "app/licenses/gradle.yaml"

COPYLEFT_RE = re.compile(r"GNU (?:LESSER |LIBRARY |AFFERO )?GENERAL PUBLIC LICENSE", re.IGNORECASE)
COPYLEFT_IDS = re.compile(r"\b(?:A|L)?GPL", re.IGNORECASE)

# Recognised license texts, most specific first.
LICENSE_TEXTS = [
    ("Apache-2.0", re.compile(r"Apache License,?\s+Version 2\.0", re.IGNORECASE)),
    ("MPL-2.0", re.compile(r"Mozilla Public License,?\s+(?:Version|v\.?)\s*2\.0", re.IGNORECASE)),
    ("MIT", re.compile(r"Permission is hereby granted, free of charge", re.IGNORECASE)),
    (
        "ISC",
        re.compile(r"Permission to use, copy, modify, and(?:/or)? distribute this software for any", re.IGNORECASE),
    ),
    ("BSD-3-Clause", re.compile(r"Neither the name of .{0,200}? nor the names of", re.IGNORECASE | re.DOTALL)),
    ("BSD-2-Clause", re.compile(r"Redistribution and use in source and binary forms", re.IGNORECASE)),
    ("Zlib", re.compile(r"This notice may not be removed or altered from any source distribution", re.IGNORECASE)),
]

LICENSE_FILE_RE = re.compile(r"^(?:licen[sc]e|copying)(?:\.(?:md|txt))?$", re.IGNORECASE)

# The packages of the Flutter SDK (source: sdk) come under Flutter's own
# BSD-3-Clause license.
SDK_LICENSE = "BSD-3-Clause"

# Our own packages, under the project's license.
OWN = {"usir_rust_builder"}
OWN_LICENSE = "AGPL-3.0-only"


def classify(text: str) -> str | None:
    """The license of a license text; ``"copyleft"`` for the GPL family."""
    if COPYLEFT_RE.search(text):
        return "copyleft"
    for license_id, pattern in LICENSE_TEXTS:
        if pattern.search(text):
            return license_id
    return None


def pub_cache() -> Path:
    return Path(os.environ.get("PUB_CACHE") or Path.home() / ".pub-cache")


def dart_licenses(lock_file: Path = PUBSPEC_LOCK, cache: Path | None = None) -> tuple[list[tuple[str, str]], list[str]]:
    """Returns ([(package, license)], [errors])."""
    cache = cache or pub_cache()
    lock = yaml.safe_load(lock_file.read_text(encoding="utf-8"))
    found: list[tuple[str, str]] = []
    errors: list[str] = []
    for name, info in sorted(lock.get("packages", {}).items()):
        source = info.get("source")
        version = info.get("version")
        if source == "sdk":
            found.append((name, SDK_LICENSE))
            continue
        if source == "path":
            if name in OWN:
                found.append((name, OWN_LICENSE))
            else:
                errors.append(f"{name} {version}: a path package that is not ours; add it to OWN or use pub.dev")
            continue
        if source != "hosted":
            errors.append(f"{name} {version}: source {source!r} is not checked; use a package from pub.dev")
            continue
        host = info.get("description", {}).get("url", "https://pub.dev")
        if host.rstrip("/") != "https://pub.dev":
            errors.append(f"{name} {version}: comes from {host}, not pub.dev")
            continue
        directory = cache / "hosted" / "pub.dev" / f"{name}-{version}"
        if not directory.is_dir():
            errors.append(f"{name} {version}: not in {directory.parent}; run `flutter pub get` first")
            continue
        texts = [p.read_text(encoding="utf-8", errors="replace") for p in sorted(directory.iterdir())
                 if p.is_file() and LICENSE_FILE_RE.match(p.name)]
        if not texts:
            errors.append(f"{name} {version}: no license file")
            continue
        license_id = classify("\n".join(texts))
        if license_id == "copyleft":
            errors.append(f"{name} {version}: GPL, LGPL or AGPL")
        elif license_id is None:
            errors.append(f"{name} {version}: license not recognised; review it and extend LICENSE_TEXTS")
        else:
            found.append((name, license_id))
    return found, errors


def check_listed(names: list[str], listed: dict[str, str], what: str, list_file: Path) -> tuple[list[tuple[str, str]], list[str]]:
    """Every name must match an entry of ``listed`` (exact name or glob) whose
    license is not in the GPL family."""
    found: list[tuple[str, str]] = []
    errors: list[str] = []
    for name in names:
        license_id = listed.get(name)
        if license_id is None:
            matches = [pattern for pattern in listed if fnmatch.fnmatchcase(name, pattern)]
            # The longest pattern is the most specific one.
            license_id = listed[max(matches, key=len)] if matches else None
        if license_id is None:
            errors.append(f"{what} {name} is not in {list_file.relative_to(REPO_ROOT)}; add it with its license")
        elif COPYLEFT_IDS.search(license_id):
            errors.append(f"{what} {name}: {license_id}")
        else:
            found.append((name, license_id))
    return found, errors


def swift(app: Path = REPO_ROOT / "app", list_file: Path = SWIFT_LIST) -> tuple[list[tuple[str, str]], list[str]]:
    errors: list[str] = []
    project = (app / "ios/Runner.xcodeproj/project.pbxproj").read_text(encoding="utf-8")
    urls = re.findall(r'repositoryURL = "([^"]+)"', project)
    # Written by `flutter pub get`.
    plugins = json.loads((app / ".flutter-plugins-dependencies").read_text(encoding="utf-8"))["plugins"]["ios"]
    for name, place in ((plugin["name"], Path(plugin["path"])) for plugin in plugins):
        # The two places where Flutter looks.
        manifests = [file for part in ("ios", "darwin") if (file := place / part / name / "Package.swift").is_file()]
        if manifests:
            urls += re.findall(r'url:\s*"([^"]+)"', manifests[0].read_text(encoding="utf-8"))
        elif any((place / part / f"{name}.podspec").is_file() for part in ("ios", "darwin")):
            errors.append(f"plugin {name} has no Swift package, and Flutter would build it with CocoaPods")
    # Written by Xcode when it fetches packages, with what those need in turn.
    resolved = app / "ios/Runner.xcworkspace/xcshareddata/swiftpm/Package.resolved"
    if resolved.is_file():
        urls += [pin["location"] for pin in json.loads(resolved.read_text(encoding="utf-8"))["pins"]]
    # The name that Swift gives a package.
    names = {url.rstrip("/").rpartition("/")[2].removesuffix(".git").lower() for url in urls}
    listed = (yaml.safe_load(list_file.read_text(encoding="utf-8")) or {}).get("packages") or {}
    found, unlisted = check_listed(sorted(names), listed, "Swift package", list_file)
    return found, errors + unlisted


# A line of the tree that Gradle prints, without the lines that it draws and its remarks.
GRADLE_LINE_RE = re.compile(r"[+\\| ]*--- (.+?)(?: \([*cn]\))?")
GRADLE_LIBRARY_RE = re.compile(r"([\w.\-]+:[\w.\-]+):([\w.+\-]+)")


class Library(NamedTuple):
    # group:artifact
    name: str
    version: str


def gradle_library(line: str) -> Library | None:
    """The library that a line of the tree brings, None for one of the app's own projects. It need
    not be the one that was asked for, and the version has many forms:

        com.example:a:1.0 -> 1.1
        com.example:b -> 1.0
        com.example:c:{strictly 1.0} -> 1.0
        com.example:d:1.0 -> org.example:e:2.0
    """
    library, _, came = line.partition(" -> ")
    if ":" in came or came.startswith("project "):
        library = came
    elif came:
        library = f"{':'.join(library.split(':')[:2])}:{came}"
    if library.startswith("project "):
        return None
    match = GRADLE_LIBRARY_RE.fullmatch(library)
    if not match:
        raise ValueError(f"cannot tell which library this is: {line}")
    return Library(match[1], match[2])


def gradle_libraries(deps_file: Path) -> tuple[set[Library], list[str]]:
    """The libraries in a tree that Gradle printed, and what is not to be learned from it."""
    libraries = set()
    unknown = []
    for line in deps_file.read_text(encoding="utf-8").splitlines():
        match = GRADLE_LINE_RE.fullmatch(line)
        if not match:
            continue
        if match.group(1).endswith(" FAILED"):
            unknown.append(f"Gradle did not get {match.group(1).removesuffix(' FAILED')}, nor what it brings along")
            continue
        try:
            libraries.add(gradle_library(match.group(1)))
        except ValueError as error:
            unknown.append(str(error))
    libraries.discard(None)
    if not libraries and not unknown:
        unknown.append(f"no dependencies in {deps_file}; is it the output of `gradlew :app:dependencies`?")
    return libraries, unknown


def gradle(
    deps_file: Path, list_file: Path = GRADLE_LIST, *, store: bool = False
) -> tuple[list[tuple[str, str]], list[str]]:
    libraries, unknown = gradle_libraries(deps_file)
    names = {library.name for library in libraries}
    if not names:
        return [], unknown
    lists = yaml.safe_load(list_file.read_text(encoding="utf-8")) or {}
    # Named one by one: a glob would let in what nobody has looked at.
    closed = lists.get("closed") or {}
    found, errors = check_listed(sorted(names - closed.keys()), lists.get("dependencies", {}), "dependency", list_file)
    for name in sorted(names & closed.keys()):
        if store:
            found.append((name, closed[name]))
        else:
            errors.append(f"dependency {name} is closed source: only the app of the stores may have it")
    return found, unknown + errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("dart")
    sub.add_parser("swift")
    gradle_parser = sub.add_parser("gradle")
    gradle_parser.add_argument("--store", action="store_true")
    gradle_parser.add_argument("deps", type=Path)
    args = parser.parse_args(argv)

    if args.command == "dart":
        found, errors = dart_licenses()
    elif args.command == "swift":
        found, errors = swift()
    else:
        found, errors = gradle(args.deps, store=args.store)

    counts: dict[str, int] = {}
    for _, license_id in found:
        counts[license_id] = counts.get(license_id, 0) + 1
    print(f"{args.command}: " + (", ".join(f"{n} {lic}" for lic, n in sorted(counts.items())) or "none"))
    for error in errors:
        print(f"::error::{error}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
