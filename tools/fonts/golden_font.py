#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The Chinese font of the app's screenshot tests (app/test/fonts/).

Flutter's test font draws every letter as a box, and a font taken from the
machine changes the screenshots from one machine to the next, so the tests
bring their own font: a subset of Noto Sans CJK SC, Google's release of
Source Han Sans (思源黑体), under the SIL Open Font License 1.1. It is a
test resource only and never goes into the app.

    golden_font.py fetch DIR        download the pinned Ubuntu package into DIR
    golden_font.py build DIR OUT    make the font and its licence in OUT
    golden_font.py check OUT        OUT holds the files of app/test/fonts/
    golden_font.py coverage         the font has every character of the app's texts

The font comes from Ubuntu's package fonts-noto-cjk, pinned by version and
SHA-256 below; the archive serves it to every machine, the development
containers included. The subset keeps ASCII, Latin-1, the common
punctuation, the full-width forms, and the symbols and the 3755 first-level
hanzi of GB 2312, plus the characters of app/test/fonts/extra-characters.txt.
When `coverage` fails, add the characters to that file (it belongs to the
app, so the work package that writes the texts adds them), run `fetch` and
`build` into app/test/fonts/, and draw the screenshots again. CI builds the
font once more whenever this script or the font changes (job "test font" of
.github/workflows/app.yml) and fails when the committed files differ; its
artifact `test-font` holds the files it made.

The font is renamed "Usir Test Sans", so it is never taken for the whole
font; the licence does not let a modified font keep reserved font names.
The output depends only on the pinned package and on the fontTools version
of tools/requirements.txt.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import shutil
import sys
import tarfile
import time
import unicodedata
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from fontTools.ttLib import TTFont

REPO_ROOT = Path(__file__).resolve().parents[2]
FONT_DIR = REPO_ROOT / "app" / "test" / "fonts"
ARB_GLOB = "app/lib/features/*/l10n/*.arb"

FAMILY = "Usir Test Sans"
POSTSCRIPT_NAME = "UsirTestSans-Regular"
FONT_FILE = f"{POSTSCRIPT_NAME}.otf"
LICENSE_FILE = "OFL.txt"


@dataclass(frozen=True)
class Source:
    name: str
    url: str
    sha256: str


# fonts-noto-cjk 1:20230817+repack1-3 of Ubuntu 24.04 (noble/main): Noto
# Sans CJK 2.004 from https://github.com/notofonts/noto-cjk. The checksum is
# the one in Ubuntu's signed package index.
SOURCE_VERSION = "Noto Sans CJK SC 2.004"
PACKAGE = Source(
    "fonts-noto-cjk_20230817+repack1-3_all.deb",
    "http://archive.ubuntu.com/ubuntu/pool/main/f/fonts-noto-cjk/fonts-noto-cjk_20230817+repack1-3_all.deb",
    "7d64b985f6fe128c99eae5610d5c047338e572bdcfb2bb09736be01b824a7f6c",
)
COLLECTION_MEMBER = "./usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
COPYRIGHT_MEMBER = "./usr/share/doc/fonts-noto-cjk/copyright"
FACE = "Noto Sans CJK SC"
LICENSE_NAME = "SIL-1.1"  # the name of the OFL in the package's copyright file

RANGES = (
    (0x0020, 0x007E),  # ASCII
    (0x00A0, 0x00FF),  # Latin-1 punctuation and letters
    (0x2010, 0x2027),  # dashes, quotation marks, ellipsis
    (0x2030, 0x203A),  # per mille, primes, angle quotation marks
    (0x3000, 0x303F),  # CJK symbols and punctuation
    (0xFF01, 0xFF65),  # full-width ASCII, half-width CJK punctuation
    (0xFFE0, 0xFFE6),  # full-width signs
)
# Rows of GB 2312: symbols, numerals, then the first-level hanzi.
GB2312_ROWS = (0xA1, 0xA2, *range(0xB0, 0xD8))
# Characters of the app's texts beyond the ranges above, kept with the font.
EXTRA_FILE = FONT_DIR / "extra-characters.txt"

