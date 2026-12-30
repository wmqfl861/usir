# SPDX-License-Identifier: AGPL-3.0-only
import subprocess
from pathlib import Path

import pytest

from released_scripts import RELEASES, REPO_ROOT, SIGNED, check, main

SERVER = "server/synapse-modules/usir_synapse/dm/migrations/001_rooms.sql"
DIRECTORY = "server/directory/migrations/0001_init.sql"
ARCHIVE = "core/usir-store/src/schema/archive_1.sql"


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    """A repository with one script of each kind."""
    git(tmp_path, "init", "-q", "-b", "main")
    for path in (SERVER, DIRECTORY, ARCHIVE):
        write(tmp_path, path, "CREATE TABLE a (b TEXT);\n")
    commit(tmp_path)
    return tmp_path


def git(repo: Path, *arguments: str) -> None:
    who = ("-c", "user.name=ci", "-c", "user.email=ci@example.invalid", "-c", "commit.gpgsign=false")
    subprocess.run(["git", *who, *arguments], cwd=repo, check=True, capture_output=True)


def write(repo: Path, path: str, text: str) -> None:
    (repo / path).parent.mkdir(parents=True, exist_ok=True)
    (repo / path).write_text(text, encoding="utf-8")


def commit(repo: Path, *tags: str) -> None:
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "--allow-empty", "-m", "a change")
    for tag in tags:
        git(repo, "tag", tag)


def test_the_repository_keeps_what_it_has_released() -> None:
    assert main([]) == 0


def test_every_script_in_the_repository_belongs_to_a_release() -> None:
    files = subprocess.run(
        ["git", "ls-files", "-z", "*/migrations/*.sql", "*/schema/*.sql"],
        cwd=REPO_ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split("\0")
    scripts = [path for path in files if path]
    assert len(scripts) > 30
    assert [path for path in scripts if not any(brings.fullmatch(path) for _, brings in RELEASES)] == []


def test_before_the_first_release_a_script_may_change(repo: Path) -> None:
    write(repo, SERVER, "CREATE TABLE a (b BIGINT);\n")
    assert check(repo) == ([], [])


def test_a_released_script_stays_as_it_is(repo: Path) -> None:
    commit(repo, "server-v20", "app-v1.0.0")
    # The next step is a script of its own.
    write(repo, SERVER.replace("001", "002"), "ALTER TABLE a ADD COLUMN c TEXT;\n")
    commit(repo, "server-v21")
    assert check(repo) == (["server-v20", "server-v21", "app-v1.0.0"], [])
    for path in (SERVER, DIRECTORY, ARCHIVE):
        write(repo, path, "CREATE TABLE a (b TEXT, c TEXT);\n")
    assert check(repo)[1] == [
        f"{DIRECTORY}: is not what it is in server-v20",
        f"{SERVER}: is not what it is in server-v20",
        f"{ARCHIVE}: is not what it is in app-v1.0.0",
    ]


def test_a_released_script_does_not_go(repo: Path) -> None:
    commit(repo, "server-v20")
    (repo / SERVER).rename(repo / SERVER.replace("001_rooms", "001_chats"))
    assert check(repo)[1] == [f"{SERVER}: is in server-v20 and not here any more"]


def test_the_scripts_of_the_app_are_released_with_the_app(repo: Path) -> None:
    commit(repo, "server-v20")
    write(repo, ARCHIVE, "CREATE TABLE a (b BIGINT);\n")
    assert check(repo)[1] == []


def test_a_checkout_without_the_tags_is_noticed(repo: Path) -> None:
    write(repo, SIGNED, "{}\n")
    commit(repo)
    assert check(repo) == ([], ["there are releases, and none of their tags are here: git fetch --tags"])
    git(repo, "tag", "server-v20")
    assert check(repo) == (["server-v20"], [])
