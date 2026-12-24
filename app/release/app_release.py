#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""What a release of the app says about itself (docs/adr/0035-releases-of-the-app.md; who does
what is in README.md).

    app_release.py version           whether what is here can be released, and as what
    app_release.py list DIRECTORY    looks at the signed packages there and writes release.json next
                                     to them: the list that the website's app looks for updates in,
                                     without its signature
    app_release.py check VERSION     whether the list on GitHub is about the package that was signed
                                     there and says what the repository says; then what to sign
    app_release.py new-key KEY       what to sign with the key for the lists before another one, of
                                     which this is the public half, can take its place

The first two are for .github/workflows/app-release.yml. With --trial they also take what cannot
be released, and any key.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, NamedTuple

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/testvectors"))

import usir_ref as ref  # noqa: E402
import yaml  # noqa: E402
from wp9 import release_ref  # noqa: E402

REPOSITORY = "wmqfl861/usir"
WORKFLOW = "app-release.yml"
PUBSPEC = "app/pubspec.yaml"
ABOUT = "app/release/release.json"
CONSTANTS = "contracts/constants.yaml"
#: What is looked through before a release is signed: the packages are made of it, and the
#: pipeline that gets to see the keys and writes the log that this check goes by is made of it too.
REVIEWED = (f".github/workflows/{WORKFLOW}", "app", "core", "contracts", "tools")
#: What Google Play takes, the least of all places where these are shown.
MAX_NOTES = 500


class ReleaseError(Exception):
    """Something is not as it has to be; the text says what."""


class Version(NamedTuple):
    name: str
    code: int

    @property
    def tag(self) -> str:
        return f"app-v{self.name}"

    @property
    def package(self) -> str:
        """The package of the website."""
        return f"usir-{self.name}.apk"

    @property
    def bundle(self) -> str:
        """That for Google Play."""
        return f"usir-{self.name}.aab"


class Signed(NamedTuple):
    """A package after it was signed."""

    sha256: str
    size: int


# ---- What the repository says ----------------------------------------------------------------


def run(*command: str | Path) -> str:
    done = subprocess.run([str(part) for part in command], capture_output=True, text=True, cwd=ROOT)
    if done.returncode:
        raise ReleaseError(f"{' '.join(map(str, command[:3]))}: {(done.stderr or done.stdout).strip()}")
    return done.stdout


def read(path: str, commit: str | None) -> str:
    """A file as this commit has it, or as it is here."""
    return run("git", "show", f"{commit}:{path}") if commit else (ROOT / path).read_text(encoding="utf-8")


def version_at(commit: str | None) -> Version:
    found = re.search(r"^version: (\d+\.\d+\.\d+)\+([1-9]\d*)$", read(PUBSPEC, commit), re.MULTILINE)
    if not found:
        raise ReleaseError(f"{PUBSPEC}: version is not written like 1.2.0+12")
    return Version(found[1], int(found[2]))


def about_at(commit: str | None) -> dict[str, Any]:
    about = ref.parse_json(read(ABOUT, commit))
    wanted = {"min_version_code", "min_sdk", "notes"}
    # Every change of the key for the lists, for ever: an app that has not looked for long finds
    # the key of the newest list over all of them.
    if not isinstance(about, dict) or about.keys() - {"next_keys"} != wanted:
        raise ReleaseError(f"{ABOUT} has to have {', '.join(sorted(wanted))}, and may have next_keys")
    for language, text in about["notes"].items():
        if len(text) > MAX_NOTES:
            raise ReleaseError(f"{ABOUT}: the notes in {language} have more than {MAX_NOTES} characters")
    return about


def constants_at(commit: str | None) -> dict[str, Any]:
    return {constant["name"]: constant for constant in yaml.safe_load(read(CONSTANTS, commit))["constants"]}


def releases() -> dict[str, Version]:
    """Those that there have been: each has a tag."""
    return {tag: version_at(tag) for tag in run("git", "tag", "--list", "app-v*").split()}


def newest(of: dict[str, Version]) -> str | None:
    return max(of, key=lambda tag: of[tag].code, default=None)


# ---- The list --------------------------------------------------------------------------------


def key_for_lists(commit: str | None) -> bytes:
    return ref.b64url_decode(constants_at(commit)["android_release_key"]["value"])