# OpenType features to keep; the others (vertical forms, the alternates of
# other regions) would pull in thousands of glyphs the tests never draw.
LAYOUT_FEATURES = ["ccmp", "kern", "liga", "calt", "clig", "rlig", "mark", "mkmk", "curs"]
# Vertical metrics: Flutter lays out horizontally only.
DROP_TABLES = ["vhea", "vmtx", "VORG"]


def extra_characters(path: Path = EXTRA_FILE) -> str:
    """The characters listed in ``path``: lines starting with ``#`` are
    comments, white space does not count."""
    lines = path.read_text(encoding="utf-8").splitlines()
    return "".join("".join(line.split()) for line in lines if not line.lstrip().startswith("#"))


def characters(extra: str | None = None) -> list[int]:
    """The code points the font keeps; ``extra`` defaults to EXTRA_FILE."""
    codepoints: set[int] = set()
    for start, end in RANGES:
        codepoints.update(range(start, end + 1))
    for row in GB2312_ROWS:
        for cell in range(0xA1, 0xFF):
            try:
                text = bytes((row, cell)).decode("gb2312")
            except UnicodeDecodeError:
                continue
            codepoints.update(map(ord, text))
    codepoints.update(map(ord, extra_characters() if extra is None else extra))
    return sorted(codepoints)


def shown(path: Path) -> str:
    """The path relative to the repository, where it lies in it."""
    return str(path.relative_to(REPO_ROOT)) if path.is_relative_to(REPO_ROOT) else str(path)


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def verify(directory: Path, source: Source = PACKAGE) -> Path:
    """The downloaded package, after checking its checksum."""
    path = directory / source.name
    if not path.is_file():
        raise SystemExit(f"{path} is missing: run `golden_font.py fetch {directory}`")
    actual = sha256_of(path)
    if actual != source.sha256:
        raise SystemExit(f"{source.name}: sha256 {actual}, expected {source.sha256} ({source.url})")
    return path


def fetch(directory: Path, source: Source = PACKAGE) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    target = directory / source.name
    for attempt in range(1, 5):
        try:
            request = urllib.request.Request(source.url, headers={"User-Agent": "usir-golden-font"})
            with urllib.request.urlopen(request, timeout=300) as response, target.open("wb") as out:
                shutil.copyfileobj(response, out)
            break
        except OSError as error:
            if attempt == 4:
                raise SystemExit(f"{source.url}: {error}") from error
            print(f"{source.url}: {error}; trying again", file=sys.stderr)
            time.sleep(2**attempt)
    verify(directory, source)
    print(f"{source.name}: {target.stat().st_size} bytes, sha256 {source.sha256}")


def ar_members(data: bytes) -> dict[str, bytes]:
    """The members of an ar archive, the container of a .deb."""
    if data[:8] != b"!<arch>\n":
        raise SystemExit("not an ar archive")
    members = {}
    pos = 8
    while pos + 60 <= len(data):
        header = data[pos : pos + 60]
        if header[58:60] != b"`\n":
            raise SystemExit(f"bad ar header at byte {pos}")
        name = header[:16].decode("ascii").strip().rstrip("/")
        size = int(header[48:58].decode("ascii"))
        members[name] = data[pos + 60 : pos + 60 + size]
        pos += 60 + size + size % 2
    return members


