# SPDX-License-Identifier: AGPL-3.0-only
"""oncall.py: what of a day on GitHub needs somebody."""

import json
import re
from datetime import UTC, datetime
from urllib.parse import parse_qs, urlsplit

import pytest

import failed_steps
import oncall
from test_failed_steps import job, step

NOW = datetime(2026, 12, 30, 2, 30, tzinfo=UTC)
GITHUB = "https://github.com/o/r"


def run(number: int, workflow: str, conclusion: str | None, at: str, event: str = "push") -> dict:
    """`at`: the day of December and the time."""
    return {
        "id": number,
        "path": f".github/workflows/{workflow}.yml",
        "conclusion": conclusion,
        "event": event,
        "head_sha": f"{number}" * 40,
        "head_branch": "main",
        "created_at": f"2026-12-{at.replace(' ', 'T')}:00Z",
        "html_url": f"{GITHUB}/actions/runs/{number}",
    }


def issue(number: int, who: str, title: str, *labels: str) -> dict:
    return {
        "number": number,
        "title": title,
        "user": {"login": who},
        "labels": [{"name": label} for label in labels],
        "created_at": "2026-12-29T08:50:35Z",
        "html_url": f"{GITHUB}/issues/{number}",
    }


def comment(number: int, who: str) -> dict:
    address = f"{GITHUB}/issues/1#issuecomment-{number}"
    return {"user": {"login": who}, "html_url": address, "updated_at": "2026-12-30T01:00:00Z"}


@pytest.fixture
def github(monkeypatch, tmp_path):
    """What GitHub answers. A day on which all is in order, for the tests to change."""
    answers: dict = {
        "runs": [
            run(1, "ci", "success", "30 01:55"),
            run(2, "mobile-build", "success", "30 01:55"),
            run(3, "nightly", "success", "29 23:45", "schedule"),
        ],
        "jobs": {},
        "workflows": {"nightly.yml": "2026-12-01T00:00:00Z"},
        "security-advisories": [],
        "issues": [],
        "issues/comments": [],
        "pulls/comments": [],
    }
    (tmp_path / "nightly.yml").write_text('on:\n  schedule:\n    - cron: "17 18 * * *" # late in the evening\n')
    (tmp_path / "ci.yml").write_text("on: push\n")

    def runs(path: str, query: dict) -> list[dict]:
        workflow = path.removeprefix("actions/").removeprefix("workflows/").removesuffix("runs").rstrip("/")
        return [
            one
            for one in sorted(answers["runs"], key=lambda one: one["created_at"], reverse=True)
            if workflow in ("", one["path"].rpartition("/")[2])
            and one["event"] == query.get("event", one["event"])
            and one["created_at"] >= query.get("created", "").removeprefix(">=")
            and (one["conclusion"] or query.get("status") != "completed")
        ]

    def ask(what: str) -> str:
        address = urlsplit(what.removeprefix("repos/o/r/"))
        path, query = address.path, {name: value[0] for name, value in parse_qs(address.query).items()}
        if found := re.fullmatch(r"actions/runs/(\d+)/jobs", path):
            return json.dumps({"jobs": answers["jobs"].get(int(found[1]), [])})
        if found := re.fullmatch(r"actions/workflows/([\w-]+\.yml)", path):
            return json.dumps({"created_at": answers["workflows"][found[1]]})
        found = runs(path, query) if path.startswith("actions/") else answers[path]
        if isinstance(found, str):
            raise SystemExit(found)
        size, page = int(query.get("per_page", 30)), int(query.get("page", 1))
        found = found[size * (page - 1) : size * page]
        return json.dumps({"workflow_runs": found} if path.startswith("actions/") else found)

    monkeypatch.setattr(failed_steps, "ask", ask)
    monkeypatch.setattr(failed_steps, "REPOSITORY", "o/r")
    monkeypatch.setattr(oncall, "WORKFLOWS", tmp_path)
    oncall.steps_of.cache_clear()
    yield answers
    oncall.steps_of.cache_clear()


def said(capsys, *arguments: str) -> dict[str, list[str]]:
    """The lines under each title."""
    assert oncall.main(list(arguments), NOW) == 0
    parts = capsys.readouterr().out.strip().split("\n\n")
    return {title[:5]: lines for title, *lines in (part.split("\n") for part in parts)}


def test_a_day_on_which_all_is_in_order(github, capsys) -> None:
    assert said(capsys) == {
        "主干最新的": ["- ci 111111111：通过（12-30 01:55 UTC）", "- mobile-build 222222222：通过（12-30 01:55 UTC）"],
        "定时的运行": ["- nightly：通过（12-29 23:45 UTC）"],
        "主干上没过": ["没有"],
        "私下报告的": ["没有"],
        "没有处理完": ["没有"],
        "流水线开的": ["没有"],
        "外面的人开": ["没有"],
    }


