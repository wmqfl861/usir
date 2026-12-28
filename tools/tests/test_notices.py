# SPDX-License-Identifier: AGPL-3.0-only
"""app/licenses/notices.py: which licences the app shows for what the Rust core is made of."""

import re
import sys
from pathlib import Path

import pytest
import yaml

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "app/licenses"))

import notices  # noqa: E402
from notices import NoticeError, Notices, Part, choice, standard  # noqa: E402

APACHE, MIT = standard("Apache-2.0"), standard("MIT")
MIT_OF_ANN = f"MIT License\n\nCopyright (c) 2020 Ann\n\n{MIT}"
BSD = (
    "Copyright 2016 Bob\n\nRedistribution and use in source and binary forms, with or without\n"
    "modification, are permitted.\n\nNeither the name of Bob nor the names of others may be used."
)
ISC = (
    "Copyright Cleo\n\nPermission to use, copy, modify, and/or distribute this software for any\n"
    "purpose with or without fee is hereby granted, provided that the above\ncopyright notice and\n"
    "this permission notice appear in all copies."
)


def part(name="ann", licence="MIT", authors="Ann, Bob", **files):
    """With `license_mit` for LICENSE-MIT, and `code_license` for code/LICENSE."""
    paths = {"code_license": "code/LICENSE"}
    named = {paths.get(file, file.upper().replace("_", "-")): text for file, text in files.items()}
    return Part(name, licence, named, authors, f"https://crates.io/crates/{name}")


def shown(*parts):
    """What Flutter makes of the file: the texts that it shows for each name."""
    texts = {}
    for entry in str(notices.collect(parts)).removesuffix("\n").split(f"\n{'-' * 80}\n"):
        names, text = entry.split("\n\n", 1)
        for name in names.split("\n"):
            texts.setdefault(name, set()).add(text)
    return texts


@pytest.mark.parametrize(
    ("expression", "chosen"),
    [
        ("MIT", {"MIT"}),
        ("MIT OR Apache-2.0", {"Apache-2.0"}),
        ("MIT/Apache-2.0", {"Apache-2.0"}),
        ("Apache-2.0 / MIT", {"Apache-2.0"}),
        ("Unlicense OR MIT", {"MIT"}),
        ("MPL-2.0+", {"MPL-2.0"}),
        ("(MIT OR Apache-2.0) AND Unicode-3.0", {"Apache-2.0", "Unicode-3.0"}),
        ("Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT", {"Apache-2.0"}),
        ("ISC AND (Apache-2.0 OR ISC)", {"ISC"}),
        ("MIT AND ISC OR Zlib", {"MIT", "ISC"}),
    ],
)
def test_one_way_out_of_an_expression(expression, chosen):
    assert choice(expression) == chosen


def test_one_copy_of_the_apache_license_for_all_that_may_be_used_under_it():
    own = APACHE.replace("[yyyy]", "2020") + "\n\nCopyright 2020 Ann"
    texts = shown(
        part("both", "MIT OR Apache-2.0", license_mit=MIT_OF_ANN, license_apache=own),
        part("in-one-file", "MIT OR Apache-2.0", license=f"{MIT_OF_ANN}\n\n{APACHE}"),
        part("without-files", "MIT/Apache-2.0"),
        part("only-that", "Apache-2.0", license=own, notice="Made by Ann."),
        part("without-an-expression", "", license=own),
    )
    assert texts.pop("only-that") == {APACHE, "Made by Ann."}
    assert set(texts) == {"both", "in-one-file", "without-files", "without-an-expression"}
    assert all(text == {APACHE} for text in texts.values())


def test_other_licences_bring_their_text():
    texts = shown(
        part("ann", "MIT", license_mit=MIT_OF_ANN),
        part("same", "MIT", license_mit=MIT_OF_ANN.replace("\n", "\r\n") + "\r\n\r\n"),
        part("bob", "BSD-3-Clause", license=BSD),
        part("as-a-comment", "ISC", license="\n".join(f"// {line}".rstrip() for line in ISC.split("\n"))),
    )
    assert texts == {"ann": {MIT_OF_ANN}, "same": {MIT_OF_ANN}, "bob": {BSD}, "as-a-comment": {ISC}}


def test_code_of_others_in_a_crate_brings_its_text_too():
    texts = shown(
        part("ann", "MIT OR Apache-2.0", license_mit=MIT_OF_ANN, code_license=f"Bob\n\n{MIT}"),
        part("cleo", "MIT OR Apache-2.0", license_third_party=ISC),
    )
    assert texts == {"ann": {APACHE, f"Bob\n\n{MIT}"}, "cleo": {APACHE, ISC}}


