#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Checks what is in the iPhone app that goes to the store.

    app=app/build/ios/archive/Runner.xcarchive/Products/Applications/Runner.app
    python3 app/ios/check_release.py $app

  - It is for the iPhone only. An app that the store once had for the iPad has
    to stay so (docs/stores/forms.md), and an update of Flutter must not slip
    that in.
  - What iOS asks the user on behalf of the app, each with a text in both
    languages, and nothing more: iOS ends an app that asks without a text, and
    Apple wants to know what each is for.
  - Nothing of a debug build, in which Flutter looks for computers on the
    network.
  - The notification extension, with the version of the app: the store takes no
    other.
  - One core library for the two, with the functions that they find by name and
    no others (UsirCore/UsirCore.exports). Xcode takes the names of all the
    rest out of an archive, a third of the file, but not out of other builds.
  - No program from which Xcode has taken the names of Swift's symbols: that can
    leave an app that no iPhone starts (STRIP_SWIFT_SYMBOLS in
    Flutter/Release.xcconfig).

What Apple wants a reason for is in check_privacy.py. Runs on macOS: it needs
nm and lipo of Xcode.
"""

import fnmatch
import plistlib
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent

# What iOS asks the user, and what for.
ASKS = {
    "NSCameraUsageDescription",  # QR codes
    "NSFaceIDUsageDescription",  # the app's lock
    "NSLocalNetworkUsageDescription",  # direct connections to phones nearby
    "NSMicrophoneUsageDescription",  # voice messages
    "NSPhotoLibraryAddUsageDescription",  # pictures that the user saves
}
LANGUAGES = ("en", "zh-Hans")

# What `strip -T` sets in the header of such a program:
# MH_NLIST_OUTOFSYNC_WITH_DYLDINFO of <mach-o/loader.h>.
SWIFT_NAMES_TAKEN = 0x4000000

# Two of the functions that Dart looks up by name when the app runs. Whatever
# Swift needs is there, or Xcode would not have linked it.
FOUND_BY_NAME = ("_frb_get_rust_content_hash", "_store_dart_post_cobject")


def run(*command: str) -> str:
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def read(file: Path) -> dict:
    return plistlib.loads(file.read_bytes())


def flags(program: Path) -> int:
    """Those in the header of a program for one processor."""
    with program.open("rb") as file:
        return int.from_bytes(file.read(28)[24:], "little")


def named(name: str) -> bool:
    """Whether UsirCore.exports names the function."""
    lines = (HERE / "UsirCore/UsirCore.exports").read_text().splitlines()
    return any(fnmatch.fnmatchcase(name, line) for line in lines if not line.startswith("#"))


def problems(app: Path) -> list[str]:
    found: list[str] = []
    about = read(app / "Info.plist")

    if (family := about.get("UIDeviceFamily")) != [1]:
        found.append(f"it is not for the iPhone alone: UIDeviceFamily is {family}")

    asks = {key for key in about if key.endswith("UsageDescription")}
    found += [f"it may ask for one thing more: {key}" for key in sorted(asks - ASKS)]
    found += [f"it has no text for {key}" for key in sorted(ASKS - asks)]
    for language in LANGUAGES:
        file = app / f"{language}.lproj/InfoPlist.strings"
        texts = read(file) if file.is_file() else {}
        found += [f"it has no {language} text for {key}" for key in sorted(ASKS) if not texts.get(key)]

    if "NSBonjourServices" in about:
        found.append("it is a debug build: Flutter has it look for computers on the network")

    extension = app / "PlugIns/NotificationService.appex"
    core = app / "Frameworks/UsirCore.framework"
    for bundle in (extension, core):
        if not bundle.is_dir():
            return [*found, f"it has no {bundle.name}"]
        for key in ("CFBundleShortVersionString", "CFBundleVersion", "MinimumOSVersion"):
            if (one := read(bundle / "Info.plist").get(key)) != (other := about.get(key)):
                found.append(f"{key} of {bundle.name} is {one}, and {other} of the app")
    copies = sorted(str(place.relative_to(app)) for place in app.rglob("UsirCore.framework"))
    if len(copies) > 1:
        found.append(f"it has the core library {len(copies)} times: {', '.join(copies)}")

    for program in (app / "Runner", extension / "NotificationService", core / "UsirCore"):
        if (kinds := run("lipo", "-archs", str(program)).split()) != ["arm64"]:
            found.append(f"{program.name} is for {' and '.join(kinds)}, not for arm64 alone")
        elif flags(program) & SWIFT_NAMES_TAKEN:
            found.append(f"{program.name} has lost the names of Swift's symbols, and may not start")

    # The address, a letter for the kind, small if nothing else finds it, and the name.
    # nm may also list what has no name any more, as "<redacted function 7>".
    listed = run("xcrun", "nm", "-U", str(core / "UsirCore")).splitlines()
    symbols = [line.split(maxsplit=2)[1:] for line in listed if "<redacted function " not in line]
    functions = {name for kind, name in symbols if kind.isupper()}
    if strange := sorted(name for name in functions if not named(name)):
        found.append(f"the core library hands out {len(strange)} functions more, such as {strange[0]}")
    found += [f"the core library has no {name}" for name in FOUND_BY_NAME if name not in functions]
    if (names := sum(kind.islower() for kind, _ in symbols)) > 100:
        found.append(f"the core library still names {names} functions that nothing looks for")
    return found


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    app = Path(sys.argv[1])
    found = problems(app)
    for problem in found:
        print(f"error: {app.name}: {problem}")
    if not found:
        size = sum(file.stat().st_size for file in app.rglob("*") if file.is_file())
        print(f"{app.name}: ok, {size / 1e6:.0f} MB")
    sys.exit(1 if found else 0)
