# SPDX-License-Identifier: AGPL-3.0-only
"""Path patterns shared by OWNERS.yaml and tools/ci/pipelines.yaml.

Patterns are relative to the repository root and use forward slashes:

* ``dir/`` matches everything under ``dir``;
* ``**`` matches any number of path segments, including none;
* ``*`` matches within one segment and ``?`` matches one character of a segment;
* a pattern without wildcards and without a trailing slash matches that file,
  or everything under it when it names a directory.
"""

from __future__ import annotations

import re
from collections.abc import Iterable
from functools import lru_cache

_WILDCARDS = ("*", "?")


@lru_cache(maxsize=4096)
def compile_pattern(pattern: str) -> re.Pattern[str]:
    if not pattern or pattern != pattern.strip():
        raise ValueError(f"invalid path pattern {pattern!r}")
    body = pattern.removeprefix("/")
    literal = not any(w in body for w in _WILDCARDS)
    if body.endswith("/"):
        body += "**"
        literal = False

    out: list[str] = []
    i = 0
    while i < len(body):
        if body.startswith("**/", i):
            out.append("(?:.*/)?")
            i += 3
        elif body.startswith("**", i):
            out.append(".*")
            i += 2
        elif body[i] == "*":
            out.append("[^/]*")
            i += 1
        elif body[i] == "?":
            out.append("[^/]")
            i += 1
        else:
            out.append(re.escape(body[i]))
            i += 1
    regex = "".join(out)
    if literal:
        regex += "(?:/.*)?"
    return re.compile(r"\A" + regex + r"\Z")


def matches(pattern: str, path: str) -> bool:
    return compile_pattern(pattern).match(path) is not None


def matches_any(patterns: Iterable[str], path: str) -> bool:
    return any(matches(p, path) for p in patterns)
