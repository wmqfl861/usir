# SPDX-License-Identifier: AGPL-3.0-only
"""ci.yml runs every pipeline of tools/ci/pipelines.yaml, and nothing falls through.

A pipeline listed in pipelines.yaml but not wired into ci.yml would be
selected and then never run, and the PR would still pass.
"""

import re
import subprocess
from pathlib import Path

import pytest
import yaml

from changes import load_config, select

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"


def _ci() -> dict:
    return yaml.safe_load((WORKFLOWS / "ci.yml").read_text(encoding="utf-8"))


@pytest.mark.parametrize("name", list(load_config().pipelines))
def test_every_pipeline_is_wired_into_ci(name: str) -> None:
    jobs = _ci()["jobs"]
    assert jobs["plan"]["outputs"][name] == "${{ steps.changes.outputs." + name + " }}"
    job = jobs[name]
    assert job["needs"] == "plan"
    assert job["if"] == f"needs.plan.outputs.{name} == 'true'"
    assert job["uses"] == f"./.github/workflows/{name}.yml"
    assert name in jobs["summary"]["needs"]

    workflow = yaml.safe_load((WORKFLOWS / f"{name}.yml").read_text(encoding="utf-8"))
    # PyYAML reads the key `on` as True.
    assert "workflow_call" in workflow[True]
    assert name in select(load_config(), [f".github/workflows/{name}.yml"])


def test_summary_waits_for_exactly_the_pipelines() -> None:
    jobs = _ci()["jobs"]
    assert set(jobs["summary"]["needs"]) == {"plan", "policy", *load_config().pipelines}
    assert set(jobs["plan"]["outputs"]) == set(load_config().pipelines)


def test_a_cancelled_run_reports_no_failure() -> None:
    """A push or a label cancels the run in progress. Its summary must not end as a failure,
    and it must still run after a pipeline that did not pass: a job without a condition of its
    own is skipped then, and GitHub counts a skipped check as passed."""
    ci = _ci()
    assert ci["concurrency"]["cancel-in-progress"] == "${{ github.event_name == 'pull_request' }}"
    assert ci["jobs"]["summary"]["if"] == "${{ !cancelled() }}"


def test_no_commit_of_main_goes_unchecked() -> None:
    """GitHub drops all but the newest run that waits in a concurrency group. ci.yml makes
    up for it: a run on main covers everything since the last one that passed. The notices
    of a contract change are only about their own push, so those runs never share a group."""
    plan = _ci()["jobs"]["plan"]
    assert plan["permissions"] == {"contents": "read", "actions": "read"}
    script = next(step["run"] for step in plan["steps"] if step.get("id") == "changes")
    push = script.split("push)", 1)[1].split(";;", 1)[0]
    assert "branch=main&event=push&status=success" in push
    assert 'changes.py --green "$green" --head "$GITHUB_SHA"' in push

    notify = yaml.safe_load((WORKFLOWS / "contracts-notify.yml").read_text(encoding="utf-8"))
    assert "concurrency" not in notify


def test_the_install_moves_to_another_runner_when_its_port_is_taken() -> None:
    """install.sh needs TCP 443, which the platform holds on a few runners (#120). The first
    job then installs nothing and passes, so the second one has to do all of it, and must not
    pass without having done it."""
    jobs = yaml.safe_load((WORKFLOWS / "server.yml").read_text(encoding="utf-8"))["jobs"]
    first, second = jobs["install"], jobs["install-again"]
    assert first["outputs"] == {"port_taken": "${{ steps.port.outputs.taken }}"}
    assert second["needs"] == "install"
    assert second["if"] == "needs.install.outputs.port_taken == 'true'"
    assert second["steps"] == first["steps"]
    assert "env" not in first
    assert second["env"] == {"LAST_RUNNER": "true"}

    checkout, port, *others = first["steps"]
    assert checkout["uses"].startswith("actions/checkout@")
    assert port == {"name": port["name"], "id": "port", "run": "tools/ci/tcp-443.sh"}
    free = "steps.port.outputs.taken == 'false'"
    assert {step["if"] for step in others} == {free, "failure()", "always()"}


def test_the_nightly_check_of_an_installed_server_waits_for_a_runner_with_a_free_port() -> None:
    nightly = yaml.safe_load((WORKFLOWS / "e2e-nightly.yml").read_text(encoding="utf-8"))
    checkout, port, *others = nightly["jobs"]["installed"]["steps"]
    assert checkout["uses"].startswith("actions/checkout@")
    assert port == {"name": port["name"], "id": "port", "run": "tools/ci/tcp-443.sh"}
    free = "steps.port.outputs.taken == 'false'"
    assert {step["if"] for step in others} == {free, "failure()", "always()"}


