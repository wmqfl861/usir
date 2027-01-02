# SPDX-License-Identifier: AGPL-3.0-only
"""tests/e2e/wp9/ios_fate.py: whose fault it was that a simulator has ended the app."""

import importlib.util
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("ios_fate", REPO_ROOT / "tests/e2e/wp9/ios_fate.py")
ios_fate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ios_fate)

APP = "org.usir.app"


def leaves(time: str, pid: int = 67963) -> str:
    return (
        f"2027-01-02 {time} Df Runner[{pid}:2c298] [com.apple.UIKit:BackgroundTask] Will add backgroundTask"
        " with taskName: rest, expirationHandler: <__NSMallocBlock__: 0x12df8f3f0>"
    )


def hears(time: str, pid: int = 67963, task: str = "rest") -> str:
    return (
        f"2027-01-02 {time} Df Runner[{pid}:2c298] [com.apple.UIKit:BackgroundTask] Calling expiration handler"
        f" for task: <_UIBackgroundTaskInfo: 0x109aab840>: taskID = 3, taskName = {task}, creationTime = 1929"
        " (elapsed = 28)"
    )


def ends(time: str, pid: int = 67963, app: str = APP, why: str = "Timed-out waiting for process") -> str:
    return (
        f"2027-01-02 {time} Df runningboardd[3884:2d915] [com.apple.runningboard:process] [app<{app}((null))>:{pid}]"
        f" Terminating with context: <RBSTerminateContext| code:0x2182BAD2 explanation:{why}"
        f" [app<{app}((null))>:{pid}] to invalidate assertion with identifier 3884-{pid}-3375"
    )


def test_an_app_that_has_had_its_time():
    status, line = ios_fate.fate([leaves("12:42:49.100"), hears("12:43:16.600"), ends("12:43:23.700")], APP)
    assert status == 1
    assert "7.1 seconds after it was told to" in line


@pytest.mark.parametrize(
    "log",
    [
        # Heard of it in the moment in which it was ended, and never.
        [leaves("12:42:49.100"), hears("12:43:23.611"), ends("12:43:23.714")],
        [leaves("12:42:49.100"), ends("12:43:23.714")],
        # Heard of it only in the stay before this one, or that was another app, or for something else.
        [hears("12:38:38.801"), leaves("12:38:48.813"), ends("12:39:27.640")],
        [hears("12:38:38.801", pid=56219), leaves("12:42:49.100"), ends("12:43:23.714")],
        [leaves("12:42:49.100"), hears("12:43:10.000", task="snapshot"), ends("12:43:23.714")],
    ],
)
def test_a_computer_that_was_too_busy(log):
    status, line = ios_fate.fate(log, APP)
    assert status == 0
    assert "has ended the app" in line


@pytest.mark.parametrize(
    "log",
    [
        [],
        ["Timestamp               Ty Process[PID:TID]", "2027-01-02 12:43:23.714 half a line"],
        [leaves("12:42:49.100"), hears("12:43:16.600")],
        # Another app, and an end that somebody asked for.
        [ends("12:43:23.714", app="org.usir.app.other")],
        [ends("12:43:23.714", why="installcoordinationd")],
    ],
)
def test_an_app_that_the_system_has_not_ended(log):
    assert ios_fate.fate(log, APP)[0] == 3


def test_what_it_prints():
    assert ios_fate.fate([ends("12:43:23.714")], APP)[1] == (
        "the system has ended the app at 12:43:23: it had not said that it was done, and was not told to before"
    )
