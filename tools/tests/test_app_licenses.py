# SPDX-License-Identifier: AGPL-3.0-only
from pathlib import Path

import app_licenses
from app_licenses import classify, dart_licenses, gradle, pods

MIT = "Permission is hereby granted, free of charge, to any person obtaining a copy"
BSD3 = (
    "Redistribution and use in source and binary forms, with or without modification...\n"
    "* Neither the name of Google Inc. nor the names of its contributors may be used"
)
APACHE = "Apache License\n                           Version 2.0, January 2004"
GPL = "GNU GENERAL PUBLIC LICENSE\n Version 3, 29 June 2007"
LGPL = "GNU LESSER GENERAL PUBLIC LICENSE"


def test_classify() -> None:
    assert classify(MIT) == "MIT"
    assert classify(BSD3) == "BSD-3-Clause"
    assert classify("Redistribution and use in source and binary forms") == "BSD-2-Clause"
    assert classify(APACHE) == "Apache-2.0"
    assert classify(GPL) == "copyleft"
    assert classify(LGPL) == "copyleft"
    assert classify(MIT + "\n" + GPL) == "copyleft"
    assert classify("All rights reserved.") is None


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def test_dart_packages(tmp_path: Path) -> None:
    lock = tmp_path / "pubspec.lock"
    write(lock, """
packages:
  good:
    dependency: "direct main"
    description: {name: good, sha256: "00", url: "https://pub.dev"}
    source: hosted
    version: "1.0.0"
  copyleft:
    dependency: transitive
    description: {name: copyleft, sha256: "00", url: "https://pub.dev"}
    source: hosted
    version: "2.0.0"
  unknown:
    dependency: transitive
    description: {name: unknown, sha256: "00", url: "https://pub.dev"}
    source: hosted
    version: "0.1.0"
  missing:
    dependency: transitive
    description: {name: missing, sha256: "00", url: "https://pub.dev"}
    source: hosted
    version: "0.1.0"
  elsewhere:
    dependency: transitive
    description: {name: elsewhere, sha256: "00", url: "https://example.org"}
    source: hosted
    version: "0.1.0"
  fromgit:
    dependency: transitive
    description: {url: "https://example.org/x.git", ref: main, resolved-ref: abc, path: "."}
    source: git
    version: "0.1.0"
  flutter:
    dependency: "direct main"
    description: flutter
    source: sdk
    version: "0.0.0"
  usir_rust_builder:
    dependency: "direct main"
    description: {path: rust_builder, relative: true}
    source: path
    version: "0.0.1"
  stranger:
    dependency: "direct main"
    description: {path: ../stranger, relative: true}
    source: path
    version: "0.0.1"
""")
    cache = tmp_path / "cache"
    write(cache / "hosted/pub.dev/good-1.0.0/LICENSE", MIT)
    write(cache / "hosted/pub.dev/copyleft-2.0.0/COPYING", GPL)
    write(cache / "hosted/pub.dev/unknown-0.1.0/LICENSE.md", "All rights reserved.")
    found, errors = dart_licenses(lock, cache)
    assert found == [("flutter", "BSD-3-Clause"), ("good", "MIT"), ("usir_rust_builder", "AGPL-3.0-only")]
    assert errors == [
        "copyleft 2.0.0: GPL, LGPL or AGPL",
        "elsewhere 0.1.0: comes from https://example.org, not pub.dev",
        "fromgit 0.1.0: source 'git' is not checked; use a package from pub.dev",
        f"missing 0.1.0: not in {cache / 'hosted/pub.dev'}; run `flutter pub get` first",
        "stranger 0.0.1: a path package that is not ours; add it to OWN or use pub.dev",
        "unknown 0.1.0: license not recognised; review it and extend LICENSE_TEXTS",
    ]


def test_pods(tmp_path: Path, monkeypatch) -> None:
    monkeypatch.setattr(app_licenses, "REPO_ROOT", tmp_path)
    lock = tmp_path / "Podfile.lock"
    write(lock, """
PODS:
  - Flutter (1.0.0)
  - integration_test (0.0.1):
    - Flutter
  - Strange/Core (2.0)
  - usir_rust_builder (0.0.1):
    - Flutter
    - UsirCore
  - UsirCore (0.0.1)
DEPENDENCIES:
  - Flutter (from `Flutter`)
""")
    listed = tmp_path / "cocoapods.yaml"
    write(listed, "pods:\n  Flutter: BSD-3-Clause\n  integration_test: BSD-3-Clause\n  usir_rust_builder: AGPL-3.0-only\n")
    found, errors = pods(lock, listed)
    # Our own pods are under the project's license; only third-party copyleft fails.
    assert found == [
        ("Flutter", "BSD-3-Clause"),
        ("UsirCore", "AGPL-3.0-only"),
        ("integration_test", "BSD-3-Clause"),
        ("usir_rust_builder", "AGPL-3.0-only"),
    ]
    assert errors == ["pod Strange is not in cocoapods.yaml; add it with its license"]


