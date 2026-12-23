#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Check that every architecture decision record has a number of its own.

    adr_numbers.py            the file names, their numbers and their headings
    adr_numbers.py --index    also compare the index in docs/adr/README.md

Two open pull requests can take the same number without seeing each other. CI
checks each of them merged into main, so the one that is merged later fails here
and takes the next free number (docs/adr/README.md).

The index belongs to the integration on-call, who updates it after a record is
merged or changes its status. So it may be behind, and CI does not compare it.
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
ADR_DIR = REPO_ROOT / "docs" / "adr"
NOT_RECORDS = {"README.md", "0000-template.md"}

NAME_RE = re.compile(r"(\d{4})-[a-z0-9]+(?:-[a-z0-9]+)*\.md")
HEADING_RE = re.compile(r"^# (\d{4}) (.+)$", re.MULTILINE)
STATUS_RE = re.compile(r"^- 状态：(.+)$", re.MULTILINE)
# | [0001](0001-name.md) | title | status |, or | 0002 | title | 占号 |
ROW_RE = re.compile(r"^\| (?:\[(\d{4})\]\(([^)]+)\)|(\d{4})) \| (.+) \| ([^|]+) \|$", re.MULTILINE)
RESERVED = "占号"


@dataclass(frozen=True)
class Record:
    file: str
    number: str
    title: str
    status: str


def read_records(adr_dir: Path = ADR_DIR) -> tuple[list[Record], list[str]]:
    """The records, and what is wrong with their names, headings and numbers."""
    records: list[Record] = []
    errors: list[str] = []
    for path in sorted(adr_dir.glob("*.md")):
        if path.name in NOT_RECORDS:
            continue
        name = NAME_RE.fullmatch(path.name)
        if not name:
            errors.append(f"{path.name}: the name must be four digits and English words joined by hyphens")
            continue
        text = path.read_text(encoding="utf-8")
        heading, status = HEADING_RE.search(text), STATUS_RE.search(text)
        if not heading or not status:
            errors.append(f"{path.name}: no heading '# {name[1]} …' or no line '- 状态：…' (0000-template.md)")
            continue
        if heading[1] != name[1]:
            errors.append(f"{path.name}: the heading has the number {heading[1]}")
        # "已采纳（第 3 条改由 0016 决定）" is 已采纳 in the index.
        records.append(Record(path.name, name[1], heading[2].strip(), status[1].split("（")[0].strip()))

    by_number: dict[str, list[str]] = {}
    for record in records:
        by_number.setdefault(record.number, []).append(record.file)
    for number, files in by_number.items():
        if len(files) > 1:
            errors.append(
                f"{number} is taken more than once ({', '.join(files)}): the record that is merged later "
                "takes the next free number, in the file name, the heading and wherever it is mentioned"
            )
    return records, errors


def index_differences(records: list[Record], index: str) -> list[str]:
    """What the integration on-call has to change in the index."""
    differences: list[str] = []
    rows: dict[str, tuple[str | None, str, str]] = {}
    for match in ROW_RE.finditer(index):
        number = match[1] or match[3]
        if number in rows:
            differences.append(f"{number} has two rows")
        rows[number] = (match[2], match[4].strip(), match[5].strip())
    if list(rows) != sorted(rows):
        differences.append("the rows are not in the order of their numbers")

    for record in records:
        if record.number not in rows:
            differences.append(f"{record.file} has no row")
            continue
        file, title, status = rows.pop(record.number)
        for what, here, there in (
            ("link", file, record.file),
            ("title", title, record.title),
            ("status", status, record.status),
        ):
            if here != there:
                differences.append(f"{record.number}: the {what} is {here!r}, in the record {there!r}")
    for number, (file, _, status) in rows.items():
        if file or status != RESERVED:
            differences.append(f"{number}: there is no such record, and it is not {RESERVED}")
    return differences


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--index", action="store_true", help="also compare the index in docs/adr/README.md")
    args = parser.parse_args(argv)

    records, errors = read_records()
    if args.index:
        errors += [f"README.md: {d}" for d in index_differences(records, (ADR_DIR / "README.md").read_text("utf-8"))]
    for error in errors:
        print(f"error: docs/adr/{error}", file=sys.stderr)
    if not errors:
        print(f"docs/adr: {len(records)} records, every number once")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
