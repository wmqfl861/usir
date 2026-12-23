#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Have the authors of the server's programs fixed a security hole that we still have?

    upstreams.py                      the programs and versions we pin (no network)
    upstreams.py check                what their authors have published since
    upstreams.py check --create --repo OWNER/NAME
                                      and an issue for what no issue names yet

An installed server runs Synapse, PostgreSQL, Caddy, HAProxy, coturn, Valkey and Sygnal,
each pinned by version and digest. The public databases of holes come too late for them: six
days after Synapse 1.167.1 closed five critical ones (2026-12-17), neither GitHub's
advisory database nor OSV had an entry, nor for the eleven of 1.157.2 from July. So this
asks where the authors publish:

- The security advisories of the program's repository. Does one cover our version?
- The releases after our version. Do their notes speak of a security fix? coturn writes
  its advisories days after the release or not at all, and some of Valkey's name the
  wrong versions.
- PostgreSQL has neither on GitHub. A newer minor release counts, because most of them
  close a hole, and so does the end of support.
- HAProxy publishes on a site of its own and seldom says that a fix is about security. A
  newer release of our branch counts; the list of what is wrong with ours is linked. Most
  of it is about HTTP and QUIC, and we only copy bytes with it.

The system packages inside the images are not covered. The Python packages in them are
advisories.py's, like the lock files.

.github/workflows/advisories.yml runs this every day. An advisory or a release that an
issue with the label names already, open or closed, does not open another one.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from datetime import datetime, timedelta
from pathlib import Path
from typing import Any

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS / "ci"))

import owners as owners_mod  # noqa: E402

REPO_ROOT = TOOLS.parent
LABEL = "security-update"
ON_CALL = "wp0"

# Image -> the program as people call it, and its repository on GitHub.
UPSTREAMS: dict[str, tuple[str, str | None]] = {
    "matrixdotorg/synapse": ("Synapse", "element-hq/synapse"),
    "matrixdotorg/sygnal": ("Sygnal", "element-hq/sygnal"),
    "caddy": ("Caddy", "caddyserver/caddy"),
    "haproxy": ("HAProxy", None),
    "coturn/coturn": ("coturn", "coturn/coturn"),
    "valkey/valkey": ("Valkey", "valkey-io/valkey"),
    "postgres": ("PostgreSQL", None),
}
# Pinned as well, and why nobody is asked about them.
NOT_ASKED = {
    "axllent/mailpit": "only in the development environment",
    "node": "builds the pages of the backend, is not in the result",
    "busybox": "carries the built pages, nothing of it runs as a service",
    "rust": "builds the directory service, is not in the result",
    "gcr.io/distroless/cc-debian13": "system packages only, without releases or advisories of its own",
}
POSTGRES_VERSIONS = "https://www.postgresql.org/versions.json"
# One for each branch (3.4, supported until 2031).
HAPROXY_RELEASES = "https://www.haproxy.org/download/{branch}/src/releases.json"

PIN_RE = re.compile(r"^\s*(?:image:|FROM)\s.*?([a-z0-9][a-z0-9./-]*):([\w.-]+)@sha256:[0-9a-f]{64}\b", re.MULTILINE)
MIRROR_RE = re.compile(r"^(?:docker\.io/(?:library/)?|mirror\.gcr\.io/library/)")
# The files that pin images.
PINNING = (":(glob)**/*compose*.yaml", ":(glob)**/*Dockerfile*", ".github/workflows")

# 1.167.1, v2.11.0-beta.2, 1.113.0rc1. "4.6.2r5" is coturn's fifth build of 4.6.2.
_NUMBER = r"v?\.?(\d+(?:\.\d+)+)(-?(?:rc|alpha|beta)\.?\d+)?"
NUMBER_RE = re.compile(_NUMBER)
LOW_RE = re.compile(r"(?:>=|=>|>)\s*" + _NUMBER)
HIGH_RE = re.compile(r"(<=|=<|<)\s*" + _NUMBER)
TAG_RE = re.compile(r"v?\d+(?:\.\d+)+")
ADVISORY_RE = re.compile(r"GHSA(?:-[0-9a-z]{4}){3}")

# What the notes of a release say when it closes a hole: an identifier, "Security fixes",
# "Upgrade urgency SECURITY", or a heading that is just "Security". Not "SECURITY.md",
# "Content-Security-Policy" or "security best practices".
SECURITY_RE = re.compile(
    r"\bCVE-\d{4}-\d{4,}|\bGHSA(?:-[0-9a-z]{4}){3}|\bvulnerabilit|\burgency:? security\b"
    r"|\bsecurity[- ](?:fix|patch|release|update|advisor|issue|bug|hole|hardening)"
    r"|^[\s#*-]*security[\s*:]*$",
    re.IGNORECASE | re.MULTILINE,
)
SEVERITIES = {"critical": "严重", "high": "高", "medium": "中", "low": "低"}
# Valkey releases a fix for all of its branches (9.2, 9.1, 9.0, ...) within hours, so ours
# has it when another branch was not released later than this after it.
SAME_ROUND = timedelta(days=1)

