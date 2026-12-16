#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Checks of the requirements trace table in docs/trace/ (format: docs/trace/README.md).

    trace_table.py validate             format, IDs, scopes, owners and test references
    trace_table.py report [--wp wpN]    first-release rows per lead work package
    trace_table.py report --gate g1|g3  fail if a first-release row is not ready for the gate

G1: every first-release row names its tests; planned ones (PLANNED prefix) count.
G3: every first-release row points at tests or acceptance records, none only planned.
"""

from __future__ import annotations

import argparse
import re
import sys
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TRACE_DIR = ROOT / "docs" / "trace"

HEADER = ("编号", "需求", "范围", "负责", "测试或验收记录")
SCOPES = ("首版", "后续", "说明", "待确认", "已删除")
FIRST_RELEASE = "首版"
NO_OWNER = "-"
PLANNED = "计划"
WORK_PACKAGES = tuple(f"wp{n}" for n in range(11))

FILE_RE = re.compile(r"\A(\d{2})-[a-z0-9]+(?:-[a-z0-9]+)*\.md\Z")
TITLE_RE = re.compile(r"\A# (\d{2}) \S")
ID_RE = re.compile(r"\AR(\d{2})-(\d{2,3})\Z")
# `path`, `path::test_name` or `path#anchor`; only tokens with a slash are paths.
CODE_RE = re.compile(r"`([^`]+)`")


@dataclass(frozen=True)
class Row:
    file: str
    line: int
    id: str
    requirement: str
    scope: str
    owners: tuple[str, ...]
    tests: str

    @property
    def lead(self) -> str | None:
        return self.owners[0] if self.owners else None


def split_row(line: str) -> list[str] | None:
    """Cells of a Markdown table row; ``\\|`` and ``\\\\`` are escapes inside a cell."""
    if not (line.startswith("|") and line.rstrip().endswith("|")):
        return None
    cells: list[str] = []
    current: list[str] = []
    i, body = 0, line.rstrip()[1:-1]
    while i < len(body):
        ch = body[i]
        if ch == "\\" and i + 1 < len(body):
            current.append(body[i + 1])
            i += 2
            continue
        if ch == "|":
            cells.append("".join(current).strip())
            current = []
        else:
            current.append(ch)
        i += 1
    cells.append("".join(current).strip())
    return cells


def referenced_paths(tests: str) -> list[str]:
    paths = []
    for token in CODE_RE.findall(tests):
        token = token.split("::", 1)[0].split("#", 1)[0].strip()
        if "/" in token and " " not in token:
            paths.append(token)
    return paths


def parse_file(path: Path, root: Path, errors: list[str]) -> list[Row]:
    name = path.name
    match = FILE_RE.match(name)
    if not match:
        errors.append(f"{name}: file names are NN-slug.md (lowercase ASCII)")
        return []
    section = match.group(1)
    lines = path.read_text(encoding="utf-8").splitlines()
    title = TITLE_RE.match(lines[0]) if lines else None
    if not title or title.group(1) != section:
        errors.append(f"{name}:1: the first line is '# {section} <section title>'")

    try:
        start = next(i for i, line in enumerate(lines) if split_row(line) is not None)
    except StopIteration:
        errors.append(f"{name}: no table")
        return []
    if tuple(split_row(lines[start]) or ()) != HEADER:
        errors.append(f"{name}:{start + 1}: the header is | {' | '.join(HEADER)} |")
        return []
    if start + 1 >= len(lines) or split_row(lines[start + 1]) != ["---"] * len(HEADER):
        errors.append(f"{name}:{start + 2}: the delimiter row is | --- | --- | --- | --- | --- |")
        return []

    rows: list[Row] = []
    previous = 0
    end = start + 2
    for end in range(start + 2, len(lines)):
        line = lines[end]
        where = f"{name}:{end + 1}"
        cells = split_row(line)
        if cells is None:
            break
        if len(cells) != len(HEADER):
            errors.append(f"{where}: {len(cells)} cells, expected {len(HEADER)}")
            continue
        rid, requirement, scope, owners_cell, tests = cells
        id_match = ID_RE.match(rid)
        if not id_match:
            errors.append(f"{where}: bad ID {rid!r}, expected R{section}-NN")
            continue
        if id_match.group(1) != section:
            errors.append(f"{where}: {rid} belongs in the file of section {id_match.group(1)}")
        number = int(id_match.group(2))
        if number <= previous:
            errors.append(f"{where}: {rid} is not after the previous row")
        previous = max(previous, number)
        if not requirement:
            errors.append(f"{where}: {rid} has no requirement text")
        if scope not in SCOPES:
            errors.append(f"{where}: {rid} scope {scope!r} is not one of {', '.join(SCOPES)}")
        if owners_cell == NO_OWNER:
            owners: tuple[str, ...] = ()
        else:
            owners = tuple(o.strip() for o in owners_cell.split(","))
            bad = [o for o in owners if o not in WORK_PACKAGES]
            if bad:
                errors.append(f"{where}: {rid} owners {bad} are not wp0 to wp10 or '-'")
            if len(set(owners)) != len(owners):
                errors.append(f"{where}: {rid} lists an owner twice")
        if scope == FIRST_RELEASE and not owners:
            errors.append(f"{where}: {rid} is first release but has no owner")
        if scope in ("说明", "已删除"):
            if owners:
                errors.append(f"{where}: {rid} is {scope}: owner must be '-'")
            if tests:
                errors.append(f"{where}: {rid} is {scope}: no tests")
        for ref in referenced_paths(tests):
            if not (root / ref).exists():
                errors.append(f"{where}: {rid} refers to {ref}, which does not exist")
        rows.append(Row(name, end + 1, rid, requirement, scope, owners, tests))
    else:
        end = len(lines)
    if any(split_row(line) is not None for line in lines[end:]):
        errors.append(f"{name}: one table per file")
    return rows


def load(trace_dir: Path = TRACE_DIR, root: Path = ROOT) -> tuple[list[Row], list[str]]:
    errors: list[str] = []
    rows: list[Row] = []
    files = sorted(p for p in trace_dir.glob("*.md") if p.name != "README.md")
    if not files:
        errors.append(f"{trace_dir}: no table files")
    sections = Counter(p.name[:2] for p in files)
    for section, count in sections.items():
        if count > 1:
            errors.append(f"section {section} has {count} files")
    for path in files:
        rows.extend(parse_file(path, root, errors))
    seen = Counter(r.id for r in rows)
    errors.extend(f"{rid} appears {n} times" for rid, n in seen.items() if n > 1)
    return rows, errors


def gate_failures(rows: list[Row], gate: str) -> list[Row]:
    first = [r for r in rows if r.scope == FIRST_RELEASE]
    if gate == "g1":
        return [r for r in first if not r.tests]
    if gate == "g3":
        return [r for r in first if not r.tests or r.tests.startswith(PLANNED)]
    raise ValueError(gate)


def report(rows: list[Row], wp: str | None) -> str:
    first = [r for r in rows if r.scope == FIRST_RELEASE]
    out = ["lead   first-release  with tests  planned only  empty"]
    for pkg in WORK_PACKAGES:
        mine = [r for r in first if r.lead == pkg]
        if not mine:
            continue
        planned = sum(1 for r in mine if r.tests.startswith(PLANNED))
        empty = sum(1 for r in mine if not r.tests)
        done = len(mine) - planned - empty
        out.append(f"{pkg:6} {len(mine):13}  {done:10}  {planned:12}  {empty:5}")
    scopes = Counter(r.scope for r in rows)
    out.append("rows: " + ", ".join(f"{s} {scopes[s]}" for s in SCOPES if scopes[s]))
    if wp:
        out.append("")
        for r in rows:
            if wp in r.owners:
                role = "lead" if r.lead == wp else "with"
                out.append(f"{r.id} {r.scope} {role} {r.tests or '(no tests yet)'}")
    return "\n".join(out)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("validate", help="check the format of the tables")
    rep = sub.add_parser("report", help="first-release rows per lead work package")
    rep.add_argument("--wp", choices=WORK_PACKAGES, help="also list the rows of one package")
    rep.add_argument("--gate", choices=("g1", "g3"), help="fail on rows not ready for the gate")
    args = parser.parse_args(argv)

    rows, errors = load()
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    if errors:
        return 1
    if args.command == "validate":
        print(f"trace table: {len(rows)} rows, valid")
        return 0
    print(report(rows, args.wp))
    if args.gate:
        failing = gate_failures(rows, args.gate)
        for r in failing:
            print(f"not ready for {args.gate.upper()}: {r.id} ({r.lead}) {r.file}:{r.line}")
        if failing:
            return 1
        print(f"all first-release rows are ready for {args.gate.upper()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
