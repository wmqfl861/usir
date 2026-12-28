#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Writes app/rust_builder/NOTICES: the licences of what the app is made of besides Dart packages.

    notices.py            writes the file
    notices.py --check    says whether it is as it should be

The app's licence page shows what Flutter finds in the packages. The Rust core is one package to
Flutter (app/rust_builder), so the file NOTICES there speaks for all that goes into the core: the
crates, the C libraries that some of them bring along, and Rust's own library. The libraries of
the Android app are in it as well (gradle.yaml). The Swift packages of the iOS app are Flutter's
own and those of Dart packages.

What may be used under the Apache License stands together above one copy of it: that is all it asks
for. Everything else brings its own text. No versions are named, so the file changes when something
comes, goes or gets another licence, and not with each update.

Needs the toolchain of core/rust-toolchain.toml and nothing for Python; cargo downloads the crates
that are missing.
"""

from __future__ import annotations

import argparse
import functools
import html
import json
import re
import subprocess
import sys
from collections import defaultdict
from collections.abc import Iterable, Iterator
from pathlib import Path
from typing import Any, NamedTuple

ROOT = Path(__file__).resolve().parents[2]
CORE = ROOT / "core"
GRADLE = ROOT / "app/licenses/gradle.yaml"
#: The licences whose text not everybody puts in, as SPDX has them.
TEXTS = ROOT / "app/licenses/texts"
NOTICES = ROOT / "app/rust_builder/NOTICES"

#: What the app is built for (app/rust_builder), the simulator aside.
TARGETS = ("aarch64-apple-ios", "aarch64-linux-android", "x86_64-linux-android")
#: Flutter splits the file at these lines, and each part at its first empty line: names above it,
#: the licence below (flutter_tools, license_collector.dart).
LINE = "-" * 80

APACHE, MPL, LLVM = "Apache-2.0", "MPL-2.0", "Apache-2.0 WITH LLVM-exception"
#: Where there is a choice: the first of these, then anything else.
PREFERRED = (APACHE, "MIT", "BSD-3-Clause", "ISC", "Zlib")

#: What only the text of a licence says, however its lines are broken.
MARKS = {
    APACHE: "terms and conditions for use, reproduction, and distribution|"
    r"licensed under the apache license, version 2\.0 \(the \"license\"\)",
    "MIT": r"the above copyright notice and this permission notice( \(.*?\))? shall be included",
    "BSD-3-Clause": r"redistribution and use in source and binary forms.*neither the name",
    "BSD-2-Clause": r"redistribution and use in source and binary forms(?!.*neither the name)",
    "ISC": "provided that the above copyright notice and this permission notice appear in all copies",
    "Zlib": "this notice may not be removed or altered from any source distribution",
    MPL: r"mozilla public license,? version 2\.0 ",
    "Unicode-3.0": "unicode license v3",
    "BSL-1.0": r"boost software license - version 1\.0",
    "MIT-0": "mit no attribution",
    "0BSD": r"for any purpose with or without fee is hereby granted\.",
    "CC0-1.0": r"cc0 1\.0 universal",
    "Unlicense": "this is free and unencumbered software released into the public domain",
    LLVM: r"llvm exceptions to the apache 2\.0 license",
    "IJG": "this software is based in part on the work of the independent jpeg group",
}
#: How long the copyright line of a file can be that has nothing else besides a licence's text.
BESIDES = 200

#: The files with a licence in a crate, and those that the Apache License wants to be passed on.
FILES = re.compile(r"(licen[cs]e|copying|unlicense|notice|third[-_]?party)", re.IGNORECASE)
CODE = (".rs", ".c", ".cc", ".h", ".go", ".py", ".pl", ".S")

#: C libraries whose source is a crate of its own, which only the build of another one needs. SQLite
#: itself and LibTomCrypt, which sqlcipher-src brings but nobody builds, are in the public domain.
SOURCES = {
    "openssl-src": ("OpenSSL", APACHE, "openssl/LICENSE.txt"),
    "sqlcipher-src": ("SQLCipher", "BSD-3-Clause", "sqlcipher/LICENSE-sqlcipher"),
}
#: Not about anything in the app.
LEFT_OUT = {
    # The license of Apple's documentation, for the comments that were made of it.
    ("security-framework", "THIRD_PARTY"),
}

#: What Rust's own library has only for tests and macros, or for another system.
NOT_IN_THE_APP = {"getopts", "rustc_literal_escaper", "library/std/src/sys/sync/mutex/fuchsia.rs"}


class NoticeError(Exception):
    """Something cannot be put into the file as it is; the text says what."""


class Part(NamedTuple):
    """Something that is in the app."""

    name: str
    #: An SPDX expression, or empty when only the files say it.
    license: str
    #: The files with licences, by their path in it.
    files: dict[str, str]
    authors: str
    source: str


def ways(expression: str) -> list[frozenset[str]]:
    """The licences to keep to, one set for each choice that an SPDX expression leaves. Older
    crates write "/" for "OR"."""
    words = re.findall(r"[()/]|[^\s()/]+", expression)

    def either() -> list[frozenset[str]]:
        found = both()
        while words and words[0] in ("OR", "/"):
            words.pop(0)
            found += both()
        return found

    def both() -> list[frozenset[str]]:
        found = one()
        while words and words[0] == "AND":
            words.pop(0)
            found = [one_of | other for other in one() for one_of in found]
        return found

    def one() -> list[frozenset[str]]:
        word = words.pop(0)
        if word == "(":
            found = either()
            words.pop(0)
            return found
        if words and words[0] == "WITH":
            word = " ".join([word, words.pop(0), words.pop(0)])
        return [frozenset({word.removesuffix("+")})]

    return either()


def choice(expression: str) -> frozenset[str]:
    """The licences that we use something under."""

    def rank(way: frozenset[str]) -> list[int]:
        """The least wanted first."""
        places = [PREFERRED.index(name) if name in PREFERRED else len(PREFERRED) for name in way]
        return sorted(places, reverse=True)

    return min(ways(expression), key=rank)


def licences_in(text: str) -> frozenset[str]:
    """The licences whose text this is."""
    found = {name for name, mark in MARKS.items() if re.search(mark, plain(text))}
    return frozenset(found - {APACHE} if LLVM in found else found)


def is_just(licence: str, text: str) -> bool:
    """Whether this is the text of the licence, with a line about the copyright at most."""
    return licences_in(text) == {licence} and len(plain(text)) < len(plain(standard(licence))) + BESIDES


def plain(text: str) -> str:
    return " ".join(tidy(text).lower().split())


def tidy(text: str) -> str:
    """The text without what would confuse Flutter, or keep the same text from being recognised."""
    lines = [line.rstrip() for line in text.replace("\ufeff", "").splitlines()]
    if all(line.startswith("//") for line in lines if line):  # copied out of a source file
        lines = [line.removeprefix("//").removeprefix(" ") for line in lines]
    lines = [line[1:] if line == LINE else line for line in lines]
    return "\n".join(lines).strip("\n")


class Notices:
    """The names that each text stands for."""

    def __init__(self) -> None:
        self.names: defaultdict[str, set[str]] = defaultdict(set)
        #: Of what is under the Mozilla licence, which wants people to be told where the source is.
        self.sources: dict[str, str] = {}

    def add(self, part: Part) -> None:
        wanted = choice(part.license) if part.license else frozenset()
        named = frozenset().union(*ways(part.license)) if part.license else frozenset()
        here: set[str] = set()
        for path, text in sorted(part.files.items()):
            if (part.name, path) in LEFT_OUT:
                continue
            found = licences_in(text)
            is_of_others = "/" in path or "third" in path.lower()
            if found and found <= named - (wanted - {APACHE}) and not is_of_others:
                continue  # what we did not choose; the Apache License comes below
            here |= found
            if shared := [licence for licence in (APACHE, MPL) if is_just(licence, text)]:
                self.add_standard(shared[0], part)
            else:
                self.names[tidy(text)].add(part.name)
        for licence in sorted(wanted - here):
            self.add_standard(licence, part)
        if not wanted and not here:
            raise NoticeError(f"{part.name}: it does not say what licence it has")

    def add_standard(self, licence: str, part: Part) -> None:
        """For a part that brings no text, or one that all have in common."""
        if licence == MPL:
            self.sources[part.name] = part.source
        elif licence == "MIT":
            self.names[f"Copyright (c) {part.authors}\n\n{standard(licence)}"].add(part.name)
        elif (TEXTS / f"{licence}.txt").exists():
            self.names[standard(licence)].add(part.name)
        else:
            raise NoticeError(f"{part.name}: no text for {licence}")

    def entries(self) -> list[tuple[list[str], str]]:
        texts = dict(self.names)
        if self.sources:
            where = "\n".join(sorted(set(self.sources.values())))
            texts[f"The source code, which the app uses unchanged:\n{where}\n\n{standard(MPL)}"] = set(
                self.sources
            )
        listed = [(sorted(names, key=str.lower), text) for text, names in texts.items()]
        return sorted(listed, key=lambda entry: ([name.lower() for name in entry[0]], entry[1]))

    def __str__(self) -> str:
        return f"\n{LINE}\n".join("\n".join(names) + "\n\n" + text for names, text in self.entries()) + "\n"


@functools.cache
def standard(licence: str) -> str:
    return tidy(read(TEXTS / f"{licence}.txt"))


def cargo(*arguments: str) -> str:
    done = subprocess.run(["cargo", *arguments], cwd=CORE, stdout=subprocess.PIPE, text=True)
    if done.returncode:
        raise NoticeError(f"cargo {arguments[0]} failed")
    return done.stdout


def crates() -> Iterator[Part]:
    """All that the core is built of for the phones, with everything that the app can switch on."""
    kinds = {"normal": set(), "build": set()}
    for target in TARGETS:
        for kind, found in kinds.items():
            edges = "normal,no-proc-macro" if kind == "normal" else "normal,build,no-proc-macro"
            tree = cargo("tree", "--locked", "--package=usir-ffi", "--all-features", f"--target={target}",
                         f"--edges={edges}", "--prefix=none", "--format={p}")  # fmt: skip
            found |= {tuple(line.split()[:2]) for line in tree.splitlines()}
    platforms = [f"--filter-platform={target}" for target in TARGETS]
    metadata = json.loads(cargo("metadata", "--locked", "--format-version=1", *platforms))
    packages = {(package["name"], f"v{package['version']}"): package for package in metadata["packages"]}
    for name, version in sorted(kinds["build"] - kinds["normal"]):
        if name.endswith("-src"):
            yield library(name, Path(packages[name, version]["manifest_path"]).parent)
    for key in sorted(kinds["normal"]):
        if packages[key]["source"]:
            yield crate(packages[key])


def library(crate_name: str, directory: Path) -> Part:
    if crate_name not in SOURCES:
        raise NoticeError(f"{crate_name}: put into SOURCES what it is the source of")
    name, licence, path = SOURCES[crate_name]
    return Part(name, licence, {"LICENSE": read(directory / path)}, "", "")


def crate(package: dict[str, Any]) -> Part:
    directory = Path(package["manifest_path"]).parent
    files = [
        file
        for file in directory.rglob("*")
        if FILES.match(file.name) and file.suffix not in CODE and file.is_file()
    ]
    project = package["repository"] or f"https://crates.io/crates/{package['name']}"
    authors = [re.sub(r"\s*<.*?>", "", author) for author in package["authors"]]
    return Part(
        name=package["name"],
        license=package["license"] or "",
        files={file.relative_to(directory).as_posix(): read(file) for file in files},
        authors=", ".join(authors) or f"the authors of {project}",
        source=f"https://crates.io/crates/{package['name']}",
    )


def read(file: Path) -> str:
    return file.read_text(encoding="utf-8", errors="replace")


def rust_library() -> Iterator[Part]:
    """Rust's own library, by what comes with the toolchain."""
    sysroot = subprocess.run(
        ["rustc", "--print=sysroot"], cwd=CORE, check=True, capture_output=True, text=True
    )
    toolchain = Path(sysroot.stdout.strip())
    crates: set[str] = set()
    for target in TARGETS:
        found = {file.stem for file in (toolchain / "lib/rustlib" / target / "lib").glob("*.rlib")}
        if not found:
            raise NoticeError(f"no library for the phones: rustup target add {target}")
        crates |= {re.sub(r"^lib|-[0-9a-f]+$", "", name) for name in found}
    page = read(toolchain / "share/doc/rust/COPYRIGHT-library.html")
    yield from parts_of_rust(page, crates)