def published(constants: dict[str, Any]) -> dict[str, Any] | None:
    """The list that is on the website now, if there is one. Nobody has looked at its signature."""
    url = f"https://{constants['website_domain']['value']}/android/release.json"
    try:
        with urllib.request.urlopen(url, timeout=60) as answer:  # noqa: S310 - it is https
            text = answer.read(release_ref.MAX_BYTES + 1).decode("utf-8")
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise ReleaseError(f"{url}: {error}") from None
    except (urllib.error.URLError, TimeoutError, UnicodeDecodeError) as error:
        raise ReleaseError(f"{url}: {error}") from None
    found = ref.parse_json(text)
    if not isinstance(found, dict) or not release_ref.fields_ok(found):
        raise ReleaseError(f"{url} is no list of versions")
    return found


def list_of(commit: str | None, package: Signed, ts: int, before: dict[str, Any] | None) -> dict[str, Any]:
    """The list for this package, before it is signed."""
    version, about = version_at(commit), about_at(commit)
    domain = constants_at(commit)["website_domain"]["value"]
    versions = {
        **about,
        "ctx": release_ref.RELEASE_CTX,
        "sha256": package.sha256,
        "size": package.size,
        "ts": ts,
        "url": f"https://{domain}/android/{version.package}",
        "v": 1,
        "version_code": version.code,
        "version_name": version.name,
    }
    if not release_ref.fields_ok(versions):
        raise ReleaseError("the app would refuse this list: see contracts/formats/android-release.md")
    if before and (ts <= before["ts"] or version.code <= before["version_code"]):
        raise ReleaseError(
            f"the website has version {before['version_code']} already, with a list of {before['ts']}"
        )
    return versions


def to_sign(versions: dict[str, Any]) -> str:
    """The code that the security review writes down, and the line for the project owner."""
    line = ref.canonical_json(versions)
    return f"check code: {hashlib.sha256(line).hexdigest()}\nto sign:\n{line.decode()}"


# ---- The commands ----------------------------------------------------------------------------


def version(trial: bool) -> str:
    now, about, before = version_at(None), about_at(None), releases()
    last = newest(before)
    problems = []
    if constants := [name for name, constant in constants_at(None).items() if constant.get("placeholder")]:
        problems.append(f"still placeholders in {CONSTANTS}: {', '.join(constants)}")
    if now.tag in before:
        problems.append(f"{now.name} has been released: raise the version in {PUBSPEC}")
    elif last and now.code <= before[last].code:
        problems.append(
            f"{last} had the number {before[last].code}: {now.code} in {PUBSPEC} has to be larger"
        )
    if last and about["notes"] == about_at(last)["notes"]:
        problems.append(f"{ABOUT} still says what was new in {last}")
    for tag in before:
        if release_ref.current_key(about.get("next_keys"), key_for_lists(tag)) != key_for_lists(None):
            problems.append(f"{tag} would not find the key of this list over next_keys in {ABOUT}")
    # The checks that the list has to pass; the package does not matter yet.
    list_of(None, Signed("0" * 64, 1), 0, None)
    if problems and not trial:
        raise ReleaseError("\n".join(problems))
    for problem in problems:
        print(f"only in a trial: {problem}", file=sys.stderr)
    # An output for the steps after this one.
    return f"name={now.name}"


def inspect(apk: Path) -> tuple[str, str]:
    """What the package says it is, and the SHA-256 of the certificate it is signed with."""
    sdk = Path(os.environ["ANDROID_HOME"])
    tools = max((sdk / "build-tools").iterdir(), key=lambda of: [int(n) for n in re.findall(r"\d+", of.name)])
    analyzer = sdk / "cmdline-tools/latest/bin/apkanalyzer"
    says = [
        run(analyzer, "manifest", what, apk).strip()
        for what in ("application-id", "version-name", "version-code", "min-sdk")
    ]
    certificates = run(tools / "apksigner", "verify", "--print-certs", apk)
    found = set(re.findall(r"certificate SHA-256 digest: ([0-9a-f]{64})", certificates))
    if len(found) != 1:
        raise ReleaseError(f"{apk.name} is signed with {len(found)} certificates")
    return " ".join(says), found.pop()


