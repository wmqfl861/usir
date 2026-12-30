#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Ownership rules of the repository (OWNERS.yaml) and the PR ownership check.

Subcommands::

    owners.py validate [OWNERS.yaml]           check the file itself
    owners.py who PATH...                      print who is responsible for paths
    owners.py check --base SHA --head SHA --pr-json FILE
                                               the CI check of one pull request

How a pull request is attributed to a work package, and when it needs the
``cross-wp`` label, is described in CONTRIBUTING.md and docs/adr/0001.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from collections import defaultdict
from dataclasses import dataclass, field
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))

import gitdiff  # noqa: E402
import pathmatch  # noqa: E402

REPO_ROOT = Path(__file__).resolve().parents[2]
OWNERS_FILE = "OWNERS.yaml"
SHARED = "shared"
CROSS_WP_LABEL = "cross-wp"

WP_RE = re.compile(r"^wp(10|[0-9])$")
TITLE_TYPES = (
    "feat",
    "fix",
    "docs",
    "test",
    "refactor",
    "perf",
    "style",
    "build",
    "ci",
    "chore",
    "revert",
)
TITLE_RE = re.compile(
    r"^(?P<type>" + "|".join(TITLE_TYPES) + r")\((?P<scope>[^()]+)\)!?: (?P<subject>\S.*)$"
)
BRANCH_RE = re.compile(r"^wp(?P<n>10|[0-9])/\S+$")


class OwnersError(Exception):
    """OWNERS.yaml or the pull request metadata is malformed."""


@dataclass(frozen=True)
class Rule:
    pattern: str
    owner: str
    note: str | None = None
    # Users of a contract file, notified when it changes (contracts.py notify).
    consumers: tuple[str, ...] = ()


@dataclass
class Owners:
    rules: list[Rule]
    caretakers: dict[str, str] = field(default_factory=dict)

    def rule_for(self, path: str) -> Rule:
        """The last rule whose pattern matches ``path`` (same as GitHub CODEOWNERS)."""
        for rule in reversed(self.rules):
            if pathmatch.matches(rule.pattern, path):
                return rule
        raise OwnersError(f"no rule matches {path!r}; the first rule must be '**'")

    def owner_of(self, path: str) -> str:
        return self.rule_for(path).owner

    def responsible_for(self, path: str) -> str:
        """The owner, or its caretaker while the owner's work package has not started."""
        owner = self.owner_of(path)
        return self.caretakers.get(owner, owner)

    def consumers_of(self, path: str) -> tuple[str, ...]:
        """Consumers listed on the rule that decides the owner of ``path``."""
        return self.rule_for(path).consumers

    def may_change(self, wp: str, path: str) -> bool:
        owner = self.owner_of(path)
        return owner in (SHARED, wp) or self.caretakers.get(owner) == wp