def parts_of_rust(page: str, crates: set[str]) -> Iterator[Part]:
    """Its own files come first on the page, then crates: these ones, and many that only build and
    test it."""
    plain = lambda text: html.unescape(re.sub(r"<[^>]*>", "", text)).strip()  # noqa: E731
    heading = r"<b>File/Directory:</b>\s*<code>(.*?)</code>|<h3>\W*([\w-]+?)-\d.*?</h3>"
    pieces = re.split(heading, page, flags=re.DOTALL)
    for file, name, piece in zip(pieces[1::3], pieces[2::3], pieces[3::3], strict=True):
        licence = re.search(r"<b>License:</b>(.*?)</p>", piece, re.DOTALL)
        if licence is None:
            raise NoticeError("the page about Rust's library has changed: read it and change parts_of_rust")
        crate = name and name.replace("-", "_")
        if (crate and crate not in crates) or (file or crate) in NOT_IN_THE_APP:
            continue
        texts = re.findall(r"<summary><code>(.*?)</code></summary>\s*<pre>(.*?)</pre>", piece, re.DOTALL)
        files = {path: plain(text) for path, text in texts}
        yield Part(name or "Rust standard library", plain(licence[1]), files, "the Rust project", "")


def gradle() -> Iterator[Part]:
    """The libraries of the Android app. Flutter brings its own notices."""
    sections = re.split(r"^(\w+):$", read(GRADLE), flags=re.MULTILINE)
    listed = sections[sections.index("dependencies") + 1]
    for pattern, licence in re.findall(r'^  "(.+?)": (\S+)$', listed, re.MULTILINE):
        group = pattern.split(":")[0].removesuffix(".*")
        if group == "io.flutter":
            continue
        if licence != APACHE:
            raise NoticeError(f"{pattern}: say in notices.py where the text of its licence is")
        yield Part(group, licence, {}, "", "")