def package_files(package: Path, wanted: tuple[str, ...]) -> dict[str, bytes]:
    """The files `wanted` from the data of a .deb, read into memory; nothing
    of the package is unpacked to disk."""
    import zstandard

    members = ar_members(package.read_bytes())
    if "data.tar.zst" not in members:
        raise SystemExit(f"{package.name}: no data.tar.zst in {sorted(members)}")
    stream = zstandard.ZstdDecompressor().stream_reader(io.BytesIO(members["data.tar.zst"]))
    found: dict[str, bytes] = {}
    with tarfile.open(fileobj=stream, mode="r|") as tar:
        for info in tar:
            if info.name in wanted and info.isfile():
                file = tar.extractfile(info)
                assert file is not None
                found[info.name] = file.read()
    missing = [name for name in wanted if name not in found]
    if missing:
        raise SystemExit(f"{package.name}: missing {missing}")
    return found


def open_face(collection: bytes, family: str) -> TTFont:
    """The font of the collection whose family name is `family`."""
    from fontTools.ttLib import TTCollection, TTFont

    faces = [face["name"].getDebugName(1) for face in TTCollection(io.BytesIO(collection), lazy=True).fonts]
    if faces.count(family) != 1:
        raise SystemExit(f"expected one {family!r} in the collection, found {faces}")
    return TTFont(io.BytesIO(collection), fontNumber=faces.index(family), recalcTimestamp=False)


def license_text(copyright_file: str, notice: str) -> str:
    """The licence to ship with the font: the font's own copyright notice and
    the OFL as the package's copyright file (Debian's machine-readable
    format) quotes it."""
    lines = copyright_file.splitlines()
    # The stand-alone paragraph with the text; the file paragraphs only
    # name the licence.
    starts = [
        i
        for i, line in enumerate(lines)
        if line == f"License: {LICENSE_NAME}" and i + 1 < len(lines) and lines[i + 1].startswith(" ")
    ]
    if len(starts) != 1:
        raise SystemExit(f"expected one 'License: {LICENSE_NAME}' paragraph with its text, found {len(starts)}")
    body = []
    for line in lines[starts[0] + 1 :]:
        if not line.startswith(" "):
            break
        body.append("" if line == " ." else line[1:])
    if len(body) < 2 or "SIL OPEN FONT LICENSE Version 1.1" not in body[1]:
        raise SystemExit("the licence paragraph is not the SIL Open Font License 1.1")
    header = [
        notice,
        "",
        "This Font Software is licensed under the SIL Open Font License, Version 1.1.",
        "This license is copied below, and is also available with a FAQ at:",
        "https://openfontlicense.org",
        "",
        "",
    ]
    return "\n".join(header + body) + "\n"


def subset(font: TTFont, codepoints: list[int]) -> None:
    from fontTools import subset as ft_subset

    options = ft_subset.Options()
    options.layout_features = LAYOUT_FEATURES
    options.name_IDs = ["*"]
    options.name_languages = [0x0409]
    options.name_legacy = False
    options.notdef_outline = True
    options.glyph_names = False
    options.drop_tables = [*options.drop_tables, *DROP_TABLES]
    subsetter = ft_subset.Subsetter(options)
    subsetter.populate(unicodes=codepoints)
    subsetter.subset(font)


def rename(font: TTFont) -> None:
    """Gives the subset its own name, in the name table and in the CFF."""
    names = font["name"]
    for name_id in (16, 17, 21, 22):  # typographic and WWS names
        names.removeNames(nameID=name_id)
    records = {
        1: FAMILY,
        2: "Regular",
        3: f"{POSTSCRIPT_NAME};subset of {SOURCE_VERSION}",
        4: f"{FAMILY} Regular",
        6: POSTSCRIPT_NAME,
        10: f"A subset of {SOURCE_VERSION} for the screenshot tests of U社, made by tools/fonts/golden_font.py.",
    }
    for name_id, text in records.items():
        names.setName(text, name_id, 3, 1, 0x0409)

    if "CFF " in font:
        cff = font["CFF "].cff
        old = cff.fontNames[0]
        cff.fontNames = [POSTSCRIPT_NAME]
        top = cff.topDictIndex[0]
        if "FullName" in top.rawDict:
            top.FullName = f"{FAMILY} Regular"
        if "FamilyName" in top.rawDict:
            top.FamilyName = FAMILY
        for fd in getattr(top, "FDArray", None) or []:
            fd_name = getattr(fd, "FontName", None)
            if fd_name and fd_name.startswith(old):
                fd.FontName = POSTSCRIPT_NAME + fd_name[len(old) :]


