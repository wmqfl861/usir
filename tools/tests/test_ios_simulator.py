# SPDX-License-Identifier: AGPL-3.0-only
"""tools/ci/ios_simulator.py picks the simulator runtime of the selected Xcode."""

import pytest

from ios_simulator import pick


def _runtime(version: str, available: bool = True, platform: str = "iOS") -> dict:
    ident = f"com.apple.CoreSimulator.SimRuntime.{platform}-{version.replace('.', '-')}"
    return {"version": version, "identifier": ident, "platform": platform, "isAvailable": available}


def _phone(name: str, udid: str) -> dict:
    return {"name": name, "udid": udid, "state": "Shutdown", "isAvailable": True}


RUNTIMES = [
    _runtime("18.5"),
    _runtime("18.4"),
    _runtime("26.1"),
    _runtime("26.0", available=False),
    _runtime("11.0", platform="watchOS"),
]
DEVICES = {
    RUNTIMES[0]["identifier"]: [_phone("iPhone 16 Pro", "A"), _phone("iPad Air", "P"), _phone("iPhone 16", "B")],
    RUNTIMES[1]["identifier"]: [_phone("iPhone 16", "C")],
    RUNTIMES[2]["identifier"]: [_phone("iPhone 17 Pro", "D")],
    RUNTIMES[4]["identifier"]: [_phone("iPhone-shaped watch", "W")],
}


def test_the_runtime_of_the_selected_sdk_wins_over_a_newer_one() -> None:
    runtime, device = pick(RUNTIMES, DEVICES, "18.5")
    assert runtime["version"] == "18.5"
    # Only iPhones, the first by name.
    assert device["udid"] == "B"


def test_the_newest_runtime_of_the_same_major_version_is_next() -> None:
    runtime, device = pick(RUNTIMES, DEVICES, "18.6")
    assert (runtime["version"], device["udid"]) == ("18.5", "B")


def test_a_runtime_of_the_same_major_version_wins_over_newer_majors() -> None:
    runtime, _ = pick(RUNTIMES, DEVICES, "18")
    assert runtime["version"] == "18.5"


def test_without_a_matching_major_version_the_newest_available_runtime() -> None:
    runtime, device = pick(RUNTIMES, DEVICES, "27.0")
    assert (runtime["version"], device["udid"]) == ("26.1", "D")


def test_runtimes_without_an_iphone_are_skipped() -> None:
    devices = {k: v for k, v in DEVICES.items() if k != RUNTIMES[0]["identifier"]}
    runtime, device = pick(RUNTIMES, devices, "18.5")
    assert (runtime["version"], device["udid"]) == ("18.4", "C")


def test_a_size_is_what_the_name_ends_with() -> None:
    runtime, device = pick(RUNTIMES, DEVICES, "18.5", "Pro")
    assert (runtime["version"], device["udid"]) == ("18.5", "A")
    with pytest.raises(LookupError):
        pick(RUNTIMES, DEVICES, "18.5", "Pro Max")


def test_with_a_version_no_other_will_do() -> None:
    runtime, device = pick(RUNTIMES, DEVICES, "26.1", only="18.4")
    assert (runtime["version"], device["udid"]) == ("18.4", "C")
    # Not the other one of the same major version, nor one that the computer cannot start.
    for version in ("18.6", "15.5", "26.0"):
        with pytest.raises(LookupError):
            pick(RUNTIMES, DEVICES, "26.1", only=version)


def test_no_iphone_at_all_is_an_error() -> None:
    with pytest.raises(LookupError):
        pick(RUNTIMES, {}, "18.5")
