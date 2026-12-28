#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Decide which pipelines a change triggers, from tools/ci/pipelines.yaml.

    changes.py --base SHA --head SHA   pipelines for the files changed since the merge base
    changes.py --green FILE --head SHA pipelines for the files changed since the last green commit
    changes.py --paths FILE            pipelines for the paths listed in FILE ('-': stdin)
    changes.py --all                   every pipeline

``--green`` is for pushes to main: FILE lists the commits of main whose run passed, newest
first. GitHub lets one run wait for the one in progress and drops the others, so when PRs
are merged in quick succession some commits never get a run of their own; the next one has
to cover them. Without a green commit in the history of SHA every pipeline runs.

``--list`` prints the selected pipelines one per line instead (tools/check.sh).

Writes ``<pipeline>=true|false`` lines and ``pipelines=<json list>`` to
$GITHUB_OUTPUT when it is set, and a readable list to stdout.
"""

from __future__ import annotations

import argparse
import json
import os
import posixpath
import re
import sys
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))

import gitdiff  # noqa: E402
import pathmatch  # noqa: E402

CONFIG = Path(__file__).resolve().parent / "pipelines.yaml"
REPO_ROOT = CONFIG.parents[2]


@dataclass(frozen=True)
class PipelineConfig:
    all_patterns: tuple[str, ...]
    pipelines: dict[str, tuple[str, ...]]


def load_config(path: Path = CONFIG) -> PipelineConfig:
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or data.get("version") != 1:
        raise ValueError(f"{path}: expected a mapping with 'version: 1'")
    pipelines = {name: tuple(_patterns(entries)) for name, entries in data["pipelines"].items()}
    all_patterns = tuple(data.get("all") or ())
    for pattern in all_patterns + tuple(p for ps in pipelines.values() for p in ps):
        pathmatch.compile_pattern(pattern)
    return PipelineConfig(all_patterns=all_patterns, pipelines=pipelines)


def _patterns(entries: Iterable[str | dict[str, str]]) -> Iterator[str]:
    for entry in entries:
        if isinstance(entry, dict):
            yield from follow(entry["follow"])
        else:
            yield entry


def follow(start: str, root: Path = REPO_ROOT) -> list[str]:
    """``start``, the end-to-end tests that it runs, and file by file what these run and import:
    a script by its path or beside it, one of the app's integration tests, a helper in Dart or
    Python. A name in a comment does not count, nor do the app's pages, which are imported as
    a package. A file that is named and is not there counts: its removal broke something."""
    if not (root / start).is_file():
        raise ValueError(f"{start}: no such file")
    found: list[str] = []
    left = [start]
    while left:
        path = left.pop()
        if path in found:
            continue
        found.append(path)
        if not (root / path).is_file():
            continue
        lines = (root / path).read_text(encoding="utf-8").splitlines()
        text = "\n".join(line for line in lines if not line.lstrip().startswith(("#", "//")))
        if path.endswith(".dart"):
            beside = re.findall(r"^(?:import|export|part) '([\w./]+)'", text, re.M)
        elif path.endswith(".py"):
            beside = [f"{name}.py" for name in re.findall(r"^(?:import|from) (\w+)", text, re.M)]
        else:
            beside = re.findall(r"[\w-]+\.(?:py|sh)\b", text)
        left += [posixpath.normpath(posixpath.join(posixpath.dirname(path), n)) for n in beside]
        left += re.findall(r"\btests/e2e/[\w/-]+\.(?:py|sh)\b", text)
        left += [f"app/{name}" for name in re.findall(r"\bintegration_test/\w+\.dart\b", text)]
    return found


def select(config: PipelineConfig, paths: list[str]) -> list[str]:
    if any(pathmatch.matches_any(config.all_patterns, p) for p in paths):
        return list(config.pipelines)
    return [
        name
        for name, patterns in config.pipelines.items()
        if any(pathmatch.matches_any(patterns, p) for p in paths)
    ]


def last_green(commits: Iterable[str], head: str, repo: Path | None = None) -> str | None:
    """The first of ``commits`` that is in the history of ``head``, ``head`` itself left out."""
    return next((c for c in commits if c != head and gitdiff.is_ancestor(c, head, repo)), None)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base")
    parser.add_argument("--head")
    parser.add_argument("--green", metavar="FILE", help="commits whose run passed, newest first")
    parser.add_argument("--all", action="store_true")
    parser.add_argument("--paths", metavar="FILE", help="changed paths, one per line ('-': stdin)")
    parser.add_argument("--list", action="store_true", help="print one pipeline per line")
    args = parser.parse_args(argv)

    config = load_config()
    base = args.base
    if args.green and args.head:
        base = last_green(Path(args.green).read_text(encoding="utf-8").split(), args.head)
        print(f"last green commit: {base or 'none, so every pipeline runs'}", file=sys.stderr)
    if args.all or (args.green and args.head and base is None):
        selected = list(config.pipelines)
    elif base and args.head:
        paths = [p for change in gitdiff.diff(base, args.head) for p in change.paths]
        selected = select(config, paths)
    elif args.paths:
        source = sys.stdin if args.paths == "-" else open(args.paths, encoding="utf-8")
        with source:
            paths = [line.strip() for line in source if line.strip()]
        selected = select(config, paths)
    else:
        parser.error("give --base and --head, --green and --head, --paths, or --all")

    lines = [f"{name}={'true' if name in selected else 'false'}" for name in config.pipelines]
    lines.append(f"pipelines={json.dumps(selected)}")
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a", encoding="utf-8") as fh:
            fh.write("\n".join(lines) + "\n")
    if args.list:
        print("\n".join(selected))
    else:
        print("pipelines to run: " + (", ".join(selected) or "none"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