PLATFORM = 'LISTEN 0 4096 *:443 *:* users:(("outbound-proxy",pid=1938,fd=4))\\n'


@pytest.mark.parametrize(
    ("listening", "last_runner", "status", "output"),
    [
        ("", {}, 0, "taken=false\n"),
        ("", {"LAST_RUNNER": "true"}, 0, "taken=false\n"),
        (PLATFORM, {}, 0, "taken=true\n"),
        (PLATFORM * 2, {}, 0, "taken=true\n"),
        (PLATFORM, {"LAST_RUNNER": "true"}, 1, ""),
    ],
)
def test_whether_a_server_can_be_installed_on_a_runner(
    tmp_path: Path, listening: str, last_runner: dict[str, str], status: int, output: str
) -> None:
    sudo = tmp_path / "sudo"
    sudo.write_text(f"#!/bin/sh\nprintf '{listening}'\n", encoding="utf-8")
    sudo.chmod(0o755)
    written = tmp_path / "output"
    result = subprocess.run(
        [ROOT / "tools" / "ci" / "tcp-443.sh"],
        env={"PATH": f"{tmp_path}:/usr/bin:/bin", "GITHUB_OUTPUT": str(written), **last_runner},
        capture_output=True,
        text=True,
    )
    said = written.read_text(encoding="utf-8") if written.exists() else ""
    assert (result.returncode, said) == (status, output), result.stderr
    # Who has the port is on the run's page, in one annotation.
    assert result.stdout.count("\n") == (1 if listening else 0)
    assert ("outbound-proxy" in result.stdout) == bool(listening)


def _mobile_build() -> dict:
    return yaml.safe_load((WORKFLOWS / "mobile-build.yml").read_text(encoding="utf-8"))["jobs"]


def test_the_ios_build_asks_twice_for_a_machine() -> None:
    """GitHub gives a job up that has waited 15 minutes for a macOS machine. The second job
    has to do all of the first one's work, and the report has to hear of both."""
    jobs = _mobile_build()
    first, second = jobs["ios"], jobs["ios-again"]
    assert second["needs"] == "ios"
    assert second["if"] == "always() && needs.ios.result == 'abandoned'"
    for key in ("runs-on", "timeout-minutes", "steps"):
        assert second[key] == first[key]
    assert set(jobs["report"]["needs"]) == set(jobs) - {"report"}


def _told(args: list[str]) -> str:
    """A call of gh in short: open <title>, comment <number> or close <number>."""
    (path,) = (a.split("/") for a in args if a.startswith("repos/o/r/issues"))
    fields = dict(a.split("=", 1) for a in args if "=" in a)
    if "title" in fields:
        assert fields["labels[]"] == "wp0"
        return f"open {fields['title']}"
    return f"close {path[-1]}" if fields.get("state") == "closed" else f"comment {path[-2]}"


NO_MACHINE = "手机编译没有等到机器："
FAILED = "open 手机编译失败：0123456"


@pytest.mark.parametrize(
    ("android", "ios", "open_issues", "calls"),
    [
        ("success", "success", ["12 手机编译失败：92be4a6"], []),
        ("success", "abandoned", [], [f"open {NO_MACHINE}iOS"]),
        # One is enough, however many commits follow, until the platform builds.
        ("success", "abandoned", [f"34 {NO_MACHINE}iOS"], []),
        ("success", "success", [f"34 {NO_MACHINE}iOS"], ["comment 34", "close 34"]),
        (
            "abandoned",
            "success",
            [f"34 {NO_MACHINE}iOS"],
            [f"open {NO_MACHINE}Android", "comment 34", "close 34"],
        ),
        # A manual run of one platform says nothing about the other.
        ("skipped", "success", [f"33 {NO_MACHINE}Android"], []),
        # A failure is reported for every commit, a job over its time limit too.
        ("failure", "success", ["12 手机编译失败：92be4a6"], [FAILED]),
        ("success", "cancelled", [f"34 {NO_MACHINE}iOS"], [FAILED]),
        ("failure", "abandoned", [], [f"open {NO_MACHINE}iOS", FAILED]),
        # A result nobody has seen yet is not passed over in silence.
        ("success", "", [], [FAILED]),
        # Nor does a report go missing when GitHub cannot list the open issues.
        ("success", "abandoned", None, [f"open {NO_MACHINE}iOS"]),
        ("success", "success", None, []),
    ],
)
def test_what_a_phone_build_on_main_reports(
    tmp_path: Path, android: str, ios: str, open_issues: list[str] | None, calls: list[str]
) -> None:
    (step,) = _mobile_build()["report"]["steps"]
    # Lists the open issues; writes every other call down, one argument a line.
    gh = tmp_path / "gh"
    gh.write_text(
        """#!/bin/sh
case "$*" in *state=open*) printf '%s\\n' "${OPEN_ISSUES?}"; exit ;; esac
printf '%s\\n' "$@" --- >>"$CALLS"
""",
        encoding="utf-8",
    )
    gh.chmod(0o755)
    written = tmp_path / "calls"
    subprocess.run(
        ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step["run"]],
        env={
            "PATH": f"{tmp_path}:/usr/bin:/bin",
            "CALLS": str(written),
            **({} if open_issues is None else {"OPEN_ISSUES": "\n".join(open_issues)}),
            "GITHUB_REPOSITORY": "o/r",
            "RUN_URL": "https://run",
            "SHA": "0123456789abcdef",
            "ANDROID": android,
            "IOS": ios,
        },
        check=True,
    )
    made = written.read_text(encoding="utf-8") if written.exists() else ""
    assert [_told(call.splitlines()) for call in made.split("---\n")[:-1]] == calls