def write_list(directory: Path, trial: bool) -> str:
    now, about, constants = version_at(None), about_at(None), constants_at(None)
    apk = directory / now.package
    says, certificate = inspect(apk)
    expected = f"{constants['app_id']['value']} {now.name} {now.code} {about['min_sdk']}"
    if says != expected:
        raise ReleaseError(f"{apk.name} says {says!r} and not {expected!r}")
    fingerprint = certificate.upper()
    fingerprint = ":".join(fingerprint[at : at + 2] for at in range(0, 64, 2))
    if not trial and fingerprint not in constants.get("android_cert_sha256", {}).get("value", []):
        raise ReleaseError(f"{apk.name}: {fingerprint} is not in android_cert_sha256 of {CONSTANTS}")
    content = apk.read_bytes()
    package = Signed(hashlib.sha256(content).hexdigest(), len(content))
    versions = list_of(None, package, time.time_ns() // 1_000_000, None if trial else published(constants))
    (directory / "release.json").write_text(ref.canonical_json(versions).decode() + "\n", encoding="utf-8")
    return to_sign(versions)


def signed_there(commit: str) -> dict[str, Signed]:
    """What the job with the keys says that it has signed. Whoever can change the page on GitHub
    cannot change that."""
    runs = json.loads(
        run(
            "gh",
            "api",
            f"repos/{REPOSITORY}/actions/workflows/{WORKFLOW}/runs?branch=main&status=success&head_sha={commit}",
        )
    )
    for one in runs["workflow_runs"]:
        jobs = json.loads(run("gh", "api", f"repos/{REPOSITORY}/actions/runs/{one['id']}/jobs"))["jobs"]
        for job in jobs:
            # In a trial, whose keys are made up, it has another name.
            if job["name"] == "sign":
                log = run("gh", "api", f"repos/{REPOSITORY}/actions/jobs/{job['id']}/logs")
                lines = re.findall(r"^\S+ signed (\S+) ([0-9a-f]{64}) (\d+) bytes$", log, re.MULTILINE)
                return {name: Signed(sha256, int(size)) for name, sha256, size in lines}
    raise ReleaseError(f"no run of {WORKFLOW} on main has signed anything from {commit}")


def check(name: str, now_ms: int) -> str:
    """What the on-call and the security review find out, each for themselves."""
    before = releases()
    tag = f"app-v{name}"
    if tag not in before:
        raise ReleaseError(f"there is no {tag}: git fetch --tags origin main")
    commit = run("git", "rev-list", "-n", "1", tag).strip()
    run("git", "merge-base", "--is-ancestor", commit, "origin/main")
    signed = signed_there(commit)
    if signed.keys() != {before[tag].package, before[tag].bundle}:
        raise ReleaseError(f"what was signed there from {commit}: {', '.join(signed) or 'nothing'}")
    found = ref.parse_json(
        run(
            "gh",
            "release",
            "download",
            tag,
            "--repo",
            REPOSITORY,
            "--pattern",
            "release.json",
            "--output",
            "-",
        )
    )
    if not isinstance(found, dict) or not isinstance(found.get("ts"), int) or found["ts"] > now_ms:
        raise ReleaseError("the list on GitHub does not say when it was made, or a time to come")
    package = signed[before[tag].package]
    expected = list_of(commit, package, found["ts"], published(constants_at(commit)))
    if found != expected:
        line = ref.canonical_json(expected).decode()
        raise ReleaseError(f"the list on GitHub is not that of {commit}, which would be\n{line}")
    lines = [
        f"{name}, number {before[tag].code}, commit {commit}",
        "the list is that of the package that was signed there",
    ]
    earlier = {of: version for of, version in before.items() if version.code < before[tag].code}
    if last := newest(earlier):
        lines += [
            f"what has changed since {last}:",
            f"    git log --oneline {last}..{tag} -- {' '.join(REVIEWED)}",
        ]
    return "\n".join([*lines, to_sign(found)])


def new_key(public_key: str, now_ms: int) -> str:
    if len(ref.b64url_decode(public_key)) != 32 or public_key in read(ABOUT, None) + read(CONSTANTS, None):
        raise ReleaseError("this takes a public key that has not been used before")
    # Whoever runs this on the same day gets the same line.
    today = now_ms - now_ms % (24 * 60 * 60 * 1000)
    return to_sign({"v": 1, "ctx": release_ref.NEXT_KEY_CTX, "public_key": public_key, "ts": today})


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--trial", action="store_true")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("version")
    commands.add_parser("list").add_argument("directory", type=Path)
    commands.add_parser("check").add_argument("version")
    commands.add_parser("new-key").add_argument("key")
    args = parser.parse_args(argv)
    try:
        match args.command:
            case "version":
                print(version(args.trial))
            case "list":
                print(write_list(args.directory, args.trial))
            case "check":
                print(check(args.version, time.time_ns() // 1_000_000))
            case "new-key":
                print(new_key(args.key, time.time_ns() // 1_000_000))
    except (ReleaseError, OSError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
