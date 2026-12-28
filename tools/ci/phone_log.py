#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""What an Android phone says about our apps, out of all that it logs.

    adb logcat -d -v threadtime | phone_log.py org.usir.app

An emulator writes 95,000 lines in the 25 minutes that the tests of mobile-build take. These are
the few thousand that say how the apps fared: what their processes wrote, what others wrote with
the name of an app in it, and how a program ended that crashed. `failed_steps.py RUN --phone`
finds those of the minute in which a test failed.
"""

from __future__ import annotations

import re
import sys
from collections.abc import Iterable, Iterator

LINE_RE = re.compile(r"\d\d-\d\d \d\d:\d\d:\d\d\.\d{3} +(\d+) +\d+ ([VDIWEF]) (.*?) *: ?(.*)")
# What the system says of every process that it starts.
START_RE = re.compile(r"Start proc (\d+):([\w.]+)")
# Another program describes one that crashed, and names it only once.
CRASH_TAGS = {"AndroidRuntime", "DEBUG", "libc"}
# They say the same whenever an app comes into view, starts or uses the microphone.
NOISE_RE = re.compile(
    r"(?:AppsFilter|GoogleInputMethodService|ImeTracker|InsetsController|PackageConfigPersister): "
    r"|AppOps: attributionTag  not declared"
)
WIDTH = 300
MOST = 8000


def about(app: str, log: Iterable[str]) -> Iterator[str]:
    """The lines about `app`, and about others whose name begins with it: org.usir.app.measure."""
    lines = [match for line in log if (match := LINE_RE.match(line))]
    started = (START_RE.match(line[4]) for line in lines)
    ours = {start[1] for start in started if start and f"{start[2]}.".startswith(f"{app}.")}
    for line in lines:
        process, level, tag, text = line.groups()
        if process in ours or app in text or (tag in CRASH_TAGS and level in "EF"):
            if not NOISE_RE.match(f"{tag}: {text}"):
                yield line[0][:WIDTH]


def main() -> int:
    app = sys.argv[1]
    sys.stdin.reconfigure(errors="replace")
    found = list(about(app, sys.stdin))
    print(f"the phone about {app}: {len(found)} lines, times in UTC")
    if len(found) > MOST:
        print(f"the last {MOST} of them:")
    print("\n".join(found[-MOST:]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