def test_what_failed_on_main_with_its_steps(github, capsys) -> None:
    github["runs"] += [
        run(4, "ci", "failure", "30 01:00"),
        # A newer commit came, and before the day began.
        run(5, "ci", "cancelled", "30 00:50"),
        run(6, "ci", "failure", "28 20:00"),
        # The iPhone's job got a machine at its second try.
        run(7, "mobile-build", "failure", "30 02:00"),
        # GitHub could not even read the file.
        run(8, "other", "startup_failure", "30 00:40"),
    ]
    github["jobs"] = {
        4: [job(41, "core", "failure", step("test", "failure", "13:00:00", "13:05:00"))],
        6: [job(61, "core", "failure", step("test", "failure", "13:00:00", "13:05:00"))],
        7: [job(71, "ios", "cancelled", runner=0), job(72, "ios (second try)", "success")],
    }
    found = said(capsys)
    assert found["主干最新的"][1] == "- mobile-build 777777777：通过（12-30 02:00 UTC）"
    assert found["主干上没过"] == [
        f"- [ci 444444444]({GITHUB}/actions/runs/4)（12-30 01:00 UTC）",
        f"  - [core]({GITHUB}/actions/runs/7/job/41)：test（13:00–13:05 UTC）",
        f"- [other 888888888]({GITHUB}/actions/runs/8)（12-30 00:40 UTC）",
        "  - startup_failure",
    ]
    assert "ci 666666666" in "\n".join(said(capsys, "48")["主干上没过"])


def test_what_begins_by_itself_and_did_not(github, capsys) -> None:
    # GitHub is hours late at times: half a day later it still can come.
    nightly = github["runs"].pop()
    assert said(capsys)["定时的运行"] == ["- nightly：没有开始，该在 12-28 18:17 UTC 开始的"]
    # There was no such pipeline yet.
    github["workflows"]["nightly.yml"] = "2026-12-28T19:00:00Z"
    assert said(capsys)["定时的运行"] == ["没有"]
    github["runs"].append(nightly | {"conclusion": None})
    assert said(capsys)["定时的运行"] == ["- nightly：还没有结束（12-29 23:45 UTC）"]
    # Nothing newer has come, so a time limit has cancelled it.
    github["runs"][-1] = nightly | {"conclusion": "cancelled"}
    found = said(capsys)
    assert found["定时的运行"] == ["- nightly：没过（12-29 23:45 UTC）"]
    assert found["主干上没过"] == [f"- [nightly 333333333]({GITHUB}/actions/runs/3)（12-29 23:45 UTC）", "  - cancelled"]


def test_when_it_was_to_begin() -> None:
    assert oncall.due("17", "18", "*", NOW) == datetime(2026, 12, 28, 18, 17, tzinfo=UTC)
    assert oncall.due("17", "2", "*", NOW) == datetime(2026, 12, 29, 2, 17, tzinfo=UTC)
    assert oncall.due("23", "2", "5", NOW) == datetime(2026, 12, 5, 2, 23, tzinfo=UTC)
    assert oncall.due("23", "2", "31", datetime(2026, 12, 2, tzinfo=UTC)) == datetime(2026, 10, 31, 2, 23, tzinfo=UTC)


def test_every_pipeline_that_begins_by_itself_is_known() -> None:
    texts = [path.read_text(encoding="utf-8") for path in oncall.WORKFLOWS.glob("*.yml")]
    assert sum(len(oncall.CRON_RE.findall(text)) for text in texts) == sum(text.count("- cron:") for text in texts) > 0


def test_what_is_open(github, capsys) -> None:
    github["security-advisories"] = [
        {"ghsa_id": "GHSA-1", "html_url": f"{GITHUB}/security/advisories/GHSA-1", "created_at": "2026-12-30T01:00:00Z"}
        | {"summary": "how it is done"}
    ]
    github["issues"] = [
        issue(1, "o", "a thread's own", "wp3"),
        issue(2, "github-actions[bot]", "an image was built again", "wp0", "security-update"),
        issue(3, "github-actions[bot]", "the nightly run failed", "wp0"),
        issue(4, "github-actions[bot]", "an interface has changed", "contracts", "wp7"),
        # A hundred to a page.
        *(issue(number, "o", "another") for number in range(5, 120)),
        issue(120, "somebody", "it does not start"),
    ]
    github["issues/comments"] = [comment(1, "o"), comment(2, "github-actions[bot]"), comment(3, "somebody")]
    github["pulls/comments"] = [comment(4, "somebody-else")]
    found = said(capsys)
    assert found["私下报告的"] == [f"- [GHSA-1]({GITHUB}/security/advisories/GHSA-1)（12-30 01:00 UTC）"]
    assert found["没有处理完"] == [f"- [#2 an image was built again]({GITHUB}/issues/2)（12-29 08:50 UTC）"]
    assert found["流水线开的"] == [f"- [#3 the nightly run failed]({GITHUB}/issues/3)（12-29 08:50 UTC）"]
    assert found["外面的人开"] == [
        f"- [#120 it does not start]({GITHUB}/issues/120)（12-29 08:50 UTC）",
        f"- [somebody 的评论]({GITHUB}/issues/1#issuecomment-3)（12-30 01:00 UTC）",
        f"- [somebody-else 的评论]({GITHUB}/issues/1#issuecomment-4)（12-30 01:00 UTC）",
    ]


def test_who_may_not_see_private_reports_is_told_so(github, capsys) -> None:
    github["security-advisories"] = "gh api: HTTP 403"
    assert said(capsys)["私下报告的"] == ["- 看不到：gh api: HTTP 403"]
