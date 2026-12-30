# SPDX-License-Identifier: AGPL-3.0-only
"""ci.yml runs every pipeline of tools/ci/pipelines.yaml, and nothing falls through.

A pipeline listed in pipelines.yaml but not wired into ci.yml would be
selected and then never run, and the PR would still pass.
"""

import itertools
import json
import re
import subprocess
from pathlib import Path

import pytest
import yaml

from advisories import read_pip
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


def test_a_report_hears_of_a_job_that_ran_out_of_time() -> None:
    """Such a job ends as cancelled, which failure() does not count (run 51568132429): the tests
    of the night could hang for weeks, and nobody would be told. So a report compares the results
    of all the others."""
    found = []
    for path in sorted(WORKFLOWS.glob("*.yml")):
        jobs = yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"]
        for name, job in jobs.items():
            assert "failure()" not in str(job.get("if")), f"{path.name}: {name}"
        if "report" not in jobs:
            continue
        report = jobs["report"]
        needs = [report["needs"]] if isinstance(report["needs"], str) else report["needs"]
        assert set(needs) == set(jobs) - {"report"}, path.name
        if report["if"].startswith("always() && "):
            # Its script goes by the results (test_what_a_phone_build_on_main_reports).
            told = str(report["steps"][-1]["env"])
        else:
            told = report["if"]
            assert told.count(" != 'success'") == len(needs), path.name
        assert all(f"needs.{name}.result" in told for name in needs), path.name
        found.append(path.name)
    assert {"advisories.yml", "e2e-nightly.yml", "mobile-build.yml", "server-release.yml"} <= set(found)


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


def _condition(step: dict) -> str:
    """A step's condition, without what has it run after a test that failed."""
    return step["if"].removeprefix("${{ !cancelled() && ").removesuffix(" }}")


def test_a_cached_target_directory_is_pruned_and_named_by_its_toolchain() -> None:
    """All caches together may take 10 GB. A run starts from the newest cache of its kind, but
    never from what another toolchain compiled: it cannot use that. main saves the next one when
    a run had to compile something that the cache did not have."""
    read, written = set(), set()
    for path in sorted(WORKFLOWS.glob("*.yml")):
        for job in yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"].values():
            restored = {}
            for before, step in itertools.pairwise([{}, *job.get("steps", [])]):
                cached = str(step.get("with", {}).get("path", "")).split()
                target = next((name for name in cached if name.endswith("/target")), None)
                if target is None:
                    continue
                if step["uses"].startswith("actions/cache/restore@"):
                    family = step["with"]["restore-keys"]
                    assert re.search(r"-\$\{\{ hashFiles\('[^']+/rust-toolchain.toml'\) \}\}-$", family)
                    assert step["with"]["key"] == f"{family}${{{{ github.run_id }}}}"
                    restored[f"${{{{ steps.{step.get('id')}.outputs.cache-primary-key }}}}"] = family
                    read.add(family)
                else:
                    assert step["uses"].startswith("actions/cache/save@")
                    assert before["run"] == f"tools/ci/prune_cargo_target.py {target}"
                    assert _condition(before) == "github.ref == 'refs/heads/main'"
                    assert _condition(step) == f"steps.{before['id']}.outputs.compiled == 'true'"
                    written.add(restored[step["with"]["key"]])
    # A job that only reads, such as those of integration.yml, reads what another one keeps.
    assert read == written


