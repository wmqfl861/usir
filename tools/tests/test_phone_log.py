# SPDX-License-Identifier: AGPL-3.0-only
"""phone_log.py: what a phone says about our apps. The lines are of an emulator with Android 16."""

import io

import phone_log

APP = "org.usir.app"
STARTED = [
    "12-28 02:15:01.114   626   756 I ActivityManager: Start proc 7663:org.usir.app/u0a221 for top-activity {x}",
    "12-28 02:15:01.200   626   756 I ActivityManager: Start proc 7700:org.usir.app.measure/u0a222 for service {x}",
]
OURS = [
    # Its first words can come before the system says that it has started.
    "12-28 02:15:01.101  7663  7663 D nativeloader: Configuring clns-9 for other apk",
    '12-28 02:15:39.065   590  6866 I CameraService: CameraService::connect call (PID 7663 "org.usir.app", camera ID 10)',
    "12-28 02:15:40.145  7663  9327 W usir-camera: the camera cannot be used",
    "12-28 02:15:41.000  7700  7700 I flutter : 00:12 +1: a message",
    "12-28 02:15:42.000  9999  9999 F DEBUG   :     #00 pc 00000000000c5f1a  /apex/libc.so (abort+202)",
]
OTHERS = [
    "--------- beginning of main",
    "12-28 02:15:01.299   626   756 I ActivityManager: Start proc 7800:org.other/u0a223 for service {x}",
    "12-28 02:15:01.301  7800  7800 I flutter : of another app",
    "12-28 02:15:36.411   626   626 W IPCThreadState: Sending oneway calls to frozen process.",
    "12-28 02:15:38.497  7663  7663 D InsetsController: hide(ime(), fromIme=false)",
    "12-28 02:16:01.770   626  1781 E AppOps  : attributionTag  not declared in manifest of org.usir.app",
    "12-28 02:16:02.000  9998  9998 I AndroidRuntime: VM exiting with result code 0.",
]


def test_what_is_about_our_apps() -> None:
    assert list(phone_log.about(APP, sorted(STARTED + OURS + OTHERS))) == sorted(STARTED + OURS)


def test_only_the_last_lines_of_a_long_log(monkeypatch, capsys) -> None:
    monkeypatch.setattr("sys.argv", ["phone_log.py", APP])
    monkeypatch.setattr("sys.stdin", io.TextIOWrapper(io.BytesIO("\n".join(STARTED[:1] + OURS).encode() + b"\n\xff")))
    monkeypatch.setattr(phone_log, "MOST", 2)
    assert phone_log.main() == 0
    assert capsys.readouterr().out.splitlines() == [
        "the phone about org.usir.app: 5 lines, times in UTC",
        "the last 2 of them:",
        OURS[2],
        OURS[4],
    ]