def build(directory: Path, out: Path, source: Source = PACKAGE) -> None:
    from fontTools.ttLib import TTFont

    package = verify(directory, source)
    files = package_files(package, (COLLECTION_MEMBER, COPYRIGHT_MEMBER))
    font = open_face(files[COLLECTION_MEMBER], FACE)
    notice = font["name"].getDebugName(0)
    if not notice:
        raise SystemExit(f"{FACE} has no copyright notice")
    subset(font, characters())
    rename(font)
    out.mkdir(parents=True, exist_ok=True)
    font.save(out / FONT_FILE)
    licence = license_text(files[COPYRIGHT_MEMBER].decode("utf-8"), notice)
    (out / LICENSE_FILE).write_text(licence, encoding="utf-8")

    built = TTFont(out / FONT_FILE, lazy=True)
    print(
        f"{FONT_FILE}: {len(built.getGlyphOrder())} glyphs, {len(built.getBestCmap())} characters, "
        f"{(out / FONT_FILE).stat().st_size} bytes, sha256 {sha256_of(out / FONT_FILE)}"
    )


def check(out: Path, font_dir: Path = FONT_DIR) -> list[str]:
    """Differences between a build in `out` and the committed files."""
    problems = []
    for name in (FONT_FILE, LICENSE_FILE):
        committed = font_dir / name
        if not committed.is_file():
            problems.append(f"{shown(committed)} is missing")
        elif committed.read_bytes() != (out / name).read_bytes():
            problems.append(f"{name} differs from the build: commit the files of the artifact test-font")
    return problems


def coverage(font_path: Path = FONT_DIR / FONT_FILE, arb_files: list[Path] | None = None) -> list[str]:
    """Characters of the app's texts that the font lacks, as messages."""
    from fontTools.ttLib import TTFont

    cmap = TTFont(font_path, lazy=True).getBestCmap()
    if arb_files is None:
        arb_files = sorted(REPO_ROOT.glob(ARB_GLOB))
    problems = []
    for arb in arb_files:
        messages = json.loads(arb.read_text(encoding="utf-8"))
        for key, value in messages.items():
            if key.startswith("@") or not isinstance(value, str):
                continue
            missing = sorted({c for c in value if ord(c) not in cmap and unicodedata.category(c) != "Cc"})
            if missing:
                problems.append(f"{shown(arb)}: {key}: {' '.join(missing)}")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("fetch").add_argument("dir", type=Path)
    build_parser = commands.add_parser("build")
    build_parser.add_argument("dir", type=Path)
    build_parser.add_argument("out", type=Path)
    commands.add_parser("check").add_argument("out", type=Path)
    commands.add_parser("coverage")
    args = parser.parse_args(argv)

    if args.command == "fetch":
        fetch(args.dir)
        return 0
    if args.command == "build":
        build(args.dir, args.out)
        return 0
    if args.command == "check":
        problems = check(args.out)
        for problem in problems:
            print(problem, file=sys.stderr)
        if not problems:
            print("the test font is the one the pinned package gives")
        return 1 if problems else 0
    font = FONT_DIR / FONT_FILE
    if not font.is_file():
        print(f"{shown(font)} is missing: see app/test/fonts/README.md", file=sys.stderr)
        return 1
    problems = coverage(font)
    for problem in problems:
        print(f"not in the test font: {problem}", file=sys.stderr)
    if problems:
        print(f"add the characters to {shown(EXTRA_FILE)}: see app/test/fonts/README.md", file=sys.stderr)
        return 1
    print(f"the test font has every character of the app's texts ({FONT_FILE})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
