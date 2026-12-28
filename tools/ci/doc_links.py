#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Check that what the documents of the repository point to is there.

    doc_links.py            every Markdown file
    doc_links.py PATH...    the given files

A link to a file or a directory needs one that exists, and a link to a heading
needs a heading of that name, as GitHub makes it from the text. What is written
as code is no link. Links to other websites are not looked at: a website can be
away for a while, or refuse a machine, and then nothing is wrong here.

A test that is named as `tests/auth/test_logins.py::test_grants_are_per_account`
has to be there as well. The trace table and the threat models name the tests that
hold what they promise, and one that is called something else now would leave the
promise without a proof, or look like it. The end of the path is enough. What only
tells of the past (docs/status/, docs/verification/) may name tests that are gone.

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
TELLS_OF_THE_PAST = ("docs/status/", "docs/verification/")

FENCE_RE = re.compile(r"\s*(?:[-*+]\s+|\d+\.\s+)?(`{3,}|~{3,})")
CODE_RE = re.compile(r"(?<!`)(`+)(?!`).+?(?<!`)\1(?!`)")
HEADING_RE = re.compile(r" {0,3}#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*")
# The target of [text](target), with at most one pair of parentheses in it.
LINK_RE = re.compile(r"\]\(((?:[^()\s]|\([^()\s]*\))+)\)")
TEXT_OF_LINK_RE = re.compile(r"!?\[([^\]]*)\]\([^)]*\)")
SCHEME_RE = re.compile(r"[A-Za-z][A-Za-z0-9+.-]*:")
# The path, or the end of it, maybe a module or a class, and the name of the test.
TEST_RE = re.compile(r"`([\w./-]+\.(?:py|rs))::(?:\w+::)*(\w+)(?:\(\))?`", re.ASCII)
FUNCTION_RE = re.compile(r"\b(?:def|fn)\s+(\w+)", re.ASCII)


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


def files(root: Path, *patterns: str) -> list[str]:
    """The files of the repository, also those that are not committed yet."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *patterns],
        cwd=root, check=True, capture_output=True, text=True,
    ).stdout.split("\0")
    return sorted({path for path in listed if path and (root / path).is_file()})


def check_tests(paths: list[str], root: Path = REPO_ROOT) -> list[tuple[str, int, str]]:
    """The tests that a document names and that are not there: as above."""
    wrong: list[tuple[str, int, str]] = []
    sources = files(root, "*.py", "*.rs")
    functions: dict[str, set[str]] = {}
    for path in paths:
        if path.startswith(TELLS_OF_THE_PAST):
            continue
        for number, line in prose((root / path).read_text(encoding="utf-8")):
            for test in TEST_RE.finditer(line):
                places = [source for source in sources if f"/{source}".endswith(f"/{test[1]}")]
                for source in places:
                    if source not in functions:
                        functions[source] = set(FUNCTION_RE.findall((root / source).read_text(encoding="utf-8")))
                if not places:
                    wrong.append((path, number, f"{test[1]}: there is no such file"))
                elif not any(test[2] in functions[source] for source in places):
                    wrong.append((path, number, f"{test[1]}: the file has no test {test[2]}"))
    return wrong


def documents() -> list[str]:
    return [path for path in files(REPO_ROOT, "*.md") if not path.startswith(LINKS_TO_A_WEBSITE)]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("paths", nargs="*")
    paths = parser.parse_args(argv).paths or documents()

    wrong = sorted(check(paths) + check_tests(paths))
    for path, number, what in wrong:
        print(f"::error file={path},line={number}::{what}")
    print(f"links and names of tests: checked {len(paths)} document(s), {len(wrong)} wrong")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
