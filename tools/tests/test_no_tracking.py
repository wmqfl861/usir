# SPDX-License-Identifier: AGPL-3.0-only
"""The first release reports to no third-party analytics or crash reporting service
(R15-14): no lock file names a package of one, and the lists of the app's native
libraries (app/licenses/) let none in."""

import json
import re
import subprocess
from pathlib import Path

import pytest
import yaml
from app_licenses import GRADLE_LIST, SWIFT_LIST, check_listed

ROOT = Path(__file__).resolve().parents[2]
LOCK_FILE_RE = re.compile(r"(?:.*/)?(?:pubspec\.lock|Cargo\.lock|package-lock\.json|requirements[\w.-]*\.txt)")

# As they appear in the names of the packages, without the separators.
SERVICES = (
    "amplitude",
    "appcenter",
    "appsflyer",
    "bugly",
    "bugsnag",
    "countly",
    "crashlytics",
    "datadog",
    "firebaseanalytics",
    "firebaseperf",
    "flurry",
    "googleanalytics",
    "googleappmeasurement",
    "instabug",
    "logrocket",
    "matomo",
    "mixpanel",
    "newrelic",
    "playservicesmeasurement",
    "posthog",
    "raygun",
    "rollbar",
    "sentry",
    "smartlook",
    "umeng",
    "uxcam",
)
GRADLE_LIBRARIES = [
    "com.google.android.gms:play-services-measurement",
    "com.google.firebase:firebase-analytics",
    "com.google.firebase:firebase-crashlytics",
    "com.umeng.umsdk:common",
    "io.sentry:sentry-android-core",
]
SWIFT_PACKAGES = ["amplitude-swift", "firebase-ios-sdk", "googleappmeasurement", "sentry-cocoa"]


def is_of_a_service(package: str) -> bool:
    name = re.sub(r"[^a-z0-9]", "", package.lower())
    return any(service in name for service in SERVICES)


def lock_files() -> list[str]:
    tracked = subprocess.run(["git", "ls-files"], cwd=ROOT, check=True, capture_output=True, text=True).stdout
    return [path for path in tracked.splitlines() if LOCK_FILE_RE.fullmatch(path)]


def packages(lock: Path) -> list[str]:
    text = lock.read_text(encoding="utf-8")
    if lock.name == "pubspec.lock":
        return list(yaml.safe_load(text)["packages"])
    if lock.name == "Cargo.lock":
        return re.findall(r'^name = "(.+)"$', text, re.MULTILINE)
    if lock.name == "package-lock.json":
        return [path.rpartition("node_modules/")[2] for path in json.loads(text)["packages"] if path]
    return re.findall(r"^[A-Za-z0-9][\w.-]*", text, re.MULTILINE)


def test_packages_of_the_services_are_recognised() -> None:
    for package in ("@sentry/browser", "firebase_analytics", "react-google-analytics", *SWIFT_PACKAGES[2:]):
        assert is_of_a_service(package), package
    for package in ("leak_tracker", "tracing", "unicode-segmentation", "firebase_messaging"):
        assert not is_of_a_service(package), package


@pytest.mark.parametrize("lock", lock_files())
def test_no_lock_file_names_one(lock: str) -> None:
    found = packages(ROOT / lock)
    assert found
    assert [package for package in found if is_of_a_service(package)] == []


@pytest.mark.parametrize(
    ("list_file", "key", "libraries"),
    [(GRADLE_LIST, "dependencies", GRADLE_LIBRARIES), (SWIFT_LIST, "packages", SWIFT_PACKAGES)],
    ids=["gradle", "swift"],
)
def test_the_lists_of_native_libraries_let_none_in(list_file: Path, key: str, libraries: list[str]) -> None:
    # An entry may be a glob: com.google.firebase:* would let in more than messaging.
    listed = yaml.safe_load(list_file.read_text(encoding="utf-8"))[key]
    let_in, _ = check_listed(libraries, listed, "library", list_file)
    assert let_in == []


def test_no_closed_part_of_the_app_is_one() -> None:
    closed = yaml.safe_load(GRADLE_LIST.read_text(encoding="utf-8")).get("closed") or {}
    assert [library for library in closed if is_of_a_service(library)] == []
    assert all(is_of_a_service(library) for library in GRADLE_LIBRARIES)