# Numbers up to the fourth, then 0 for a pre-release and 1 for a release.
Version = tuple[int, ...]


class UpstreamError(Exception):
    """An answer that cannot be used; the check has to be looked at."""


def version(number: str, pre: str | None = None) -> Version:
    parts = [int(p) for p in number.split(".")][:4]
    return (*parts, *([0] * (4 - len(parts))), 0 if pre else 1)


def versions(text: str) -> list[Version]:
    return [version(m[1], m[2]) for m in NUMBER_RE.finditer(text)]


@dataclass(frozen=True)
class Pin:
    image: str
    version: str
    files: tuple[str, ...]


def pins(files: Iterable[tuple[str, str]]) -> list[Pin]:
    """The images that the files (path and text) pin by version and digest."""
    found: dict[tuple[str, str], list[str]] = {}
    for path, text in files:
        for match in PIN_RE.finditer(text):
            image = MIRROR_RE.sub("", match[1])
            if image in NOT_ASKED:
                continue
            if image not in UPSTREAMS:
                raise UpstreamError(
                    f"{path}: who publishes the security updates of {image}? "
                    "Add it to UPSTREAMS or NOT_ASKED in tools/ci/upstreams.py"
                )
            number = NUMBER_RE.match(match[2])
            if not number:
                raise UpstreamError(f"{path}: {image}:{match[2]} does not say which release it is (18.7, not 18)")
            names = found.setdefault((image, number[1]), [])
            if path not in names:
                names.append(path)
    return [Pin(image, number, tuple(paths)) for (image, number), paths in sorted(found.items())]