def parse_owners(text: str, source: str = OWNERS_FILE) -> Owners:
    data = yaml.safe_load(text)
    if not isinstance(data, dict) or data.get("version") != 1:
        raise OwnersError(f"{source}: expected a mapping with 'version: 1'")
    unknown = set(data) - {"version", "caretakers", "paths"}
    if unknown:
        raise OwnersError(f"{source}: unknown top-level keys {sorted(unknown)}")

    caretakers = data.get("caretakers") or {}
    if not isinstance(caretakers, dict):
        raise OwnersError(f"{source}: 'caretakers' must be a mapping")
    for wp, keeper in caretakers.items():
        if not WP_RE.match(str(wp)) or not WP_RE.match(str(keeper)):
            raise OwnersError(f"{source}: caretaker entry {wp}: {keeper} must map wpN to wpM")
        if keeper in caretakers:
            raise OwnersError(f"{source}: caretaker {keeper} has a caretaker itself")
        if wp == keeper:
            raise OwnersError(f"{source}: {wp} cannot be its own caretaker")

    entries = data.get("paths")
    if not isinstance(entries, list) or not entries:
        raise OwnersError(f"{source}: 'paths' must be a non-empty list")
    rules: list[Rule] = []
    seen: set[str] = set()
    for index, entry in enumerate(entries):
        where = f"{source}: paths[{index}]"
        if not isinstance(entry, dict) or not {"pattern", "owner"} <= set(entry) <= {
            "pattern",
            "owner",
            "note",
            "consumers",
        }:
            raise OwnersError(
                f"{where}: needs 'pattern' and 'owner', optionally 'note' and 'consumers'"
            )
        pattern, owner = entry["pattern"], entry["owner"]
        if not isinstance(pattern, str):
            raise OwnersError(f"{where}: pattern must be a string")
        try:
            pathmatch.compile_pattern(pattern)
        except ValueError as err:
            raise OwnersError(f"{where}: {err}") from err
        if pattern in seen:
            raise OwnersError(f"{where}: duplicate pattern {pattern!r}")
        seen.add(pattern)
        if owner != SHARED and not WP_RE.match(str(owner)):
            raise OwnersError(f"{where}: owner {owner!r} must be wp0..wp10 or '{SHARED}'")
        consumers = entry.get("consumers", [])
        if not isinstance(consumers, list) or not all(
            isinstance(c, str) and WP_RE.match(c) for c in consumers
        ):
            raise OwnersError(f"{where}: consumers must be a list of wp0..wp10")
        if len(set(consumers)) != len(consumers):
            raise OwnersError(f"{where}: consumers lists a work package twice")
        if owner in consumers:
            raise OwnersError(f"{where}: the owner {owner} cannot be its own consumer")
        rules.append(
            Rule(pattern=pattern, owner=owner, note=entry.get("note"), consumers=tuple(consumers))
        )
    if rules[0].pattern != "**":
        raise OwnersError(f"{source}: the first rule must be the catch-all pattern '**'")
    return Owners(rules=rules, caretakers=dict(caretakers))


def load_owners(path: Path) -> Owners:
    return parse_owners(path.read_text(encoding="utf-8"), str(path))


def wp_from_title(title: str) -> str:
    match = TITLE_RE.match(title.strip())
    if not match:
        raise OwnersError(
            f"PR title {title!r} is not a conventional commit with a work package scope; "
            "expected e.g. 'feat(wp5): 送达确认的汇总帧' "
            f"(types: {', '.join(TITLE_TYPES)})"
        )
    scope = match.group("scope").strip()
    if not WP_RE.match(scope):
        raise OwnersError(f"PR title scope {scope!r} must be a work package: wp0 .. wp10")
    return scope


def wp_of_pull_request(title: str, branch: str) -> str:
    """The work package of a PR: the title scope, which a wpN/ branch must agree with."""
    wp = wp_from_title(title)
    match = BRANCH_RE.match(branch)
    if match and f"wp{match.group('n')}" != wp:
        raise OwnersError(f"branch {branch!r} belongs to wp{match.group('n')}, title says {wp}")
    return wp


@dataclass
class CheckResult:
    wp: str
    foreign: dict[str, list[str]]  # responsible work package -> paths
    labels: frozenset[str]

    @property
    def needs_cross_wp(self) -> bool:
        return bool(self.foreign)

    @property
    def ok(self) -> bool:
        return not self.foreign or CROSS_WP_LABEL in self.labels


def check_changes(
    owners: Owners, wp: str, changes: list[gitdiff.Change], labels: frozenset[str]
) -> CheckResult:
    foreign: dict[str, list[str]] = defaultdict(list)
    for change in changes:
        for path in change.paths:
            if not owners.may_change(wp, path):
                foreign[owners.responsible_for(path)].append(path)
    return CheckResult(wp=wp, foreign=dict(sorted(foreign.items())), labels=labels)


