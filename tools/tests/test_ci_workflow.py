# SPDX-License-Identifier: AGPL-3.0-only
"""ci.yml runs every pipeline of tools/ci/pipelines.yaml, and nothing falls through.

A pipeline listed in pipelines.yaml but not wired into ci.yml would be
selected and then never run, and the PR would still pass.
"""

import itertools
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
                    assert before["if"] == "github.ref == 'refs/heads/main'"
                    assert step["if"] == f"steps.{before['id']}.outputs.compiled == 'true'"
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


PACKAGES = ROOT / "tools" / "ci" / "mobile-packages.sh"
LOCK = """version = 4

[[package]]
name = "serde"
version = "{serde}"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "usir-core"
version = "0.0.0"
dependencies = [
 {ours}
]
"""


def _commit(repo: Path, path: str, text: str | None = None) -> str:
    """Writes the text, or one character more, into the file and commits that. Returns the
    commit."""
    file = repo / path
    file.parent.mkdir(parents=True, exist_ok=True)
    before = file.read_text(encoding="utf-8") if file.exists() else ""
    file.write_text(f"{before}." if text is None else text, encoding="utf-8")
    git = ["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@example.org"]
    subprocess.run([*git, "add", "-A"], check=True)
    subprocess.run([*git, "commit", "-q", "-m", path], check=True)
    done = subprocess.run([*git, "rev-parse", "HEAD"], check=True, capture_output=True, text=True)
    return done.stdout.strip()


@pytest.mark.parametrize(
    ("event", "passed", "wanted", "packages"),
    [
        # After a merge: what changed since the run that passed last, not only the merge.
        ("push", "before the code", "", False),
        ("push", "before the crates", "", True),
        ("push", "before the packing", "", True),
        # When nobody knows what the last run covered.
        ("push", "", "", True),
        ("push", "0" * 40, "", True),
        ("schedule", "before the code", "", True),
        ("workflow_dispatch", "before the code", "true", True),
        ("workflow_dispatch", "before the packing", "false", False),
    ],
)
def test_when_the_phones_packages_are_built(
    tmp_path: Path, event: str, passed: str, wanted: str, packages: bool
) -> None:
    origin, clone = tmp_path / "origin", tmp_path / "clone"
    subprocess.run(["git", "init", "-q", str(origin)], check=True)
    # GitHub gives out any commit.
    allow = ["config", "uploadpack.allowAnySHA1InWant", "true"]
    subprocess.run(["git", "-C", str(origin), *allow], check=True)
    commits = {}
    _commit(origin, "core/Cargo.lock", LOCK.format(serde="1.0.227", ours='"serde",'))
    commits["before the packing"] = _commit(origin, "app/lib/main.dart")
    _commit(origin, "app/android/app/build.gradle.kts")
    commits["before the crates"] = _commit(origin, "app/rust_builder/pubspec.yaml")
    lock = LOCK.format(serde="1.0.228", ours='"serde",')
    commits["before the code"] = _commit(origin, "core/Cargo.lock", lock)
    _commit(origin, "core/usir-core/src/lib.rs")
    _commit(origin, "core/Cargo.lock", lock.replace('"serde",', '"serde",\n "usir-types",'))
    # As actions/checkout does it: the last commit only.
    subprocess.run(["git", "clone", "-q", "--depth=1", f"file://{origin}", str(clone)], check=True)

    gh = tmp_path / "gh"
    gh.write_text("#!/bin/sh\necho \"$PASSED\"\n", encoding="utf-8")
    gh.chmod(0o755)
    output = tmp_path / "output"
    subprocess.run(
        [str(PACKAGES)],
        cwd=clone,
        env={
            "PATH": f"{tmp_path}:/usr/bin:/bin",
            "PASSED": commits.get(passed, passed),
            "WANTED": wanted,
            "GITHUB_EVENT_NAME": event,
            "GITHUB_REPOSITORY": "o/r",
            "GITHUB_OUTPUT": str(output),
            "GITHUB_STEP_SUMMARY": str(tmp_path / "summary"),
        },
        check=True,
    )
    assert output.read_text(encoding="utf-8") == f"packages={'true' if packages else 'false'}\n"


def test_what_says_how_the_app_is_packed_is_there() -> None:
    """A file that has moved would no longer have the packages built."""
    listed = re.search(r"^PACKED_BY=\((.*?)^\)", PACKAGES.read_text(encoding="utf-8"), re.S | re.M)
    paths = [line.split("#")[0].strip() for line in listed.group(1).splitlines()]
    assert "app/android" in paths
    assert [path for path in paths if path and not (ROOT / path).exists()] == []


def test_only_a_build_of_the_packages_keeps_what_gradle_downloads() -> None:
    """Its cache goes by the files that ask for the downloads, and is never written again: what
    the first run did not need, all later ones would download."""
    steps = _mobile_build()["android"]["steps"]
    saves = [step for step in steps if step.get("uses", "").startswith("actions/cache/save@")]
    (gradle,) = (step for step in saves if "~/.gradle/" in step["with"]["path"])
    assert "steps.packages.outputs.packages == 'true'" in gradle["if"]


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


@pytest.mark.parametrize(("job", "tool"), [("servers", "upstreams"), ("packages", "advisories")])
def test_the_daily_checks_open_issues_only_on_main(job: str, tool: str, tmp_path: Path) -> None:
    jobs = yaml.safe_load((WORKFLOWS / "advisories.yml").read_text(encoding="utf-8"))["jobs"]
    step = jobs[job]["steps"][-1]
    python = tmp_path / "python3"
    python.write_text('#!/bin/sh\necho "$@"\n', encoding="utf-8")
    python.chmod(0o755)

    def run(ref: str) -> str:
        env = {"PATH": f"{tmp_path}:/usr/bin:/bin", "GITHUB_REPOSITORY": "o/r", "GITHUB_REF": ref}
        command = ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step["run"]]
        return subprocess.run(command, env=env, check=True, capture_output=True, text=True).stdout.strip()

    assert run("refs/heads/main") == f"tools/ci/{tool}.py check --repo o/r --create"
    assert run("refs/heads/claude/wp0-trial") == f"tools/ci/{tool}.py check --repo o/r"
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


def test_every_tracked_component_file_selects_a_pipeline() -> None:
    config = load_config()
    paths = _tracked("contracts", "server", "core", "app", "web")
    assert paths
    orphans = [p for p in paths if not select(config, [p])]
    assert orphans == []
