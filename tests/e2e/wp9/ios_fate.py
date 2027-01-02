#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Whether an iOS simulator has ended the app while the user was away, and whose fault that was.

    xcrun simctl spawn <simulator> log show --style compact … | ios_fate.py <app ID>

An app that has left the screen may go on for half a minute. Shortly before that is over the
system tells it so, and some seconds later it ends an app that has not said that it is done. On a
computer that is too busy the app hears of it too late to say anything, and nobody can tell what
it would have done.

Prints a line about it. The exit status is 0 when the computer was too busy, 1 when the app has had
time enough, and 3 when the system has not ended the app for this.
"""

from __future__ import annotations

import re
import sys
from collections.abc import Iterable
from datetime import datetime

# On a computer with nothing else to do the app has about seven seconds. It says that it is done
# five seconds after it was told, whatever happens (app/ios/Runner/BackgroundChannel.swift).
ENOUGH = 6.0

_LINE = re.compile(r"(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+) +\w+ +([^\[]+)\[(\d+):\w+\] (.*)")


def fate(log: Iterable[str], app: str) -> tuple[int, str]:
    """The exit status and the line for the last time that the system has ended the app."""
    told: dict[str, datetime] = {}
    name = rf"\[app<{re.escape(app)}(?![\w.-])[^\]]*:(\d+)\]"
    ends = re.compile(name + " Terminating with context: .*Timed-out waiting")
    status, line = 3, "the system has not ended the app"
    for entry in log:
        if not (match := _LINE.match(entry)):
            continue
        time, process, pid, text = match.groups()
        at = datetime.fromisoformat(time)
        # The app asks for the half minute each time that it leaves the screen.
        if process != "runningboardd" and "backgroundTask with taskName: rest," in text:
            told.pop(pid, None)
        elif process != "runningboardd" and re.search("Calling expiration handler.* taskName = rest,", text):
            told[pid] = at
        elif end := ends.search(text):
            heard = told.get(end[1])
            had = (at - heard).total_seconds() if heard else 0.0
            status = int(had >= ENOUGH)
            line = f"the system has ended the app at {at:%H:%M:%S}: it had not said that it was done, "
            line += f"{had:.1f} seconds after it was told to" if heard else "and was not told to before"
    return status, line


def main() -> int:
    status, line = fate(sys.stdin, sys.argv[1])
    print(line)
    return status


if __name__ == "__main__":
    sys.exit(main())
