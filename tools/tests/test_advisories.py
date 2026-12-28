# SPDX-License-Identifier: AGPL-3.0-only
"""tools/ci/advisories.py. The advisories are what GitHub's database said on 2026-12-23."""

from __future__ import annotations

import json
from collections.abc import Iterable
from pathlib import Path
from typing import Any
from urllib.parse import parse_qs

import advisories
import pytest
import upstreams
import yaml
from advisories import PYTHON_IMAGES, Package, Place, UpstreamError, check, spellings
from app_licenses import SWIFT_LIST

DIGEST = "@sha256:" + "0" * 64


def entry(name: str, severity: str, *about: tuple[str, str, str | None], **other: Any) -> dict[str, Any]:
    """An advisory about packages: (npm:vite, the vulnerable versions, the first one without it)."""
    return {
        "ghsa_id": name,
        "type": "reviewed",
        "severity": severity,
        "withdrawn_at": None,
        "summary": "Hello @everyone [x](https://example.org)",
        "vulnerabilities": [
            {
                "package": dict(zip(("ecosystem", "name"), package.split(":", 1), strict=True)),
                "vulnerable_version_range": versions,
                "first_patched_version": fixed,
            }
            for package, versions, fixed in about
        ],
        **other,
    }


LAUNCH_EDITOR = entry(
    "GHSA-r825-w8mm-5pxw", "medium",
    ("npm:launch-editor", "<= 2.14.1", "2.14.2"),
    ("npm:vite", ">= 8.3.0, <= 8.3.2", "8.3.3"),
    ("npm:vite", ">= 8.2.0, <= 8.2.3", "8.2.4"),
    ("npm:vite-plus", "<= 1.0.0", "1.1.0"),
)  # fmt: skip
DEV_SERVER = entry("GHSA-p4f5-76q4-ffq7", "critical", ("npm:vite", ">= 8.3.0, < 8.3.7", "8.3.7"))
IMAGE_MATH = entry("GHSA-rr9w-vmjp-9cg9", "medium", ("pip:pillow", "<= 13.0.0", None))
DUPLICATE = entry(
    "GHSA-fmhg-jj2c-g77v", "medium", ("pip:pillow", "<= 13.0.0", None), withdrawn_at="2026-12-22T00:25:50Z"
)
MACINTOSH = entry("GHSA-wqgw-9xfh-qf2g", "medium", ("pip:Pillow", "<= 12.3.0", "13.0.0"))


class Database:
    """Answers like GitHub: about every name@version, exactly as it is written."""

    def __init__(self, ecosystem: str, **known: list[dict[str, Any]]) -> None:
        self.ecosystem = ecosystem
        self.known = known
        self.questions: list[list[str]] = []

    def __call__(self, what: str) -> list[dict[str, Any]]:
        path, _, query = what.partition("?")
        assert path == "advisories"
        asked = {key: value for key, (value,) in parse_qs(query).items()}
        assert asked["per_page"] == "100"
        packages = asked["affects"].split(",")
        self.questions.append(packages)
        if asked["ecosystem"] != self.ecosystem:
            return []
        entries = [e for package in packages for e in self.known.get(package, []) if e["type"] == asked["type"]]
        return json.loads(json.dumps(entries))


def place(name: str, ecosystem: str, *packages: tuple[str, str], files: tuple[str, ...] = ()) -> Place:
    return Place(name, ecosystem, files or (name,), frozenset(Package(*package) for package in packages))


def test_every_lock_file_of_the_repository_is_read() -> None:
    names = {p.name: {package.name for package in p.packages} for p in advisories.lock_files()}
    assert all(names.values())
    assert "preact" in names["web/admin/package-lock.json"]
    assert "vite" in names["web/site/package-lock.json"]
    assert "flutter_rust_bridge" in names["app/pubspec.lock"]
    # Not what comes with Flutter, and not the server's program.
    assert "flutter" not in names["app/pubspec.lock"]
    assert "pytest" in names["server/synapse-modules/requirements-dev.txt"]
    assert "matrix-synapse" not in names["server/synapse-modules/requirements-dev.txt"]
    assert advisories.main([]) == 0


