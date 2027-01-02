#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Boots an iPhone simulator for the self-check and prints its UDID.

    tools/ci/ios_simulator.py [--ios <version>] [size]

The macOS runner images carry the simulator runtimes of several Xcode
versions, and the newest runtime usually belongs to a newer Xcode than the
selected one. The simulator is picked on the runtime of the selected Xcode's
SDK (`xcrun --sdk iphonesimulator --show-sdk-version`), else the newest
runtime of the same major version, else the newest runtime there is. With
--ios it is this version, and no other will do. With a size, such as "Pro Max",
only an iPhone whose name ends with it will do. What it found and picked goes
to standard error.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys


def _version(text: str) -> tuple[int, ...]:
    return tuple(int(part) for part in text.split(".") if part.isdigit())


def pick(
    runtimes: list[dict], devices: dict[str, list[dict]], sdk: str, size: str = "", only: str = ""
) -> tuple[dict, dict]:
    """Returns the runtime and the iPhone to use.

    `runtimes` is `simctl list runtimes --json`["runtimes"], `devices` is
    `simctl list devices available --json`["devices"], `sdk` the version of
    the selected Xcode's simulator SDK, `size` how the iPhone's name ends, and
    `only` the one version of iOS that will do.
    """
    want = _version(sdk)
    ios = [r for r in runtimes if r.get("platform") == "iOS" and r.get("isAvailable")]
    if only:
        ios = [r for r in ios if r["version"] == only]

    def preference(runtime: dict) -> tuple[int, tuple[int, ...]]:
        have = _version(runtime["version"])
        if have[: len(want)] == want:
            rank = 2
        elif have[:1] == want[:1]:
            rank = 1
        else:
            rank = 0
        return rank, have

    for runtime in sorted(ios, key=preference, reverse=True):
        phones = [
            d
            for d in devices.get(runtime["identifier"], [])
            if d.get("isAvailable", True) and d["name"].startswith("iPhone") and d["name"].endswith(size)
        ]
        if phones:
            return runtime, sorted(phones, key=lambda d: d["name"])[0]
    raise LookupError(f"no available iPhone {size} simulator on an iOS runtime".replace("  ", " "))


def _json(*args: str) -> dict:
    out = subprocess.run(["xcrun", "simctl", "list", *args, "--json"], check=True, capture_output=True, text=True)
    return json.loads(out.stdout)


def _stop(udid: str, service: str) -> bool:
    """Takes a service out of a simulator for as long as it runs. Returns whether that worked."""
    command = ["xcrun", "simctl", "spawn", udid, "launchctl", "bootout", f"system/{service}"]
    return subprocess.run(command, stdout=sys.stderr).returncode == 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ios", default="", help="the version of iOS, such as 15.5; empty for the one of Xcode")
    parser.add_argument("size", nargs="?", default="", help="how the name of the iPhone ends")
    args = parser.parse_args()
    sdk = subprocess.run(
        ["xcrun", "--sdk", "iphonesimulator", "--show-sdk-version"], check=True, capture_output=True, text=True
    ).stdout.strip()
    xcode = subprocess.run(["xcode-select", "-p"], check=True, capture_output=True, text=True).stdout.strip()
    runtimes = _json("runtimes")["runtimes"]
    devices = _json("devices", "available")["devices"]
    print(f"Xcode {xcode}, simulator SDK {sdk}", file=sys.stderr)
    for r in runtimes:
        if r.get("platform") == "iOS":
            print(f"  runtime {r['version']} ({r['identifier']}), available: {r.get('isAvailable')}", file=sys.stderr)
    try:
        runtime, device = pick(runtimes, devices, sdk, args.size, args.ios)
    except LookupError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    if not args.ios and _version(runtime["version"])[:1] != _version(sdk)[:1]:
        print(f"warning: no iOS {sdk.split('.')[0]} runtime, using iOS {runtime['version']}", file=sys.stderr)
    print(f"picked {device['name']} on iOS {runtime['version']} ({device['udid']})", file=sys.stderr)

    if device.get("state") != "Booted":
        subprocess.run(["xcrun", "simctl", "boot", device["udid"]], check=True)
        # It waits for what Apple pushes, which nothing here is sent. On GitHub's Macs it writes three
        # thousand lines a second into the log, and that kept one of the three processors busy for as long
        # as the simulator ran. `simctl push` does not need it.
        if not _stop(device["udid"], "com.apple.apsd"):
            print("warning: com.apple.apsd goes on and will keep the Mac busy", file=sys.stderr)
    subprocess.run(["xcrun", "simctl", "bootstatus", device["udid"], "-b"], check=True, stdout=sys.stderr)
    print(device["udid"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
