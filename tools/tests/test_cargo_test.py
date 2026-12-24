# SPDX-License-Identifier: AGPL-3.0-only
"""Tests for tools/ci/cargo_test.py, with a cargo and test programs that are scripts."""

import json
import os
from pathlib import Path

import pytest

import cargo_test

BUILT = {"reason": "compiler-artifact", "profile": {"test": True}}


class Workspace:
    def __init__(self, root: Path, monkeypatch: pytest.MonkeyPatch) -> None:
        self.root = root
        self.messages: list[dict[str, object]] = [
            {**BUILT, "profile": {"test": False}, "manifest_path": "/serde", "executable": None},
            {"reason": "build-finished", "success": True},
        ]
        monkeypatch.setenv("PATH", f"{root}:{os.environ['PATH']}")
        monkeypatch.setenv("AT", str(root))
        self.cargo(0)

    def script(self, name: str, text: str) -> str:
        path = self.root / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(f"#!/bin/sh\n{text}\n", encoding="utf-8")
        path.chmod(0o755)
        return str(path)

    def cargo(self, code: int) -> None:
        lines = "\n".join(json.dumps(message) for message in self.messages)
        self.script("cargo", f'echo "$*" > "$AT/asked"\ncat <<"END"\n{lines}\nEND\nexit {code}')

    def crate(self, name: str, tests: int, run: str) -> None:
        """A crate with a test program: `run` is what the program does."""
        listed = "echo 'a: test'\n" * tests + "echo 'b: benchmark'"
        program = self.script(f"{name}/program", f'if [ "$1" = --list ]; then\n{listed}\nelse\n{run}\nfi')
        manifest = str(self.root / name / "Cargo.toml")
        self.messages.insert(0, {**BUILT, "manifest_path": manifest, "executable": program})
        self.cargo(0)


@pytest.fixture
def workspace(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Workspace:
    return Workspace(tmp_path, monkeypatch)


def run(at_once: int, *arguments: str) -> int:
    return cargo_test.main(["cargo_test.py", str(at_once), *arguments])


def test_as_many_at_once_as_asked(workspace: Workspace) -> None:
    """Each waits for the other one."""
    meet = 'touch "$AT/{0}"; for i in $(seq 20); do [ -e "$AT/{1}" ] && exit 0; sleep 0.05; done; exit 1'
    workspace.crate("one", 1, meet.format("here", "there"))
    workspace.crate("two", 1, meet.format("there", "here"))
    assert run(2, "--workspace", "--test", "devserver") == 0
    asked = (workspace.root / "asked").read_text(encoding="utf-8")
    assert asked == "test --no-run --message-format=json-render-diagnostics --workspace --test devserver\n"
    for name in ("here", "there"):
        (workspace.root / name).unlink()
    assert run(1) == 1


def test_the_largest_first_each_in_its_crate(
    workspace: Workspace, capfd: pytest.CaptureFixture[str]
) -> None:
    where = 'pwd; echo "$CARGO_MANIFEST_DIR" >&2'
    for name, tests in (("small", 1), ("large", 12), ("middle", 3)):
        workspace.crate(name, tests, where)
    assert run(1) == 0
    lines = capfd.readouterr().out.splitlines()
    crates = [str(workspace.root / name) for name in ("large", "middle", "small")]
    said = [f"{Path(crate).name}: {crate}" for crate in crates for _ in range(2)]
    assert lines[: len(said)] == said
    assert [line.rsplit(",")[0] for line in lines[len(said) :]] == ["", "ok large", "ok middle", "ok small"]


def test_the_others_run_after_one_has_failed(
    workspace: Workspace, capfd: pytest.CaptureFixture[str]
) -> None:
    workspace.crate("good", 1, "echo fine")
    workspace.crate("bad", 2, "echo wrong; exit 101")
    assert run(1) == 1
    out = capfd.readouterr().out
    assert "bad: wrong\ngood: fine\n" in out
    assert "\nFAILED (101) bad, 0 s\nok good, 0 s\n" in out


def test_nothing_runs_when_cargo_fails(workspace: Workspace) -> None:
    workspace.crate("one", 1, 'touch "$AT/ran"')
    workspace.cargo(101)
    with pytest.raises(SystemExit) as stopped:
        run(2)
    assert stopped.value.code == 101
    assert not (workspace.root / "ran").exists()


def test_no_programs_is_an_error(workspace: Workspace) -> None:
    assert run(2, "--test", "misspelled") == 1


@pytest.mark.parametrize("arguments", [[], ["0"], ["--workspace"], ["two"]])
def test_how_many_comes_first(arguments: list[str]) -> None:
    assert cargo_test.main(["cargo_test.py", *arguments]) == 2
