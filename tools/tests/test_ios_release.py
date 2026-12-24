# SPDX-License-Identifier: AGPL-3.0-only
"""app/ios/check_release.py: what may not go to the App Store."""

import importlib.util
import plistlib
import shutil
import struct
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("check_release", REPO_ROOT / "app/ios/check_release.py")
check_release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_release)

SOURCES = REPO_ROOT / "app/ios/Runner"
EXTENSION = "PlugIns/NotificationService.appex"
CORE = "Frameworks/UsirCore.framework"


def change(bundle: Path, **values) -> None:
    """Writes the values into the bundle's Info.plist; None takes one out."""
    file = bundle / "Info.plist"
    about = (plistlib.loads(file.read_bytes()) if file.exists() else {}) | values
    file.write_bytes(plistlib.dumps({key: value for key, value in about.items() if value is not None}))


@pytest.fixture
def app(tmp_path):
    """An app as it should be, with the texts of ours."""
    app = tmp_path / "Runner.app"
    for bundle, program in (
        (app, "Runner"),
        (app / CORE, "UsirCore"),
        (app / EXTENSION, "NotificationService"),
    ):
        bundle.mkdir(parents=True, exist_ok=True)
        (bundle / program).touch()
        change(bundle, CFBundleShortVersionString="1.0", CFBundleVersion="7", MinimumOSVersion="15.0")
    texts = plistlib.loads((SOURCES / "Info.plist").read_bytes())
    change(app, UIDeviceFamily=[1], **{key: text for key, text in texts.items() if key.startswith("NS")})
    for language in check_release.LANGUAGES:
        strings = f"{language}.lproj/InfoPlist.strings"
        lines = (SOURCES / strings).read_text(encoding="utf-8").splitlines()
        texts = dict(line.removesuffix('";').split(' = "', 1) for line in lines if ' = "' in line)
        (app / strings).parent.mkdir()
        (app / strings).write_bytes(plistlib.dumps(texts))
    return app


@pytest.fixture
def tools(monkeypatch):
    """What Xcode's tools answer."""
    answers = {"lipo": "arm64\n", "xcrun": functions(*check_release.FOUND_BY_NAME, "_$s8UsirCore6NoticeV")}
    monkeypatch.setattr(check_release, "run", lambda *command: answers[command[0]])
    return answers


def functions(*names: str, kind: str = "T") -> str:
    return "".join(f"0000000000004000 {kind} {name}\n" for name in names)


def test_what_we_build(app, tools):
    assert check_release.problems(app) == []


@pytest.mark.parametrize(
    ("spoil", "problem"),
    [
        (
            lambda app: change(app, UIDeviceFamily=[1, 2]),
            "it is not for the iPhone alone: UIDeviceFamily is [1, 2]",
        ),
        (
            lambda app: change(app, NSContactsUsageDescription="To find friends"),
            "it may ask for one thing more: NSContactsUsageDescription",
        ),
        (
            lambda app: change(app, NSCameraUsageDescription=None),
            "it has no text for NSCameraUsageDescription",
        ),
        (
            lambda app: (app / "zh-Hans.lproj/InfoPlist.strings").write_bytes(
                plistlib.dumps(dict.fromkeys(check_release.ASKS - {"NSFaceIDUsageDescription"}, "…"))
            ),
            "it has no zh-Hans text for NSFaceIDUsageDescription",
        ),
        (
            lambda app: change(app, NSBonjourServices=["_dartVmService._tcp"]),
            "it is a debug build: Flutter has it look for computers on the network",
        ),
        (
            lambda app: shutil.rmtree(app / EXTENSION),
            "it has no NotificationService.appex",
        ),
        (
            lambda app: change(app / EXTENSION, CFBundleVersion="6"),
            "CFBundleVersion of NotificationService.appex is 6, and 7 of the app",
        ),
        (
            lambda app: shutil.copytree(app / CORE, app / EXTENSION / CORE),
            f"it has the core library 2 times: {CORE}, {EXTENSION}/{CORE}",
        ),
    ],
)
def test_what_is_wrong(app, tools, spoil, problem):
    spoil(app)
    assert check_release.problems(app) == [problem]


def test_for_a_simulator(app, tools):
    tools["lipo"] = "arm64 x86_64\n"
    assert "Runner is for arm64 and x86_64, not for arm64 alone" in check_release.problems(app)


def test_without_the_names_of_swift(app, tools):
    # The start of a dynamic library for arm64, as `strip -T` leaves it.
    header = (0xFEEDFACF, 0x100000C, 0, 6, 20, 2000, 0x4100085, 0)
    (app / CORE / "UsirCore").write_bytes(struct.pack("<8I", *header))
    assert check_release.problems(app) == [
        "UsirCore has lost the names of Swift's symbols, and may not start"
    ]


def test_functions(app, tools):
    tools["xcrun"] = functions("_frb_get_rust_content_hash", "_sqlite3_open", "_SSL_new")
    assert check_release.problems(app) == [
        "the core library hands out 2 functions more, such as _SSL_new",
        "the core library has no _store_dart_post_cobject",
    ]


def test_names_of_functions(app, tools):
    without = functions(*(f"<redacted function {number}>" for number in range(200_000)), kind="t")
    tools["xcrun"] += without
    assert check_release.problems(app) == []

    tools["xcrun"] += functions(*(f"__ZN9usir_core{number}" for number in range(200_000)), kind="t")
    assert check_release.problems(app) == [
        "the core library still names 200000 functions that nothing looks for"
    ]