def test_gradle(tmp_path: Path, monkeypatch) -> None:
    monkeypatch.setattr(app_licenses, "REPO_ROOT", tmp_path)
    deps = tmp_path / "deps.txt"
    write(deps, """
releaseRuntimeClasspath - Runtime classpath of /release.
+--- io.flutter:flutter_embedding_release:1.0.0-abc
|    +--- androidx.lifecycle:lifecycle-common:2.7.0 -> 2.8.7
|    |    \\--- org.jetbrains.kotlin:kotlin-stdlib:2.1.0 (*)
|    \\--- androidx.window:window-java:1.2.0
+--- project :usir_rust_builder
\\--- org.example:copyleft:1.0
""")
    listed = tmp_path / "gradle.yaml"
    write(listed, """
dependencies:
  "io.flutter:*": BSD-3-Clause
  "androidx.*:*": Apache-2.0
  "org.jetbrains.kotlin:*": Apache-2.0
  "org.example:*": MIT
  "org.example:copyleft": LGPL-2.1-only
""")
    found, errors = gradle(deps, listed)
    assert sorted(found) == [
        ("androidx.lifecycle:lifecycle-common", "Apache-2.0"),
        ("androidx.window:window-java", "Apache-2.0"),
        ("io.flutter:flutter_embedding_release", "BSD-3-Clause"),
        ("org.jetbrains.kotlin:kotlin-stdlib", "Apache-2.0"),
    ]
    assert errors == ["dependency org.example:copyleft: LGPL-2.1-only"]


def test_gradle_versions(tmp_path: Path, monkeypatch) -> None:
    # The lines are as Gradle 9.5.0 prints them.
    monkeypatch.setattr(app_licenses, "REPO_ROOT", tmp_path)
    deps = tmp_path / "deps.txt"
    write(deps, """
------------------------------------------------------------
Project ':app'
------------------------------------------------------------

+--- com.example:a:1.0 (*)
|    \\--- com.example:b:1.0 -> 1.1
+--- com.example:c -> 1.0
+--- com.example:d:{strictly [1.0,2.0[; prefer 1.5} -> 1.5
|    +--- com.example:e:[1.0,2.0) -> 1.9
|    \\--- com.example:f:1.0 -> org.example:g:2.0
+--- com.example:h:1.0 -> project :plugin
+--- project :plugin
+--- com.example:i:1.0 (c)
+--- com.example:j:1.0 -> 1.1 FAILED
\\--- something else

(c) - A dependency constraint, not a dependency.
""")
    listed = tmp_path / "gradle.yaml"
    write(listed, 'dependencies: {"*": MIT}')
    names = [f"com.example:{name}" for name in "abcdei"] + ["org.example:g"]
    assert gradle(deps, listed) == (
        [(name, "MIT") for name in names],
        [
            "Gradle did not get com.example:j:1.0 -> 1.1, nor what it brings along",
            "cannot tell which library this is: something else",
        ],
    )


def test_gradle_closed_parts(tmp_path: Path, monkeypatch) -> None:
    monkeypatch.setattr(app_licenses, "REPO_ROOT", tmp_path)
    deps = tmp_path / "deps.txt"
    write(deps, """
+--- androidx.credentials:credentials:1.6.0
\\--- com.example:closed:1.0
     \\--- com.example:closed-too:1.0
""")
    listed = tmp_path / "gradle.yaml"
    write(listed, """
dependencies:
  "androidx.*:*": Apache-2.0
closed:
  "com.example:closed": Closed
""")
    open_part = ("androidx.credentials:credentials", "Apache-2.0")
    not_listed = "dependency com.example:closed-too is not in gradle.yaml; add it with its license"
    assert gradle(deps, listed, store=True) == ([open_part, ("com.example:closed", "Closed")], [not_listed])
    assert gradle(deps, listed) == (
        [open_part],
        [not_listed, "dependency com.example:closed is closed source: only the app of the stores may have it"],
    )


def test_the_repository_lists_parse() -> None:
    import yaml

    for name in ("cocoapods.yaml", "gradle.yaml"):
        data = yaml.safe_load((app_licenses.REPO_ROOT / "app/licenses" / name).read_text(encoding="utf-8"))
        assert data
