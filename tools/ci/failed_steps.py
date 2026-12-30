#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Which steps of a workflow run failed, and why.

    failed_steps.py RUN                   a line for each job that did not pass
    failed_steps.py RUN --log [LINES]     and what those steps printed last, 40 lines unless told
    failed_steps.py RUN --phone [SECONDS] and what the phone itself logged in the 75 seconds,
                                          unless told, until a test on it failed

RUN is the number of the run or the address of its page. GitHub is asked with `gh api`.

The end of a job's log seldom says why it failed. In many of our jobs the other steps go on,
and then the servers' logs follow, 100,000 lines of them at times. Of each step that failed this
shows the lines that look like a failure and the last ones, without the tests that passed. What
Flutter says of a test can also be in a later step, if the test ran on a phone: it is looked for
in all that follows.

The phone's lines are those that the jobs with an emulator or a simulator print after a test has
failed: about our apps, with Android from tools/ci/android-emulator.sh log. When it failed
tools/ci/device-test.sh prints; without that, it was at the end of the step.

The reports of e2e-nightly.yml and mobile-build.yml put the lines about the jobs into their
issues.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from datetime import datetime, timedelta
from typing import Any

REPOSITORY = os.environ.get("GITHUB_REPOSITORY", "wmqfl861/usir")
RUN_RE = re.compile(r"(?:https://github\.com/([\w.-]+/[\w.-]+)/actions/runs/)?(\d+)(?:/.*)?")
PASSED = (None, "success", "skipped", "neutral")  # None: not over yet
# The job of ci.yml that fails whenever another one does.
SUMMARY = "summary"
# How mobile-build.yml names the job that starts when another one got no machine.
AGAIN = " (second try)"

LINES = 40
WIDTH = 400
TIME_RE = re.compile(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)\.\d+Z ?")
COLOR_RE = re.compile(r"\x1b\[[0-9;]*m")
# With what GitHub ends the log of a step that failed, or that ran into the time limit.
END_RE = re.compile(r"##\[error\](?:Process completed with exit code \d+|The operation was canceled)\.")
# How our scripts, pytest, cargo, vitest, Flutter and compilers say what is wrong, and proptest
# with which numbers ...
WRONG_RE = re.compile(
    r"\s*(?:##\[group\])?(?:FAIL(?:ED)?\s|ERROR\s|##\[error\]|[Ee]rror(?:\[E\d+\])?:|❌)"
    r"|.*(?:\.\.\. FAILED|\bcc [0-9a-f]{64})$"
)
PANIC_RE = re.compile(r".* panicked at \S+:$")
PANIC_LINES = 3
WRONG_LINES = 30
# ... and that a test has passed.
RIGHT_RE = re.compile(r"\s*(?:##\[group\])?(?:✅|✓|PASS(?:ED)?\s)|.*\.\.\. ok$")
FLUTTER_BEGIN = "EXCEPTION CAUGHT BY FLUTTER TEST FRAMEWORK"
FLUTTER_END_RE = re.compile(r"═+")
# The parts of its stack that are not in our code.
FLUTTER_REST_RE = re.compile(r"<asynchronous suspension>|#\d+ .*\((?:package|dart):.*\)")
FLUTTER_BLOCKS = 5
# How Flutter's reporter says that a test has failed, and how the logs of Android, without the
# year, and of iOS look.
FLUTTER_FAILED_RE = re.compile(r"\d+:\d\d \+\d+(?: ~\d+)? -\d+: .* \[E\]$")
PHONE_RE = re.compile(
    r"(?:\d{4}-)?(\d\d-\d\d) (\d\d:\d\d:\d\d)\.\d{3} +(?:\d+ +\d+ [VDIWEF]|\w+ +\w+\[\d+:[0-9a-f]+\]) "
)
# A test on a phone gives up after a minute.
PHONE_SECONDS = 75

Json = dict[str, Any]
Line = tuple[str, str]  # its time, such as 2026-12-27T22:51:35, and its text


def ask(what: str) -> str:
    done = subprocess.run(["gh", "api", what], capture_output=True)
    if done.returncode:
        sys.exit(f"gh api {what}: {done.stderr.decode(errors='replace').strip()[:300]}")
    return done.stdout.decode(errors="replace")


def failed(job: Json) -> list[Json]:
    return [step for step in job["steps"] if step["conclusion"] not in PASSED]


def about(job: Json) -> str | None:
    """The line about a job, None if nothing in it has failed."""
    what = []
    for step in failed(job):
        end = "" if step["conclusion"] == "failure" else "，到了时限或者被取消"
        what.append(f"{step['name']}（{step['started_at'][11:16]}–{step['completed_at'][11:16]} UTC{end}）")
    if not what:
        if job["conclusion"] in PASSED:
            return None
        what = [job["conclusion"] if job["runner_id"] else "没有等到机器"]
    return f"- [{job['name']}]({job['html_url']})：{'，'.join(what)}"


