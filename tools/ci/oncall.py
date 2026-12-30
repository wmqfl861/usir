#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The daily look at GitHub of whoever looks after CI, in one go.

    oncall.py [HOURS]    what has happened in the last 26 hours, unless told

  - how the checks and the builds for phones went, of the newest commit on main that has them
  - how those pipelines went that begin by themselves, and which did not begin
  - which steps failed on main meanwhile
  - what is open: private reports of holes, security updates, what the pipelines have found,
    and all that people from outside the project have written

Why a step failed says `failed_steps.py RUN --log`. GitHub is asked with `gh api`. It shows the
private reports only to those who administer the repository. What is in them stays out of here:
our issues, commits and logs are public.
"""

from __future__ import annotations

import argparse
import functools
import itertools
import json
import re
import sys
from collections.abc import Iterator
from datetime import UTC, datetime, timedelta
from pathlib import Path

import failed_steps
from failed_steps import Json

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github/workflows"
CRON_RE = re.compile(r'^\s*- cron: "(\d+) (\d+) (\d+|\*) \* \*"', re.MULTILINE)
HOURS = 26
# GitHub begins them hours late, nine at times.
LATE = timedelta(hours=12)
OF_THE_NEWEST = ("ci.yml", "mobile-build.yml")

ROBOT = "github-actions[bot]"
SECURITY = "security-update"
# Issues with it are for the work packages that use what has changed. They close them.
FOR_OTHERS = "contracts"


def ask(what: str) -> Json:
    return json.loads(failed_steps.ask(f"repos/{failed_steps.REPOSITORY}/{what}"))


def every(what: str, key: str | None = None) -> Iterator[Json]:
    """All pages. `gh api --paginate` stops after the first one where a proxy is in between."""
    for page in itertools.count(1):
        found = ask(f"{what}{'&' if '?' in what else '?'}per_page=100&page={page}")
        found = found[key] if key else found
        yield from found
        if len(found) < 100:
            return


def stamp(when: datetime) -> str:
    return f"{when:%Y-%m-%dT%H:%M:%SZ}"


def clock(when: str) -> str:
    return f"{when[5:10]} {when[11:16]} UTC"


@functools.cache
def steps_of(run: int) -> list[str]:
    jobs = failed_steps.not_passed(f"repos/{failed_steps.REPOSITORY}/actions/runs/{run}")
    return [f"  {line}" for job in jobs if (line := failed_steps.about(job))]


def passed(run: Json) -> bool:
    # A run is red for GitHub when a job got no machine, also if its second try had one.
    return run["conclusion"] == "success" or (run["conclusion"] == "failure" and not steps_of(run["id"]))


def ended(run: Json) -> str:
    return "还没有结束" if run["conclusion"] is None else "通过" if passed(run) else "没过"


def needless(run: Json) -> bool:
    """Cancelled because a newer commit came. Where nothing newer comes, a time limit does that."""
    return run["conclusion"] in ("skipped", "neutral") or (run["conclusion"] == "cancelled" and run["event"] == "push")


def name(run: Json) -> str:
    return f"{run['path'].rpartition('/')[2].removesuffix('.yml')} {run['head_sha'][:9]}"


def newest() -> Iterator[str]:
    for workflow in OF_THE_NEWEST:
        for run in ask(f"actions/workflows/{workflow}/runs?branch=main&status=completed&per_page=30")["workflow_runs"]:
            if not needless(run):
                yield f"- {name(run)}：{ended(run)}（{clock(run['created_at'])}）"
                break


def due(minute: str, hour: str, day: str, now: datetime) -> datetime:
    """When it was to begin last, but for a time from which it can still be late."""
    when = (now - LATE).replace(minute=int(minute), hour=int(hour), second=0, microsecond=0)
    while when > now - LATE or (day != "*" and when.day != int(day)):
        when -= timedelta(days=1)
    return when


def by_themselves(now: datetime) -> Iterator[str]:
    for file in sorted(WORKFLOWS.glob("*.yml")):
        for cron in CRON_RE.findall(file.read_text(encoding="utf-8")):
            begin = stamp(due(*cron, now))
            runs = ask(f"actions/workflows/{file.name}/runs?event=schedule&created=%3E%3D{begin}")["workflow_runs"]
            if runs:
                yield f"- {file.stem}：{ended(runs[0])}（{clock(runs[0]['created_at'])}）"
            elif ask(f"actions/workflows/{file.name}")["created_at"][:19] < begin[:19]:
                yield f"- {file.stem}：没有开始，该在 {clock(begin)} 开始的"


def failed(since: datetime) -> Iterator[str]:
    for run in every(f"actions/runs?branch=main&created=%3E%3D{stamp(since)}", "workflow_runs"):
        if run["conclusion"] is not None and not needless(run) and not passed(run):
            yield f"- [{name(run)}]({run['html_url']})（{clock(run['created_at'])}）"
            yield from steps_of(run["id"]) or [f"  - {run['conclusion']}"]


def reports() -> Iterator[str]:
    try:
        for report in every("security-advisories?state=triage"):
            yield f"- [{report['ghsa_id']}]({report['html_url']})（{clock(report['created_at'])}）"
    except SystemExit as refused:
        yield f"- 看不到：{refused}"


def issues(since: datetime) -> tuple[list[str], list[str], list[str]]:
    """The security updates, what the pipelines have found, and what others have written."""
    ours = (failed_steps.REPOSITORY.partition("/")[0], ROBOT)
    updates, found, others = [], [], []
    for issue in every("issues?state=open"):
        labels = [label["name"] for label in issue["labels"]]
        line = f"- [#{issue['number']} {issue['title']}]({issue['html_url']})（{clock(issue['created_at'])}）"
        if issue["user"]["login"] not in ours:
            others.append(line)
        elif SECURITY in labels:
            updates.append(line)
        elif issue["user"]["login"] == ROBOT and FOR_OTHERS not in labels:
            found.append(line)
    for what in ("issues/comments", "pulls/comments"):
        for comment in every(f"{what}?since={stamp(since)}"):
            if (who := comment["user"]["login"]) not in ours:
                others.append(f"- [{who} 的评论]({comment['html_url']})（{clock(comment['updated_at'])}）")
    return updates, found, others


def main(argv: list[str] | None = None, now: datetime | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("hours", nargs="?", type=int, default=HOURS, metavar="HOURS")
    args = parser.parse_args(argv)
    now = now or datetime.now(UTC)
    since = now - timedelta(hours=args.hours)
    updates, found, others = issues(since)
    for title, lines in {
        "主干最新的检查": newest(),
        "定时的运行": by_themselves(now),
        f"主干上没过的，{args.hours} 小时以来": failed(since),
        "私下报告的漏洞（写了什么不要带到公开的地方）": reports(),
        "没有处理完的安全更新": updates,
        "流水线开的 issue，还开着的": found,
        "外面的人开的 issue 和 PR，还开着的，和新的评论": others,
    }.items():
        print(f"{title}：", *(list(lines) or ["没有"]), "", sep="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
