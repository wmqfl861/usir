#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Check that GitHub shows the whole of the tables in the repository's documents.

    doc_tables.py            every Markdown file
    doc_tables.py PATH...    the given files

An empty line ends a table: a row after it is shown as text with bars in it. Of
a row with more cells than the table has columns the last ones are not shown at
all, and mostly it has them only because of a bar in the text. That one has to
be written as \\|, in code as well.

It looks at the same documents as doc_links.py.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

from doc_links import REPO_ROOT, documents, prose

ROW_RE = re.compile(r"\s*\|")
UNDER_THE_HEAD_RE = re.compile(r"\s*\|(?:\s*:?-+:?\s*\|)+\s*")
ESCAPED_RE = re.compile(r"\\.")


def cells(row: str) -> int:
    """How many cells GitHub finds in a row. The bar at its end may be missing."""
    return ESCAPED_RE.sub("", row).strip().removeprefix("|").removesuffix("|").count("|") + 1


def check(paths: list[str], root: Path = REPO_ROOT) -> list[tuple[str, int, str]]:
    """The rows of which GitHub does not show everything: the document, the line and what is wrong."""
    wrong: list[tuple[str, int, str]] = []
    for path in paths:
        lines = dict(prose((root / path).read_text(encoding="utf-8")))
        columns = 0
        for number, line in lines.items():
            if not ROW_RE.match(line):
                continue
            if not ROW_RE.match(lines.get(number - 1, "")):
                columns = cells(line)
                below = lines.get(number + 1, "")
                if not UNDER_THE_HEAD_RE.fullmatch(below) or cells(below) != columns:
                    columns = 0
                    wrong.append((path, number, "this row is in no table; the one above ends at the first empty line"))
            elif columns and cells(line) > columns:
                extra = cells(line) - columns
                wrong.append((path, number, f"the last {extra} cell(s) are not shown; a bar in the text is written \\|"))
    return wrong


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("paths", nargs="*")
    paths = parser.parse_args(argv).paths or documents()

    wrong = check(paths)
    for path, number, what in wrong:
        print(f"::error file={path},line={number}::{what}")
    print(f"tables: checked {len(paths)} document(s), {len(wrong)} row(s) wrong")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
