# SPDX-License-Identifier: AGPL-3.0-only
"""The migrator, its rules, and every upgrade script in the repository."""

from __future__ import annotations

from pathlib import Path

import pytest

from usir_synapse.common.context import FEATURE_SUBPACKAGES
from usir_synapse.common.migrations import (
    PACKAGE_ROOT,
    SUBPACKAGES,
    MigrationError,
    check_statement,
    load_migrations,
    migrate,
    package_migrations,
    split_statements,
)
from usir_synapse.common.testing import FakeModuleApi, resolve


def write(directory: Path, name: str, sql: str) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    (directory / name).write_text(sql, encoding="utf-8")


# -- the scripts in the repository ----------------------------------------------


def test_every_subpackage_has_a_migration_directory() -> None:
    assert ("common", *FEATURE_SUBPACKAGES) == SUBPACKAGES
    for sub in SUBPACKAGES:
        assert (PACKAGE_ROOT / sub / "migrations").is_dir(), sub


def test_repository_scripts_follow_the_rules() -> None:
    migrations = package_migrations()  # raises on any rule violation
    assert [m.path.name for m in migrations["common"]] == [
        "001_tunables.sql",
        "002_service_account.sql",
        "003_service_token.sql",
        "004_tunables_before.sql",
        "005_restores.sql",
        "006_withdrawals.sql",
    ]
    for sub, scripts in migrations.items():
        for script in scripts:
            head = script.path.read_text(encoding="utf-8").splitlines()[0]
            assert head == "-- SPDX-License-Identifier: AGPL-3.0-only", script.path
            assert script.subpackage == sub


def test_repository_scripts_run_on_sqlite() -> None:
    api = FakeModuleApi()
    versions = resolve(migrate(api, package_migrations()))
    assert versions["common"] == 6
    assert "usir_common_tunables" in api.db.tables()
    assert resolve(migrate(api, package_migrations())) == versions  # nothing left to do


# -- splitting and checking ---------------------------------------------------------


def test_split_statements() -> None:
    sql = """
    -- a comment; with a semicolon
    CREATE TABLE usir_x_a (  -- trailing comment
        id TEXT NOT NULL
    );

    CREATE INDEX usir_x_a_id ON usir_x_a (id);
    """
    assert split_statements(sql) == [
        "CREATE TABLE usir_x_a ( id TEXT NOT NULL )",
        "CREATE INDEX usir_x_a_id ON usir_x_a (id)",
    ]
    assert split_statements("-- only a comment\n") == []
    with pytest.raises(MigrationError, match="does not end"):
        split_statements("CREATE TABLE usir_x_a (id TEXT)")


@pytest.mark.parametrize(
    "statement",
    [
        "CREATE TABLE usir_dm_requests (id TEXT)",
        "create table if not exists usir_dm_requests (id TEXT)",
        'CREATE TABLE "usir_dm_requests" (id TEXT)',
        "CREATE UNIQUE INDEX usir_dm_requests_id ON usir_dm_requests (id)",
        "CREATE INDEX IF NOT EXISTS usir_dm_requests_ts ON usir_dm_requests (ts)",
        "ALTER TABLE usir_dm_requests ADD COLUMN ts BIGINT",
        "DROP TABLE IF EXISTS usir_dm_requests",
        "DROP INDEX usir_dm_requests_ts",
        "INSERT INTO usir_dm_requests (id) VALUES ('a')",
        "UPDATE usir_dm_requests SET ts = 0",
        "DELETE FROM usir_dm_requests WHERE ts < 0",
        "CREATE TABLE usir_dm_b (id TEXT REFERENCES usir_dm_requests (id))",
        "INSERT INTO usir_dm_b (id) SELECT id FROM usir_dm_requests",
    ],
)
def test_allowed_statements(statement: str) -> None:
    check_statement("dm", statement)


@pytest.mark.parametrize(
    ("statement", "message"),
    [
        ("CREATE TABLE usir_auth_x (id TEXT)", "does not start with 'usir_dm_'"),
        ("CREATE TABLE users_extra (id TEXT)", "does not start"),
        ("CREATE INDEX usir_dm_i ON users (name)", "does not start"),
        ("CREATE INDEX users_i ON usir_dm_x (name)", "does not start"),
        ("ALTER TABLE users ADD COLUMN x TEXT", "does not start"),
        ("DROP TABLE events", "does not start"),
        ("INSERT INTO usir_dm_x (id) SELECT name FROM users", "does not start"),
        ("UPDATE usir_dm_x SET a = (SELECT b FROM room_memberships)", "does not start"),
        ("DELETE FROM usir_dm_x WHERE id IN (SELECT a FROM usir_dm_y JOIN events)", "does not"),
        ("CREATE TABLE usir_dm_b (id TEXT REFERENCES users (name))", "does not start"),
        ("CREATE TABLE usir_dm_x (id TEXT); DROP TABLE users", "one statement"),
        ("SELECT * FROM usir_dm_x", "not allowed"),
        ("CREATE VIEW usir_dm_v AS SELECT 1", "not allowed"),
        ("CREATE TRIGGER usir_dm_t AFTER INSERT ON users BEGIN SELECT 1", "not allowed"),
        ("GRANT ALL ON usir_dm_x TO public", "not allowed"),
        ("TRUNCATE usir_dm_x", "not allowed"),
    ],
)
def test_forbidden_statements(statement: str, message: str) -> None:
    with pytest.raises(MigrationError, match=message):
        check_statement("dm", statement)