def tracked(root: Path, *patterns: str) -> list[tuple[str, str]]:
    """Path and text of the repository's files that match."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", *patterns], cwd=root, check=True, capture_output=True, text=True
    ).stdout
    return [(name, (root / name).read_text(encoding="utf-8")) for name in listed.split("\0") if name]


def repository_pins(root: Path = REPO_ROOT) -> list[Pin]:
    return pins(tracked(root, *PINNING))


@dataclass(frozen=True)
class Finding:
    """One thing that the authors published: a release with a security fix, or an advisory."""

    url: str
    name: str
    note: str


@dataclass
class Result:
    program: str
    pin: Pin
    updates: list[Finding] = field(default_factory=list)
    advisories: list[Finding] = field(default_factory=list)
    # Newer, without a fix that we lack, as far as their notes say.
    others: list[str] = field(default_factory=list)

    @property
    def findings(self) -> list[Finding]:
        return self.updates + self.advisories


def covers(vulnerability: dict[str, Any], pinned: Version) -> bool | None:
    """Does this entry of an advisory cover the version? None when it does not say.

    The authors fill in the versions by hand: "< 1.167.1", "<1.138.3, =1.139.0",
    "v2.4.0 and later", "<= 9.1.1, <= 9.0.5" for one branch each, or nothing. The version
    with the fix is the more reliable of the two fields.
    """
    affected = vulnerability.get("vulnerable_version_range") or ""
    low = [version(m[1], m[2]) for m in LOW_RE.finditer(affected)]
    if low and pinned < min(low):
        return False
    fixed = versions(vulnerability.get("patched_versions") or "")
    if fixed:
        # Fixed in the newest branch, or in the branch that we use.
        return not (pinned >= max(fixed) or any(f[:2] == pinned[:2] and pinned >= f for f in fixed))
    high = [(m[1], version(m[2], m[3])) for m in HIGH_RE.finditer(affected)]
    if high:
        return any(pinned < v or (pinned == v and sign != "<") for sign, v in high)
    return None


def affected(advisory: dict[str, Any], pinned: Version, released: str) -> bool:
    answers = [covers(v, pinned) for v in advisory.get("vulnerabilities") or []]
    if any(answers):
        return True
    if answers and None not in answers:
        return False
    # It does not say. Then it counts if it is younger than the release that we use.
    return advisory["published_at"] > released


Get = Callable[[str], Any]


def check_github(result: Result, repo: str, get: Get) -> None:
    pinned = version(result.pin.version)
    releases = {
        r["tag_name"]: r
        for r in get(f"repos/{repo}/releases?per_page=100")
        if TAG_RE.fullmatch(r["tag_name"]) and not r["prerelease"] and not r["draft"]
    }
    ours = next((r for tag, r in releases.items() if versions(tag) == [pinned]), None)
    if ours is None:
        raise UpstreamError(f"{repo} has no release {result.pin.version} among its last ones")
    for tag, release in sorted(releases.items(), key=lambda item: versions(item[0]), reverse=True):
        newer = versions(tag)[0]
        if newer <= pinned:
            continue
        number = tag.removeprefix("v")
        later = datetime.fromisoformat(release["published_at"]) - datetime.fromisoformat(ours["published_at"])
        in_ours = newer[:2] != pinned[:2] and later <= SAME_ROUND
        if SECURITY_RE.search(release["body"] or "") and not in_ours:
            url = f"https://github.com/{repo}/releases/tag/{tag}"
            result.updates.append(Finding(url, number, release["published_at"][:10]))
        else:
            result.others.append(number)
    for advisory in get(f"repos/{repo}/security-advisories?state=published&per_page=100"):
        name = advisory["ghsa_id"]
        if advisory.get("withdrawn_at") or not ADVISORY_RE.fullmatch(name):
            continue
        if affected(advisory, pinned, ours["published_at"]):
            url = f"https://github.com/{repo}/security/advisories/{name}"
            result.advisories.append(Finding(url, name, SEVERITIES.get(advisory["severity"], "没有定级")))


def check_postgres(result: Result, get: Get) -> None:
    major, minor = result.pin.version.split(".")
    row = next((r for r in get(POSTGRES_VERSIONS) if str(r["major"]) == major), None)
    if row is None:
        raise UpstreamError(f"{POSTGRES_VERSIONS} has no PostgreSQL {major}")
    latest = int(row["latestMinor"])
    if latest > int(minor):
        number = f"{major}.{latest}"
        date = re.sub(r"[^0-9-]", "", str(row["relDate"]))
        result.updates.append(Finding(f"https://www.postgresql.org/docs/release/{number}/", number, date))
    if not row["supported"]:
        url = f"https://www.postgresql.org/support/versioning/#{major}"
        result.advisories.append(Finding(url, f"PostgreSQL {major}", "不再维护"))


def check_haproxy(result: Result, get: Get) -> None:
    ours = result.pin.version
    url = HAPROXY_RELEASES.format(branch=".".join(ours.split(".")[:2]))
    latest = str(get(url)["latest_release"])
    if not TAG_RE.fullmatch(latest):
        raise UpstreamError(f"{url} does not say which release is the latest")
    if versions(latest)[0] > version(ours):
        # The page belongs to our version. What follows the # keeps the releases apart.
        known = f"https://www.haproxy.org/bugs/bugs-{ours}.html#{latest}"
        note = f"链接是 {ours} 已知的错误；我们只用它转发 TCP，只和 HTTP、QUIC 有关的不用管"
        result.updates.append(Finding(known, latest, note))


# How to ask about those that are not on GitHub.
ELSEWHERE: dict[str, Callable[[Result, Get], None]] = {"postgres": check_postgres, "haproxy": check_haproxy}


def check(pin: Pin, get: Get) -> Result:
    program, repo = UPSTREAMS[pin.image]
    result = Result(program, pin)
    if repo:
        check_github(result, repo, get)
    else:
        ELSEWHERE[pin.image](result, get)
    return result


def gh_api(*arguments: str) -> Any:
    for pause in (5, 30, 0):
        done = subprocess.run(["gh", "api", *arguments], capture_output=True, text=True)
        if done.returncode == 0:
            return json.loads(done.stdout)
        time.sleep(pause)
    raise UpstreamError(f"gh api {arguments[-1]}: {done.stderr.strip()[:300]}")


def fetch_all(what: str) -> list[Any]:
    """Every page of a list of GitHub's API."""
    return [item for page in gh_api("--paginate", "--slurp", what) for item in page]


def fetch(what: str) -> Any:
    """An answer of GitHub's API, or of another server when it is a whole address."""
    if not what.startswith("https://"):
        return gh_api(what)
    try:
        with urllib.request.urlopen(what, timeout=30) as answer:  # noqa: S310 - https only, see above
            return json.load(answer)
    except (urllib.error.URLError, TimeoutError, ValueError) as error:
        raise UpstreamError(f"{what}: {error}") from error