def render_summary(result: CheckResult, owners_source: str) -> str:
    lines = ["## 归属检查", "", f"PR 属于 **{result.wp}**，归属规则取自 {owners_source}。", ""]
    if not result.foreign:
        lines.append("只改了本工作包（或共用）的文件。")
        return "\n".join(lines) + "\n"
    lines.append("改到了别的工作包负责的文件：")
    lines.append("")
    lines.append("| 负责方 | 文件 |")
    lines.append("| --- | --- |")
    for owner, paths in result.foreign.items():
        for path in paths:
            lines.append(f"| {owner} | `{path}` |")
    lines.append("")
    if result.ok:
        lines.append(f"PR 已打上 `{CROSS_WP_LABEL}` 标签，上表的负责方在 PR 里写下同意以后才合并。")
    else:
        lines.append(
            f"请给 PR 打上 `{CROSS_WP_LABEL}` 标签，并在说明里写明对方是谁，对方同意以后才合并。"
            "打完标签后检查会自动重跑。"
        )
    return "\n".join(lines) + "\n"


def _write_summary(text: str) -> None:
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as fh:
            fh.write(text)


def cmd_check(args: argparse.Namespace) -> int:
    pr = json.loads(Path(args.pr_json).read_text(encoding="utf-8"))
    title, branch = pr["title"], pr["head"]["ref"]
    labels = frozenset(label["name"] for label in pr.get("labels", []))

    try:
        wp = wp_of_pull_request(title, branch)
    except OwnersError as err:
        print(f"::error title=PR 标题::{err}")
        _write_summary(f"## 归属检查\n\n{err}\n")
        return 1

    base_text = gitdiff.read_file_at(args.base, OWNERS_FILE)
    if base_text is not None:
        owners, source = parse_owners(base_text, f"{OWNERS_FILE}@base"), "目标分支上的 OWNERS.yaml"
    else:
        # Bootstrap: the base has no OWNERS.yaml yet, so use the one in the PR.
        owners, source = load_owners(REPO_ROOT / OWNERS_FILE), "本 PR 里的 OWNERS.yaml（目标分支还没有）"

    result = check_changes(owners, wp, gitdiff.diff(args.base, args.head), labels)
    summary = render_summary(result, source)
    _write_summary(summary)
    print(summary)
    if not result.ok:
        print(f"::error title=归属检查::改到了别的工作包的文件，PR 需要 {CROSS_WP_LABEL} 标签")
        return 1
    return 0


def cmd_validate(args: argparse.Namespace) -> int:
    path = Path(args.file)
    try:
        owners = load_owners(path)
    except (OwnersError, yaml.YAMLError) as err:
        print(f"::error file={path}::{err}")
        return 1
    print(f"{path}: {len(owners.rules)} rules, caretakers: {owners.caretakers or 'none'}")
    return 0


def cmd_who(args: argparse.Namespace) -> int:
    owners = load_owners(REPO_ROOT / OWNERS_FILE)
    for path in args.paths:
        rule = owners.rule_for(path)
        keeper = owners.caretakers.get(rule.owner)
        extra = f" (caretaker {keeper} until {rule.owner} starts)" if keeper else ""
        print(f"{path}: {rule.owner}{extra}  [rule {rule.pattern!r}]")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    p_check = sub.add_parser("check", help="check the files changed by a pull request")
    p_check.add_argument("--base", required=True)
    p_check.add_argument("--head", required=True)
    p_check.add_argument("--pr-json", required=True, help="pull request as returned by the API")
    p_check.set_defaults(func=cmd_check)

    p_validate = sub.add_parser("validate", help="validate OWNERS.yaml")
    p_validate.add_argument("file", nargs="?", default=str(REPO_ROOT / OWNERS_FILE))
    p_validate.set_defaults(func=cmd_validate)

    p_who = sub.add_parser("who", help="show who is responsible for paths")
    p_who.add_argument("paths", nargs="+")
    p_who.set_defaults(func=cmd_who)

    args = parser.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