def not_passed(run: str) -> list[Json]:
    """The jobs of a run that did not pass. `run`: where GitHub's API has it."""
    jobs = json.loads(ask(f"{run}/jobs?per_page=100"))["jobs"]
    # How that one went is all that counts, once it has a machine.
    again = {job["name"].removesuffix(AGAIN) for job in jobs if job["name"].endswith(AGAIN) and job["runner_id"]}
    jobs = [job for job in jobs if job["name"] not in again or job["runner_id"]]
    return [job for job in jobs if job["name"] != SUMMARY and about(job)]


def lines_of(log: str) -> list[Line]:
    """The lines of a job's log, each with its time. One without belongs to the line before it."""
    lines: list[Line] = []
    when = ""
    for line in COLOR_RE.sub("", log.lstrip("\ufeff")).split("\n"):
        if match := TIME_RE.match(line):
            when, line = match[1], line[match.end() :]
        lines.append((when, line.rstrip()))
    return lines


def printed(log: list[Line], step: Json, after: int) -> tuple[int, int]:
    """Where in the log of its job a step that failed begins and ends. `after`: the end of the
    one that failed before it, which can be in the same second."""
    began, over = step["started_at"][:19], step["completed_at"][:19]
    begin = after
    while begin < len(log) and log[begin][0] < began:
        begin += 1
    for at in range(begin, len(log)):
        when, text = log[at]
        if when > over:
            return begin, at
        if END_RE.match(text):
            return begin, at + 1
    return begin, len(log)


def wrong(lines: list[Line]) -> list[Line]:
    """Those that look like a failure, with the message of a panic, each of them once."""
    found: dict[str, Line] = {}
    more = 0
    for line in lines:
        if PANIC_RE.match(line[1]):
            more = 1 + PANIC_LINES
        if more or WRONG_RE.match(line[1]):
            found.setdefault(line[1], line)
        more = max(0, more - 1)
    return list(found.values())


def flutter(log: list[Line]) -> list[list[Line]]:
    """What Flutter says of each test that failed."""
    blocks: list[list[Line]] = []
    inside = False
    for line in log:
        if FLUTTER_BEGIN in line[1]:
            blocks.append([])
            inside = True
        if inside:
            if not FLUTTER_REST_RE.fullmatch(line[1]):
                blocks[-1].append(line)
            inside = not FLUTTER_END_RE.fullmatch(line[1])
    return blocks


def show(title: str, lines: list[Line]) -> None:
    print(f"\n=== {title}")
    for when, text in lines:
        print(f"{when[11:]} {text[:WIDTH]}".lstrip())


def show_log(job: Json, log: list[Line], last: int) -> None:
    first = printed(log, failed(job)[0], 0)[0]
    after = 0
    for step in failed(job):
        begin, after = printed(log, step, after)
        lines = [line for line in log[begin:after] if not RIGHT_RE.match(line[1])]
        title = f"{job['name']}: {step['name']}"
        if early := wrong(lines[: max(0, len(lines) - last)]):
            show(f"{title}, {len(early)} lines that look wrong", early[:WRONG_LINES])
        show(f"{title}, the end", lines[-last:])
    blocks = flutter(log[first:])
    for number, block in enumerate(blocks[:FLUTTER_BLOCKS], 1):
        show(f"{job['name']}: Flutter, {number} of {len(blocks)}", block)


def show_phone(job: Json, log: list[Line], seconds: int) -> None:
    """What the phone logged before each test that failed on it."""
    phone = {(f"{found[1]}T{found[2]}", text) for _, text in log if (found := PHONE_RE.match(text))}
    if not phone:
        print(f"\n=== {job['name']}: 没有手机的日志")
        return
    after = 0
    for step in failed(job):
        begin, after = printed(log, step, after)
        tests = [line for line in log[begin:after] if FLUTTER_FAILED_RE.match(line[1])]
        for when, what in tests or [(step["completed_at"][:19], step["name"])]:
            over = datetime.fromisoformat(when)
            since, until = (f"{over - timedelta(seconds=before):%m-%dT%H:%M:%S}" for before in (seconds, 0))
            # With the time that the phone writes itself.
            lines = [("", text) for at, text in sorted(phone) if since <= at <= until]
            show(f"{job['name']}: the phone before {what}, {len(lines)} lines", lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("run")
    parser.add_argument("--log", nargs="?", type=int, const=LINES, metavar="LINES")
    parser.add_argument("--phone", nargs="?", type=int, const=PHONE_SECONDS, metavar="SECONDS")
    args = parser.parse_args(argv)
    if not (run := RUN_RE.fullmatch(args.run)):
        parser.error(f"not a run: {args.run}")
    actions = f"repos/{run[1] or REPOSITORY}/actions"

    jobs = not_passed(f"{actions}/runs/{run[2]}")
    print("\n".join(line for job in jobs if (line := about(job))) or "没有失败的步骤")
    if args.log or args.phone:
        for job in jobs:
            if job["conclusion"] is None:
                print(f"\n=== {job['name']}: 还没有结束，GitHub 要等它结束才给日志")
            elif failed(job):
                log = lines_of(ask(f"{actions}/jobs/{job['id']}/logs"))
                if args.log:
                    show_log(job, log, args.log)
                if args.phone:
                    show_phone(job, log, args.phone)
    return 0


if __name__ == "__main__":
    sys.exit(main())