def issue(result: Result, run_url: str) -> tuple[str, str]:
    """Title and body. Of what the authors wrote, only numbers and identifiers go in."""
    pinned = result.pin.version
    if result.updates:
        title = f"上游的安全更新：{result.program} {result.updates[0].name}（现在用 {pinned}）"
    else:
        names = [f.name for f in result.advisories]
        more = f" 等 {len(names)} 条" if len(names) > 1 else ""
        title = f"上游的安全公告：{result.program} {pinned} 受影响（{names[0]}{more}）"
    lines = [f"{result.program} 的作者公布了安全更新或公告，我们钉的 {pinned} 还没有修好。", ""]
    lines.append("- 钉在：" + "、".join(f"`{path}`" for path in result.pin.files))
    for finding in result.updates:
        lines.append(f"- 带安全修正的版本：[{finding.name}]({finding.url})（{finding.note}）")
    for finding in result.advisories:
        lines.append(f"- 影响到 {pinned} 的公告：[{finding.name}]({finding.url})（{finding.note}）")
    lines += [
        "",
        "看过以后二选一：",
        "",
        "- 升级：标签和摘要一起换，开发环境和安装脚本用同一个版本。同一个 PR 里照 "
        "`server/deploy/RELEASES.md` 加一版，自建服务器的运营者靠它知道要升级。",
        "- 不受影响：写明理由，关掉这一条。",
        "",
        "上面列出的，关掉以后不会再提醒；以后有新的会另开一条。",
        "",
        f"由 `tools/ci/upstreams.py` 每天检查。运行记录：{run_url}",
    ]
    return title, "\n".join(lines)


def labels(files: Iterable[str]) -> list[str]:
    """The on-call, and who owns the files that pin the program."""
    owners = owners_mod.load_owners(REPO_ROOT / owners_mod.OWNERS_FILE)
    responsible = {owners.responsible_for(path) for path in files} - {owners_mod.SHARED}
    return [LABEL, *sorted({ON_CALL, *responsible})]


def issue_bodies(repo: str, get_all: Get) -> list[str]:
    """What the issues with the label say, the closed ones too."""
    return [item["body"] or "" for item in get_all(f"repos/{repo}/issues?state=all&labels={LABEL}&per_page=100")]


Create = Callable[[str, str, list[str]], None]


def opener(repo: str | None, create: bool) -> Create:
    """Opens an issue, or only prints it."""

    def opened(title: str, body: str, names: list[str]) -> None:
        if not create:
            print(f"--- would open an issue: {title} ({', '.join(names)})\n{body}\n")
            return
        command = ["gh", "api", f"repos/{repo}/issues", "--jq", ".html_url", "-f", f"title={title}"]
        command += ["-f", f"body={body}", *(part for name in names for part in ("-f", f"labels[]={name}"))]
        subprocess.run(command, check=True)

    return opened


def report(results: list[Result], repo: str, run_url: str, get_all: Get, create: Create) -> None:
    """Open an issue for every program with a finding that no issue names yet."""
    if not any(result.findings for result in results):
        return
    named = "\n".join(issue_bodies(repo, get_all))
    for result in results:
        if not result.findings:
            continue
        if all(f"]({finding.url})" in named for finding in result.findings):
            print(f"{result.program}: an issue names all of it already")
            continue
        create(*issue(result, run_url), labels(result.pin.files))


def print_result(result: Result) -> None:
    print(f"{result.program} {result.pin.version} ({', '.join(result.pin.files)})")
    for finding in result.updates:
        print(f"  security update {finding.name}, {finding.note}: {finding.url}")
    for finding in result.advisories:
        print(f"  advisory {finding.name} ({finding.note}): {finding.url}")
    if result.others:
        print(f"  newer, without a security fix that we lack: {', '.join(result.others)}")
    if not result.findings:
        print("  no security update that we lack")


def main(argv: list[str] | None = None, get: Get = fetch, get_all: Get = fetch_all) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command")
    p = sub.add_parser("check", help="ask the authors what they have published")
    p.add_argument("--create", action="store_true", help="open the issues (default: print them)")
    p.add_argument("--repo", help="OWNER/NAME, needed with --create")
    args = parser.parse_args(argv)
    if args.command and args.create and not args.repo:
        parser.error("--create needs --repo")

    try:
        pinned = repository_pins()
    except UpstreamError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    if not args.command:
        for pin in pinned:
            print(f"{UPSTREAMS[pin.image][0]} {pin.version}: {', '.join(pin.files)}")
        return 0

    results: list[Result] = []
    errors: list[str] = []
    for pin in pinned:
        try:
            result = check(pin, get)
        except (UpstreamError, KeyError, TypeError, ValueError) as error:
            # The others are still asked.
            errors.append(f"{UPSTREAMS[pin.image][0]}: {type(error).__name__}: {error}")
            continue
        results.append(result)
        print_result(result)

    if args.repo:
        report(results, args.repo, os.environ.get("RUN_URL", "没有"), get_all, opener(args.repo, args.create))
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
