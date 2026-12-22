# SPDX-License-Identifier: AGPL-3.0-only
"""bin/logout-all: every device logs in again (server/deploy/logout-all.sh and .sql).

What the SQL does to a real Synapse is in tests/integration/test_synapse.py (SQLite) and
in tests/e2e/wp1/backup_restore.sh (an installed server on PostgreSQL).
"""

from __future__ import annotations

import os
import re
import subprocess
from pathlib import Path

import pytest

from .scripts import DEPLOY, bash

DOMAIN = "hs1.example.org"
SCRIPT = "logout-all.sh"
SQL = (DEPLOY / "logout-all.sql").read_text(encoding="utf-8")
FUNCTIONS = (
    "usage",
    "parse_args",
    "setting",
    "running",
    "count",
    "confirm",
    "start_synapse",
    "cleanup",
    "logout_all",
)
PSQL = (
    "exec -T db psql -U synapse -d synapse --quiet --no-psqlrc --single-transaction"
    " --set ON_ERROR_STOP=1"
)


def install(home: Path) -> Path:
    home.mkdir(parents=True)
    (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\n", encoding="utf-8")
    (home / "compose.yaml").write_text("services: {}\n", encoding="utf-8")
    return home


def run(
    tmp_path: Path,
    *,
    answer: str = DOMAIN + "\n",
    options: str = "",
    synapse: bool = True,
    db: bool = True,
    counted: str = "12 13 0",
    sql: bool = True,
    stop: bool = True,
    start: bool = True,
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    """logout_all with a stand-in for docker compose that records its calls.

    Like the real one, its exec reads the standard input to the end.
    """
    home = tmp_path / "usir"
    if not home.exists():
        install(home)
    calls = tmp_path / "compose-calls"
    calls.touch()

    def says(ok: bool, text: str = ":") -> str:
        return text if ok else "return 1"

    stand_in = f"""
compose() {{
  echo "$*" | head -n 1 >>"{calls}"
  case "$*" in
    "ps -q --status running db") {"echo 1" if db else ":"} ;;
    "ps -q --status running synapse") {"echo 1" if synapse else ":"} ;;
    "exec -T db psql -U synapse -d synapse -At"*) cat >/dev/null; echo "{counted}" ;;
    "stop synapse") {says(stop)} ;;
    *--single-transaction*) cat >"{calls}.sql"; {says(sql)} ;;
    "up -d --wait"*synapse) {says(start)} ;;
    *) echo "unexpected: compose $*" >&2; return 1 ;;
  esac
}}
"""
    done = bash(
        SCRIPT,
        FUNCTIONS,
        f"{stand_in}\nHOME_DIR=/none START=0 YES=0 here={DEPLOY}\n"
        f"parse_args --home '{home}' {options}\nlogout_all",
        stdin=answer,
    )
    return done, calls.read_text(encoding="utf-8").splitlines()


def changes(calls: list[str]) -> list[str]:
    """The calls that are more than a look."""
    return [call for call in calls if not call.startswith("ps ") and " -At " not in call]


def test_synapse_is_stopped_the_tokens_end_and_synapse_starts_again(tmp_path: Path) -> None:
    done, calls = run(tmp_path)
    assert done.returncode == 0, done.stderr
    assert changes(calls) == ["stop synapse", PSQL, "up -d --wait --wait-timeout 300 synapse"]
    assert (tmp_path / "compose-calls.sql").read_text(encoding="utf-8") == SQL
    assert f"这会让 {DOMAIN} 上 12 个账号的 13 台设备都要重新登录" in done.stdout
    assert "不要卸载 App" in done.stdout
    assert "手机号" not in done.stdout  # nobody here logs in with one
    assert "做完了：12 个账号的 13 台设备都要重新登录。" in done.stdout
    assert f"{tmp_path}/usir/bin/backup" in done.stdout  # the earlier ones hold the tokens


@pytest.mark.parametrize("answer", ["", "\n", "yes\n", "hs1.example.com\n"])
def test_without_the_servers_name_nothing_changes(tmp_path: Path, answer: str) -> None:
    done, calls = run(tmp_path, answer=answer)
    assert done.returncode == 1
    assert "没有输入服务器名，什么也没有改" in done.stderr
    assert changes(calls) == []


def test_yes_asks_nothing_but_still_says_what_it_costs(tmp_path: Path) -> None:
    done, calls = run(tmp_path, answer="", options="--yes", counted="3 3 2")
    assert done.returncode == 0, done.stderr
    assert len(changes(calls)) == 3
    assert "3 个账号的 3 台设备" in done.stdout and "输入服务器名" not in done.stdout
    assert "2 个账号用手机号登录，都要收短信" in done.stdout


@pytest.mark.parametrize("failing", ["sql", "stop"])
def test_whatever_fails_synapse_runs_again(tmp_path: Path, failing: str) -> None:
    done, calls = run(tmp_path, **{failing: False})  # type: ignore[arg-type]
    assert done.returncode == 1
    assert calls[-1] == "up -d --wait --wait-timeout 300 synapse"
    assert calls.count(calls[-1]) == 1
    assert "做完了" not in done.stdout
    if failing == "sql":
        assert "所有设备照旧登录着" in done.stderr


def test_a_synapse_that_does_not_start_is_an_error(tmp_path: Path) -> None:
    done, calls = run(tmp_path, start=False)
    assert done.returncode == 1
    assert "Synapse 没有启动" in done.stderr
    assert calls.count("up -d --wait --wait-timeout 300 synapse") == 1  # not tried twice


def test_a_synapse_stopped_before_stays_stopped(tmp_path: Path) -> None:
    done, calls = run(tmp_path, synapse=False)
    assert done.returncode == 0, done.stderr
    assert changes(calls) == [PSQL]
    assert "Synapse 本来就没有在运行，没有启动它" in done.stderr


def test_it_wants_a_running_database_and_a_finished_install(tmp_path: Path) -> None:
    done, calls = run(tmp_path, db=False)
    assert (done.returncode, changes(calls)) == (1, [])
    assert "数据库没有在运行" in done.stderr
    done, calls = run(tmp_path, counted="")
    assert (done.returncode, changes(calls)) == (1, [])
    assert "读不到数据库里的设备" in done.stderr
    (tmp_path / "usir" / ".restore-unfinished").touch()
    done, calls = run(tmp_path)
    assert (done.returncode, changes(calls)) == (2, [])
    assert "上次从备份恢复还没有做完" in done.stderr
    (tmp_path / "usir" / ".env").unlink()
    done, _ = run(tmp_path)
    assert done.returncode == 2 and "里没有装好的 U社 服务器" in done.stderr


def test_the_mark_of_an_unfinished_restore_is_the_installers() -> None:
    marks = {
        re.findall(r"^RESTORE_MARK=(\S+)$", (DEPLOY / name).read_text(encoding="utf-8"), re.M)[0]
        for name in ("install.sh", "backup.sh", SCRIPT)
    }
    assert marks == {".restore-unfinished"}


def test_install_copies_the_command_and_its_sql() -> None:
    install_sh = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert 'install -m 0755 "$here/logout-all.sh" "$HOME_DIR/bin/logout-all"' in install_sh
    assert 'install -m 0644 "$here/logout-all.sql" "$HOME_DIR/bin/logout-all.sql"' in install_sh
    assert os.access(DEPLOY / SCRIPT, os.X_OK)


def test_the_sql_leaves_no_kind_of_session_out() -> None:
    """Every table of Synapse and of the module whose name says that it may hold sessions:
    one that a new version adds is ended too, or belongs with those below."""
    import synapse

    from usir_synapse.common.migrations import package_migrations

    ended = set(re.findall(r"^(?:UPDATE|DELETE FROM) (\w+)", SQL, re.M))
    assert ended == {
        "access_tokens",
        "refresh_tokens",
        "login_tokens",
        "usir_auth_login_grants",
        "usir_auth_admin_sessions",
    }
    no_session = {
        "open_id_tokens",  # an hour, and only to say who somebody is
        "registration_tokens",  # invitations; the module has its own
        "ui_auth_sessions",  # a second verification under way: it wants a token too
        "ui_auth_sessions_credentials",
        "ui_auth_sessions_ips",
        "threepid_validation_token",  # Synapse's own email addresses, not used
        "threepid_validation_session",
        "threepid_guest_access_tokens",  # guests, not allowed
        "device_auth_providers",  # which single sign-on made a device, not used
        "sessions",  # the pages of a space's hierarchy
        "room_stats_earliest_token",  # a stream position
        "new_access_tokens",  # access_tokens while an upgrade rewrites it
    }
    schema = Path(synapse.__file__).parent / "storage" / "schema" / "main"
    tables = {
        name
        for path in [*schema.rglob("*.sql"), *schema.rglob("*.sql.postgres"), *schema.rglob("*.py")]
        for name in re.findall(
            r"CREATE TABLE (?:IF NOT EXISTS )?(\w*(?:token|session|auth_provider)\w*)",
            path.read_text(encoding="utf-8"),
        )
    }
    assert tables - no_session == {"access_tokens", "refresh_tokens", "login_tokens"}
    module = {
        table
        for scripts in package_migrations().values()
        for script in scripts
        for statement in script.statements
        for table in re.findall(r"^CREATE TABLE (\w*(?:session|login|token)\w*)", statement)
    }
    assert module - {
        "usir_auth_code_sessions",  # an email or SMS code on its way
        "usir_auth_login_guards",  # the login passphrases
    } == {"usir_auth_login_grants", "usir_auth_admin_sessions"}