def _tracked(*pathspecs: str) -> list[str]:
    files = subprocess.run(
        ["git", "ls-files", "-z", "--", *pathspecs], cwd=ROOT, check=True, capture_output=True
    ).stdout.decode("utf-8")
    return [p for p in files.split("\0") if p]


def test_the_daily_advisory_check_covers_every_cargo_deny_configuration() -> None:
    workflow = yaml.safe_load((WORKFLOWS / "advisories.yml").read_text(encoding="utf-8"))
    checked = [
        step["working-directory"]
        for step in workflow["jobs"]["rust"]["steps"]
        if step.get("run") == "cargo deny --locked check advisories"
    ]
    assert sorted(checked) == sorted(str(Path(p).parent) for p in _tracked(":(glob)**/deny.toml"))
    # Every pipeline and the daily check run the same cargo-deny.
    versions = {
        name: yaml.safe_load((WORKFLOWS / f"{name}.yml").read_text(encoding="utf-8"))["env"]["CARGO_DENY_VERSION"]
        for name in ("core", "directory", "advisories")
    }
    assert len(set(versions.values())) == 1, versions


def test_the_daily_check_asks_for_updates_of_the_server_and_opens_issues_only_on_main(tmp_path: Path) -> None:
    jobs = yaml.safe_load((WORKFLOWS / "advisories.yml").read_text(encoding="utf-8"))["jobs"]
    step = jobs["servers"]["steps"][-1]
    python = tmp_path / "python3"
    python.write_text('#!/bin/sh\necho "$@"\n', encoding="utf-8")
    python.chmod(0o755)

    def run(ref: str) -> str:
        env = {"PATH": f"{tmp_path}:/usr/bin:/bin", "GITHUB_REPOSITORY": "o/r", "GITHUB_REF": ref}
        command = ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step["run"]]
        return subprocess.run(command, env=env, check=True, capture_output=True, text=True).stdout.strip()

    assert run("refs/heads/main") == "tools/ci/upstreams.py check --repo o/r --create"
    assert run("refs/heads/claude/wp0-trial") == "tools/ci/upstreams.py check --repo o/r"
    assert jobs["servers"]["permissions"] == {"contents": "read", "issues": "write"}
    assert set(jobs["report"]["needs"]) == {"rust", "servers"}


def test_downloads_are_tried_again_when_the_server_cannot_be_reached() -> None:
    """curl's --retry covers time-outs and answers like 503, but not a connection that cannot
    be made: one such moment failed the Android build of main in run 51066689571."""
    files = [*WORKFLOWS.glob("*.yml"), *(ROOT / "tools" / "ci").glob("*.sh")]
    lines = [line for file in files for line in file.read_text(encoding="utf-8").splitlines()]
    downloads = [line.strip() for line in lines if re.match(r"\s*(- run: )?curl\s", line)]
    assert downloads
    assert [line for line in downloads if "--retry-all-errors" not in line] == []


def test_apt_runs_only_for_what_the_runner_image_lacks() -> None:
    """Ubuntu's mirror can be very slow: `web / site` waited 20 minutes for it in run
    51091735158, for fonts and upgrades that Playwright's --with-deps asks for. A step that
    needs a package first asks whether the image has it (`dpkg -s ... || ... apt-get`)."""
    lines = [
        line.strip()
        for file in WORKFLOWS.glob("*.yml")
        for line in file.read_text(encoding="utf-8").splitlines()
        if not line.lstrip().startswith("#")
    ]
    assert [line for line in lines if "apt-get" in line and "||" not in line] == []
    assert [line for line in lines if "--with-deps" in line] == []


def test_every_tracked_component_file_selects_a_pipeline() -> None:
    config = load_config()
    paths = _tracked("contracts", "server", "core", "app", "web")
    assert paths
    orphans = [p for p in paths if not select(config, [p])]
    assert orphans == []
