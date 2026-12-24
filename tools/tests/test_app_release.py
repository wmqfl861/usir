# SPDX-License-Identifier: AGPL-3.0-only
"""app/release/app_release.py: what may be released, the list for the app from the website, and
what is compared before somebody signs it."""

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

import pytest
import yaml

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "app/release"))

import app_release  # noqa: E402
import usir_ref as ref  # noqa: E402
from wp9 import release_ref  # noqa: E402

NOW = 1_800_000_000_000
SEED, NEXT_SEED = bytes(range(32)), bytes(range(1, 33))
CERTIFICATE = "0f" * 32
APK = b"a signed package"


def key_of(seed):
    return ref.b64url(ref.public_key(seed))


class Repository:
    """A small one with the files that a release is about."""

    def __init__(self, root):
        self.root = root
        self.constants = {
            "website_domain": "www.example.org",
            "app_id": "org.usir.app",
            "android_release_key": key_of(SEED),
            "android_cert_sha256": [":".join(["0F"] * 32)],
        }
        self.about = {"min_version_code": 1, "min_sdk": 24, "notes": {"en": "First.", "zh-Hans": "第一版。"}}
        self.version = "1.0.0+1"
        self.git("init", "-q", "-b", "main")

    def git(self, *command):
        who = ["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"]
        done = subprocess.run(
            ["git", *who, *command], cwd=self.root, check=True, capture_output=True, text=True
        )
        return done.stdout.strip()

    def write(self):
        constants = [{"name": name, "value": value} for name, value in self.constants.items()]
        for path, text in {
            app_release.PUBSPEC: f"name: usir\nversion: {self.version}\n",
            app_release.ABOUT: json.dumps(self.about),
            app_release.CONSTANTS: yaml.safe_dump({"constants": constants}),
        }.items():
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            (self.root / path).write_text(text, encoding="utf-8")

    def release(self):
        """What is here now goes out."""
        self.write()
        self.git("add", ".")
        self.git("commit", "-q", "-m", "a release")
        self.git("tag", f"app-v{self.version.partition('+')[0]}")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")

    def next(self, version="1.1.0+2", notes="Second."):
        self.version = version
        self.about["notes"] = {"en": notes, "zh-Hans": "第二版。"}


@pytest.fixture
def repo(tmp_path, monkeypatch):
    monkeypatch.setattr(app_release, "ROOT", tmp_path)
    monkeypatch.setattr(app_release, "published", lambda constants: None)
    return Repository(tmp_path)


def test_only_something_new_goes_out(repo):
    repo.write()
    assert app_release.version(trial=False) == "name=1.0.0"
    repo.release()
    with pytest.raises(
        app_release.ReleaseError, match="1.0.0 has been released.*\n.*still says what was new"
    ):
        app_release.version(trial=False)
    repo.next("1.1.0+1")
    repo.write()
    with pytest.raises(app_release.ReleaseError, match="app-v1.0.0 had the number 1: 1 in .* larger"):
        app_release.version(trial=False)
    repo.next()
    repo.write()
    assert app_release.version(trial=False) == "name=1.1.0"


def test_nothing_goes_out_with_a_placeholder(repo, capsys):
    repo.write()
    path = repo.root / app_release.CONSTANTS
    path.write_text(path.read_text().replace("- name: app_id", "- placeholder: true\n  name: app_id"))
    with pytest.raises(app_release.ReleaseError, match="placeholders in .*: app_id$"):
        app_release.version(trial=False)
    assert app_release.version(trial=True) == "name=1.0.0"
    assert "only in a trial: still placeholders" in capsys.readouterr().err


@pytest.mark.parametrize(
    "about",
    [
        {"notes": {"en": "First.", "zh-Hans": "一" * 501}},
        {"notes": {"en": "First."}},
        {"min_version_code": 2},
        {"min_sdk": "24"},
        {"url": "https://www.example.com/app.apk"},
    ],
)
def test_the_list_is_one_that_the_app_takes(repo, about):
    repo.about |= about
    repo.write()
    with pytest.raises(app_release.ReleaseError):
        app_release.version(trial=True)


def test_every_app_finds_the_key_after_a_change(repo):
    repo.release()
    repo.next()
    repo.constants["android_release_key"] = key_of(NEXT_SEED)
    repo.write()
    with pytest.raises(app_release.ReleaseError, match="app-v1.0.0 would not find the key"):
        app_release.version(trial=False)
    with pytest.raises(app_release.ReleaseError, match="not been used before"):
        app_release.new_key(key_of(NEXT_SEED), NOW)

    repo.constants["android_release_key"] = key_of(SEED)
    repo.write()
    said = app_release.new_key(key_of(NEXT_SEED), NOW)
    assert said == app_release.new_key(key_of(NEXT_SEED), NOW + 60_000)
    change = ref.sign(json.loads(said.splitlines()[-1]), SEED)
    repo.constants["android_release_key"] = key_of(NEXT_SEED)
    repo.about["next_keys"] = [change]
    repo.write()
    assert app_release.version(trial=False) == "name=1.1.0"
    versions = app_release.list_of(None, app_release.Signed("0" * 64, 1), NOW, None)
    key, _ = release_ref.read(release_ref.write(versions, NEXT_SEED), ref.public_key(SEED))
    assert key == ref.public_key(NEXT_SEED)