def test_the_directory_is_kept_by_all_that_its_image_is_built_from() -> None:
    """tools/dev/env.sh takes the image it is given without a look at the sources, so the key
    of the cache has to change with each file that the build can read. That is what
    Dockerfile.dockerignore lets through, and the Dockerfile."""
    ignore = ROOT / "server" / "directory" / "Dockerfile.dockerignore"
    lines = ignore.read_text(encoding="utf-8").splitlines()
    first, *rules = [line for line in lines if line and not line.startswith("#")]
    assert first == "*" and all(rule.startswith("!") for rule in rules)
    read = [rule.removeprefix("!") for rule in rules]
    names = {f"{name}/**" if (ROOT / name).is_dir() else name for name in read}

    found = []
    for path in sorted(WORKFLOWS.glob("*.yml")):
        jobs = yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"]
        for name, job in jobs.items():
            kept = job.get("env", {}).get("USIR_DEV_DIRECTORY_IMAGE")
            if kept is None:
                continue
            found.append((path.name, name))
            # The first step that starts the environment, with those before and after it.
            starts = ["tools/dev/env.sh up" in step.get("run", "") for step in job["steps"]].index(True)
            restore = next(s["with"] for s in job["steps"][:starts] if s.get("id") == "directory")
            save = job["steps"][starts + 1]
            assert save["uses"].startswith("actions/cache/save@")
            assert set(restore) == {"path", "key"}, "an older image must not do instead"
            hashed = re.fullmatch(r"dev-directory-\$\{\{ hashFiles\((.+)\) \}\}", restore["key"])
            assert hashed, restore["key"]
            files = re.findall(r"'([^']+)'", hashed.group(1))
            assert set(files) == names | {"server/directory/Dockerfile*"}
            assert restore["path"] == save["with"]["path"] == kept
            # Only main fills the cache: what a pull request keeps, no other one can read.
            assert "github.ref == 'refs/heads/main'" in save["if"]
    assert found == [("integration.yml", "core"), ("server.yml", "devserver")]


IN_ITS_NETWORK = "sudo nsenter --net=/run/netns/usir "


def test_a_server_is_installed_in_a_network_of_its_own() -> None:
    """install.sh needs TCP 443, which the platform holds on part of the runners (#120). Docker
    has to be in the network namespace before it pulls or starts anything, and whatever talks
    to the server from "the same machine" has to be there too."""
    found = []
    for path in sorted(WORKFLOWS.glob("*.yml")):
        jobs = yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"]
        for name, job in jobs.items():
            runs = [step["run"] for step in job.get("steps", []) if "run" in step]
            if not any("/install.sh" in run for run in runs):
                continue
            found.append((path.name, name))
            assert runs[:2] == ["tools/ci/own-network.sh", "tools/dev/ci-docker-mirror.sh"], name
            for run in runs[2:]:
                talks = "/tmp/usir-install" in run and "docker compose" not in run
                assert run.startswith(IN_ITS_NETWORK) == talks, run
    assert found == [("e2e-nightly.yml", "installed"), ("server.yml", "install")]


DOCKERD = "/usr/bin/dockerd -H fd:// --containerd=/run/containerd/containerd.sock"


def test_gradle_asks_the_mirror_of_maven_central_first() -> None:
    """Maven Central turns GitHub's runners away at times, for longer than Gradle asks again
    (run 51499428256). Every job that runs Gradle reads the cache of what it downloads."""
    found = []
    for path in sorted(WORKFLOWS.glob("*.yml")):
        for name, job in yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"].items():
            steps = job.get("steps", [])
            reads = [
                i
                for i, step in enumerate(steps)
                if step.get("uses", "").startswith("actions/cache/restore@") and "~/.gradle/" in step["with"]["path"]
            ]
            for i in reads:
                assert "cp tools/ci/maven-mirror.init.gradle ~/.gradle/init.d/" in steps[i + 1]["run"]
                found.append((path.name, name))
    assert found == [
        ("advisories.yml", "packages"),
        ("e2e-nightly.yml", "app"),
        ("e2e-nightly.yml", "older-android"),
        ("licenses.yml", "app"),
        ("mobile-build.yml", "android"),
        ("store-pictures.yml", "android"),
    ]


def _own_network(tmp_path: Path, **env: str) -> tuple[subprocess.CompletedProcess, str]:
    """Runs the script on a runner that only writes down what it is asked to do as root."""
    done = tmp_path / "done"
    done.touch()
    programs = {
        "sudo": f"""
            echo "$*" >>"{done}"
            case "$*" in
              *" ss "*) printf "$LISTENING" ;;
              *" getent "*) exit "$UNRESOLVED" ;;
              tee*) cat >>"{done}" ;;
            esac""",
        "systemctl": f"printf '[Service]\\nExecStart=\\nExecStart={DOCKERD}\\n'",
        # systemd-resolved's own list of resolvers.
        "grep": "echo nameserver 192.0.2.53",
    }
    for name, does in programs.items():
        (tmp_path / name).write_text(f"#!/bin/sh\n{does}\n", encoding="utf-8")
        (tmp_path / name).chmod(0o755)
    result = subprocess.run(
        [ROOT / "tools" / "ci" / "own-network.sh"],
        env={"PATH": f"{tmp_path}:/usr/bin:/bin", "LISTENING": "", "UNRESOLVED": "0", **env},
        capture_output=True,
        text=True,
    )
    return result, done.read_text(encoding="utf-8")


