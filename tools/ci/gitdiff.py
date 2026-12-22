# SPDX-License-Identifier: AGPL-3.0-only
"""Changed files between two commits, as reported by ``git diff --name-status``."""

from __future__ import annotations

import subprocess
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Change:
    status: str  # A, M, D, T, R or C (first letter of git's status)
    path: str  # the path after the change
    old_path: str | None = None  # the path before a rename or copy

    @property
    def paths(self) -> tuple[str, ...]:
        """Every path this change touches: a rename touches both of its paths."""
        if self.old_path and self.old_path != self.path:
            return (self.old_path, self.path)
        return (self.path,)

    @property
    def exists_after(self) -> bool:
        return self.status != "D"


def parse_name_status_z(output: str) -> list[Change]:
    """Parse ``git diff --name-status -z`` output."""
    fields = output.split("\0")
    if fields and fields[-1] == "":
        fields.pop()
    changes: list[Change] = []
    i = 0
    while i < len(fields):
        status = fields[i][:1]
        if status in ("R", "C"):
            changes.append(Change(status, fields[i + 2], fields[i + 1]))
            i += 3
        else:
            changes.append(Change(status, fields[i + 1]))
            i += 2
    return changes


def diff(base: str, head: str, repo: Path | None = None) -> list[Change]:
    """Changes from the merge base of ``base`` and ``head`` to ``head``."""
    out = subprocess.run(
        ["git", "diff", "--name-status", "-z", "-M", f"{base}...{head}"],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return parse_name_status_z(out)


def is_ancestor(commit: str, head: str, repo: Path | None = None) -> bool:
    """Whether ``head`` contains ``commit``. A commit this clone does not know is not contained."""
    result = subprocess.run(
        ["git", "merge-base", "--is-ancestor", commit, head], cwd=repo, capture_output=True
    )
    return result.returncode == 0


def read_file_at(rev: str, path: str, repo: Path | None = None) -> str | None:
    """Content of ``path`` at ``rev``, or None when it does not exist there."""
    result = subprocess.run(
        ["git", "show", f"{rev}:{path}"],
        cwd=repo,
        capture_output=True,
        text=True,
    )
    return result.stdout if result.returncode == 0 else None