def test_the_images_with_python_are_found_where_they_are_pinned() -> None:
    images = advisories.pinned_images(upstreams.tracked(upstreams.REPO_ROOT, *upstreams.PINNING))
    assert set(images) == set(PYTHON_IMAGES)
    for pin in upstreams.repository_pins():
        if pin.image in PYTHON_IMAGES:
            files = [paths for reference, paths in images[pin.image].items() if f"v{pin.version}@" in reference]
            assert files == [list(pin.files)]


def test_npm() -> None:
    lock = {
        "lockfileVersion": 3,
        "packages": {
            "": {"name": "admin", "version": "0.0.0"},
            "node_modules/@babel/traverse": {"version": "7.23.2"},
            "node_modules/vite/node_modules/picomatch": {"version": "4.0.7"},
            "node_modules/picomatch": {"version": "2.3.1"},
            "node_modules/shared": {"resolved": "../shared", "link": True},
            "node_modules/old-chalk": {"name": "chalk", "version": "4.1.2"},
        },
    }
    assert list(advisories.read_npm(json.dumps(lock))) == [
        ("@babel/traverse", "7.23.2"), ("picomatch", "4.0.7"), ("picomatch", "2.3.1"), ("chalk", "4.1.2")
    ]  # fmt: skip


def test_dart() -> None:
    lock = """
packages:
  http:
    dependency: transitive
    description: {name: http, sha256: "00", url: "https://pub.dev"}
    source: hosted
    version: "1.1.0"
  flutter: {dependency: "direct main", description: flutter, source: sdk, version: "0.0.0"}
  usir_rust_builder: {description: {path: rust_builder, relative: true}, source: path, version: "0.0.1"}
"""
    assert list(advisories.read_pub(lock)) == [("http", "1.1.0")]


def test_python() -> None:
    text = "# pytest==1\n-r ../requirements.txt\npyyaml==6.0.5  # why\n\nPyJWT[crypto]==2.8.0\npyobjc==11.0.post1\n"
    assert list(advisories.read_pip(text)) == [("pyyaml", "6.0.5"), ("PyJWT", "2.8.0"), ("pyobjc", "11.0.post1")]
    with pytest.raises(UpstreamError, match="'pytest>=8' does not pin a version"):
        list(advisories.read_pip("pytest>=8"))
    locked = f"--require-hashes\n--only-binary :all:\ncffi==2.1.1 --hash=sha256:{'0a' * 32}\n"
    assert list(advisories.read_pip(locked)) == [("cffi", "2.1.1")]


def test_the_database_knows_a_python_package_by_more_than_one_name() -> None:
    assert spellings("pip", "Pillow") == {"Pillow", "pillow"} == spellings("pip", "pillow")
    assert {"PyYAML", "pyyaml"} < spellings("pip", "PyYAML")
    assert {"jaraco.context", "jaraco-context", "jaraco_context"} < spellings("pip", "jaraco.context")
    assert spellings("npm", "@babel/traverse") == {"@babel/traverse"}

    image = place("matrixdotorg/synapse", "pip", ("Pillow", "12.3.0"))
    github = Database("pip", **{"pillow@12.3.0": [IMAGE_MATH, DUPLICATE], "Pillow@12.3.0": [MACINTOSH]})
    (findings,) = check(image, github).values()
    # Not the one that was withdrawn.
    assert [(f.name, f.note) for f in findings] == [
        ("GHSA-rr9w-vmjp-9cg9", "中，还没有修好的版本"),
        ("GHSA-wqgw-9xfh-qf2g", "中，修好的版本 13.0.0"),
    ]
    assert findings[0].url == "https://github.com/advisories/GHSA-rr9w-vmjp-9cg9"


