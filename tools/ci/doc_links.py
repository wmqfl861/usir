#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Check that the links between the documents of the repository lead somewhere.

    doc_links.py            every Markdown file
    doc_links.py PATH...    the given files

A link to a file or a directory needs one that exists, and a link to a heading
needs a heading of that name, as GitHub makes it from the text. What is written
as code is no link. Links to other websites are not looked at: a website can be
away for a while, or refuse a machine, and then nothing is wrong here.

The pages of the website (web/site/content/) link to the addresses of the
website; its own tests look at those.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import unicodedata
from collections.abc import Iterator
from pathlib import Path
from urllib.parse import unquote

REPO_ROOT = Path(__file__).resolve().parents[2]
LINKS_TO_A_WEBSITE = "web/site/content/"

FENCE_RE = re.compile(r"\s*(?:[-*+]\s+|\d+\.\s+)?(`{3,}|~{3,})")
CODE_RE = re.compile(r"(?<!`)(`+)(?!`).+?(?<!`)\1(?!`)")
HEADING_RE = re.compile(r" {0,3}#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*")
# The target of [text](target), with at most one pair of parentheses in it.
LINK_RE = re.compile(r"\]\(((?:[^()\s]|\([^()\s]*\))+)\)")
TEXT_OF_LINK_RE = re.compile(r"!?\[([^\]]*)\]\([^)]*\)")
SCHEME_RE = re.compile(r"[A-Za-z][A-Za-z0-9+.-]*:")


def prose(text: str) -> Iterator[tuple[int, str]]:
    """The lines outside of code blocks, with their numbers."""
    fence = ""
    for number, line in enumerate(text.splitlines(), start=1):
        mark = FENCE_RE.match(line)
        if fence:
            if mark and mark[1].startswith(fence):
                fence = ""
        elif mark:
            fence = mark[1]
        else:
            yield number, line


def name_of(heading: str) -> str:
    """What GitHub calls a heading: its text in small letters without punctuation,
    a hyphen for each space."""
    text = TEXT_OF_LINK_RE.sub(r"\1", heading).lower()
    kinds = {"Lu", "Ll", "Lt", "Lm", "Lo", "Mn", "Mc", "Me", "Nd", "Nl", "Pc"}
    return "".join(c for c in text if c in "- " or unicodedata.category(c) in kinds).replace(" ", "-")


def headings(text: str) -> set[str]:
    names: set[str] = set()
    seen: dict[str, int] = {}
    for _, line in prose(text):
        if heading := HEADING_RE.fullmatch(line):
            name = name_of(heading[1])
            again = seen.get(name, 0)
            seen[name] = again + 1
            names.add(f"{name}-{again}" if again else name)
    return names


def links(text: str) -> Iterator[tuple[int, str]]:
    """Where the links of a document lead, with the numbers of their lines."""
    for number, line in prose(text):
        for link in LINK_RE.finditer(CODE_RE.sub("", line)):
            yield number, link[1]


def check(paths: list[str], root: Path = REPO_ROOT) -> list[tuple[str, int, str]]:
    """The links that lead nowhere: the document, the line and what is wrong."""
    wrong: list[tuple[str, int, str]] = []
    known: dict[Path, set[str]] = {}
    for path in paths:
        document = root / path
        for number, link in links(document.read_text(encoding="utf-8")):
            if SCHEME_RE.match(link):
                continue
            place, _, heading = link.partition("#")
            # GitHub takes a leading slash for the top of the repository.
            start = root if place.startswith("/") else document.parent
            target = (start / unquote(place).lstrip("/")).resolve() if place else document
            if not target.exists():
                wrong.append((path, number, f"{link}: there is no such file"))
            elif heading and target.suffix == ".md":
                if target not in known:
                    known[target] = headings(target.read_text(encoding="utf-8"))
                if unquote(heading) not in known[target]:
                    wrong.append((path, number, f"{link}: the file has no such heading"))
    return wrong


def documents() -> list[str]:
    """Every Markdown file, also one that is not committed yet."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.md"],
        cwd=REPO_ROOT, check=True, capture_output=True, text=True,
    ).stdout.split("\0")
    return sorted(
        {path for path in listed if path and not path.startswith(LINKS_TO_A_WEBSITE) and (REPO_ROOT / path).is_file()}
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("paths", nargs="*")
    paths = parser.parse_args(argv).paths or documents()

    wrong = check(paths)
    for path, number, what in wrong:
        print(f"::error file={path},line={number}::{what}")
    print(f"links: checked {len(paths)} document(s), {len(wrong)} wrong")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