def test_only_a_runner_moves_its_docker_into_another_network(tmp_path: Path) -> None:
    result, done = _own_network(tmp_path)
    assert (result.returncode, done) == (2, "")


def test_docker_starts_again_in_the_new_network(tmp_path: Path) -> None:
    result, done = _own_network(tmp_path, GITHUB_ACTIONS="true")
    assert result.returncode == 0, result.stderr
    # The runner keeps its resolvers. One that is not on its loopback comes after them.
    mine = Path("/etc/resolv.conf").read_text(encoding="utf-8")
    assert f"tee /etc/resolv.conf.usir\n{mine}nameserver 192.0.2.53\n" in done
    # The unit's own command, after the reset of it, and before Docker starts again.
    command = f"\nExecStart=\nExecStart=/usr/bin/nsenter --net=/run/netns/usir {DOCKERD}\n"
    before, after = done.split("systemctl daemon-reload\nsystemctl restart containerd docker\n")
    assert before.startswith("ip netns add usir\n")
    assert before.count(command) == 2
    assert all(line.startswith("nsenter ") for line in after.splitlines())


@pytest.mark.parametrize(
    "env", [{"LISTENING": "tcp LISTEN 0 4096 *:443 *:*\\n"}, {"UNRESOLVED": "2"}]
)
def test_a_network_that_is_of_no_use_fails_the_job(tmp_path: Path, env: dict[str, str]) -> None:
    result, _ = _own_network(tmp_path, GITHUB_ACTIONS="true", **env)
    assert result.returncode == 1
    assert "error:" in result.stderr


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


def test_what_gradle_downloads_is_cached_when_it_is_new() -> None:
    """Every run starts from the newest cache. main saves the next one when a run had to download
    something that the cache did not have, whatever it builds."""
    steps = _mobile_build()["android"]["steps"]
    restore = next(step for step in steps if step.get("id") == "gradle")
    save = next(i for i, step in enumerate(steps) if "steps.gradle." in str(step.get("with")))
    assert restore["with"]["key"] == restore["with"]["restore-keys"] + "${{ github.run_id }}"
    assert steps[save]["with"]["path"] == restore["with"]["path"]
    before = steps[save - 1]
    assert before["run"] == "tools/ci/gradle-downloads.sh"
    assert _condition(before) == "github.ref == 'refs/heads/main'"
    assert _condition(steps[save]) == f"steps.{before['id']}.outputs.new == 'true'"


def test_a_test_that_fails_on_a_phone_costs_no_package_and_no_cache() -> None:
    """Otherwise nobody hears that night whether the packages can be built, and the runs after it
    compile and download the same things again until one passes. That can take a day, and an hour
    of a machine that is hard to get each time."""
    for job, package in (("android", "packages"), ("ios", "package")):
        steps = _mobile_build()[job]["steps"]
        first = next(i for i, step in enumerate(steps) if step.get("id") == package)
        assert "prune" in [step.get("id") for step in steps[first:]]
        assert all(step["if"].startswith("${{ !cancelled() && ") for step in steps[first:])


def _told(args: list[str]) -> str:
    """A call of gh in short: open <title>, comment <number> or close <number>."""
    (path,) = (a.split("/") for a in args if a.startswith("repos/o/r/issues"))
    fields = dict(a.split("=", 1) for a in args if "=" in a)
    if "title" in fields:
        assert fields["labels[]"] == "wp0"
        return f"open {fields['title']}"
    return f"close {path[-1]}" if fields.get("state") == "closed" else f"comment {path[-2]}"


STEP_THAT_FAILED = "- [app](https://job)：build（01:02–01:03 UTC）"