def test_an_advisory_about_several_packages_counts_only_for_those_it_means() -> None:
    lock = place("web/admin/package-lock.json", "npm", ("launch-editor", "2.14.2"), ("vite", "8.3.1"), ("zod", "4.1.0"))
    github = Database("npm", **{"vite@8.3.1": [LAUNCH_EDITOR, DEV_SERVER]})
    found = check(lock, github)
    assert list(found) == [("vite", "8.3.1")]
    assert [f.note for f in found[Package("vite", "8.3.1")]] == ["严重，修好的版本 8.3.7", "中，修好的版本 8.3.3、8.2.4"]
    # Once about all of them, then about the two that were named; and each time about malware too.
    assert github.questions[::2] == [
        ["launch-editor@2.14.2", "vite@8.3.1", "zod@4.1.0"], ["launch-editor@2.14.2"], ["vite@8.3.1"]
    ]  # fmt: skip


def test_packages_with_malware_in_them() -> None:
    stolen = entry("GHSA-8mgj-vmr8-frr6", "critical", ("npm:debug", "= 4.4.2", None), type="malware")
    github = Database("npm", **{"debug@4.4.2": [stolen]})
    ((finding,),) = check(place("package-lock.json", "npm", ("debug", "4.4.2")), github).values()
    assert finding.note == "恶意代码，还没有修好的版本"
    assert check(place("package-lock.json", "npm", ("debug", "4.4.3")), github) == {}


def test_a_long_lock_file_is_asked_about_in_parts() -> None:
    packages = [(f"p{n}", "1.0.0") for n in range(125)]
    known = {"p0@1.0.0": [entry("GHSA-aaaa-aaaa-aaaa", "low", ("npm:p0", "<= 1", None))]}
    known["p99@1.0.0"] = [entry("GHSA-bbbb-bbbb-bbbb", "low", ("npm:p99", "<= 1", None))]
    github = Database("npm", **known)
    assert list(check(place("package-lock.json", "npm", *packages), github)) == [("p0", "1.0.0"), ("p99", "1.0.0")]
    assert [len(asked) for asked in github.questions] == [50, 50, 50, 50, 25, 25, 1, 1, 1, 1]


def test_an_image_that_is_pinned_twice() -> None:
    old, new = f"matrixdotorg/synapse:v1.167.0{DIGEST}", f"matrixdotorg/synapse:v1.167.1{DIGEST}"
    compose, dockerfile = f"  image: {old}\n  image: {old}\n", f"FROM {new}\nFROM busybox:1{DIGEST}\n"
    images = advisories.pinned_images([("compose.yaml", compose), ("Dockerfile", dockerfile)])
    assert images == {"matrixdotorg/synapse": {old: ["compose.yaml"], new: ["Dockerfile"]}}

    def installed(reference: str) -> Iterable[Package]:
        yield Package("matrix-synapse", "1.167.1")
        yield Package("pillow", "12.3.0" if reference == old else "13.0.0")

    assert advisories.image_place("matrixdotorg/synapse", images["matrixdotorg/synapse"], installed) == place(
        "matrixdotorg/synapse", "pip", ("pillow", "12.3.0"), ("pillow", "13.0.0"), files=("Dockerfile", "compose.yaml")
    )


