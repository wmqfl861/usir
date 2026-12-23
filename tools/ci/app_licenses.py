#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""License checks of the app's third-party dependencies. Any GPL, LGPL or
AGPL dependency fails, and so does one whose license is not known.

    app_licenses.py dart                 the packages of app/pubspec.lock, from
                                         the license files in the pub cache
                                         (run `flutter pub get` first)
    app_licenses.py pods [PODFILE_LOCK]  the pods of app/ios/Podfile.lock
                                         against app/licenses/cocoapods.yaml
    app_licenses.py gradle DEPS_TXT      the output of
                                         `./gradlew :app:dependencies --configuration
                                         releaseRuntimeClasspath` against
                                         app/licenses/gradle.yaml

The Dart packages carry their license text, so their license is read from
it. CocoaPods and Gradle dependencies are listed by hand with their license
in app/licenses/; the first lists hold only what Flutter itself brings in,
and WP9 keeps them up to date.
"""

from __future__ import annotations

import argparse
import fnmatch
import os
import re
import sys
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
PUBSPEC_LOCK = REPO_ROOT / "app/pubspec.lock"
PODFILE_LOCK = REPO_ROOT / "app/ios/Podfile.lock"
PODS_LIST = REPO_ROOT / "app/licenses/cocoapods.yaml"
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

# Our own components, under the project's license.
OWN = {"usir_rust_builder", "UsirCore"}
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
        if name in OWN:
            found.append((name, OWN_LICENSE))
            continue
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


def pods(lock_file: Path = PODFILE_LOCK, list_file: Path = PODS_LIST) -> tuple[list[tuple[str, str]], list[str]]:
    if not lock_file.is_file():
        return [], []
    lock = yaml.safe_load(lock_file.read_text(encoding="utf-8")) or {}
    names = set()
    for entry in lock.get("PODS", []):
        spec = next(iter(entry)) if isinstance(entry, dict) else entry
        # "Flutter (1.0.0)", "Foo/Subspec (1.2)"
        names.add(spec.split(" ", 1)[0].split("/", 1)[0])
    listed = (yaml.safe_load(list_file.read_text(encoding="utf-8")) or {}).get("pods", {})
    return check_listed(sorted(names), listed, "pod", list_file)


GRADLE_COORDINATE_RE = re.compile(r"[+\\|` -]*--- ([\w.\-]+):([\w.\-]+):[\w.\-+]+")


def gradle(deps_file: Path, list_file: Path = GRADLE_LIST) -> tuple[list[tuple[str, str]], list[str]]:
    names = set()
    for line in deps_file.read_text(encoding="utf-8").splitlines():
        match = GRADLE_COORDINATE_RE.match(line)
        if match:
            names.add(f"{match.group(1)}:{match.group(2)}")
    if not names:
        return [], [f"no dependencies in {deps_file}; is it the output of `gradlew :app:dependencies`?"]
    listed = (yaml.safe_load(list_file.read_text(encoding="utf-8")) or {}).get("dependencies", {})
    return check_listed(sorted(names), listed, "dependency", list_file)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("dart")
    pods_parser = sub.add_parser("pods")
    pods_parser.add_argument("lock", nargs="?", type=Path, default=PODFILE_LOCK)
    gradle_parser = sub.add_parser("gradle")
    gradle_parser.add_argument("deps", type=Path)
    args = parser.parse_args(argv)

    if args.command == "dart":
        found, errors = dart_licenses()
    elif args.command == "pods":
        if not args.lock.is_file():
            print(f"{args.lock}: not there; the iOS build writes it on macOS, nothing to check")
            return 0
        found, errors = pods(args.lock)
    else:
        found, errors = gradle(args.deps)

    counts: dict[str, int] = {}
    for _, license_id in found:
        counts[license_id] = counts.get(license_id, 0) + 1
    print(f"{args.command}: " + ", ".join(f"{n} {lic}" for lic, n in sorted(counts.items())))
    for error in errors:
        print(f"::error::{error}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
