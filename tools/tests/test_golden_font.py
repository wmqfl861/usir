# SPDX-License-Identifier: AGPL-3.0-only
import hashlib
import io
import json
import tarfile
from pathlib import Path

import pytest
import zstandard
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.ttLib import TTCollection, TTFont

from fonts import golden_font
from fonts.golden_font import COLLECTION_MEMBER, COPYRIGHT_MEMBER, FONT_FILE, LICENSE_FILE, Source

COPYRIGHT = """Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: noto-cjk

Files: *
Copyright: 2010-2012, Google Corporation
License: SIL-1.1

Files: debian/*
Copyright: 2013, A Packager
License: GPL-3+

License: SIL-1.1
 -----------------------------------------------------------
 SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
 -----------------------------------------------------------
 .
 PREAMBLE
 The goals of the Open Font License (OFL) are to stimulate worldwide
 development of collaborative font projects.

License: GPL-3+
 This program is free software.
"""


def glyph_name(char: str) -> str:
    return f"uni{ord(char):04X}" if ord(char) <= 0xFFFF else f"u{ord(char):05X}"


def make_font(chars: str, family: str, postscript: str) -> TTFont:
    """A small CFF font, one box per character."""
    order = [".notdef", *(glyph_name(c) for c in chars)]
    builder = FontBuilder(1000, isTTF=False)
    builder.setupGlyphOrder(order)
    builder.setupCharacterMap({ord(c): glyph_name(c) for c in chars})
    charstrings = {}
    for name in order:
        pen = T2CharStringPen(600, None)
        pen.moveTo((100, 0))
        pen.lineTo((100, 700))
        pen.lineTo((500, 700))
        pen.closePath()
        charstrings[name] = pen.getCharString()
    builder.setupCFF(postscript, {"FullName": f"{family} Regular", "FamilyName": family}, charstrings, {})
    builder.setupHorizontalMetrics({name: (600, 100) for name in order})
    builder.setupHorizontalHeader(ascent=880, descent=-120)
    builder.setupNameTable(
        {
            "copyright": "Copyright 2014-2021 Adobe (http://www.adobe.com/).",
            "familyName": family,
            "styleName": "Regular",
            "psName": postscript,
            "typographicFamily": family,
            "licenseDescription": "SIL Open Font License, Version 1.1",
        }
    )
    builder.setupOS2(sTypoAscender=880, usWinAscent=880, usWinDescent=120)
    builder.setupPost()
    return builder.font


def collection(sc_chars: str = "A中。𠀀") -> bytes:
    """A collection like the package's: a Japanese face, then the SC one."""
    fonts = TTCollection()
    fonts.fonts = [
        make_font("A", "Noto Sans CJK JP", "NotoSansCJKjp-Regular"),
        make_font(sc_chars, "Noto Sans CJK SC", "NotoSansCJKsc-Regular"),
    ]
    out = io.BytesIO()
    fonts.save(out)
    return out.getvalue()


def ar(members: list[tuple[str, bytes]]) -> bytes:
    out = bytearray(b"!<arch>\n")
    for name, data in members:
        header = f"{name + '/':<16}{0:<12}{0:<6}{0:<6}{100644:<8}{len(data):<10}`\n".encode("ascii")
        out += header + data + (b"\n" if len(data) % 2 else b"")
    return bytes(out)


def tar_zst(files: dict[str, bytes]) -> bytes:
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w") as tar:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    return zstandard.ZstdCompressor().compress(raw.getvalue())


def package(directory: Path, files: dict[str, bytes] | None = None) -> Source:
    """A .deb like the pinned one in `directory`, and its source entry."""
    if files is None:
        files = {COLLECTION_MEMBER: collection(), COPYRIGHT_MEMBER: COPYRIGHT.encode("utf-8")}
    directory.mkdir(parents=True, exist_ok=True)
    deb = directory / "fonts.deb"
    deb.write_bytes(
        ar(
            [
                ("debian-binary", b"2.0\n"),
                ("control.tar.zst", tar_zst({})),
                ("data.tar.zst", tar_zst({"./usr/share/doc/README": b"x", **files})),
            ]
        )
    )
    return Source(deb.name, "http://archive.invalid/fonts.deb", hashlib.sha256(deb.read_bytes()).hexdigest())


def test_the_subset_keeps_ascii_punctuation_and_the_first_level_hanzi() -> None:
    codepoints = golden_font.characters(extra="")
    hanzi = [c for c in codepoints if 0x4E00 <= c <= 0x9FFF]
    assert len(hanzi) == 3755
    for char in "Az0 ，。、《》“”…—还没有私聊社群我的":
        assert ord(char) in codepoints, char
    assert codepoints == sorted(set(codepoints))
    assert ord("龘") not in codepoints
    assert ord("龘") in golden_font.characters(extra="龘")