def _calls_of_gh(report: dict, tmp_path: Path, open_issues: str | None, **env: str) -> list[str]:
    """What a job that reports has gh do, one argument a line. `open_issues`: None when GitHub
    lists nothing."""
    checkout, step = report["steps"]
    # The issue has to open when this fails, without the steps.
    assert checkout["continue-on-error"] is True
    assert report["permissions"] == {"actions": "read", "contents": "read", "issues": "write"}
    gh = tmp_path / "gh"
    gh.write_text(
        """#!/bin/sh
case "$*" in
  *state=open*) printf '%s\\n' "${OPEN_ISSUES?}"; exit ;;
  *actions/runs/7/jobs*) printf '%s\\n' "${JOBS?}"; exit ;;
esac
printf '%s\\n' "$@" --- >>"$CALLS"
""",
        encoding="utf-8",
    )
    gh.chmod(0o755)
    times = {"started_at": "2026-12-28T01:02:03Z", "completed_at": "2026-12-28T01:03:04Z"}
    steps = [{"name": "build", "conclusion": "failure", **times}]
    job = {"id": 1, "name": "app", "conclusion": "failure", "html_url": "https://job", "steps": steps}
    lists = {} if open_issues is None else {"OPEN_ISSUES": open_issues, "JOBS": json.dumps({"jobs": [job]})}
    written = tmp_path / "calls"
    subprocess.run(
        ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step["run"]],
        cwd=ROOT,
        env={
            "PATH": f"{tmp_path}:/usr/bin:/bin",
            "PYTHONDONTWRITEBYTECODE": "1",
            "CALLS": str(written),
            "GITHUB_REPOSITORY": "o/r",
            "GITHUB_RUN_ID": "7",
            "RUN_URL": "https://run",
            **lists,
            **env,
        },
        check=True,
    )
    return written.read_text(encoding="utf-8").split("---\n")[:-1] if written.exists() else []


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
        # Nor does a report go missing when GitHub lists nothing, neither issues nor jobs.
        ("success", "abandoned", None, [f"open {NO_MACHINE}iOS"]),
        ("success", "success", None, []),
        ("failure", "success", None, [FAILED]),
    ],
)
def test_what_a_phone_build_on_main_reports(
    tmp_path: Path, android: str, ios: str, open_issues: list[str] | None, calls: list[str]
) -> None:
    names = None if open_issues is None else "\n".join(open_issues)
    made = _calls_of_gh(_mobile_build()["report"], tmp_path, names, SHA="0123456789abcdef", ANDROID=android, IOS=ios)
    assert [_told(call.splitlines()) for call in made] == calls
    if calls[-1:] == [FAILED] and open_issues is not None:
        assert STEP_THAT_FAILED in made[-1]


def test_the_report_of_a_night_names_the_steps(tmp_path: Path) -> None:
    report = yaml.safe_load((WORKFLOWS / "e2e-nightly.yml").read_text(encoding="utf-8"))["jobs"]["report"]
    (call,) = _calls_of_gh(report, tmp_path, "")
    assert _told(call.splitlines()).startswith("open 每晚端到端测试失败：")
    assert STEP_THAT_FAILED in call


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


@pytest.mark.parametrize(
    ("job", "tool", "more"),
    [
        ("servers", "upstreams.py check", ""),
        ("servers", "rebuilt_images.py", ""),
        ("packages", "advisories.py check", " --gradle /tmp/runner/store.txt"),
    ],
)
def test_the_daily_checks_open_issues_only_on_main(job: str, tool: str, more: str, tmp_path: Path) -> None:
    jobs = yaml.safe_load((WORKFLOWS / "advisories.yml").read_text(encoding="utf-8"))["jobs"]
    step = next(step for step in jobs[job]["steps"] if f"tools/ci/{tool} " in step.get("run", ""))
    python = tmp_path / "python3"
    python.write_text('#!/bin/sh\necho "$@"\n', encoding="utf-8")
    python.chmod(0o755)

    def run(ref: str) -> str:
        env = {"PATH": f"{tmp_path}:/usr/bin:/bin", "GITHUB_REPOSITORY": "o/r", "GITHUB_REF": ref}
        env["RUNNER_TEMP"] = "/tmp/runner"
        command = ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step["run"]]
        return subprocess.run(command, env=env, check=True, capture_output=True, text=True).stdout.strip()

    assert run("refs/heads/main") == f"tools/ci/{tool} --repo o/r{more} --create"
    assert run("refs/heads/claude/wp0-trial") == f"tools/ci/{tool} --repo o/r{more}"
    assert jobs[job]["permissions"] == {"contents": "read", "issues": "write"}
    assert set(jobs["report"]["needs"]) == set(jobs) - {"report"}
    assert f"needs.{job}.result != 'success'" in jobs["report"]["if"]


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