def test_the_libraries_of_the_android_app(tmp_path: Path) -> None:
    tree = tmp_path / "store.txt"
    tree.write_text("""
+--- io.flutter:flutter_embedding_release:1.0.0-abc
|    \\--- androidx.core:core:1.13.0 -> 1.15.0
+--- project :camera_android_camerax
|    \\--- com.google.guava:guava:31.0.1-android (*)
\\--- com.google.guava:guava:31.0.1-android
""")
    libraries = ("androidx.core:core", "1.15.0"), ("com.google.guava:guava", "31.0.1-android")
    app = place("app/android", "maven", *libraries, files=("app/android/app/build.gradle.kts",))
    assert advisories.android_place(tree) == app

    fixed = "32.0.0-android"
    files = entry("GHSA-7g45-4rm6-3mm3", "medium", ("maven:com.google.guava:guava", f"< {fixed}", fixed))
    github = Database("maven", **{"com.google.guava:guava@31.0.1-android": [files]})
    ((title, body, labels),) = Issues().report((app, check(app, github)))
    assert title == "安全公告：app/android 里的 com.google.guava:guava 31.0.1-android"
    link = "[GHSA-7g45-4rm6-3mm3](https://github.com/advisories/GHSA-7g45-4rm6-3mm3)"
    assert f"- `com.google.guava:guava` 31.0.1-android：{link}（中，修好的版本 32.0.0-android）\n" in body
    assert "- 升级：在 `app/android/app/build.gradle.kts` 里写明要修好的版本，或者升级把它带来的插件。\n" in body
    assert labels == ["security-update", "wp0", "wp9"]

    # With one that Gradle did not get, nobody knows what is in the app.
    tree.write_text("+--- androidx.core:core:1.15.0\n\\--- com.google.guava:guava:31.0.1-android FAILED\n")
    with pytest.raises(UpstreamError, match="Gradle did not get com.google.guava:guava:31.0.1-android"):
        advisories.android_place(tree)


def test_no_swift_package_goes_unnoticed() -> None:
    # Then this has to ask about them too: GitHub's database has them under "swift".
    assert yaml.safe_load(SWIFT_LIST.read_text(encoding="utf-8"))["packages"] == {}


SYNAPSE = place(
    "matrixdotorg/synapse", "pip", ("pillow", "12.3.0"), ("attrs", "26.1.0"),
    files=("server/deploy/dev/compose.yaml", "server/deploy/synapse/Dockerfile"),
)  # fmt: skip
APP = place("app/pubspec.lock", "pub", ("http", "0.13.2"))


class Issues:
    """The issues with the label, as GitHub returns them."""

    def __init__(self) -> None:
        self.opened: list[tuple[str, str, list[str]]] = []

    def get(self, what: str) -> Any:
        assert what == "repos/wmqfl861/usir/issues?state=all&labels=security-update&per_page=100"
        return [{"body": None}, *({"body": body} for _, body, _ in self.opened)]

    def report(self, *results: tuple[Place, advisories.Findings]) -> list[tuple[str, str, list[str]]]:
        before = len(self.opened)
        create = lambda *new: self.opened.append(new)  # noqa: E731
        advisories.report(list(results), "wmqfl861/usir", "https://example.org/run", self.get, create)
        return self.opened[before:]


def test_an_issue_is_opened_once_for_what_is_new() -> None:
    issues = Issues()
    assert issues.report((SYNAPSE, {})) == []

    known = {"pillow@12.3.0": [IMAGE_MATH]}
    ((title, body, labels),) = issues.report((SYNAPSE, check(SYNAPSE, Database("pip", **known))))
    assert title == "安全公告：Synapse 镜像里的 pillow 12.3.0"
    assert "- 镜像钉在：`server/deploy/dev/compose.yaml`、`server/deploy/synapse/Dockerfile`" in body
    link = "[GHSA-rr9w-vmjp-9cg9](https://github.com/advisories/GHSA-rr9w-vmjp-9cg9)"
    assert f"- `pillow` 12.3.0：{link}（中，还没有修好的版本）\n" in body
    # Nothing that others wrote in their own words.
    assert "everyone" not in body
    assert labels == ["security-update", "wp0", "wp1"]

    # The next day, whether the issue is open or was closed, and when the image is a newer one.
    assert issues.report((SYNAPSE, check(SYNAPSE, Database("pip", **known)))) == []
    newer = place("matrixdotorg/synapse", "pip", ("pillow", "13.0.0"), files=SYNAPSE.files)
    assert issues.report((newer, check(newer, Database("pip", **{"pillow@13.0.0": [IMAGE_MATH]})))) == []

    # One more: only that one.
    known["Pillow@12.3.0"] = [MACINTOSH]
    ((_, body, _),) = issues.report((SYNAPSE, check(SYNAPSE, Database("pip", **known))))
    assert ("GHSA-wqgw-9xfh-qf2g" in body, "GHSA-rr9w-vmjp-9cg9" in body) == (True, False)