@pytest.fixture
def signed(repo, tmp_path, monkeypatch):
    """The packages after they were signed, and stand-ins for the programs that look at them."""
    sdk = tmp_path / "sdk"
    analyzer = """case "$2" in
      application-id) echo org.usir.app ;;
      version-name) echo 1.0.0 ;;
      version-code) echo 1 ;;
      min-sdk) echo 24 ;;
    esac"""
    signer = f"echo 'Signer #1 certificate SHA-256 digest: {CERTIFICATE}'"
    for path, text in {
        "cmdline-tools/latest/bin/apkanalyzer": analyzer,
        "build-tools/36.0.0/apksigner": signer,
        "build-tools/9.0.0/apksigner": "exit 1",
    }.items():
        (sdk / path).parent.mkdir(parents=True)
        (sdk / path).write_text(f"#!/bin/sh\n{text}\n")
        (sdk / path).chmod(0o755)
    monkeypatch.setenv("ANDROID_HOME", str(sdk))
    directory = tmp_path / "signed"
    directory.mkdir()
    (directory / "usir-1.0.0.apk").write_bytes(APK)
    return directory


def test_the_list_is_about_the_signed_package(repo, signed):
    repo.write()
    said = app_release.write_list(signed, trial=False)
    line = (signed / "release.json").read_text(encoding="utf-8")
    code = hashlib.sha256(line.strip().encode()).hexdigest()
    assert said == f"check code: {code}\nto sign:\n{line.strip()}"
    key, versions = release_ref.read(release_ref.write(json.loads(line), SEED), ref.public_key(SEED))
    assert versions["url"] == "https://www.example.org/android/usir-1.0.0.apk"
    assert (versions["sha256"], versions["size"]) == (hashlib.sha256(APK).hexdigest(), len(APK))
    assert (versions["version_name"], versions["version_code"], versions["min_sdk"]) == ("1.0.0", 1, 24)
    assert versions["notes"] == repo.about["notes"]


def test_another_package_or_certificate_is_refused(repo, signed):
    repo.version = "1.0.0+2"
    repo.write()
    with pytest.raises(app_release.ReleaseError, match="says 'org.usir.app 1.0.0 1 24' and not"):
        app_release.write_list(signed, trial=False)
    repo.version = "1.0.0+1"
    repo.constants["android_cert_sha256"] = [":".join(["AA"] * 32)]
    repo.write()
    with pytest.raises(app_release.ReleaseError, match="0F:0F:.* is not in android_cert_sha256"):
        app_release.write_list(signed, trial=False)
    assert app_release.write_list(signed, trial=True)


def test_the_website_does_not_go_back(repo, signed, monkeypatch):
    repo.write()
    monkeypatch.setattr(app_release, "published", lambda constants: {"ts": 1, "version_code": 1})
    with pytest.raises(app_release.ReleaseError, match="has version 1 already"):
        app_release.write_list(signed, trial=False)


class GitHub:
    """What ``gh`` answers about a release, its run and the log of its job with the keys. Somebody
    has made a trial with the same commit since."""

    def __init__(self, repo, versions):
        workflow = yaml.safe_load((REPO / f".github/workflows/{app_release.WORKFLOW}").read_text())
        self.of_a_trial, self.of_a_release = re.findall("'([^']+)'", workflow["jobs"]["sign"]["name"])
        self.commit = repo.git("rev-parse", "HEAD")
        self.page = versions
        self.log = [f"signed usir-1.0.0.aab {'1' * 64} 99 bytes"]
        self.log.append(f"signed usir-1.0.0.apk {hashlib.sha256(APK).hexdigest()} {len(APK)} bytes")

    def run(self, *command):
        if command[0] != "gh":
            return subprocess.run(
                command, cwd=app_release.ROOT, check=True, capture_output=True, text=True
            ).stdout
        asked = " ".join(command)
        if "release download app-v1.0.0" in asked:
            return json.dumps(self.page)
        if asked.endswith(f"runs?branch=main&status=success&head_sha={self.commit}"):
            return json.dumps({"workflow_runs": [{"id": 8}, {"id": 5}]})
        if asked.endswith("/runs/8/jobs"):
            return json.dumps({"jobs": [{"id": 9, "name": self.of_a_trial}]})
        if asked.endswith("/runs/5/jobs"):
            return json.dumps({"jobs": [{"id": 6, "name": "build"}, {"id": 7, "name": self.of_a_release}]})
        assert asked.endswith("/jobs/7/logs"), asked
        return "\n".join(f"2026-12-24T06:00:00.0000000Z {line}" for line in ["sign", *self.log, "done"])


@pytest.fixture
def github(repo, signed, monkeypatch):
    repo.release()
    app_release.write_list(signed, trial=False)
    fake = GitHub(repo, json.loads((signed / "release.json").read_text(encoding="utf-8")))
    monkeypatch.setattr(app_release, "run", fake.run)
    return fake


def test_the_check_says_what_to_sign(github):
    said = app_release.check("1.0.0", github.page["ts"])
    assert said.splitlines()[0] == f"1.0.0, number 1, commit {github.commit}"
    assert said.endswith(app_release.to_sign(github.page))


@pytest.mark.parametrize("name, value", [("sha256", "2" * 64), ("min_version_code", 9), ("extra", "x")])
def test_the_check_finds_another_list(github, name, value):
    github.page[name] = value
    with pytest.raises(app_release.ReleaseError, match="the list on GitHub is not that of"):
        app_release.check("1.0.0", github.page["ts"])


def test_the_check_finds_a_list_of_tomorrow(github):
    with pytest.raises(app_release.ReleaseError, match="a time to come"):
        app_release.check("1.0.0", github.page["ts"] - 1)


def test_the_check_finds_what_else_was_signed(github):
    github.log.append(f"signed usir-9.0.0.apk {'3' * 64} 5 bytes")
    with pytest.raises(app_release.ReleaseError, match="what was signed there .*usir-9.0.0.apk"):
        app_release.check("1.0.0", github.page["ts"])