def test_a_job_that_can_change_the_repository_installs_only_what_is_locked() -> None:
    """Whatever it installs runs within reach of a token that can push to main."""
    jobs, installed = [], set()
    for path in sorted(WORKFLOWS.glob("*.yml")):
        workflow = yaml.safe_load(path.read_text(encoding="utf-8"))
        for name, job in workflow["jobs"].items():
            if job.get("permissions", workflow["permissions"]).get("contents") != "write":
                continue
            jobs.append((path.name, name))
            lines = [line.strip() for step in job["steps"] for line in step.get("run", "").splitlines()]
            installed |= {line for line in lines if re.search(r"\b(apt-get|cargo|dart|flutter|npm|npx|pip)\b", line)}
    assert jobs == [("app-release.yml", "page"), ("server-release.yml", "publish")]
    assert installed == {"pip install -r tools/release/requirements-locked.txt"}


def test_only_the_jobs_that_sign_see_a_key() -> None:
    """The keys of the app, and that of the testers' app, are secrets of environments. What runs
    next to them can take them, so that is GitHub's own actions and one step of ours, and no
    other job asks for a secret."""
    with_secrets = []
    for path in sorted(WORKFLOWS.glob("*.yml")):
        for name, job in yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"].items():
            asks = re.search(r"\$\{\{[^}]*\bsecrets\b", yaml.safe_dump(job, width=float("inf")))
            if asks or "environment" in job or "secrets" in job:
                with_secrets.append((path.name, name))
    assert with_secrets == [("app-release.yml", "sign"), ("measuring-app.yml", "sign")]
    seen = {}
    for file, name in with_secrets:
        jobs = yaml.safe_load((WORKFLOWS / file).read_text(encoding="utf-8"))["jobs"]
        assert jobs["build"]["if"] == "inputs.trial || github.ref == 'refs/heads/main'"
        steps = jobs[name]["steps"]
        assert [re.sub("@.*", "", step.get("uses", step.get("name"))) for step in steps] == [
            "actions/checkout",
            "actions/download-artifact",
            "sign",
            "actions/upload-artifact",
        ]
        assert re.findall(r"\S+\.(?:sh|py)\b", steps[2]["run"]) == ["app/android/sign_release.sh"]
        seen[jobs[name]["environment"]] = set(re.findall(r"\bsecrets\.(\w+)", str(steps[2]["env"])))
    keys = {"ANDROID_APP_KEY", "ANDROID_UPLOAD_KEY"}
    # Whoever gets hold of the testers' key cannot sign the app.
    assert seen == {
        "${{ !inputs.trial && 'app-release' || '' }}": keys | {f"{key}_PASSWORD" for key in keys},
        "${{ !inputs.trial && 'app-testing' || '' }}": {"ANDROID_TEST_KEY", "ANDROID_TEST_KEY_PASSWORD"},
    }


def test_the_locked_packages_are_the_ones_that_the_tests_run_with() -> None:
    files = ("requirements.txt", "release/requirements-locked.txt")
    texts = [(ROOT / "tools" / name).read_text(encoding="utf-8") for name in files]
    assert "\n--require-hashes\n" in texts[1]
    usual, locked = (dict(read_pip(text)) for text in texts)
    both = usual.keys() & locked.keys()
    assert both == {"canonicaljson", "pynacl", "pyyaml"}
    assert {name: locked[name] for name in both} == {name: usual[name] for name in both}


def test_every_tracked_component_file_selects_a_pipeline() -> None:
    config = load_config()
    paths = _tracked("contracts", "server", "core", "app", "web")
    assert paths
    orphans = [p for p in paths if not select(config, [p])]
    assert orphans == []