def collect(parts: Iterable[Part]) -> Notices:
    notices = Notices()
    for part in parts:
        notices.add(part)
    return notices


def difference(old: str, new: str) -> str:
    """What is not as it should be, in a few lines."""

    def names(text: str) -> set[str]:
        return {name for entry in text.split(f"\n{LINE}\n") for name in entry.split("\n\n")[0].splitlines()}

    lines = [f"  + {name}" for name in sorted(names(new) - names(old))]
    lines += [f"  - {name}" for name in sorted(names(old) - names(new))]
    return "\n".join(lines) or "  the text of a licence is another one"


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--check", action="store_true", help="change nothing, fail if the file is not up to date"
    )
    arguments = parser.parse_args()
    where = NOTICES.relative_to(ROOT)
    try:
        new = str(collect([*crates(), *rust_library(), *gradle()]))
    except NoticeError as error:
        print(f"app/licenses/notices.py: {error}", file=sys.stderr)
        return 1
    old = read(NOTICES) if NOTICES.exists() else ""
    if old == new:
        print(f"{where}: up to date")
        return 0
    if arguments.check:
        print(f"{where} is not up to date:\n{difference(old, new)}\nRun: python3 app/licenses/notices.py")
        return 1
    NOTICES.write_text(new, encoding="utf-8", newline="\n")
    print(f"{where}: written\n{difference(old, new)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
