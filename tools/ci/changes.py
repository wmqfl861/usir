#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Decide which pipelines a change triggers, from tools/ci/pipelines.yaml.

    changes.py --base SHA --head SHA   pipelines for the files changed since the merge base
    changes.py --paths FILE            pipelines for the paths listed in FILE ('-': stdin)
    changes.py --all                   every pipeline

``--list`` prints the selected pipelines one per line instead (tools/check.sh).

Writes ``<pipeline>=true|false`` lines and ``pipelines=<json list>`` to
$GITHUB_OUTPUT when it is set, and a readable list to stdout.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from dataclasses import dataclass
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent))

import gitdiff  # noqa: E402
import pathmatch  # noqa: E402

CONFIG = Path(__file__).resolve().parent / "pipelines.yaml"


@dataclass(frozen=True)
class PipelineConfig:
    all_patterns: tuple[str, ...]
    pipelines: dict[str, tuple[str, ...]]


def load_config(path: Path = CONFIG) -> PipelineConfig:
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or data.get("version") != 1:
        raise ValueError(f"{path}: expected a mapping with 'version: 1'")
    pipelines = {name: tuple(patterns) for name, patterns in data["pipelines"].items()}
    all_patterns = tuple(data.get("all") or ())
    for pattern in all_patterns + tuple(p for ps in pipelines.values() for p in ps):
        pathmatch.compile_pattern(pattern)
    return PipelineConfig(all_patterns=all_patterns, pipelines=pipelines)


def select(config: PipelineConfig, paths: list[str]) -> list[str]:
    if any(pathmatch.matches_any(config.all_patterns, p) for p in paths):
        return list(config.pipelines)
    return [
        name
        for name, patterns in config.pipelines.items()
        if any(pathmatch.matches_any(patterns, p) for p in paths)
    ]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base")
    parser.add_argument("--head")
    parser.add_argument("--all", action="store_true")
    parser.add_argument("--paths", metavar="FILE", help="changed paths, one per line ('-': stdin)")
    parser.add_argument("--list", action="store_true", help="print one pipeline per line")
    args = parser.parse_args(argv)

    config = load_config()
    if args.all:
        selected = list(config.pipelines)
    elif args.base and args.head:
        paths = [p for change in gitdiff.diff(args.base, args.head) for p in change.paths]
        selected = select(config, paths)
    elif args.paths:
        source = sys.stdin if args.paths == "-" else open(args.paths, encoding="utf-8")
        with source:
            paths = [line.strip() for line in source if line.strip()]
        selected = select(config, paths)
    else:
        parser.error("give --base and --head, --paths, or --all")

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