# -- loading ------------------------------------------------------------------------


def test_load_migrations_in_order(tmp_path: Path) -> None:
    write(tmp_path, "002_b.sql", "CREATE TABLE usir_dm_b (id TEXT);\n")
    write(tmp_path, "001_a.sql", "CREATE TABLE usir_dm_a (id TEXT);\n")
    write(tmp_path, ".gitkeep", "")
    write(tmp_path, "README.md", "notes")
    loaded = load_migrations("dm", tmp_path)
    assert [(m.version, m.statements) for m in loaded] == [
        (1, ("CREATE TABLE usir_dm_a (id TEXT)",)),
        (2, ("CREATE TABLE usir_dm_b (id TEXT)",)),
    ]
    assert load_migrations("dm", tmp_path / "missing") == []


@pytest.mark.parametrize(
    ("files", "message"),
    [
        ({"1_a.sql": "CREATE TABLE usir_dm_a (id TEXT);"}, "001_what.sql"),
        ({"001_A.sql": "CREATE TABLE usir_dm_a (id TEXT);"}, "001_what.sql"),
        ({"002_a.sql": "CREATE TABLE usir_dm_a (id TEXT);"}, "expected version 001"),
        (
            {
                "001_a.sql": "CREATE TABLE usir_dm_a (id TEXT);",
                "003_c.sql": "DROP TABLE usir_dm_a;",
            },
            "expected version 002",
        ),
        ({"001_a.sql": "-- nothing\n"}, "no statements"),
        ({"001_a.sql": "CREATE TABLE users2 (id TEXT);"}, "does not start"),
    ],
)
def test_load_migrations_rejects_bad_files(
    tmp_path: Path, files: dict[str, str], message: str
) -> None:
    for name, sql in files.items():
        write(tmp_path, name, sql)
    with pytest.raises(MigrationError, match=message):
        load_migrations("dm", tmp_path)


def test_unknown_subpackage(tmp_path: Path) -> None:
    with pytest.raises(MigrationError, match="unknown sub-package"):
        load_migrations("chat", tmp_path)


# -- running ------------------------------------------------------------------------


def fake_package(root: Path) -> None:
    write(root / "common" / "migrations", "001_a.sql", "CREATE TABLE usir_common_a (id TEXT);")
    write(root / "dm" / "migrations", "001_a.sql", "CREATE TABLE usir_dm_a (id TEXT);")


def versions(api: FakeModuleApi) -> dict[str, int]:
    rows = api.db.query("SELECT subpackage, version FROM usir_common_schema_versions")
    return dict(rows)


def test_migrate_applies_new_scripts_once(tmp_path: Path) -> None:
    api = FakeModuleApi()
    fake_package(tmp_path)
    assert resolve(migrate(api, package_migrations(tmp_path)))["dm"] == 1
    assert versions(api) == {"common": 1, "dm": 1}

    write(
        tmp_path / "dm" / "migrations", "002_b.sql", "ALTER TABLE usir_dm_a ADD COLUMN ts BIGINT;"
    )
    result = resolve(migrate(api, package_migrations(tmp_path)))
    assert (result["common"], result["dm"], result["auth"]) == (1, 2, 0)
    assert versions(api) == {"common": 1, "dm": 2}
    columns = [row[1] for row in api.db.query("PRAGMA table_info(usir_dm_a)")]
    assert columns == ["id", "ts"]


def test_a_failing_script_leaves_nothing_behind(tmp_path: Path) -> None:
    api = FakeModuleApi()
    fake_package(tmp_path)
    # Allowed by the rules, but fails when it runs: the table does not exist.
    write(
        tmp_path / "dm" / "migrations", "002_b.sql", "ALTER TABLE usir_dm_nope ADD COLUMN x TEXT;"
    )
    with pytest.raises(Exception, match="usir_dm_nope"):
        resolve(migrate(api, package_migrations(tmp_path)))
    assert api.db.tables() == set()


def test_a_newer_database_stops_the_start(tmp_path: Path) -> None:
    api = FakeModuleApi()
    fake_package(tmp_path)
    resolve(migrate(api, package_migrations(tmp_path)))
    api.db.query("UPDATE usir_common_schema_versions SET version = 5 WHERE subpackage = 'dm'")
    with pytest.raises(MigrationError, match="downgrades are not supported"):
        resolve(migrate(api, package_migrations(tmp_path)))
