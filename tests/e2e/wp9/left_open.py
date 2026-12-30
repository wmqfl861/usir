#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Reads what Android's StrictMode has written into the log about an app, and prints what of it
has to do with the app's own code:

    adb logcat -d -v threadtime -s StrictMode:V | tests/e2e/wp9/left_open.py

Fails when there is anything. What other apps, Android and Flutter leave open is not ours, and
neither is what StrictStandIn.kt leaves open to try it."""

import re
import sys

LINE = re.compile(r"^(\S+ \S+) +(\d+) +(\d+) \w StrictMode *: ?(.*)$")
#: The first line of each finding has no indentation, and those that belong to it are these.
GOES_ON = re.compile(r"\s|at |Caused by|Suppressed|\.\.\. |#|java\.lang\.Throwable|android\.os\.StrictMode\$")
#: The activity that takes the links comes and goes with each of them, dozens of times in a test, and
#: Android can keep one that has ended a moment longer than it says is fine.
OF_LINKS = re.compile(r"class org\.usir\.app\.LinkActivity; instances=(\d+); limit=(\d+)")


def findings(lines):
    """The lines of each finding, of which several threads can write at a time."""
    found, last = [], {}
    for line in lines:
        match = LINE.match(line.rstrip("\r\n"))
        if not match:
            continue
        thread, text = match.group(2, 3), match[4]
        if thread in last and GOES_ON.match(text):
            last[thread].append(text.strip())
        else:
            last[thread] = [f"{match[1]} {text.strip()}"]
            found.append(last[thread])
    return found


def ours(finding):
    text = "\n".join(finding)
    # Those left behind for good would add up.
    of_links = OF_LINKS.search(text)
    if of_links and int(of_links[1]) <= int(of_links[2]) + 3:
        return False
    return "org.usir." in text and "StrictStandIn" not in text


def main():
    left = [finding for finding in findings(sys.stdin) if ours(finding)]
    for finding in left:
        print(*finding[:12], sep="\n  ")
    sys.exit(1 if left else 0)


if __name__ == "__main__":
    main()