def test_every_lock_file_gets_an_issue_of_its_own() -> None:
    admin, site = (place(f"web/{name}/package-lock.json", "npm", ("vite", "8.3.5")) for name in ("admin", "site"))
    github = Database("npm", **{"vite@8.3.5": [DEV_SERVER]})
    issues = Issues()
    ((title, _, labels),) = issues.report((admin, check(admin, github)), (APP, {}))
    assert title == "安全公告：web/admin/package-lock.json 里的 vite 8.3.5"
    assert labels == ["security-update", "wp0", "wp10"]
    # The one about the other file does not count for this one.
    ((title, _, _),) = issues.report((admin, check(admin, github)), (site, check(site, github)))
    assert title == "安全公告：web/site/package-lock.json 里的 vite 8.3.5"

    # Nobody owns the app's lock file alone: the on-call finds out whose package it is.
    injection = entry("GHSA-4rgh-jx4f-qfcq", "medium", ("pub:http", "< 0.13.3", "0.13.3"))
    path = entry("GHSA-9v85-q87q-g4vg", "high", ("pub:archive", "<= 3.3.7", "3.3.8"))
    app = place("app/pubspec.lock", "pub", ("http", "0.13.2"), ("archive", "3.3.7"))
    github = Database("pub", **{"http@0.13.2": [injection], "archive@3.3.7": [path]})
    ((title, _, labels),) = issues.report((app, check(app, github)))
    assert title == "安全公告：app/pubspec.lock 里的 archive 3.3.7 等 2 个包"
    assert labels == ["security-update", "wp0"]


def test_what_cannot_be_asked_about_does_not_keep_the_rest_from_it(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str], tmp_path: Path
) -> None:
    lost = place("web/admin/package-lock.json", "npm", ("vite", "8.3.5"))
    monkeypatch.setattr(advisories, "lock_files", lambda: [lost, APP])
    injection = entry("GHSA-4rgh-jx4f-qfcq", "medium", ("pub:http", "< 0.13.3", "0.13.3"))
    github = Database("pub", **{"http@0.13.2": [injection]})

    def get(what: str) -> list[dict[str, Any]]:
        if "/issues?" in what:
            return []
        if "ecosystem=npm" in what:
            raise UpstreamError("gh api: HTTP 503")
        return github(what)

    def installed(reference: str) -> Iterable[Package]:
        if "sygnal" in reference:
            raise UpstreamError(f"docker run {reference}: exit status 125")
        return [Package("matrix-synapse", "1.167.1")]

    # On a branch: the issue is printed, not opened. And Gradle did not run.
    tree = str(tmp_path / "store.txt")
    assert advisories.main(["check", "--repo", "wmqfl861/usir", "--gradle", tree], get, installed) == 1
    out, err = capsys.readouterr()
    assert "--- would open an issue: 安全公告：app/pubspec.lock 里的 http 0.13.2 (security-update, wp0)" in out
    assert "matrixdotorg/synapse: 0 packages of Python\n  no advisory" in out
    first, android, second = err.splitlines()
    assert android.startswith("error: app/android: FileNotFoundError: ")
    assert first.startswith("error: matrixdotorg/sygnal: UpstreamError: docker run matrixdotorg/sygnal:v")
    assert second == "error: web/admin/package-lock.json: UpstreamError: gh api: HTTP 503"
