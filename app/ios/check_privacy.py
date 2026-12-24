#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Compares the privacy manifests of the built iOS app with what it calls.

    python3 app/ios/check_privacy.py app/build/ios/iphoneos/Runner.app

App Store Connect refuses an app that calls a function of Apple's list of
"required reason API" when the PrivacyInfo.xcprivacy of the same bundle does
not say why. Every bundle of ours is looked at: the app, the notification
extension and the frameworks of app/rust_builder/ios. What others deliver
(Flutter, the plugins) brings a file of its own.

Runs on macOS: it needs nm of Xcode. A debug build for the simulator will do,
but only the app for phones is what the store gets.

https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api
"""

import plistlib
import re
import subprocess
import sys
from pathlib import Path

PREFIX = "NSPrivacyAccessedAPICategory"

# What the list names: functions and constants, which a program imports, and
# methods, whose names stand in it as text.
IMPORTS = {
    "FileTimestamp": "stat fstat fstatat lstat getattrlist getattrlistbulk fgetattrlist getattrlistat "
    "NSFileCreationDate NSFileModificationDate NSURLCreationDateKey NSURLContentModificationDateKey",
    "SystemBootTime": "mach_absolute_time",
    "DiskSpace": "statfs statvfs fstatfs fstatvfs NSFileSystemFreeSize NSFileSystemSize "
    "NSURLVolumeAvailableCapacityKey NSURLVolumeAvailableCapacityForImportantUsageKey "
    "NSURLVolumeAvailableCapacityForOpportunisticUsageKey NSURLVolumeTotalCapacityKey",
    "UserDefaults": "OBJC_CLASS_$_NSUserDefaults",
}
METHODS = {
    "FileTimestamp": "fileModificationDate",
    "SystemBootTime": "systemUptime",
    "ActiveKeyboards": "activeInputModes",
}

OURS = ("UsirCore.framework", "usir_rust_builder.framework")
MACHO = (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe")


def programs(bundle: Path) -> list[Path]:
    """The executable of the bundle, and the libraries that Xcode puts next to it in debug builds."""
    return [
        file
        for file in sorted(bundle.iterdir())
        if file.is_file() and not file.is_symlink() and file.open("rb").read(4) in MACHO
    ]


def used(program: Path) -> dict[str, set[str]]:
    """The categories that the program needs, each with what it calls."""
    listing = subprocess.run(
        ["xcrun", "nm", "-u", str(program)], check=True, capture_output=True, text=True
    ).stdout
    imports = {line.split()[-1].removeprefix("_") for line in listing.splitlines() if line.strip()}
    imports |= {name.split("$")[0] for name in imports if not name.startswith("OBJC")}
    texts = set(re.findall(rb"[A-Za-z:]{8,}(?=\0)", program.read_bytes()))
    found: dict[str, set[str]] = {}
    for category, names in IMPORTS.items():
        found.setdefault(category, set()).update(name for name in names.split() if name in imports)
    for category, names in METHODS.items():
        found.setdefault(category, set()).update(name for name in names.split() if name.encode() in texts)
    return {category: names for category, names in found.items() if names}


def declared(bundle: Path) -> dict[str, list[str]]:
    """The categories of the bundle's manifest, each with the reasons."""
    file = bundle / "PrivacyInfo.xcprivacy"
    if not file.exists():
        return {}
    with file.open("rb") as manifest:
        entries = plistlib.load(manifest).get("NSPrivacyAccessedAPITypes", [])
    return {
        entry["NSPrivacyAccessedAPIType"].removeprefix(PREFIX): entry["NSPrivacyAccessedAPITypeReasons"]
        for entry in entries
    }


def check(app: Path) -> int:
    bundles = [app, *sorted((app / "PlugIns").glob("*.appex")), *(app / "Frameworks" / name for name in OURS)]
    problems = 0
    for bundle in bundles:
        calls: dict[str, set[str]] = {}
        for program in programs(bundle):
            for category, names in used(program).items():
                calls.setdefault(category, set()).update(names)
        reasons = declared(bundle)
        print(f"== {bundle.name}")
        for category in sorted(calls.keys() | reasons.keys()):
            why, names = reasons.get(category), ", ".join(sorted(calls.get(category, [])))
            if why is None:
                problems += 1
                print(
                    f"error: {bundle.name}: PrivacyInfo.xcprivacy does not say why it calls {names} ({category})"
                )
            else:
                print(f"{category} {'/'.join(why)}: {names or 'nothing of it is called'}")
    return problems


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.exit(1 if check(Path(sys.argv[1])) else 0)
