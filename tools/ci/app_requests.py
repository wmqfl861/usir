#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Fails if the app asked a server for something that it never may.

    docker compose -f server/deploy/dev/compose.yaml logs --no-color hs1 hs2 | app_requests.py

The app tells nobody what the user has read or that they are typing (R08-18),
and no server that they are there (R07-18). The Matrix SDK can do all of it, so
this looks at what really went out: Synapse logs each request of a client, and
the tests of the core library and of the whole app have made some thousands of
them on the development servers when this runs.

Prints how many requests there were. Exit status 1 when one of them should not
be there, and when there is none at all: the log looks different then.
"""

from __future__ import annotations

import re
import sys
from collections import Counter
from collections.abc import Iterable

REQUEST = re.compile(r'Processed request: .* "([A-Z]+ /_matrix/client/[^ "]*)')

#: What the app never asks for: the requirement, what it is, and the request.
NEVER = [
    ("R08-18", "已读回执", re.compile(r"POST .*/rooms/[^/]+/receipt/")),
    ("R08-18", "已读到哪里", re.compile(r"POST .*/rooms/[^/]+/read_markers\b")),
    ("R08-18", "正在输入", re.compile(r"PUT .*/rooms/[^/]+/typing/")),
    ("R07-18", "在线状态", re.compile(r"PUT .*/presence/[^/]+/status\b")),
]


def requests(log: Iterable[str]) -> list[str]:
    """The method and path of each request of a client in the log."""
    return [found[1] for line in log if (found := REQUEST.search(line))]


def never(asked: Iterable[str]) -> Counter[str]:
    """What should not have been asked for, and how often it was."""
    found: Counter[str] = Counter()
    for request in asked:
        for requirement, what, pattern in NEVER:
            if pattern.match(request):
                found[f"{what}（{requirement}）"] += 1
    return found


def main() -> int:
    asked = requests(sys.stdin)
    if not asked:
        print("error: 服务器的日志里没有 App 的请求，格式变了？", file=sys.stderr)
        return 1
    wrong = never(asked)
    for what, times in wrong.items():
        print(f"error: App 向服务器发了{what}，{times} 次", file=sys.stderr)
    if not wrong:
        print(f"App 的 {len(asked)} 个请求里没有{'、'.join(what for _, what, _ in NEVER)}。")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