def test_a_crate_without_the_text_of_its_licence():
    assert shown(part(authors="Ann, Bob")) == {"ann": {f"Copyright (c) Ann, Bob\n\n{MIT}"}}
    with pytest.raises(NoticeError, match="ann: no text for ISC"):
        Notices().add(part(licence="ISC"))
    with pytest.raises(NoticeError, match="ann: it does not say what licence it has"):
        Notices().add(part(licence="", readme="Ask Ann."))


def test_the_mozilla_licence_says_where_the_source_is():
    texts = shown(
        part("ann", "MPL-2.0", license=standard("MPL-2.0")), part("bob", "MPL-2.0+"), part("cleo", "MIT")
    )
    assert texts["ann"] == texts["bob"] != texts["cleo"]
    (text,) = texts["ann"]
    assert "https://crates.io/crates/ann\nhttps://crates.io/crates/bob\n\n" in text
    assert text.endswith(standard("MPL-2.0"))


def test_nothing_in_a_text_looks_like_the_end_of_it():
    text = f"{MIT_OF_ANN}\n{'-' * 80}\nMore."
    assert shown(part(license=text)) == {"ann": {text.replace("-" * 80, "-" * 79)}}


def test_the_parts_of_rusts_own_library():
    def on_the_page(heading, licence, text=""):
        more = f"<summary><code>LICENSE</code></summary>\n<pre>\n{text}\n</pre>" if text else ""
        return f"{heading}</p>\n<p><b>License:</b> {licence}</p>\n{more}"

    file = "<p>\n<b>File/Directory:</b> <code>{}</code>\n"
    page = "\n".join(
        [
            "<h1>Copyright notices</h1>",
            on_the_page(file.format("."), "Apache-2.0 OR MIT"),
            on_the_page(file.format("library/unicode_data.rs"), "Unicode-3.0"),
            on_the_page(file.format("library/std/src/sys/sync/mutex/fuchsia.rs"), "BSD-2-Clause"),
            on_the_page("<h3>📦 fold-hash-0.2.0</h3>", "BSD-3-Clause", BSD.replace("Bob", "&#39;Bob&#39;")),
            on_the_page("<h3>📦 wasip2-1.0.3+wasi-0.2.9</h3>", "MPL-2.0"),
            on_the_page("<h3>📦 getopts-0.2.24</h3>", "MPL-2.0"),
        ]
    )
    crates = {"std", "fold_hash", "getopts"}
    assert shown(*notices.parts_of_rust(page, crates)) == {
        "Rust standard library": {APACHE, standard("Unicode-3.0")},
        "fold-hash": {BSD.replace("Bob", "'Bob'")},
    }
    with pytest.raises(NoticeError, match="has changed"):
        list(notices.parts_of_rust(page.replace("<b>License:</b>", "<b>Licenses:</b>"), crates))


def test_the_source_of_a_c_library_that_nobody_knows():
    with pytest.raises(NoticeError, match="luajit-src: put into SOURCES"):
        notices.library("luajit-src", REPO)


def test_what_is_out_of_date_is_said_by_name():
    old, new = (str(notices.collect([part("ann"), part(name)])) for name in ("bob", "cleo"))
    assert notices.difference(old, new) == "  + cleo\n  - bob"
    assert "text of a licence" in notices.difference(old, old + "x")


def test_the_file_in_the_repository():
    """Without the crates only what everybody can see: `notices.py --check` in CI does the rest."""
    text = notices.NOTICES.read_text(encoding="utf-8")
    entries = [entry.split("\n\n", 1) for entry in text.split(f"\n{notices.LINE}\n")]
    names = {name for listed, _ in entries for name in listed.split("\n")}
    assert all(name.strip() == name and name for name in names)
    assert len(entries) == len({licence for _, licence in entries})
    assert not re.search(r"^\s*GNU .*GENERAL PUBLIC LICENSE$", text, re.MULTILINE)
    assert {"OpenSSL", "SQLCipher", "aws-lc-sys", "ruma", "tokio", "Rust standard library"} <= names
    listed = yaml.safe_load(notices.GRADLE.read_text(encoding="utf-8"))["dependencies"]
    android = {found.name for found in notices.gradle()}
    assert len(android) == len({key.split(":")[0] for key in listed} - {"io.flutter"})
    assert android <= names
