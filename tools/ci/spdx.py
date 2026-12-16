#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Check that source files carry an SPDX license identifier near the top.

    spdx.py --base SHA --head SHA   check the files added or changed since the merge base
    spdx.py PATH...                 check the given files

Our own files use ``AGPL-3.0-only``. A file with another identifier (for
example vendored third-party code) passes with a warning, so a reviewer sees it.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import gitdiff  # noqa: E402

REPO_ROOT = Path(__file__).resolve().parents[2]
EXPECTED = "AGPL-3.0-only"
HEADER_LINES = 10
SPDX_RE = re.compile(r"SPDX-License-Identifier:\s*(?P<id>[^\s*]+(?: (?:OR|AND|WITH) [^\s*]+)*)")

# Files that can carry a comment and therefore must carry the identifier.
SOURCE_SUFFIXES = {
    ".py", ".rs", ".dart", ".ts", ".tsx", ".js", ".mjs", ".cjs", ".kt", ".kts",
    ".swift", ".m", ".h", ".c", ".sh", ".yml", ".yaml", ".toml", ".proto", ".sql",
    ".gradle", ".css", ".scss", ".html", ".vue",
}
SOURCE_NAMES = {"Dockerfile", "Caddyfile", "Makefile", "log.config"}


def needs_identifier(path: str) -> bool:
    p = Path(path)
    return p.suffix in SOURCE_SUFFIXES or p.name in SOURCE_NAMES


def identifier_of(text: str) -> str | None:
    for line in text.splitlines()[:HEADER_LINES]:
        match = SPDX_RE.search(line)
        if match:
            return match.group("id")
    return None


def check(paths: list[str], root: Path = REPO_ROOT) -> tuple[list[str], list[tuple[str, str]]]:
    """Returns (files missing an identifier, files with a different identifier)."""
    missing: list[str] = []
    other: list[tuple[str, str]] = []
    for path in paths:
        if not needs_identifier(path):
            continue
        file = root / path
        if not file.is_file():
            continue
        ident = identifier_of(file.read_text(encoding="utf-8", errors="replace"))
        if ident is None:
            missing.append(path)
        elif ident != EXPECTED:
            other.append((path, ident))
    return missing, other


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base")
    parser.add_argument("--head")
    parser.add_argument("paths", nargs="*")
    args = parser.parse_args(argv)

    if args.base and args.head:
        paths = [c.path for c in gitdiff.diff(args.base, args.head) if c.exists_after]
    else:
        paths = args.paths

    missing, other = check(paths)
    for path, ident in other:
        print(f"::warning file={path}::SPDX identifier is {ident}, not {EXPECTED}")
    for path in missing:
        print(f"::error file={path}::missing 'SPDX-License-Identifier: {EXPECTED}' in the first {HEADER_LINES} lines")
    checked = sum(1 for p in paths if needs_identifier(p))
    print(f"SPDX: checked {checked} file(s), {len(missing)} missing")
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
