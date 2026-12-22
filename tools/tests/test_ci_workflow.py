# SPDX-License-Identifier: AGPL-3.0-only
"""ci.yml runs every pipeline of tools/ci/pipelines.yaml, and nothing falls through.

A pipeline listed in pipelines.yaml but not wired into ci.yml would be
selected and then never run, and the PR would still pass.
"""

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


def test_every_tracked_component_file_selects_a_pipeline() -> None:
    config = load_config()
    paths = _tracked("contracts", "server", "core", "app", "web")
    assert paths
    orphans = [p for p in paths if not select(config, [p])]
    assert orphans == []