def test_the_extra_characters_skip_comments_and_white_space(tmp_path: Path) -> None:
    listed = tmp_path / "extra-characters.txt"
    listed.write_text("# 注释里的字不算\n龘 鑫\n\n  # 也是注释\n\t犇　\n", encoding="utf-8")
    assert golden_font.extra_characters(listed) == "龘鑫犇"
    # The committed list parses, and every character in it is kept.
    committed = golden_font.extra_characters()
    assert set(map(ord, committed)) <= set(golden_font.characters())


def test_build_subsets_and_renames_the_sc_face(tmp_path: Path) -> None:
    source = package(tmp_path / "release")
    out = tmp_path / "out"
    golden_font.build(tmp_path / "release", out, source)

    font = TTFont(out / FONT_FILE)
    assert set(font.getBestCmap()) == {ord("A"), ord("中"), ord("。")}
    names = font["name"]
    assert names.getDebugName(1) == "Usir Test Sans"
    assert names.getDebugName(4) == "Usir Test Sans Regular"
    assert names.getDebugName(6) == "UsirTestSans-Regular"
    assert names.getDebugName(16) is None
    assert names.getDebugName(0) == "Copyright 2014-2021 Adobe (http://www.adobe.com/)."
    assert names.getDebugName(13) == "SIL Open Font License, Version 1.1"
    cff = font["CFF "].cff
    assert cff.fontNames == ["UsirTestSans-Regular"]
    assert cff.topDictIndex[0].FamilyName == "Usir Test Sans"


def test_the_licence_is_the_notice_of_the_font_and_the_ofl(tmp_path: Path) -> None:
    source = package(tmp_path / "release")
    golden_font.build(tmp_path / "release", tmp_path / "out", source)
    licence = (tmp_path / "out" / LICENSE_FILE).read_text(encoding="utf-8")
    assert licence.startswith("Copyright 2014-2021 Adobe (http://www.adobe.com/).\n\n")
    assert "SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007\n-------" in licence
    assert "\n\nPREAMBLE\nThe goals" in licence
    assert licence.endswith("development of collaborative font projects.\n")
    assert "GPL" not in licence and "Google Corporation" not in licence


def test_a_copyright_file_without_the_ofl_text_is_refused() -> None:
    with pytest.raises(SystemExit, match="expected one 'License: SIL-1.1' paragraph"):
        golden_font.license_text("Files: *\nLicense: SIL-1.1\n", "notice")
    with pytest.raises(SystemExit, match="not the SIL Open Font License"):
        golden_font.license_text("License: SIL-1.1\n --\n Some other licence\n", "notice")


def test_the_same_package_gives_the_same_bytes(tmp_path: Path) -> None:
    source = package(tmp_path / "release")
    golden_font.build(tmp_path / "release", tmp_path / "one", source)
    golden_font.build(tmp_path / "release", tmp_path / "two", source)
    for name in (FONT_FILE, LICENSE_FILE):
        assert (tmp_path / "one" / name).read_bytes() == (tmp_path / "two" / name).read_bytes()


def test_a_package_with_another_checksum_is_refused(tmp_path: Path) -> None:
    source = package(tmp_path / "release")
    wrong = Source(source.name, source.url, "0" * 64)
    with pytest.raises(SystemExit, match="sha256"):
        golden_font.build(tmp_path / "release", tmp_path / "out", wrong)


def test_a_package_without_the_font_is_refused(tmp_path: Path) -> None:
    source = package(tmp_path / "release", {COPYRIGHT_MEMBER: COPYRIGHT.encode("utf-8")})
    with pytest.raises(SystemExit, match="missing"):
        golden_font.build(tmp_path / "release", tmp_path / "out", source)


def test_check_compares_the_build_with_the_committed_files(tmp_path: Path) -> None:
    source = package(tmp_path / "release")
    out = tmp_path / "out"
    golden_font.build(tmp_path / "release", out, source)
    committed = tmp_path / "committed"
    committed.mkdir()
    assert golden_font.check(out, committed) == [
        f"{committed / FONT_FILE} is missing",
        f"{committed / LICENSE_FILE} is missing",
    ]

    for name in (FONT_FILE, LICENSE_FILE):
        (committed / name).write_bytes((out / name).read_bytes())
    assert golden_font.check(out, committed) == []

    (committed / LICENSE_FILE).write_text("another licence", encoding="utf-8")
    assert golden_font.check(out, committed) == [
        f"{LICENSE_FILE} differs from the build: commit the files of the artifact test-font"
    ]


def test_coverage_names_the_characters_the_font_lacks(tmp_path: Path) -> None:
    font = tmp_path / "font.otf"
    make_font("还没有私聊 {}", "Usir Test Sans", "UsirTestSans-Regular").save(str(font))
    arb = tmp_path / "messages_zh.arb"
    arb.write_text(
        json.dumps(
            {
                "@@locale": "zh",
                "messagesEmpty": "还没有私聊",
                "@messagesEmpty": {"description": "说明文字不检查：社群"},
                "meSignedIn": "已登录：{userId}\n",
            },
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )
    problems = golden_font.coverage(font, [arb])
    assert len(problems) == 1
    assert problems[0].endswith("meSignedIn: I d e r s u 已 录 登 ：")
