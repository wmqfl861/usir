# SPDX-License-Identifier: AGPL-3.0-only
"""server/deploy/backup.sh and the backup parts of install.sh, without Docker.

What a backup may hold (its listing before unpacking and the files after), what of an
install stops a backup, what goes into the archive, where a backup may be written, a
whole backup and unpack with stand-ins for Docker and age, what unpacking tames, which
backups ``--keep`` leaves, one backup at a time, when install.sh backs up before an
upgrade and the way back after a failed one, where a restore may write, what it takes
from a backup and moves into place, the database restored first, age installed, the
backup key and the closing notes. Each test runs single functions of the scripts with
bash, docker compose, age and apt-get replaced by stand-ins (the real age where it is
installed). What only a real install shows (Docker, PostgreSQL's pg_dump and
pg_restore, Synapse on restored data, the self-check) runs in
``tests/e2e/wp1/backup_restore.sh``.
"""

from __future__ import annotations

import contextlib
import datetime
import fcntl
import hashlib
import os
import re
import shutil
import socket
import sqlite3
import stat
import subprocess
import tarfile
import threading
from collections.abc import Iterator
from pathlib import Path

import pytest

from tests.deploy.scripts import (
    DEPLOY,
    MODULES,
    NO_OFFICIAL_SETTINGS,
    bash,
    constants,
    functions,
)
from usir_synapse.governance.condition import Made, _get_txn

TAR = shutil.which("tar") or "tar"
DOMAIN = "hs1.example.org"
DIRECTORY = "directory.example.org"
SITE = "www.example.org"


@pytest.fixture(autouse=True)
def a_root_shells_umask() -> Iterator[None]:
    """What the tests make, they make as root's shell would (022), whatever the caller's.

    Under an ordinary user's 002 the made-up installs would be writable by their group,
    which a backup rightly refuses.
    """
    caller = os.umask(0o022)
    yield
    os.umask(caller)


# -- stand-ins for age ------------------------------------------------------------------

FAKE_AGE = r"""#!/usr/bin/env bash
# Stands in for age: the "encrypted" file is the plain one. A key file that says
# WRONG opens nothing. With AGE_SECOND set, every decryption after the first gives
# that file instead: a backup that changed between two reads. With AGE_PEEK set,
# each decryption first notes the mode of that directory in AGE_PEEK_TO.
set -eu
if [ -n "${AGE_PEEK:-}" ]; then stat -c %a "$AGE_PEEK" >>"$AGE_PEEK_TO"; fi
decrypt=0 out="" key="" file=""
while [ $# -gt 0 ]; do
  case $1 in
    -d) decrypt=1; shift ;;
    -R) shift 2 ;;
    -o) out=$2; shift 2 ;;
    -i) key=$2; shift 2 ;;
    *) file=$1; shift ;;
  esac
done
if [ "$decrypt" = 0 ]; then
  if [ -n "$out" ]; then exec cat >"$out"; fi
  exec cat
fi
if grep -q WRONG "$key"; then
  echo "age: error: no identity matched any of the recipients" >&2
  exit 1
fi
if [ -n "${AGE_SECOND:-}" ]; then
  if [ -e "$AGE_SECOND.read" ]; then exec cat "$AGE_SECOND"; fi
  : >"$AGE_SECOND.read"
fi
exec cat "$file"
"""

FAKE_AGE_KEYGEN = r"""#!/usr/bin/env bash
# Stands in for age-keygen: -o FILE writes a made-up key, -y FILE prints its public half.
set -eu
case $1 in
  -o)
    public=age1$(head -c 29 /dev/urandom | od -An -v -tx1 | tr -d ' \n')
    secret=AGE-SECRET-KEY-1$(head -c 29 /dev/urandom | od -An -v -tx1 | tr -d ' \n' | tr a-f A-F)
    printf '# created: now\n# public key: %s\n%s\n' "$public" "$secret" >"$2"
    echo "Public key: $public" >&2
    ;;
  -y)
    grep -q '^AGE-SECRET-KEY-1' "$2" || { echo "age-keygen: error: no identity" >&2; exit 1; }
    sed -n 's/^# public key: //p' "$2"
    ;;
esac
"""


@pytest.fixture
def fake_age(tmp_path: Path) -> Path:
    """A directory with the stand-ins, to put first in PATH."""
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    for name, text in (("age", FAKE_AGE), ("age-keygen", FAKE_AGE_KEYGEN)):
        (bin_dir / name).write_text(text)
        (bin_dir / name).chmod(0o755)
    return bin_dir


def fake_key(path: Path, *, wrong: bool = False) -> Path:
    public = "age1" + "q" * 58
    lines = ["# created: test", f"# public key: {public}", "AGE-SECRET-KEY-1" + "Q" * 58]
    if wrong:
        lines.insert(0, "# WRONG")
    path.write_text("\n".join(lines) + "\n")
    return path


def test_the_functions_run_with_their_scripts_umask() -> None:
    """Taken out of their script, the functions make files as the script does.

    Whatever the umask of whoever runs the tests; a_root_shells_umask is the tests' own.
    """
    assert bash("backup.sh", (), "umask").stdout == "0077\n"
    assert bash("install.sh", (), "umask").stdout == "0022\n"


# -- what a backup may hold --------------------------------------------------------------

LISTING = """\
-rw------- 0/0             121 2026-12-17 06:37 MANIFEST
-rw------- 0/0          352787 2026-12-17 06:37 db.dump
-rw-r--r-- 0/0             487 2026-12-17 05:45 .env
-rw-r--r-- 0/0               0 2026-12-17 05:45 .first-invites-issued
drwx------ 0/0               0 2026-12-17 06:27 secrets/
-r-------- 70/70            65 2026-12-17 05:45 secrets/postgres_password
-r-------- 0/0              63 2026-12-17 06:35 secrets/backup_recipient
drwx------ 991/991           0 2026-12-17 06:27 secrets/synapse/
-r-------- 991/991          45 2026-12-17 05:45 secrets/synapse/identity_key
drwx------ 991/991           0 2026-12-17 05:45 data/synapse/
-rw-r----- 991/991          59 2026-12-17 05:45 data/synapse/hs1.example.org.signing.key
-rw-r--r-- 991/991        1234 2026-12-17 05:45 data/synapse/media_store/local_content/ab/cd/efgh
drwx------ 0/0               0 2026-12-17 05:45 data/caddy/
-rw------- 0/0             227 2026-12-17 05:45 data/caddy/caddy/acme/account.json
"""

LISTING_FUNCTIONS = ("entries_of_listing", "check_entries")


def check_listing(listing: str) -> subprocess.CompletedProcess[str]:
    """The rule of --unpack on a listing, as list and write_archive apply it."""
    return bash("backup.sh", LISTING_FUNCTIONS, "entries_of_listing | check_entries", stdin=listing)


def test_a_backups_listing_passes() -> None:
    done = check_listing(LISTING)
    assert done.returncode == 0, done.stderr
    assert done.stdout == "10\n"  # regular files


def test_what_the_website_was_given_passes_too() -> None:
    given = """\
drwxr-xr-x 0/0               0 2026-12-17 05:45 data/site/given/
-rw-r--r-- 0/0              42 2026-12-17 05:45 data/site/given/settings
-rw-r--r-- 0/0         5000000 2026-12-17 05:45 data/site/given/android/package.apk
"""
    done = check_listing(LISTING + given)
    assert (done.returncode, done.stdout) == (0, "12\n"), done.stderr


@pytest.mark.parametrize(
    "line",
    [
        "lrwxrwxrwx 0/0 0 2026-12-17 05:45 data/synapse/link -> /etc/shadow",
        "hrw-r--r-- 0/0 0 2026-12-17 05:45 data/synapse/copy link to secrets/postgres_password",
        "crw-rw-rw- 0/0 1,3 2026-12-17 05:45 data/synapse/null",
        "prw-r--r-- 0/0 0 2026-12-17 05:45 data/synapse/fifo",
        "-rw-r--r-- 0/0 1 2026-12-17 05:45 ../etc/cron.d/x",
        "-rw-r--r-- 0/0 1 2026-12-17 05:45 data/synapse/../../etc/x",
        "-rw-r--r-- 0/0 1 2026-12-17 05:45 /etc/passwd",
        "-rw-r--r-- 0/0 1 2026-12-17 05:45 ./secrets/x",
        "-rw-r--r-- 70/70 1 2026-12-17 05:45 data/postgres/18/docker/PG_VERSION",
        "-rw-r--r-- 0/0 1 2026-12-17 05:45 config/server.yaml",
        "-rw-r--r-- 0/0 1 2026-12-17 05:45 bin/backup",
        "-rw-r--r-- 0/0 1 2026-12-17 05:45 data/site/www/20261217T054500Z/index.html",
        "lrwxrwxrwx 0/0 0 2026-12-17 05:45 data/site/given/text -> /etc",
        "drwx------ 0/0 0 2026-12-17 05:45 MANIFEST/",
        "-r-------- 0/0 184 2026-12-17 05:45 secrets/backup_key",
        "-r-------- 0/0 184 2026-12-17 05:45 secrets/backup_key.new",
        "-r-------- 0/0 184 2026-12-17 05:45 secrets/backup_key.bak",
    ],
)
def test_links_special_files_and_other_paths_fail(line: str) -> None:
    done = check_listing(LISTING + line + "\n")
    assert done.returncode == 1
    assert "备份文件里有" in done.stderr
    assert done.stdout == ""


@pytest.mark.parametrize(
    "missing",
    ["MANIFEST", "db.dump", ".env", "secrets/postgres_password", "secrets/synapse/identity_key"],
)
def test_what_a_restore_needs_must_be_there(missing: str) -> None:
    listing = "".join(
        line + "\n" for line in LISTING.splitlines() if not line.endswith(" " + missing)
    )
    done = check_listing(listing)
    assert done.returncode == 1
    assert f"备份文件里缺少 {missing}" in done.stderr


def test_the_manifest_names_the_format_and_the_server() -> None:
    names = ("manifest_value", "check_manifest")
    good = f"format=usir-server-backup-1\ndomain={DOMAIN}\n"
    done = bash("backup.sh", names, "check_manifest", stdin=good)
    assert done.returncode == 0
    assert done.stdout == good
    # With the community directory, which versions before it do not know.
    good = good.replace("backup-1", "backup-2")
    assert bash("backup.sh", names, "check_manifest", stdin=good).stdout == good
    done = bash("backup.sh", names, "check_manifest", stdin="format=usir-server-backup-3\n")
    assert done.returncode == 1
    assert "不认识这个备份的格式" in done.stderr
    done = bash("backup.sh", names, "check_manifest", stdin="format=usir-server-backup-1\n")
    assert done.returncode == 1
    assert "没有服务器名" in done.stderr
    for name in ("../../etc", "HS1.example.org", "hs1.example.org ", "-hs1.example.org"):
        manifest = f"format=usir-server-backup-1\ndomain={name}\n"
        done = bash("backup.sh", names, "check_manifest", stdin=manifest)
        assert done.returncode == 1, name
        assert "不是一个域名" in done.stderr


def unpacked_tree(root: Path) -> Path:
    """What --unpack of a good backup leaves in its directory."""
    for name, content in {
        "MANIFEST": f"format=usir-server-backup-1\ndomain={DOMAIN}\n",
        "db.dump": "PGDMP",
        ".env": f"USIR_DOMAIN='{DOMAIN}'\n",
        "secrets/postgres_password": "0123456789abcdef\n",
        "secrets/synapse/identity_key": "aWRlbnRpdHk=\n",
        f"data/synapse/{DOMAIN}.signing.key": "ed25519 a_bcde x\n",
        "data/caddy/caddy/acme/account.json": "{}",
    }.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    return root


def check_tree(root: Path) -> subprocess.CompletedProcess[str]:
    return bash(
        "backup.sh",
        ("entries_of_tree", "one_per_line", "check_entries"),
        f'entries_of_tree "{root}" | check_entries',
    )


def test_what_was_unpacked_passes_the_same_check(tmp_path: Path) -> None:
    done = check_tree(unpacked_tree(tmp_path / "into"))
    assert done.returncode == 0, done.stderr
    assert done.stdout == "7\n"


def test_a_line_break_in_a_name_neither_splits_an_entry_nor_makes_one_up(
    tmp_path: Path,
) -> None:
    """tar lists such a name on one line; what was unpacked is read the same way."""
    root = unpacked_tree(tmp_path / "into")
    (root / "data" / "synapse" / "a\nb").write_text("one file")
    done = check_tree(root)
    assert done.returncode == 0, done.stderr
    assert done.stdout == "8\n"
    # A name whose second line looks like a file the restore needs is no such file.
    (root / "db.dump").unlink()
    (root / "data" / "synapse" / "x\n- db.dump").write_text("not the dump")
    done = check_tree(root)
    assert done.returncode == 1
    assert "备份文件里缺少 db.dump" in done.stderr


@pytest.mark.parametrize("kind", ["symlink", "hard link", "fifo", "other path"])
def test_what_was_unpacked_holds_no_link_or_special_file(tmp_path: Path, kind: str) -> None:
    root = unpacked_tree(tmp_path / "into")
    synapse = root / "data" / "synapse"
    if kind == "symlink":
        (synapse / "link").symlink_to(f"{DOMAIN}.signing.key")
    elif kind == "hard link":
        os.link(root / "secrets" / "postgres_password", synapse / "copy")
    elif kind == "fifo":
        os.mkfifo(synapse / "fifo")
    else:
        (root / "config").mkdir()
        (root / "config" / "server.yaml").write_text("{}\n")
    done = check_tree(root)
    assert done.returncode == 1
    assert "备份文件里有" in done.stderr


# -- what goes into the archive -------------------------------------------------------------


def make_install(home: Path) -> None:
    files = {
        ".env": f"USIR_DOMAIN='{DOMAIN}'\nUSIR_REVISION='{'c' * 40}'\n",
        ".first-invites-issued": "",
        "compose.yaml": "name: usir\n",
        "config/server.yaml": "{}\n",
        "bin/backup": "#!/bin/sh\n",
        f"backups/usir-backup-{DOMAIN}-20261216T000000Z.tar.age": "old",
        "secrets/backup_key": "AGE-SECRET-KEY-1TEST\n",
        "secrets/backup_key.new": "AGE-SECRET-KEY-1TEST\n",
        "secrets/backup_key.bak": "AGE-SECRET-KEY-1TEST\n",
        "secrets/backup_recipient": "age1test\n",
        "secrets/postgres_password": "0123456789abcdef\n",
        "secrets/synapse/identity_key": "aWRlbnRpdHk=\n",
        f"data/synapse/{DOMAIN}.signing.key": "ed25519 a_bcde x\n",
        "data/synapse/media_store/local_content/ab/cd/efgh": "media",
        "data/caddy/caddy/acme/account.json": "{}",
        "data/caddy-config/caddy/autosave.json": "{}",
        "data/postgres/18/docker/PG_VERSION": "18\n",
    }
    for name, content in files.items():
        path = home / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)


def members(tarball: Path) -> list[str]:
    with tarfile.open(tarball) as archive:
        return archive.getnames()


def tar_listing(tarball: Path) -> str:
    return subprocess.run(  # noqa: S603 - tar on a file of this test
        [TAR, "--numeric-owner", "-tvf", str(tarball)], capture_output=True, text=True, check=True
    ).stdout


def assert_a_backups_members(names: list[str]) -> None:
    # The dump comes first: restore reads it before anything else.
    assert names[:2] == ["MANIFEST", "db.dump"]
    for name in [
        ".env",
        ".first-invites-issued",
        "secrets/backup_recipient",
        "secrets/postgres_password",
        "secrets/synapse/identity_key",
        f"data/synapse/{DOMAIN}.signing.key",
        "data/synapse/media_store/local_content/ab/cd/efgh",
        "data/caddy/caddy/acme/account.json",
    ]:
        assert name in names
    assert not [
        name
        for name in names
        if name.startswith(
            ("secrets/backup_key", "data/postgres", "data/caddy-config", "config", "bin", "backups")
        )
        or name == "compose.yaml"
    ]


def test_the_archive_holds_the_dump_settings_secrets_and_files_but_not_the_backup_key(
    tmp_path: Path,
) -> None:
    home, stage = tmp_path / "usir", tmp_path / "stage"
    make_install(home)
    stage.mkdir()
    (stage / "MANIFEST").write_text("format=usir-server-backup-1\n")
    (stage / "db.dump").write_text("PGDMP")
    tarball = tmp_path / "backup.tar"
    done = bash(
        "backup.sh",
        ("set_parts", "archive"),
        f'set_parts\narchive >"{tarball}"',
        env={"HOME_DIR": str(home), "STAGE": str(stage), "DIRECTORY": "", "SITE": ""},
    )
    assert done.returncode == 0, done.stderr
    assert_a_backups_members(members(tarball))
    # What backup.sh writes, --unpack takes; the listing kept of it is what tar lists.
    assert check_listing(tar_listing(tarball)).returncode == 0
    assert (stage / "listing").read_text() == tar_listing(tarball)


# -- a whole backup, with stand-ins for Docker and age -------------------------------------

BACKUP_FUNCTIONS = (
    "setting",
    "entries_of_listing",
    "check_entries",
    "has_signing_key",
    "has_directory_dump",
    "one_per_line",
    "safe_dir",
    "on_home_path",
    "take_lock",
    "cleanup",
    "clear_leftovers",
    "psql_value",
    "directory_psql_value",
    "start_database",
    "free_kb",
    "need_space",
    "check_room_for_dump",
    "write_manifest",
    "dump_database",
    "dump_directory",
    "set_parts",
    "check_parts",
    "archive",
    "write_archive",
    "backups_in",
    "prune",
    "note",
    "copy_host",
    "copy_tool",
    "copy_away",
    "backup",
)


def compose_stand_in(
    calls: Path, *, running: bool = True, dump: bool = True, notes: bool = True
) -> str:
    """docker compose as backup.sh calls it: the databases answer, pg_dump writes.

    ``notes``: the database takes down that there is a backup.
    """
    ps = "echo db-container" if running else ":"
    pg_dump = "printf 'PGDMP fake dump'" if dump else "return 1"
    noted = "echo 'INSERT 0 1'" if notes else "echo 'ERROR: no such table' >&2; return 1"
    return f"""
compose() {{
  echo "$*" >>"{calls}"
  case "$*" in
    *"ps -q --status running "*db) {ps} ;;
    *"up -d --wait"*|"stop "*) ;;
    *pg_table_size*) echo 64 ;;
    *"SHOW server_version"*) echo 18.1 ;;
    *"directory-db pg_dump"*) printf 'PGDMP fake directory' ;;
    *pg_dump*) {pg_dump} ;;
    *"INSERT INTO usir_governance_meta"*) {noted} ;;
    *) echo "unexpected: compose $*" >&2; return 1 ;;
  esac
}}
"""


def run_backup(
    tmp_path: Path,
    bin_dir: Path,
    *,
    home: Path | None = None,
    dest: str = "",
    keep: str = "",
    running: bool = True,
    dump: bool = True,
    notes: bool = True,
    free: str = "echo 99999999",
    cwd: Path | None = None,
    then: str = "",
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    """backup with the stand-ins; ``then`` comes after the functions, to change one.

    The install is ``home``, by default ``usir`` in ``tmp_path``, made up if not there.
    """
    home = home or tmp_path / "usir"
    if not home.exists():
        make_install(home)
    calls = tmp_path / "compose-calls"
    calls.touch()
    done = bash(
        "backup.sh",
        BACKUP_FUNCTIONS,
        compose_stand_in(calls, running=running, dump=dump, notes=notes)
        + f"free_kb() {{ {free}; }}\n{then}\n"
        + "STAGE='' PARTIAL='' SCRATCH='' STARTED=() UNPACKING='' UNSAFE=''\nbackup",
        env={"HOME_DIR": str(home), "DEST": dest, "KEEP": keep},
        cwd=cwd,
        bin_dir=bin_dir,
    )
    return done, calls.read_text().splitlines()


def made(directory: Path) -> list[Path]:
    return sorted(directory.glob(f"usir-backup-{DOMAIN}-*.tar.age"))


def test_a_backup_with_stand_ins_for_docker_and_age(tmp_path: Path, fake_age: Path) -> None:
    done, calls = run_backup(tmp_path, fake_age, keep="5")
    assert done.returncode == 0, done.stderr
    backups = tmp_path / "usir" / "backups"
    old, new = made(backups)  # the old one is kept: --keep 5
    assert old.name.endswith("20261216T000000Z.tar.age")
    assert oct(new.stat().st_mode & 0o777) == "0o600"
    assert oct(backups.stat().st_mode & 0o777) == "0o700"
    # The stand-in for age writes the archive as it is.
    assert_a_backups_members(members(new))
    assert check_listing(tar_listing(new)).returncode == 0
    with tarfile.open(new) as archive:
        manifest = archive.extractfile("MANIFEST")
        assert manifest is not None
        lines = manifest.read().decode().splitlines()
        dump = archive.extractfile("db.dump")
        assert dump is not None and dump.read() == b"PGDMP fake dump"
    assert lines[:3] == ["format=usir-server-backup-1", f"domain={DOMAIN}", f"revision={'c' * 40}"]
    assert re.fullmatch(r"created=\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", lines[3])
    assert lines[4] == "postgres=18.1"
    # The plain dump and the half-written file are gone.
    assert not list(backups.glob(".stage.*"))
    assert not list(backups.glob(".*.partial"))
    digest = hashlib.sha256(new.read_bytes()).hexdigest()
    assert f"  SHA-256 {digest}\n" in done.stdout
    assert f"备份写好了：{new}" in done.stdout
    # The running database was used as it is.
    assert not [call for call in calls if "up -d" in call or "stop db" in call]
    # The devices' one-time keys stay out: a restored server would hand them out again.
    (dumped,) = [call for call in calls if "pg_dump" in call]
    assert dumped == (
        "exec -T db pg_dump -U synapse -d synapse --format=custom"
        " --exclude-table-data=e2e_one_time_keys_json"
    )


def noted(calls: list[str]) -> list[str]:
    """The statements that tell the server of a backup."""
    statement = r"-Atc (INSERT INTO usir_governance_meta .*?excluded\.value)"
    return re.findall(statement, "\n".join(calls), re.S)


def test_the_server_is_told_when_the_last_backup_is_from(tmp_path: Path, fake_age: Path) -> None:
    """As the module reads it (usir_synapse/governance/condition.py)."""
    done, calls = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    assert "INSERT" not in done.stdout and done.stderr == ""
    with tarfile.open(made(tmp_path / "usir" / "backups")[-1]) as archive:
        manifest = archive.extractfile("MANIFEST")
        assert manifest is not None
        (created,) = re.findall(r"^created=(.*)$", manifest.read().decode(), re.M)
    (statement,) = noted(calls)
    table = MODULES / "usir_synapse/governance/migrations/011_meta.sql"
    with contextlib.closing(sqlite3.connect(":memory:")) as db:
        db.executescript(table.read_text(encoding="utf-8"))
        for _ in range(2):  # the next one takes its place
            db.execute(statement)
        last, told = _get_txn(db.cursor())
    assert told is None
    made_ts = int(datetime.datetime.fromisoformat(created).timestamp() * 1000)
    assert last == Made(backup_ts=made_ts, copy_ts=None)


def test_a_backup_that_the_server_is_not_told_of_counts_all_the_same(
    tmp_path: Path, fake_age: Path
) -> None:
    done, _ = run_backup(tmp_path, fake_age, notes=False, keep="1")
    assert done.returncode == 0
    assert "没有记进数据库" in done.stderr
    (new,) = made(tmp_path / "usir" / "backups")
    assert f"备份写好了：{new}" in done.stdout


def test_a_backup_that_failed_is_not_told_of(tmp_path: Path, fake_age: Path) -> None:
    done, calls = run_backup(tmp_path, fake_age, dump=False)
    assert done.returncode == 1
    assert noted(calls) == []


def test_a_stopped_database_is_started_and_stopped_again(tmp_path: Path, fake_age: Path) -> None:
    done, calls = run_backup(tmp_path, fake_age, running=False)
    assert done.returncode == 0, done.stderr
    assert "数据库没有在运行" in done.stdout
    assert [call for call in calls if call.startswith(("up ", "stop "))] == [
        "up -d --wait --wait-timeout 300 db",
        "stop db",
    ]


@pytest.mark.parametrize("running", [True, False])
def test_the_directorys_database_goes_in_as_well(
    tmp_path: Path, fake_age: Path, running: bool
) -> None:
    home = tmp_path / "usir"
    make_install(home)
    with (home / ".env").open("a", encoding="utf-8") as env:
        env.write(f"USIR_DIRECTORY_DOMAIN='{DIRECTORY}'\n")
    done, calls = run_backup(tmp_path, fake_age, running=running)
    assert done.returncode == 0, done.stderr
    new = made(home / "backups")[-1]
    assert members(new)[:3] == ["MANIFEST", "db.dump", "directory.dump"]
    with tarfile.open(new) as archive:
        contents = [archive.extractfile(name) for name in ("MANIFEST", "directory.dump")]
        manifest, dump = (file.read().decode() for file in contents if file is not None)
    # Versions before the directory refuse it, instead of leaving the directory out.
    assert manifest.startswith(f"format=usir-server-backup-2\ndomain={DOMAIN}\n")
    assert dump == "PGDMP fake directory"
    assert "exec -T directory-db pg_dump -U postgres -d directory --format=custom" in calls
    # Both sizes count before the dumps.
    assert len([call for call in calls if "pg_table_size" in call]) == 2
    started = [call for call in calls if call.startswith(("up ", "stop "))]
    assert started == (
        []
        if running
        else [
            "up -d --wait --wait-timeout 300 db",
            "up -d --wait --wait-timeout 300 directory-db",
            "stop db directory-db",
        ]
    )
    done, into = unpack(tmp_path, fake_age, new)
    assert done.returncode == 0, done.stderr
    assert (into / "directory.dump").read_text() == "PGDMP fake directory"


def test_what_the_website_was_given_goes_in_as_well(tmp_path: Path, fake_age: Path) -> None:
    """Not its pages: install.sh makes them again."""
    home = tmp_path / "usir"
    make_install(home)
    with (home / ".env").open("a", encoding="utf-8") as env:
        env.write(f"USIR_SITE_DOMAIN='{SITE}'\n")
    given = {"settings": "APP_STORE_ID=''\n", "android/package.apk": "apk", "text/zh/x.md": "# x\n"}
    for name, content in given.items():
        file = home / "data/site/given" / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content)
    pages = home / "data/site/www/20261217T054500Z"
    pages.mkdir(parents=True)
    (pages / "index.html").write_text("page")
    (home / "data/site/www/current").symlink_to(pages.name)
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    new = made(home / "backups")[-1]
    names = [name for name in members(new) if name.startswith("data/site")]
    assert {f"data/site/given/{name}" for name in given} < set(names)
    assert not [name for name in names if not name.startswith("data/site/given")]
    done, into = unpack(tmp_path, fake_age, new)
    assert done.returncode == 0, done.stderr
    assert (into / "MANIFEST").read_text().startswith("format=usir-server-backup-2\n")
    for name, content in given.items():
        assert (into / "data/site/given" / name).read_text() == content


def test_a_failed_dump_leaves_nothing_behind(tmp_path: Path, fake_age: Path) -> None:
    done, _ = run_backup(tmp_path, fake_age, dump=False)
    assert done.returncode == 1
    assert "数据库导出失败" in done.stderr
    backups = tmp_path / "usir" / "backups"
    assert [path.name for path in made(backups)] == [
        f"usir-backup-{DOMAIN}-20261216T000000Z.tar.age"
    ]
    assert not list(backups.glob(".stage.*"))
    assert not list(backups.glob(".*.partial"))


def test_what_a_run_cut_off_left_is_removed(tmp_path: Path, fake_age: Path) -> None:
    home = tmp_path / "usir"
    make_install(home)
    stage = home / "backups" / ".stage.Ab12Cd"
    stage.mkdir()
    (stage / "db.dump").write_text("PGDMP plain")
    ours = home / "backups" / f".usir-backup-{DOMAIN}-Ab12Cd.partial"
    theirs = home / "backups" / ".usir-backup-hs2.example.org-Ab12Cd.partial"
    ours.write_text("x")
    theirs.write_text("x")
    # A link left under such a name is removed, not followed.
    victim = tmp_path / "victim"
    victim.write_text("keep me")
    victim.chmod(0o644)
    linked = home / "backups" / f".usir-backup-{DOMAIN}-Ef34Gh.partial"
    linked.symlink_to(victim)
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    assert "清掉上次没有做完的备份留下的临时文件" in done.stdout
    assert not stage.exists() and not ours.exists() and not linked.is_symlink()
    assert theirs.exists()  # another server's
    assert victim.read_text() == "keep me"
    assert oct(victim.stat().st_mode & 0o7777) == "0o644"
    (new,) = [path for path in made(home / "backups") if "20261216" not in path.name]
    assert new.is_file() and not new.is_symlink()


def test_a_directory_of_the_operators_keeps_its_mode(tmp_path: Path, fake_age: Path) -> None:
    elsewhere = tmp_path / "mnt" / "backups"
    elsewhere.mkdir(parents=True)
    elsewhere.chmod(0o755)
    done, _ = run_backup(tmp_path, fake_age, dest="mnt/backups", cwd=tmp_path)
    assert done.returncode == 0, done.stderr
    (backup,) = made(elsewhere)
    assert oct(elsewhere.stat().st_mode & 0o777) == "0o755"
    assert oct(backup.stat().st_mode & 0o777) == "0o600"
    # The dump was made on this machine, under the install, not where backups are kept.
    assert not list(elsewhere.glob(".stage.*"))
    assert "--to" not in done.stderr


def test_a_new_directory_for_backups_is_roots_only(tmp_path: Path, fake_age: Path) -> None:
    done, _ = run_backup(tmp_path, fake_age, dest=str(tmp_path / "new" / "backups"))
    assert done.returncode == 0, done.stderr
    assert oct((tmp_path / "new" / "backups").stat().st_mode & 0o777) == "0o700"


def victim(tmp_path: Path) -> Path:
    """A file that root must not write over: the target of a planted link."""
    path = tmp_path / "victim"
    path.write_text("keep me")
    path.chmod(0o644)
    return path


def untouched(path: Path) -> bool:
    return path.read_text() == "keep me" and oct(path.stat().st_mode & 0o7777) == "0o644"


@pytest.mark.parametrize(
    "case",
    [
        "writable by everyone",
        "writable by its group",
        "writable by everyone, sticky",
        "the directory above writable by everyone",
        "another owner",
    ],
)
def test_backups_go_only_where_nobody_but_root_can_write(
    tmp_path: Path, fake_age: Path, case: str
) -> None:
    shared = tmp_path / "shared"
    dest = shared / "backups"
    dest.mkdir(parents=True)
    dest.chmod(0o700)
    if case == "writable by everyone":
        dest.chmod(0o777)
    elif case == "writable by its group":
        dest.chmod(0o770)
    elif case == "writable by everyone, sticky":
        dest.chmod(0o1777)
    elif case == "the directory above writable by everyone":
        shared.chmod(0o777)  # anyone may rename backups/ and put a link there
    else:
        if os.geteuid() != 0:
            pytest.skip("chown needs root")
        os.chown(dest, 1000, 1000)
    # What someone who can write there would plant: a link under a name a run might use.
    target = victim(tmp_path)
    (dest / f".usir-backup-{DOMAIN}-Ab12Cd.partial").symlink_to(target)
    done, calls = run_backup(tmp_path, fake_age, dest=str(dest))
    assert done.returncode == 1
    assert f"备份不能写到 {dest}" in done.stderr
    assert untouched(target)
    assert made(dest) == []
    assert not [call for call in calls if "pg_dump" in call]


def test_a_directory_like_tmp_above_the_backups_is_fine(tmp_path: Path, fake_age: Path) -> None:
    """Writable by everyone, but only owners may rename and delete in it."""
    shared = tmp_path / "tmp"
    shared.mkdir()
    shared.chmod(0o1777)
    dest = shared / "backups"
    dest.mkdir()
    dest.chmod(0o700)
    done, _ = run_backup(tmp_path, fake_age, dest=str(dest))
    assert done.returncode == 0, done.stderr
    assert len(made(dest)) == 1


@pytest.mark.parametrize("above", ["writable by its group", "another owner"])
def test_an_install_below_a_directory_others_can_change_is_backed_up(
    tmp_path: Path, fake_age: Path, above: str
) -> None:
    """Who can change a directory above the home can change the install itself.

    So the backup is no safer for refusing: the walk up stops where a directory's path
    meets the home's. Into the default directory, the one before an upgrade, and one
    beside the home below the same directory.
    """
    srv = tmp_path / "srv"
    srv.mkdir()
    if above == "writable by its group":
        srv.chmod(0o775)
    else:
        if os.geteuid() != 0:
            pytest.skip("chown needs root")
        os.chown(srv, 1000, 1000)  # the operator's own account, say
    home = srv / "usir"
    make_install(home)
    upgrade, beside = home / "backups" / "before-upgrade", srv / "backups"
    for dest in ("", str(upgrade), str(beside)):
        done, _ = run_backup(tmp_path, fake_age, home=home, dest=dest)
        assert done.returncode == 0, (dest, done.stderr)
    assert len(made(home / "backups")) == 2  # with the old one
    assert len(made(upgrade)) == 1 and len(made(beside)) == 1


def test_a_backups_directory_others_can_change_stops_the_backup(
    tmp_path: Path, fake_age: Path
) -> None:
    """Linked to a disk below a directory everyone can write to: its own message."""
    home = tmp_path / "usir"
    make_install(home)
    shared = tmp_path / "shared"
    (shared / "backups").mkdir(parents=True)
    shared.chmod(0o777)
    shutil.rmtree(home / "backups")
    (home / "backups").symlink_to(shared / "backups")
    done, calls = run_backup(tmp_path, fake_age)
    assert done.returncode == 1
    assert f"备份的目录 {shared}/backups 不能用：{shared} 的属主是 " in done.stderr
    assert "chown root: 目录 && chmod go-w 目录" in done.stderr
    assert "先备份到默认的" not in done.stderr  # this is the default
    assert calls == []


@pytest.mark.parametrize("kind", ["data on another disk", "a link inside", "a FIFO", "a device"])
def test_what_a_restore_refuses_stops_the_backup_before_the_dump(
    tmp_path: Path, fake_age: Path, kind: str
) -> None:
    home = tmp_path / "usir"
    make_install(home)
    synapse = home / "data" / "synapse"
    if kind == "data on another disk":
        elsewhere = tmp_path / "bigdisk" / "synapse"
        elsewhere.parent.mkdir()
        synapse.rename(elsewhere)
        synapse.symlink_to(elsewhere)  # what install.sh and Docker follow
        odd = "data/synapse"
    elif kind == "a link inside":
        (synapse / "media_store" / "remote").symlink_to("local_content")
        odd = "data/synapse/media_store/remote"
    elif kind == "a FIFO":
        os.mkfifo(synapse / "fifo")
        odd = "data/synapse/fifo"
    else:
        try:
            os.mknod(synapse / "null", 0o600 | stat.S_IFCHR, os.makedev(1, 3))
        except PermissionError:
            pytest.skip("mknod needs root")
        odd = "data/synapse/null"
    done, calls = run_backup(tmp_path, fake_age)
    assert done.returncode == 1
    assert f"恢复时也会被拒绝：{odd}（共 1 个" in done.stderr
    assert "不要用符号链接" in done.stderr
    backups = home / "backups"
    assert len(made(backups)) == 1  # the old one only
    assert not [call for call in calls if "pg_dump" in call]
    assert not list(backups.glob(".stage.*")) and not list(backups.glob(".*.partial"))


def test_what_went_into_the_archive_is_checked_too(tmp_path: Path, fake_age: Path) -> None:
    """A link that turns up after check_parts: no backup counts as made."""
    home = tmp_path / "usir"
    make_install(home)
    (home / "data" / "synapse" / "link").symlink_to(f"{DOMAIN}.signing.key")
    done, _ = run_backup(tmp_path, fake_age, then="check_parts() { :; }")
    assert done.returncode == 1
    assert "备份文件里有链接或特殊文件：data/synapse/link" in done.stderr
    assert "打出来的备份恢复时会被拒绝" in done.stderr
    backups = home / "backups"
    assert len(made(backups)) == 1
    assert not list(backups.glob(".stage.*")) and not list(backups.glob(".*.partial"))


def test_hard_links_go_in_as_copies(tmp_path: Path, fake_age: Path) -> None:
    home = tmp_path / "usir"
    make_install(home)
    secrets = home / "secrets"
    os.link(secrets / "postgres_password", secrets / "postgres_password.old")
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    new = made(home / "backups")[-1]
    assert check_listing(tar_listing(new)).returncode == 0
    with tarfile.open(new) as archive:
        for name in ("secrets/postgres_password", "secrets/postgres_password.old"):
            member = archive.getmember(name)
            content = archive.extractfile(member)
            assert member.isfile() and content is not None
            assert content.read() == b"0123456789abcdef\n"


def test_a_socket_is_left_out(tmp_path: Path, fake_age: Path) -> None:
    """Without tar's note on it, which cron would mail every night."""
    home = tmp_path / "usir"
    make_install(home)
    with socket.socket(socket.AF_UNIX) as listening:
        listening.bind(str(home / "data" / "synapse" / "socket"))
        done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    assert "data/synapse/socket" not in members(made(home / "backups")[-1])
    assert "socket ignored" not in done.stderr


def test_a_name_with_a_line_break_restores_as_backup_and_verify_said(
    tmp_path: Path, fake_age: Path
) -> None:
    """A process of Synapse's may make such a name: backup, --verify and --unpack agree."""
    home = tmp_path / "usir"
    make_install(home)
    odd = home / "data" / "synapse" / "media_store" / "a\nb"
    odd.write_text("one file")
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    new = made(home / "backups")[-1]
    verified = verify(tmp_path, fake_age, new)
    assert verified.returncode == 0, verified.stderr
    assert "，11 个文件" in verified.stdout
    unpacked, into = unpack(tmp_path, fake_age, new)
    assert unpacked.returncode == 0, unpacked.stderr
    assert (into / "data" / "synapse" / "media_store" / "a\nb").read_text() == "one file"


def test_a_link_with_a_line_break_in_its_name_is_named_on_one_line(
    tmp_path: Path, fake_age: Path
) -> None:
    home = tmp_path / "usir"
    make_install(home)
    (home / "data" / "synapse" / "l\nk").symlink_to(f"{DOMAIN}.signing.key")
    done, calls = run_backup(tmp_path, fake_age)
    assert done.returncode == 1
    assert "恢复时也会被拒绝：data/synapse/l?k（共 1 个" in done.stderr
    assert not [call for call in calls if "pg_dump" in call]


def test_a_backup_without_the_servers_signing_key_is_not_left(
    tmp_path: Path, fake_age: Path
) -> None:
    """--unpack would refuse it; a data disk that is not mounted gives such a backup."""
    home = tmp_path / "usir"
    make_install(home)
    (home / "data" / "synapse" / f"{DOMAIN}.signing.key").unlink()
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 1
    assert f"备份里没有服务器的签名密钥 data/synapse/{DOMAIN}.signing.key" in done.stderr
    assert "备份写好了" not in done.stdout
    backups = home / "backups"
    assert len(made(backups)) == 1  # the old one only
    assert not list(backups.glob(".stage.*")) and not list(backups.glob(".*.partial"))


def test_no_backup_while_a_restore_into_the_home_is_unfinished(
    tmp_path: Path, fake_age: Path
) -> None:
    """Its database is empty: the backup would verify and hold no data."""
    home = tmp_path / "usir"
    make_install(home)
    (home / ".restore-unfinished").write_text("")
    done, calls = run_backup(tmp_path, fake_age, keep="1")
    assert done.returncode == 2
    assert f"{home} 里上次从备份恢复还没有做完" in done.stderr
    assert "用同样的 install.sh --restore 和 --backup-key 再运行一次" in done.stderr
    assert calls == []  # not even the database was started
    assert len(made(home / "backups")) == 1  # and --keep 1 removed nothing


def test_backup_and_install_mark_an_unfinished_restore_alike() -> None:
    assert constants("backup.sh", "RESTORE_MARK") == constants("install.sh", "RESTORE_MARK")


@pytest.mark.parametrize(
    ("free", "what"),
    [
        ("echo 1", "数据库的导出要"),
        # Room for the dump, not for the backup after it.
        (
            'n=$(cat "$COUNT" 2>/dev/null || echo 0); echo $((n + 1)) >"$COUNT";'
            ' if [ "$n" = 0 ]; then echo 99999999; else echo 1; fi',
            "这次备份要",
        ),
    ],
)
def test_too_little_room_stops_the_backup(
    tmp_path: Path, fake_age: Path, free: str, what: str
) -> None:
    free = free.replace("$COUNT", str(tmp_path / "count"))
    done, _ = run_backup(tmp_path, fake_age, free=free)
    assert done.returncode == 1
    assert what in done.stderr and "清出空间，或者用 --to 写到别的磁盘" in done.stderr
    backups = tmp_path / "usir" / "backups"
    assert len(made(backups)) == 1  # the old one only
    assert not list(backups.glob(".stage.*"))


@pytest.mark.parametrize("missing_kb", [0, 1])
def test_a_gigabyte_is_left_for_the_database(missing_kb: int) -> None:
    """A full disk stops it, so it comes before the backup."""
    free = 5 * 1024 + 1024**2 - missing_kb
    asked = f'free_kb() {{ echo {free}; }}\nneed_space /srv 5120 "这次备份"'
    done = bash("backup.sh", ("need_space",), asked)
    said = "" if missing_kb == 0 else "错误：/srv 所在的磁盘只剩 1028 MB。这次备份要 5 MB，另外要留"
    assert (done.returncode, done.stderr[: len(said) or None]) == (missing_kb, said)
    assert missing_kb == 0 or "另外要留 1024 MB，不然数据库会写不进去。清出空间" in done.stderr


# -- --unpack and --verify, with the stand-in for age ----------------------------------------

UNPACK_FUNCTIONS = (
    "entries_of_listing",
    "entries_of_tree",
    "one_per_line",
    "check_entries",
    "manifest_value",
    "check_manifest",
    "server_of",
    "has_signing_key",
    "has_directory_dump",
    "list",
    "check_key",
    "tame",
    "safe_dir",
    "on_home_path",
    "cleanup",
    "unpack",
)
NOTHING_YET = "STAGE='' PARTIAL='' SCRATCH='' STARTED=() UNPACKING='' UNSAFE=''"
# Where backup.sh, run from this repository, takes its home to be by default: what a
# --unpack by hand has.
SCRIPTS_HOME = DEPLOY.parent


def tar_of(root: Path, tarball: Path) -> Path:
    names = sorted(path.name for path in root.iterdir())
    subprocess.run(  # noqa: S603 - tar on files of this test
        [TAR, "--numeric-owner", "-cf", str(tarball), "-C", str(root), *names], check=True
    )
    return tarball


def a_backup(tmp_path: Path) -> Path:
    """A backup as the stand-in for age writes it: the plain archive."""
    return tar_of(unpacked_tree(tmp_path / "backup.tree"), tmp_path / "backup.tar.age")


def unpack(
    tmp_path: Path,
    bin_dir: Path,
    backup: Path,
    *,
    key: Path | None = None,
    into: Path | None = None,
    **env: str,
) -> tuple[subprocess.CompletedProcess[str], Path]:
    """--unpack into ``into``, by default ``into`` in ``tmp_path``, made if not there."""
    into = into or tmp_path / "into"
    into.mkdir(parents=True, exist_ok=True)
    key = key or fake_key(tmp_path / "backup_key")
    done = bash(
        "backup.sh",
        UNPACK_FUNCTIONS,
        f"{NOTHING_YET}\nunpack",
        env={
            "UNPACK": str(backup),
            "INTO": str(into),
            "KEY": str(key),
            "HOME_DIR": str(SCRIPTS_HOME),
            **env,
        },
        bin_dir=bin_dir,
    )
    return done, into


def verify(
    tmp_path: Path, bin_dir: Path | None, backup: Path, *, key: Path | None = None, **env: str
) -> subprocess.CompletedProcess[str]:
    key = key or fake_key(tmp_path / "backup_key")
    return bash(
        "backup.sh",
        (*UNPACK_FUNCTIONS, "verify"),
        f"{NOTHING_YET}\nverify",
        env={"VERIFY": str(backup), "KEY": str(key), "HOME_DIR": "/nowhere", **env},
        bin_dir=bin_dir,
    )


def test_unpack_checks_and_unpacks(tmp_path: Path, fake_age: Path) -> None:
    done, into = unpack(tmp_path, fake_age, a_backup(tmp_path))
    assert done.returncode == 0, done.stderr
    assert (into / "db.dump").read_text() == "PGDMP"
    assert (into / "secrets" / "synapse" / "identity_key").exists()
    assert (into / "data" / "synapse" / f"{DOMAIN}.signing.key").exists()


@pytest.mark.parametrize("change", ["symlink", "fifo", "other path", "file gone"])
def test_a_backup_that_changed_between_the_two_reads_is_refused(
    tmp_path: Path, fake_age: Path, change: str
) -> None:
    good = a_backup(tmp_path)
    tree = unpacked_tree(tmp_path / "second.tree")
    synapse = tree / "data" / "synapse"
    if change == "symlink":
        (synapse / "link").symlink_to(f"{DOMAIN}.signing.key")
    elif change == "fifo":
        os.mkfifo(synapse / "fifo")
    elif change == "other path":
        (tree / "config").mkdir()
        (tree / "config" / "server.yaml").write_text("{}\n")
    else:
        (tree / "secrets" / "synapse" / "identity_key").unlink()
    second = tar_of(tree, tmp_path / "second.tar")
    done, into = unpack(tmp_path, fake_age, good, AGE_SECOND=str(second))
    assert done.returncode == 1
    assert "解开的备份和检查过的不一样" in done.stderr
    assert list(into.iterdir()) == []  # emptied again


def test_a_wrong_key_opens_nothing(tmp_path: Path, fake_age: Path) -> None:
    wrong = fake_key(tmp_path / "other_key", wrong=True)
    done, into = unpack(tmp_path, fake_age, a_backup(tmp_path), key=wrong)
    assert done.returncode == 1
    assert "备份文件解不开" in done.stderr
    assert list(into.iterdir()) == []


def test_unpack_wants_an_empty_directory_and_a_key_file(tmp_path: Path, fake_age: Path) -> None:
    backup = a_backup(tmp_path)
    (tmp_path / "into").mkdir()
    (tmp_path / "into" / "x").write_text("x")
    done, _ = unpack(tmp_path, fake_age, backup)
    assert (done.returncode, "空目录" in done.stderr) == (2, True)
    (tmp_path / "into" / "x").unlink()
    (tmp_path / "not_a_key").write_text("hello\n")
    done, _ = unpack(tmp_path, fake_age, backup, key=tmp_path / "not_a_key")
    assert (done.returncode, "不是 age 的密钥文件" in done.stderr) == (2, True)


def test_verify_names_the_server_the_time_and_the_sha256(tmp_path: Path, fake_age: Path) -> None:
    backup = a_backup(tmp_path)
    done = verify(tmp_path, fake_age, backup)
    assert done.returncode == 0, done.stderr
    assert f"备份没有问题：{DOMAIN}， 做的，7 个文件" in done.stdout  # no created= in the test's
    assert f"  SHA-256 {hashlib.sha256(backup.read_bytes()).hexdigest()}\n" in done.stdout


def test_verify_names_a_home_that_is_not_there(tmp_path: Path, fake_age: Path) -> None:
    done = bash(
        "backup.sh",
        (*UNPACK_FUNCTIONS, "verify"),
        f"{NOTHING_YET}\nverify",
        env={"VERIFY": str(a_backup(tmp_path)), "KEY": "", "HOME_DIR": "/no/such/home"},
        bin_dir=fake_age,
    )
    assert done.returncode == 2
    assert "没有这个目录：/no/such/home" in done.stderr


@pytest.mark.parametrize(
    ("case", "message"),
    [
        ("settings of another server", "备份里的设置（.env）是 hs2.example.org，MANIFEST 写的是"),
        ("no signing key", f"备份里没有服务器的签名密钥 data/synapse/{DOMAIN}.signing.key"),
        ("no domain name", "不是一个域名"),
        ("no database of the directory", "备份里没有社群目录的数据库 directory.dump"),
    ],
)
def test_verify_and_unpack_refuse_what_the_restore_would(
    tmp_path: Path, fake_age: Path, case: str, message: str
) -> None:
    """--verify says no to what install.sh --restore would refuse after unpacking."""
    tree = unpacked_tree(tmp_path / "backup.tree")
    if case == "settings of another server":
        (tree / ".env").write_text("USIR_DOMAIN='hs2.example.org'\n")
    elif case == "no signing key":
        (tree / "data" / "synapse" / f"{DOMAIN}.signing.key").unlink()
    elif case == "no domain name":
        (tree / "MANIFEST").write_text("format=usir-server-backup-1\ndomain=../../etc\n")
    else:
        settings = f"USIR_DOMAIN='{DOMAIN}'\nUSIR_DIRECTORY_DOMAIN='{DIRECTORY}'\n"
        (tree / ".env").write_text(settings)
    backup = tar_of(tree, tmp_path / "backup.tar.age")
    verified = verify(tmp_path, fake_age, backup)
    assert verified.returncode == 1
    assert message in verified.stderr
    assert "备份没有问题" not in verified.stdout
    done, into = unpack(tmp_path, fake_age, backup)
    assert done.returncode == 1
    assert message in done.stderr
    assert list(into.iterdir()) == []


def test_unpacking_tames_owners_and_modes(tmp_path: Path, fake_age: Path) -> None:
    """A made-up backup cannot leave set-uid files, writable or someone else's directories.

    Writable by a group neither: a group such as nobody's (65534, a group install.sh
    uses) has members.
    """
    tree = unpacked_tree(tmp_path / "backup.tree")
    secrets, synapse = tree / "secrets", tree / "data" / "synapse"
    (secrets / "suid-root").write_text("#!/bin/sh\n")
    (secrets / "suid-root").chmod(0o4755)
    (synapse / "shared").mkdir()
    (synapse / "shared").chmod(0o2777)
    (tree / "data" / "caddy" / "tmp").mkdir()
    (tree / "data" / "caddy" / "tmp").chmod(0o1777)
    (tree / ".env").chmod(0o4755)
    secrets.chmod(0o777)
    as_root = os.geteuid() == 0
    key = synapse / f"{DOMAIN}.signing.key"
    if as_root:
        os.chown(secrets, 1000, 1000)  # a local user's
        os.chown(key, 991, 1000)  # Synapse's, in a local user's group
        os.chown(synapse / "shared", 70, 70)
    done, into = unpack(tmp_path, fake_age, tar_of(tree, tmp_path / "backup.tar.age"))
    assert done.returncode == 0, done.stderr
    for path in into.rglob("*"):
        assert not path.lstat().st_mode & 0o7022, path
    assert oct((into / "secrets").stat().st_mode & 0o7777) == "0o755"
    assert oct((into / "secrets" / "suid-root").stat().st_mode & 0o7777) == "0o755"
    assert oct((into / "data" / "synapse" / "shared").stat().st_mode & 0o7777) == "0o755"
    assert oct((into / "data" / "caddy" / "tmp").stat().st_mode & 0o7777) == "0o755"
    if as_root:
        unpacked = into / "data" / "synapse"
        assert ((into / "secrets").stat().st_uid, (into / "secrets").stat().st_gid) == (0, 0)
        assert (unpacked / key.name).stat().st_uid == 991
        assert (unpacked / key.name).stat().st_gid == 991
        assert (unpacked / "shared").stat().st_uid == 70  # a known owner is kept


def test_nobody_but_root_reaches_what_is_being_unpacked(tmp_path: Path, fake_age: Path) -> None:
    """Made with mkdir, others could enter it and run a made-up backup's set-uid file.

    The directory is root's alone before anything is unpacked into it, not only once
    tame has run.
    """
    into = tmp_path / "into"
    into.mkdir()
    into.chmod(0o755)
    modes = tmp_path / "modes"
    done, _ = unpack(
        tmp_path, fake_age, a_backup(tmp_path), AGE_PEEK=str(into), AGE_PEEK_TO=str(modes)
    )
    assert done.returncode == 0, done.stderr
    # Once to check the listing, once to unpack.
    assert modes.read_text().splitlines() == ["700", "700"]
    assert oct(into.stat().st_mode & 0o7777) == "0o700"


@pytest.mark.parametrize(
    "case",
    [
        "writable by everyone",
        "writable by its group",
        "the directory above writable by everyone",
        "another owner",
    ],
)
def test_backups_are_unpacked_only_where_nobody_but_root_can_write(
    tmp_path: Path, fake_age: Path, case: str
) -> None:
    shared = tmp_path / "shared"
    into = shared / "into"
    into.mkdir(parents=True)
    mode = {"writable by everyone": 0o777, "writable by its group": 0o775}.get(case, 0o755)
    into.chmod(mode)
    if case == "the directory above writable by everyone":
        shared.chmod(0o777)  # anyone may put another directory in its place
    elif case == "another owner":
        if os.geteuid() != 0:
            pytest.skip("chown needs root")
        os.chown(into, 1000, 1000)
    done, _ = unpack(tmp_path, fake_age, a_backup(tmp_path), into=into)
    assert done.returncode == 1
    assert f"备份不能解开到 {into}：" in done.stderr
    assert "mktemp -d" in done.stderr
    assert list(into.iterdir()) == []
    assert oct(into.stat().st_mode & 0o7777) == oct(mode)  # not made root's


def test_a_restore_below_a_directory_others_can_change_unpacks(
    tmp_path: Path, fake_age: Path
) -> None:
    """install.sh gives its home: the directories above it are the install's premise."""
    srv = tmp_path / "srv"
    srv.mkdir()
    srv.chmod(0o775)
    home = srv / "usir"
    restore = home / ".restore"
    restore.mkdir(parents=True)
    restore.chmod(0o700)
    backup = a_backup(tmp_path)
    done, _ = unpack(tmp_path, fake_age, backup, into=restore, HOME_DIR=str(home))
    assert done.returncode == 0, done.stderr
    assert (restore / "db.dump").exists()
    # By hand, with the script's own home, srv is a directory others can change.
    shutil.rmtree(restore)
    restore.mkdir()
    refused, _ = unpack(tmp_path, fake_age, backup, into=restore)
    assert refused.returncode == 1
    assert f"备份不能解开到 {restore}：{srv} 的属主是 " in refused.stderr


def age_keygen(*args: str) -> str:
    keygen = shutil.which("age-keygen")
    assert keygen is not None
    return subprocess.run(  # noqa: S603 - age-keygen on files of this test
        [keygen, *args], capture_output=True, text=True, check=True
    ).stdout


@pytest.mark.skipif(shutil.which("age") is None, reason="needs age (apt-get install age)")
def test_a_backup_made_and_opened_with_the_real_age(tmp_path: Path) -> None:
    """The same steps with age itself: what backup writes, --verify and --unpack read."""
    home, stage = tmp_path / "usir", tmp_path / "stage"
    make_install(home)
    stage.mkdir()
    (stage / "MANIFEST").write_text(f"format=usir-server-backup-1\ndomain={DOMAIN}\ncreated=now\n")
    (stage / "db.dump").write_text("PGDMP")
    key, recipient = tmp_path / "backup_key", tmp_path / "backup_recipient"
    age_keygen("-o", str(key))
    recipient.write_text(age_keygen("-y", str(key)))
    backup = tmp_path / "backup.tar.age"
    made = bash(
        "backup.sh",
        (
            *LISTING_FUNCTIONS,
            "has_signing_key",
            "has_directory_dump",
            "set_parts",
            "archive",
            "write_archive",
        ),
        f'set_parts\nwrite_archive "{backup}"',
        env={
            "DIRECTORY": "",
            "SITE": "",
            "HOME_DIR": str(home),
            "STAGE": str(stage),
            "RECIPIENTS": str(recipient),
            "DOMAIN": DOMAIN,
        },
    )
    assert made.returncode == 0, made.stderr
    assert b"PGDMP" not in backup.read_bytes() and b"identity" not in backup.read_bytes()
    verified = verify(tmp_path, None, backup, key=key, HOME_DIR=str(home))
    assert verified.returncode == 0, verified.stderr
    assert f"备份没有问题：{DOMAIN}，now 做的，10 个文件" in verified.stdout
    age = shutil.which("age")
    assert age is not None
    done, into = unpack(tmp_path, Path(age).parent, backup, key=key)
    assert done.returncode == 0, done.stderr
    assert (into / "secrets" / "synapse" / "identity_key").read_text() == "aWRlbnRpdHk=\n"
    assert not (into / "secrets" / "backup_key").exists()
    other = tmp_path / "other_key"
    age_keygen("-o", str(other))
    refused, _ = unpack(tmp_path, Path(age).parent, backup, key=other, into=tmp_path / "into2")
    assert refused.returncode == 1
    assert "备份文件解不开" in refused.stderr


# -- options of backup.sh ---------------------------------------------------------------------


@pytest.mark.parametrize(
    ("args", "message"),
    [
        ("--keep 0", "--keep 要是 1 到 9999 之间的整数"),
        ("--keep 10000", "--keep 要是 1 到 9999 之间的整数"),
        ("--keep two", "--keep 要是 1 到 9999 之间的整数"),
        ("--verify f --unpack f", "--verify 和 --unpack 不能一起用"),
        ("--verify f --to d", "--to 和 --keep 只用于做备份"),
        ("--unpack f --keep 2", "--to 和 --keep 只用于做备份"),
        ("--key k", "--key 只和 --verify 或 --unpack 一起用"),
        ("--into d", "--into 只和 --unpack 一起用"),
        ("--copy-check --keep 2", "--copy-check 不和别的选项一起用"),
        ("--to", "--to 后面要跟一个值"),
        ("--restore f", "不认识的选项 --restore"),
    ],
)
def test_backup_options(args: str, message: str) -> None:
    done = bash(
        "backup.sh",
        ("usage", "parse_args"),
        "DEST='' KEEP='' VERIFY='' UNPACK='' INTO='' KEY='' COPY_CHECK=0 HOME_DIR=/opt/usir\n"
        f"parse_args {args}",
    )
    assert done.returncode == 2
    assert message in done.stderr


# -- --keep ----------------------------------------------------------------------------------


def test_keep_leaves_the_newest_backups_of_this_server(tmp_path: Path) -> None:
    dest = tmp_path / "backups"
    dest.mkdir()
    ours = [f"usir-backup-{DOMAIN}-2026120{day}T040000Z.tar.age" for day in range(1, 6)]
    others = [
        "usir-backup-hs2.example.org-20261201T040000Z.tar.age",
        "usir-backup-hs1xexample.org-20261201T040000Z.tar.age",  # the dots are dots
        f".usir-backup-{DOMAIN}-20261206T040000Z.tar.age.partial",
        f"usir-backup-{DOMAIN}-20261201T040000Z.tar",
        "notes.txt",
    ]
    for name in ours + others:
        (dest / name).write_text("x")
    (dest / "before-upgrade").mkdir()
    done = bash(
        "backup.sh",
        ("backups_in", "prune"),
        "prune",
        env={"HOME_DIR": str(tmp_path / "usir"), "DEST": str(dest), "KEEP": "2", "DOMAIN": DOMAIN},
    )
    assert done.returncode == 0, done.stderr
    assert sorted(p.name for p in dest.iterdir()) == sorted([*ours[-2:], *others, "before-upgrade"])
    assert done.stdout.count("删掉较早的备份") == 3


# -- backups made before upgrades ------------------------------------------------------------


def aged(days: float, domain: str = DOMAIN) -> str:
    """The name of a backup made so many days ago."""
    made = datetime.datetime.now(datetime.UTC) - datetime.timedelta(days=days)
    return f"usir-backup-{domain}-{made:%Y%m%dT%H%M%SZ}.tar.age"


def before_upgrades(home: Path, *names: str) -> Path:
    directory = home / "backups" / "before-upgrade"
    directory.mkdir(parents=True, exist_ok=True)
    for name in names:
        (directory / name).write_text("x")
    return directory


def left_in(directory: Path) -> set[str]:
    return {path.name for path in directory.iterdir()}


@pytest.mark.parametrize("dest", ["", "elsewhere", "before-upgrade"])
def test_a_backup_before_an_upgrade_goes_after_a_month(
    tmp_path: Path, fake_age: Path, dest: str
) -> None:
    """With the next backup, wherever that goes: nobody goes back to the version before any
    more, and what people have deleted since is still in it."""
    home = tmp_path / "usir"
    make_install(home)
    others = {aged(400, "hs2.example.org"), "notes.txt", f".{aged(400)}.partial"}
    directory = before_upgrades(home, aged(400), aged(29.01), *others)
    done, _ = run_backup(
        tmp_path,
        fake_age,
        dest={"": "", "elsewhere": str(tmp_path / "disk")}.get(dest, str(directory)),
    )
    assert done.returncode == 0, done.stderr
    assert done.stdout.count("删掉升级前的备份") == 2
    new = left_in(directory) - others
    assert len(new) == (dest == "before-upgrade") and others <= left_in(directory)
    assert len(made(home / "backups")) == (2 if dest == "" else 1)  # the others stay


def test_a_backup_before_a_recent_upgrade_stays(tmp_path: Path, fake_age: Path) -> None:
    make_install(tmp_path / "usir")
    directory = before_upgrades(tmp_path / "usir", aged(28.9), aged(0.5))
    before = left_in(directory)
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    assert left_in(directory) == before


def test_no_backup_goes_when_none_was_made_or_others_can_change_its_directory(
    tmp_path: Path, fake_age: Path
) -> None:
    make_install(tmp_path / "usir")
    directory = before_upgrades(tmp_path / "usir", aged(400))
    failed, _ = run_backup(tmp_path, fake_age, dump=False)
    assert failed.returncode == 1 and len(left_in(directory)) == 1
    directory.chmod(0o777)
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0 and len(left_in(directory)) == 1
    assert f"没有清理 {directory} 里升级前的旧备份：{directory} 的属主是 " in done.stderr


def test_one_backup_at_a_time(tmp_path: Path) -> None:
    """A second run waits for the lock, and gives up after LOCK_WAIT seconds."""
    lock = tmp_path / ".lock"

    def take_lock(wait: int) -> subprocess.CompletedProcess[str]:
        return bash(
            "backup.sh", ("take_lock",), f'LOCK_WAIT={wait}\ntake_lock "{tmp_path}"\necho locked'
        )

    with lock.open("w") as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        release = threading.Timer(1.0, fcntl.flock, (held, fcntl.LOCK_UN))
        release.start()
        done = take_lock(30)
        release.join()
    assert done.returncode == 0, done.stderr
    assert done.stdout == "==> 另一个备份正在进行，等它做完\nlocked\n"
    with lock.open("w") as held:
        fcntl.flock(held, fcntl.LOCK_EX)
        done = take_lock(1)
    assert done.returncode == 1
    assert "另一个备份还没有做完" in done.stderr
    assert "locked" not in done.stdout
    assert take_lock(1).stdout == "locked\n"  # free again


def test_backup_wants_an_installed_server(tmp_path: Path) -> None:
    home = tmp_path / "usir"
    home.mkdir()

    def installed(where: Path) -> subprocess.CompletedProcess[str]:
        return bash(
            "backup.sh",
            ("installed_home",),
            'installed_home\necho "$HOME_DIR"',
            env={"HOME_DIR": str(where)},
        )

    refused = installed(home)
    assert refused.returncode == 2
    assert "里没有装好的 U社 服务器" in refused.stderr
    (home / ".env").write_text("")
    (home / "compose.yaml").write_text("")
    linked = tmp_path / "linked"
    linked.symlink_to(home)
    done = installed(linked)
    assert done.returncode == 0, done.stderr
    assert done.stdout == f"{os.path.realpath(home)}\n"


# -- install.sh: the backup before an upgrade --------------------------------------------------


FAKE_BACKUP = """#!/usr/bin/env bash
# Stands in for backup.sh: records its arguments and writes one backup.
FORMAT=usir-server-backup-1
FORMAT_OFFICIAL=usir-server-backup-2
printf '%s\\n' "$*" >>"$CALLS"
while [ $# -gt 0 ]; do
  case $1 in --to) to=$2 ;; esac
  shift
done
mkdir -p "$to"
: >"$to/usir-backup-hs1.example.org-20261217T040000Z.tar.age"
"""


def install_for_upgrade(
    tmp_path: Path,
    *,
    installed: str | None,
    data: bool = True,
    can_restore: bool = True,
    format_before: str = "usir-server-backup-1",
) -> tuple[Path, Path]:
    """An install to upgrade; can_restore: the version installed has bin/backup."""
    home, here = tmp_path / "usir", tmp_path / "deploy"
    (home / "data" / "postgres").mkdir(parents=True)
    if data:
        (home / "data" / "postgres" / "18").mkdir()
    if installed is not None:
        (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\nUSIR_REVISION='{installed}'\n")
    if can_restore:
        (home / "bin").mkdir()
        (home / "bin" / "backup").write_text(f"#!/bin/sh\nFORMAT={format_before}\n")
        (home / "bin" / "backup").chmod(0o755)
    here.mkdir()
    (here / "backup.sh").write_text(FAKE_BACKUP)
    return home, here


def run_upgrade(
    tmp_path: Path,
    home: Path,
    here: Path,
    *,
    revision: str,
    no_backup: str = "0",
    restore: str = "",
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    calls = tmp_path / "calls"
    calls.touch()
    done = bash(
        "install.sh",
        ("stored", "backup_before_upgrade"),
        f'source_revision() {{ echo "{revision}"; }}\n'
        "backup_before_upgrade\n"
        'echo "backup=$UPGRADE_BACKUP from=$UPGRADE_FROM can_restore=$UPGRADE_CAN_RESTORE"',
        env={
            "HOME_DIR": str(home),
            "here": str(here),
            "NO_BACKUP": no_backup,
            "RESTORE_FILE": restore,
            "UPGRADE_BACKUP": "",
            "UPGRADE_FROM": "",
            "UPGRADE_CAN_RESTORE": "0",
            "CALLS": str(calls),
        },
    )
    return done, calls.read_text().splitlines()


def upgrade(
    tmp_path: Path,
    *,
    installed: str | None,
    revision: str,
    data: bool = True,
    no_backup: str = "0",
    restore: str = "",
    can_restore: bool = True,
    format_before: str = "usir-server-backup-1",
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    home, here = install_for_upgrade(
        tmp_path,
        installed=installed,
        data=data,
        can_restore=can_restore,
        format_before=format_before,
    )
    return run_upgrade(
        tmp_path, home, here, revision=revision, no_backup=no_backup, restore=restore
    )


OLD = "a" * 40
NEW = "b" * 40
FORMAT = "usir-server-backup-1"
FORMAT_OFFICIAL = "usir-server-backup-2"


@pytest.mark.parametrize(
    ("before", "can_restore"),
    [("restores", True), ("no bin/backup", False), ("another format", False)],
)
def test_an_upgrade_to_another_version_backs_up_first(
    tmp_path: Path, before: str, can_restore: bool
) -> None:
    done, calls = upgrade(
        tmp_path,
        installed=OLD,
        revision=NEW,
        can_restore=before != "no bin/backup",
        format_before="usir-server-backup-0" if before == "another format" else FORMAT,
    )
    assert done.returncode == 0, done.stderr
    home = tmp_path / "usir"
    assert calls == [f"--home {home} --to {home}/backups/before-upgrade --keep 2"]
    made = f"{home}/backups/before-upgrade/usir-backup-{DOMAIN}-20261217T040000Z.tar.age"
    # The version installed so far can restore the backup once it has put backup.sh
    # into bin/, and if that reads the format this version writes.
    assert f"backup={made} from={OLD} can_restore={int(can_restore)}" in done.stdout
    assert "aaaaaaaaaaaa → bbbbbbbbbbbb" in done.stdout


@pytest.mark.parametrize("part", ["DIRECTORY", "SITE"])
@pytest.mark.parametrize(
    ("official_format", "can_restore"),
    [(FORMAT_OFFICIAL, True), ("usir-server-backup-3", False), (None, False)],
)
def test_the_way_back_with_the_directory_or_the_website_compares_their_format(
    tmp_path: Path, part: str, official_format: str | None, can_restore: bool
) -> None:
    home, here = install_for_upgrade(tmp_path, installed=OLD)
    with (home / ".env").open("a") as env:
        env.write(f"USIR_{part}_DOMAIN='name.example.org'\n")
    if official_format is not None:
        with (home / "bin" / "backup").open("a") as script:
            script.write(f"FORMAT_OFFICIAL={official_format}\n")
    done, _ = run_upgrade(tmp_path, home, here, revision=NEW)
    assert done.returncode == 0, done.stderr
    assert f"can_restore={int(can_restore)}" in done.stdout


def test_the_format_the_way_back_compares_is_the_one_backups_carry() -> None:
    backup = (DEPLOY / "backup.sh").read_text(encoding="utf-8")
    line = re.search(r"^FORMAT=(\S+)$", backup, re.M)
    assert line is not None and line.group(1) == FORMAT
    line = re.search(r"^FORMAT_OFFICIAL=(\S+)$", backup, re.M)
    assert line is not None and line.group(1) == FORMAT_OFFICIAL
    manifest = functions("backup.sh", "write_manifest")
    assert "format=$FORMAT\n" in manifest and 'echo "format=$format"' in manifest
    assert 'if [ -n "$DIRECTORY$SITE" ]; then format=$FORMAT_OFFICIAL; fi' in manifest
    check = functions("backup.sh", "check_manifest")
    assert '-e "format=$FORMAT" -e "format=$FORMAT_OFFICIAL"' in check


@pytest.mark.parametrize(
    ("installed", "revision"),
    [(OLD, f"{OLD}-modified"), (f"{OLD}-modified", f"{OLD}-modified"), ("unknown", "unknown")],
)
def test_a_version_that_is_not_a_clean_commit_backs_up_too(
    tmp_path: Path, installed: str, revision: str
) -> None:
    done, calls = upgrade(tmp_path, installed=installed, revision=revision)
    assert done.returncode == 0, done.stderr
    assert len(calls) == 1


@pytest.mark.parametrize(
    "case",
    ["same version", "first install", "no database yet", "--no-backup", "--restore"],
)
def test_no_backup_without_an_upgrade(tmp_path: Path, case: str) -> None:
    done, calls = upgrade(
        tmp_path,
        installed=None if case == "first install" else OLD,
        revision=OLD if case == "same version" else NEW,
        data=case != "no database yet",
        no_backup="1" if case == "--no-backup" else "0",
        restore=str(tmp_path / "backup.tar.age") if case == "--restore" else "",
    )
    assert done.returncode == 0, done.stderr
    assert calls == []
    assert "backup= from= can_restore=0" in done.stdout


def test_a_failed_backup_stops_the_upgrade(tmp_path: Path) -> None:
    home, here = install_for_upgrade(tmp_path, installed=OLD)
    (here / "backup.sh").write_text("exit 1\n")
    failed, _ = run_upgrade(tmp_path, home, here, revision=NEW)
    assert failed.returncode == 1
    assert "升级前的备份没有做成（见上面），没有升级" in failed.stderr
    assert "backup=" not in failed.stdout
    # One that claims success and writes nothing stops it as well.
    (here / "backup.sh").write_text("exit 0\n")
    failed, _ = run_upgrade(tmp_path, home, here, revision=NEW)
    assert failed.returncode == 1
    assert "升级前的备份不在" in failed.stderr


def rollback_hint(home: Path, *, can_restore: str, installed: str) -> list[str]:
    backup = f"{home}/backups/before-upgrade/usir-backup-{DOMAIN}-20261217T040000Z.tar.age"
    done = bash(
        "install.sh",
        ("rollback_hint",),
        "rollback_hint",
        env={
            "HOME_DIR": str(home),
            "UPGRADE_BACKUP": backup,
            "UPGRADE_FROM": installed,
            "UPGRADE_CAN_RESTORE": can_restore,
        },
    )
    assert done.returncode == 0 and done.stdout == ""
    return done.stderr.splitlines()[1:]


def test_the_way_back_after_a_failed_upgrade(tmp_path: Path) -> None:
    home = tmp_path / "usir"
    (home / "secrets").mkdir(parents=True)
    (home / "secrets" / "backup_key").write_text("AGE-SECRET-KEY-1\n")
    hint = rollback_hint(home, can_restore="1", installed=OLD)
    at = re.escape(str(home))
    moved = re.fullmatch(rf"  \(cd {at} && docker compose down\) && mv {at} (\S+)", hint[1])
    assert moved is not None
    moved_to = moved.group(1)
    assert re.fullmatch(rf"{at}\.failed-\d{{8}}T\d{{6}}Z", moved_to)
    # In a subshell: the shell does not stay in the directory that moves. And with the
    # script that the upgrade has put there: nobody has to download one (ADR 0022, item 4).
    assert hint == [
        "要回到升级前的版本：先把这次的安装移开，再用升级前的备份恢复",
        f"  (cd {home} && docker compose down) && mv {home} {moved_to}",
        f"  sudo {moved_to}/bin/upgrade --restore {moved_to}/backups/before-upgrade/"
        f"usir-backup-{DOMAIN}-20261217T040000Z.tar.age \\",
        f"    --backup-key {moved_to}/secrets/backup_key --home {home} --ref {OLD}",
        "  运行时会提示这一版没有签名，不要紧：装回来的就是升级前的那个提交，"
        "编号是这台服务器自己记下的",
    ]
    # A version before that cannot restore, or no commit: no --ref, and a note.
    for can_restore, installed in (("0", OLD), ("1", f"{OLD}-modified")):
        hint = rollback_hint(home, can_restore=can_restore, installed=installed)
        assert hint[3].endswith(f"--home {home}")
        assert "不能用 --ref 装回来" in hint[4]
    # The key kept away from the server only.
    (home / "secrets" / "backup_key").unlink()
    hint = rollback_hint(home, can_restore="1", installed=OLD)
    assert hint[3].startswith("    --backup-key <另外存的备份密钥> ")
    nothing = bash("install.sh", ("rollback_hint",), "rollback_hint", env={"UPGRADE_BACKUP": ""})
    assert nothing.returncode == 0
    assert nothing.stderr == ""


# -- install.sh: where a restore writes, and what it moves there -------------------------------


def restore_target(
    home: Path, tmp_path: Path, *, backup: Path | None = None, key: Path | None = None
) -> subprocess.CompletedProcess[str]:
    return bash(
        "install.sh",
        ("check_restore_target",),
        "check_restore_target\necho ok",
        env={
            "HOME_DIR": str(home),
            "RESTORE_FILE": str(backup or tmp_path / "backup.tar.age"),
            "BACKUP_KEY": str(key or tmp_path / "backup_key"),
        },
    )


def test_a_restore_goes_into_an_empty_home(tmp_path: Path) -> None:
    home = tmp_path / "usir"
    assert restore_target(home, tmp_path).stdout == "ok\n"
    home.mkdir()
    assert restore_target(home, tmp_path).stdout == "ok\n"
    # A new disk mounted there: its lost+found is no content.
    (home / "lost+found").mkdir()
    assert restore_target(home, tmp_path).stdout == "ok\n"
    (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\n")
    refused = restore_target(home, tmp_path)
    assert refused.returncode == 2
    assert "不是空的" in refused.stderr
    assert (home / ".env").exists()
    afile = tmp_path / "a-file"
    afile.write_text("x")
    refused = restore_target(afile, tmp_path)
    assert refused.returncode == 2
    assert "不是一个目录" in refused.stderr


def half_done_restore(home: Path) -> None:
    """What a restore that stopped after unpacking leaves in its --home."""
    for name in (
        ".restore-unfinished",
        ".restore/db.dump",
        ".env",
        "secrets/synapse/identity_key",
        "data/synapse/x",
    ):
        (home / name).parent.mkdir(parents=True, exist_ok=True)
        (home / name).write_text("x")


def clear_unfinished_restore(home: Path, calls: Path) -> subprocess.CompletedProcess[str]:
    calls.touch()
    return bash(
        "install.sh",
        ("clear_unfinished_restore",),
        f'compose() {{ echo "$*" >>"{calls}"; }}\nclear_unfinished_restore\necho ok',
        env={"HOME_DIR": str(home)},
    )


@pytest.mark.parametrize("linked", [False, True], ids=["home", "home linked to it"])
def test_a_half_done_restore_is_cleared_and_done_again(tmp_path: Path, linked: bool) -> None:
    real, calls = tmp_path / "usir", tmp_path / "compose-calls"
    half_done_restore(real)
    (real / "compose.yaml").write_text("name: usir\n")
    (real / "lost+found").mkdir()
    home = real
    if linked:
        home = tmp_path / "home"
        home.symlink_to(real)
    # Checking the target takes the half-done one and leaves it as it is.
    done = restore_target(home, tmp_path)
    assert done.returncode == 0, done.stderr
    assert (real / ".restore" / "db.dump").exists()
    done = clear_unfinished_restore(home, calls)
    assert done.returncode == 0, done.stderr
    assert "上次的恢复没有做完" in done.stdout
    assert calls.read_text() == "down -v\n"
    assert [path.name for path in real.iterdir()] == ["lost+found"]
    assert home.is_symlink() == linked
    # Nothing half done there: nothing to clear.
    (real / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\n")
    assert clear_unfinished_restore(home, calls).stdout == "ok\n"
    assert (real / ".env").exists()
    assert calls.read_text() == "down -v\n"


def test_another_servers_containers_survive_a_half_done_restore(tmp_path: Path) -> None:
    """The compose project is always "usir": the ``down`` for a half-done restore would
    take down a server in another directory too, say the old one, started again after the
    restore had failed. check_other_install stops before that."""
    home, other = tmp_path / "usir", tmp_path / "usir.before"
    half_done_restore(home)
    (home / "compose.yaml").write_text("name: usir\n")
    calls = tmp_path / "compose-calls"
    calls.touch()
    # The steps of main that this is about, in its order.
    about = {"check_restore_target", "check_other_install", "clear_unfinished_restore"}
    steps = [
        s for s in re.findall(r"^ +(\w+)$", functions("install.sh", "main"), re.M) if s in about
    ]
    assert len(steps) == 3
    done = bash(
        "install.sh",
        tuple(steps),
        f'docker() {{ echo "{other}"; }}\ncompose() {{ echo "$*" >>"{calls}"; }}\n'
        + "\n".join(steps),
        env={
            "HOME_DIR": str(home),
            "RESTORE_FILE": str(tmp_path / "backup.tar.age"),
            "BACKUP_KEY": str(tmp_path / "backup_key"),
        },
    )
    assert done.returncode == 1
    assert f"这台机器上已经在 {other} 装了 U社 服务器" in done.stderr
    assert calls.read_text() == ""
    assert (home / ".restore" / "db.dump").exists()


def test_a_directory_named_restore_is_no_half_done_restore(tmp_path: Path) -> None:
    """Only the mark unpack_backup writes clears a home, so a live one is never wiped."""
    home = tmp_path / "usir"
    half_done_restore(home)
    (home / ".restore-unfinished").unlink()
    refused = restore_target(home, tmp_path)
    assert refused.returncode == 2
    assert "不是空的" in refused.stderr
    assert (home / ".env").exists() and (home / ".restore" / "db.dump").exists()


def test_a_run_without_restore_stops_at_a_half_done_restore(tmp_path: Path) -> None:
    home = tmp_path / "usir"
    home.mkdir()

    def plain_run() -> subprocess.CompletedProcess[str]:
        return bash(
            "install.sh",
            ("refuse_half_done_restore",),
            "refuse_half_done_restore\necho ok",
            env={"HOME_DIR": str(home)},
        )

    (home / ".restore").mkdir()
    assert plain_run().stdout == "ok\n"
    (home / ".restore-unfinished").write_text("")
    stopped = plain_run()
    assert stopped.returncode == 2
    assert "上次从备份恢复没有做完：用同样的 --restore 和 --backup-key 再运行一次" in stopped.stderr
    main = functions("install.sh", "main")
    assert main.index("refuse_half_done_restore") < main.index("load_settings")


@pytest.mark.parametrize("inside", ["backup", "key"])
def test_the_backup_and_its_key_stay_out_of_the_home(tmp_path: Path, inside: str) -> None:
    home = tmp_path / "usir"
    half_done_restore(home)
    there = home / "secrets" / "backup_key"
    there.write_text("x")
    done = restore_target(
        home,
        tmp_path,
        backup=there if inside == "backup" else None,
        key=there if inside == "key" else None,
    )
    assert done.returncode == 2
    assert "恢复用的文件不能放在要恢复到的" in done.stderr
    assert there.exists() and (home / ".env").exists()  # nothing was cleared


FAKE_UNPACK = """#!/usr/bin/env bash
# Stands in for backup.sh --unpack FILE --key KEY --into DIR: copies a prepared tree,
# and keeps its arguments in $TREE.args. What backup.sh itself checks and tames has its
# tests above.
printf '%s\\n' "$*" >"$TREE.args"
while [ $# -gt 0 ]; do
  case $1 in --into) into=$2 ;; esac
  shift
done
cp -a "$TREE/." "$into/"
"""


def unpack_backup(
    tmp_path: Path, bin_dir: Path, *, domain: str = "", running: str = "", tree: Path | None = None
) -> subprocess.CompletedProcess[str]:
    here = tmp_path / "deploy"
    here.mkdir(exist_ok=True)
    (here / "backup.sh").write_text(FAKE_UNPACK)
    if tree is None:
        tree = unpacked_tree(tmp_path / "tree")
        env = tree / ".env"
        env.write_text(env.read_text() + "USIR_PUBLIC_IP='192.0.2.10'\nUSIR_RELAY_IP='10.0.0.5'\n")
        (tree / ".first-invites-issued").write_text("")
    key = fake_key(tmp_path / "backup_key")
    asked = f"ARG[--domain]='{domain}'\n" if domain else ""
    return bash(
        "install.sh",
        ("unpack_backup",),
        f"docker() {{ echo '{running}'; }}\ndeclare -A ARG=()\n{asked}"
        "RESTORE_DIR='' RESTORED=''\nunpack_backup",
        env={
            "HOME_DIR": str(tmp_path / "usir"),
            "here": str(here),
            "RESTORE_FILE": str(tmp_path / "backup.tar.age"),
            "BACKUP_KEY": str(key),
            "TREE": str(tree),
        },
        bin_dir=bin_dir,
    )


def test_a_restore_moves_the_backup_into_place(tmp_path: Path, fake_age: Path) -> None:
    done = unpack_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    home = tmp_path / "usir"
    # backup.sh checks .restore as a directory of this install (safe_dir): the
    # directories above the home are the install's to trust, not the restore's.
    assert (tmp_path / "tree.args").read_text() == (
        f"--unpack {tmp_path}/backup.tar.age --key {tmp_path}/backup_key"
        f" --into {home}/.restore --home {home}\n"
    )
    # Until the database is back, the restore is a half-done one.
    assert (home / ".restore-unfinished").exists()
    # This machine's addresses are found again; the rest of the settings stay.
    assert (home / ".env").read_text() == f"USIR_DOMAIN='{DOMAIN}'\n"
    assert (home / "secrets" / "synapse" / "identity_key").exists()
    assert (home / "data" / "synapse" / f"{DOMAIN}.signing.key").exists()
    assert (home / "data" / "caddy" / "caddy" / "acme" / "account.json").exists()
    # No first invite codes again; the database waits in .restore.
    assert (home / ".first-invites-issued").exists()
    assert sorted(p.name for p in (home / ".restore").iterdir()) == ["MANIFEST", "data", "db.dump"]
    # The key that opened the backup opens the next ones.
    key = home / "secrets" / "backup_key"
    assert key.read_text() == (tmp_path / "backup_key").read_text()
    assert oct(key.stat().st_mode & 0o777) == "0o400"
    assert (home / "secrets" / "backup_recipient").read_text() == "age1" + "q" * 58 + "\n"


@pytest.mark.parametrize(
    ("case", "status", "message"),
    [("another server name", 2, "服务器名不能改"), ("a server running", 1, "还在运行")],
)
def test_what_a_restore_refuses(
    tmp_path: Path, fake_age: Path, case: str, status: int, message: str
) -> None:
    """And what backup.sh refuses (test_verify_and_unpack_refuse_what_the_restore_would)."""
    done = unpack_backup(
        tmp_path,
        fake_age,
        domain="HS2.example.org" if case == "another server name" else "",
        running="3f2a1b" if case == "a server running" else "",
    )
    assert done.returncode == status
    assert message in done.stderr
    home = tmp_path / "usir"
    assert not (home / "secrets").exists()  # nothing moved into place
    # Refused before anything was written, or a restore to do again.
    assert (home / ".restore-unfinished").exists() == (case == "another server name")


def test_a_restore_takes_only_the_settings_install_writes(tmp_path: Path, fake_age: Path) -> None:
    """A made-up .env reaches neither docker compose nor install.sh, nor does its mode.

    Nor does the image it names: until write_env, a docker compose run by hand in the
    home finds none. A NUL byte does not make its lines "binary" and so lost.
    """
    tree = unpacked_tree(tmp_path / "tree")
    env = tree / ".env"
    env.write_text(
        f"USIR_DOMAIN='{DOMAIN}'\n"
        "COMPOSE_PROJECT_NAME=other\n"
        "USIR_TLS='internal'\n"
        "USIR_PUBLIC_IP='192.0.2.10'\n"
        "USIR_RELAY_IP='10.0.0.5'\n"
        "USIR_SYNAPSE_IMAGE='registry.example.org/other/synapse:latest'\n"
        f"USIR_REVISION='{'d' * 40}'\n"
        "USIR_SOMETHING_ELSE='1'\n"
        "USIR_MAIL_FROM='a'b'\n"
        "USIR_SMTP_HOST='mail.example.org' # a remark\n"
        "export USIR_SMTP_USER='someone'\n"
        "NOTE=\0\n"
        "USIR_BACKUP_KEY='1'\n"
    )
    env.chmod(0o4755)
    (tree / "secrets").chmod(0o777)
    (tree / "data" / "caddy").chmod(0o777)
    (tree / "data" / "synapse").chmod(0o777)
    done = unpack_backup(tmp_path, fake_age, tree=tree)
    assert done.returncode == 0, done.stderr
    home = tmp_path / "usir"
    restored = home / ".env"
    kept = f"USIR_DOMAIN='{DOMAIN}'\nUSIR_TLS='internal'\nUSIR_BACKUP_KEY='1'\n"
    assert restored.read_text() == kept
    assert oct(restored.stat().st_mode & 0o7777) == "0o644"
    assert not (home / ".restore" / ".env").exists()
    # As prepare_home has them, also while the restore is not done yet.
    for directory in (home / "secrets", home / "data" / "caddy", home / "data" / "synapse"):
        assert oct(directory.stat().st_mode & 0o7777) == "0o700"


def test_a_restore_keeps_every_setting_but_the_addresses_images_and_version() -> None:
    """This machine's addresses are found again, the images and the version built anew."""
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    written = set(re.findall(r"USIR_([A-Z_]+)='", functions("install.sh", "write_env")))
    line = re.search(r'^RESTORED_SETTINGS="([^"]*)"$', install, re.M)
    assert line is not None
    kept = set(line.group(1).split())
    assert kept <= written
    anew = {"PUBLIC_IP", "RELAY_IP", "SYNAPSE_IMAGE", "DIRECTORY_IMAGE", "REVISION"}
    # What follows from the names of the server and of the website, too.
    anew |= {"SITE_IMAGE", "SITE_HERE"}
    assert written - kept == anew


def test_a_restore_keeps_the_owners_and_groups_install_gives() -> None:
    backup = (DEPLOY / "backup.sh").read_text(encoding="utf-8")
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")

    def value(text: str, name: str) -> str:
        line = re.search(rf"^{name}=\"?([^\"\n]*)\"?$", text, re.M)
        assert line is not None, name
        return line.group(1)

    names = ("POSTGRES_UID", "SYNAPSE_UID", "PUSH_UID", "VALKEY_UID")
    users = {"0", *(value(install, name) for name in names)}
    assert set(value(backup, "KNOWN_OWNERS").split()) == users
    assert set(value(backup, "KNOWN_GROUPS").split()) == users | {value(install, "COTURN_GID")}


def test_the_same_server_name_in_capitals_is_the_same(tmp_path: Path, fake_age: Path) -> None:
    done = unpack_backup(tmp_path, fake_age, domain="HS1.Example.org")
    assert done.returncode == 0, done.stderr


def restore_database(
    tmp_path: Path,
    *,
    up: bool = True,
    restore: bool = True,
    prepare: bool = True,
    logout: bool = True,
    analyze: bool = True,
    logout_all: str = "0",
    directory: str = "",
    directory_dump: bool = False,
    directory_up: bool = True,
    directory_restore: bool = True,
) -> tuple[subprocess.CompletedProcess[str], list[str], Path]:
    """restore_database with a stand-in for docker compose that records its calls."""
    home = tmp_path / "usir"
    (home / ".restore").mkdir(parents=True)
    (home / ".restore" / "db.dump").write_text("PGDMP restored")
    if directory_dump:
        (home / ".restore" / "directory.dump").write_text("PGDMP directory")
    (home / ".restore-unfinished").write_text("")
    calls = tmp_path / "compose-calls"
    calls.touch()

    def answer(ok: bool) -> str:
        return ":" if ok else "return 1"

    stand_in = f"""
compose() {{
  echo "$*" >>"{calls}"
  case "$*" in
    "up -d --wait"*directory-db) {answer(directory_up)} ;;
    *"up -d --wait"*) {answer(up)} ;;
    *"directory-db pg_restore"*) cat >"{calls}.directory"; {answer(directory_restore)} ;;
    *pg_restore*) cat >"{calls}.dump"; {answer(restore)} ;;
    *psql*--single-transaction*) cat >"{calls}.logout"; {answer(logout)} ;;
    *psql*) cat >"{calls}.sql"; {answer(prepare)} ;;
    *vacuumdb*) {answer(analyze)} ;;
    *) echo "unexpected: compose $*" >&2; return 1 ;;
  esac
}}
"""
    done = bash(
        "install.sh",
        ("restore_database", "restore_directory"),
        stand_in + 'restore_database\necho "left=$RESTORE_DIR"',
        env={
            "DIRECTORY_DOMAIN": directory,
            "HOME_DIR": str(home),
            "RESTORE_DIR": str(home / ".restore"),
            "here": str(DEPLOY),
            "LOGOUT_ALL": logout_all,
        },
    )
    return done, calls.read_text().splitlines(), home


def test_the_database_comes_back_before_synapse_starts(tmp_path: Path) -> None:
    done, calls, home = restore_database(tmp_path)
    assert done.returncode == 0, done.stderr
    # Only the database runs; the dump goes in in one transaction, then what the
    # returning devices need (after-restore.sql), then ANALYZE.
    assert calls == [
        "up -d --wait --wait-timeout 300 db",
        "exec -T db pg_restore -U synapse -d synapse --exit-on-error --single-transaction",
        "exec -T db psql -U synapse -d synapse --quiet --no-psqlrc --set ON_ERROR_STOP=1",
        "exec -T db vacuumdb -U synapse -d synapse --analyze-only --quiet",
    ]
    assert (tmp_path / "compose-calls.dump").read_text() == "PGDMP restored"
    sql = (DEPLOY / "postgres" / "after-restore.sql").read_text(encoding="utf-8")
    assert (tmp_path / "compose-calls.sql").read_text(encoding="utf-8") == sql
    assert not (home / ".restore").exists()
    assert not (home / ".restore-unfinished").exists()
    assert done.stdout.endswith("left=\n")


def test_a_restore_can_make_every_device_log_in_again(tmp_path: Path) -> None:
    """Before Synapse starts on the database: no old token works for a moment."""
    done, calls, home = restore_database(tmp_path, logout_all="1")
    assert done.returncode == 0, done.stderr
    assert calls[3] == (
        "exec -T db psql -U synapse -d synapse --quiet --no-psqlrc --single-transaction"
        " --set ON_ERROR_STOP=1"
    )
    assert "vacuumdb" in calls[4] and len(calls) == 5
    sql = (DEPLOY / "logout-all.sql").read_text(encoding="utf-8")
    assert (tmp_path / "compose-calls.logout").read_text(encoding="utf-8") == sql
    assert not (home / ".restore-unfinished").exists()


@pytest.mark.parametrize(
    ("failing", "message", "made"),
    [
        ("up", "数据库没有启动", 1),
        ("restore", "数据库没有恢复（见上面 pg_restore 的输出）", 2),
        ("prepare", "恢复的数据库没有准备好（见上面 psql 的输出）", 3),
        ("logout", "备份里的令牌没有作废（见上面 psql 的输出）", 4),
    ],
)
def test_a_database_not_restored_leaves_the_restore_to_do_again(
    tmp_path: Path, failing: str, message: str, made: int
) -> None:
    done, calls, home = restore_database(tmp_path, logout_all="1", **{failing: False})
    assert done.returncode == 1
    assert message in done.stderr
    assert (home / ".restore" / "db.dump").exists()
    assert (home / ".restore-unfinished").exists()
    assert len(calls) == made


def test_an_analyze_that_fails_is_only_a_note(tmp_path: Path) -> None:
    done, _, home = restore_database(tmp_path, analyze=False)
    assert done.returncode == 0, done.stderr
    assert "恢复后的 ANALYZE 没有做完" in done.stderr
    assert not (home / ".restore").exists() and not (home / ".restore-unfinished").exists()


def test_the_directorys_database_comes_back_too(tmp_path: Path) -> None:
    done, calls, home = restore_database(tmp_path, directory=DIRECTORY, directory_dump=True)
    assert done.returncode == 0, done.stderr
    assert calls[4:] == [
        "up -d --wait --wait-timeout 300 directory-db",
        "exec -T directory-db pg_restore -U postgres -d directory --exit-on-error"
        " --single-transaction",
        "exec -T directory-db vacuumdb -U postgres -d directory --analyze-only --quiet",
    ]
    assert (tmp_path / "compose-calls.directory").read_text() == "PGDMP directory"
    assert not (home / ".restore-unfinished").exists()


@pytest.mark.parametrize(
    ("directory", "dump"), [("", True), (DIRECTORY, False)], ids=["no longer", "for the first time"]
)
def test_a_directory_on_one_side_only_is_not_restored(
    tmp_path: Path, directory: str, dump: bool
) -> None:
    """--restore with --directory-domain "", or with one that the old server did not have."""
    done, calls, home = restore_database(tmp_path, directory=directory, directory_dump=dump)
    assert done.returncode == 0, done.stderr
    assert not [call for call in calls if "directory-db" in call]
    assert not (home / ".restore").exists()
    assert ("备份里社群目录的数据没有恢复" in done.stderr) == dump


@pytest.mark.parametrize(
    ("failing", "message"),
    [
        ("directory_up", "目录的数据库没有启动"),
        ("directory_restore", "目录的数据库没有恢复（见上面 pg_restore 的输出）"),
    ],
)
def test_a_directory_not_restored_leaves_the_restore_to_do_again(
    tmp_path: Path, failing: str, message: str
) -> None:
    done, _, home = restore_database(
        tmp_path, directory=DIRECTORY, directory_dump=True, **{failing: False}
    )
    assert done.returncode == 1
    assert message in done.stderr
    assert (home / ".restore" / "directory.dump").exists()
    assert (home / ".restore-unfinished").exists()


@pytest.mark.parametrize(
    ("args", "message"),
    [
        (["--restore", "{backup}"], "--restore 要用 --backup-key 给出备份的密钥"),
        (["--backup-key", "{key}"], "--backup-key 只和 --restore 一起用"),
        (
            ["--restore", "{backup}", "--backup-key", "{key}", "--check"],
            "--restore 和 --check 不能一起用",
        ),
        (["--restore", "{missing}", "--backup-key", "{key}"], "--restore 的文件不存在"),
        (["--logout-all"], "--logout-all 只和 --restore 一起用。装好的服务器：/opt/usir/bin/log"),
    ],
)
def test_restore_options(tmp_path: Path, args: list[str], message: str) -> None:
    backup, key = tmp_path / "backup.tar.age", tmp_path / "backup_key"
    backup.write_text("x")
    key.write_text("x")
    values = {"backup": str(backup), "key": str(key), "missing": str(tmp_path / "none")}
    quoted = " ".join(f"'{a.format(**values)}'" for a in args)
    done = bash(
        "install.sh",
        ("usage", "parse_args"),
        "CHECK_ONLY=0 NO_SMTP=0 NO_BACKUP=0 LOGOUT_ALL=0 NEW_SECRETS=0\n"
        "RESTORE_FILE='' BACKUP_KEY='' HOME_DIR=/opt/usir\n"
        f"declare -A ARG=()\nparse_args {quoted}",
    )
    assert done.returncode == 2
    assert message in done.stderr


def test_restore_options_name_absolute_files(tmp_path: Path) -> None:
    (tmp_path / "backup.tar.age").write_text("x")
    (tmp_path / "backup_key").write_text("x")
    done = bash(
        "install.sh",
        ("usage", "parse_args"),
        "CHECK_ONLY=0 NO_SMTP=0 NO_BACKUP=0 LOGOUT_ALL=0 NEW_SECRETS=0\n"
        "RESTORE_FILE='' BACKUP_KEY='' HOME_DIR=/opt/usir\n"
        "declare -A ARG=()\n"
        "parse_args --restore backup.tar.age --backup-key ./backup_key --no-backup --logout-all\n"
        'echo "$RESTORE_FILE|$BACKUP_KEY|$NO_BACKUP|$LOGOUT_ALL"',
        cwd=tmp_path,
    )
    assert done.returncode == 0, done.stderr
    assert done.stdout == f"{tmp_path}/backup.tar.age|{tmp_path}/backup_key|1|1\n"


# -- install.sh: the backup key -------------------------------------------------------------------


def age_keygen_dirs() -> list[object]:
    real = shutil.which("age-keygen")
    return [
        pytest.param(None, id="stand-in"),
        pytest.param(
            Path(real).parent if real else None,
            id="age-keygen",
            marks=pytest.mark.skipif(real is None, reason="the real one: apt-get install age"),
        ),
    ]


def ensure_backup_key(
    home: Path, bin_dir: Path, *, new_secrets: bool = False
) -> subprocess.CompletedProcess[str]:
    return bash(
        "install.sh",
        ("stored", "ensure_backup_key"),
        'NEW_BACKUP_KEY=0\nensure_backup_key\necho "new=$NEW_BACKUP_KEY"',
        env={"HOME_DIR": str(home), "NEW_SECRETS": "1" if new_secrets else "0"},
        bin_dir=bin_dir,
    )


@pytest.mark.parametrize("real", age_keygen_dirs())
def test_the_backup_key_is_made_once_and_may_be_taken_away(
    tmp_path: Path, fake_age: Path, real: Path | None
) -> None:
    bin_dir = real or fake_age
    home = tmp_path / "usir"
    (home / "secrets").mkdir(parents=True)
    key, recipient = home / "secrets" / "backup_key", home / "secrets" / "backup_recipient"

    def ensure(new: str) -> None:
        done = ensure_backup_key(home, bin_dir)
        assert done.returncode == 0, done.stderr
        # age-keygen's note stays quiet.
        assert (done.stdout, done.stderr) == (f"new={new}\n", "")

    ensure("1")
    assert oct(key.stat().st_mode & 0o777) == "0o400"
    assert oct(recipient.stat().st_mode & 0o777) == "0o400"
    assert key.read_text().splitlines()[-1].startswith("AGE-SECRET-KEY-1")
    public = recipient.read_text()
    assert re.fullmatch(r"age1[0-9a-z]{58}\n", public)
    first = key.read_text()
    ensure("0")
    assert key.read_text() == first and recipient.read_text() == public
    # The public half lost: made again from the key.
    recipient.chmod(0o600)
    recipient.unlink()
    ensure("0")
    assert recipient.read_text() == public
    # Kept elsewhere by the operator: backups go on with the public half alone.
    key.chmod(0o600)
    key.unlink()
    ensure("0")
    assert not key.exists()
    assert recipient.read_text() == public


def test_no_new_key_once_one_was_made(tmp_path: Path, fake_age: Path) -> None:
    home = tmp_path / "usir"
    (home / "secrets").mkdir(parents=True)
    (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\nUSIR_BACKUP_KEY='1'\n")
    refused = ensure_backup_key(home, fake_age)
    assert refused.returncode == 1
    assert "备份的密钥也不在这台机器上" in refused.stderr
    assert "USIR_BACKUP_KEY" in refused.stderr
    assert list((home / "secrets").iterdir()) == []
    # Taken out of .env by the operator: a new one.
    (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\n")
    done = ensure_backup_key(home, fake_age)
    assert done.returncode == 0, done.stderr
    assert done.stdout == "new=1\n"


@pytest.mark.parametrize("kept_here", [True, False])
def test_new_secrets_make_another_backup_key(
    tmp_path: Path, fake_age: Path, kept_here: bool
) -> None:
    """The old one still opens the backups made so far; backup.sh leaves it out by name."""
    home = tmp_path / "usir"
    (home / "secrets").mkdir(parents=True)
    assert ensure_backup_key(home, fake_age).returncode == 0
    (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\nUSIR_BACKUP_KEY='1'\n")
    key, recipient = home / "secrets" / "backup_key", home / "secrets" / "backup_recipient"
    first, public = key.read_text(), recipient.read_text()
    if not kept_here:  # the operator has it elsewhere
        key.unlink()
    done = ensure_backup_key(home, fake_age, new_secrets=True)
    assert (done.returncode, done.stdout) == (0, "new=1\n"), done.stderr
    assert key.read_text() != first and recipient.read_text() != public
    old = [path for path in (home / "secrets").iterdir() if path not in (key, recipient)]
    if kept_here:
        assert re.fullmatch(r"backup_key\.old-\d{8}T\d{6}Z", old[0].name)
    assert [path.read_text() for path in old] == ([first] if kept_here else [])


def test_a_backup_key_that_cannot_be_made_stops_the_install(tmp_path: Path) -> None:
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    (bin_dir / "age-keygen").write_text("#!/bin/sh\nexit 1\n")
    (bin_dir / "age-keygen").chmod(0o755)
    home = tmp_path / "usir"
    (home / "secrets").mkdir(parents=True)
    done = ensure_backup_key(home, bin_dir)
    assert done.returncode == 1
    assert "备份的密钥没有生成" in done.stderr
    assert not (home / "secrets" / "backup_key").exists()


FAKE_APT = """#!/bin/sh
# Stands in for apt-get: records its arguments; with APT_FAILS the install fails.
echo "$*" >>"$CALLS"
case "$*" in *install*)
  [ -z "$APT_FAILS" ] || { echo "E: Unable to locate package age" >&2 && exit 100; } ;;
esac
"""


@pytest.mark.parametrize(
    ("case", "os_id", "status", "message"),
    [
        ("installed", "debian", 0, ""),
        ("from the system", "ubuntu", 0, "安装 age（加密备份用）"),
        ("not installable", "debian", 1, "Unable to locate package age\n错误：age 没有装上"),
        ("another system", "fedora", 1, "缺少 age（加密备份用）"),
    ],
)
def test_age_comes_from_the_systems_packages(
    tmp_path: Path, case: str, os_id: str, status: int, message: str
) -> None:
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    (bin_dir / "apt-get").write_text(FAKE_APT)
    (bin_dir / "apt-get").chmod(0o755)
    (bin_dir / "grep").symlink_to(shutil.which("grep") or "/bin/grep")
    if case == "installed":
        for name in ("age", "age-keygen"):
            (bin_dir / name).write_text("#!/bin/sh\n")
            (bin_dir / name).chmod(0o755)
    calls = tmp_path / "apt-calls"
    calls.touch()
    done = bash(
        "install.sh",
        ("apt_get", "ensure_age"),
        "ensure_age\necho done",
        env={
            "PATH": str(bin_dir),  # no age but the stand-ins
            "OS_ID": os_id,
            "CALLS": str(calls),
            "APT_FAILS": "1" if case == "not installable" else "",
            "APT_WAIT_S": "0",
        },
    )
    assert done.returncode == status
    assert message in done.stdout + done.stderr
    apt = calls.read_text().splitlines()
    if case in ("from the system", "not installable"):
        assert apt == ["-qq update", "-qq install -y age"]
    else:
        assert apt == []


def closing_notes(**env: str) -> str:
    settings = {
        "DOMAIN": DOMAIN,
        "TLS": "acme",
        "PUBLIC_IP": "192.0.2.10",
        "SMTP_HOST": "",
        "FIRST_INVITES": "",
        "FIRST_LINK": "",
        "HOME_DIR": "/opt/usir",
        "NEW_BACKUP_KEY": "0",
        "RESTORED": "",
        "RESTORE_FILE": "",
        "LOGOUT_ALL": "0",
        "NEW_SECRETS": "0",
        "OLD_BACKUP_KEY": "",
        **NO_OFFICIAL_SETTINGS,
    }
    done = bash(
        "install.sh", ("summary", "new_secrets_summary"), "summary", env={**settings, **env}
    )
    assert done.returncode == 0, done.stderr
    return done.stdout


def test_the_closing_notes_on_the_backup_key_and_a_restore() -> None:
    made = closing_notes(NEW_BACKUP_KEY="1")
    assert "新生成了备份的密钥 /opt/usir/secrets/backup_key。现在就另外存一份" in made
    assert "这台服务器是从备份恢复的" not in made
    kept = closing_notes()
    assert "新生成了备份的密钥" not in kept
    assert "备份只有备份的密钥（/opt/usir/secrets/backup_key）解得开" in kept
    name = f"usir-backup-{DOMAIN}-20261219T033000Z.tar.age"
    of_restore = {
        "RESTORED": "format=usir-server-backup-1\ncreated=2026-12-19T03:30:00Z\ncreated=again\n",
        "RESTORE_FILE": f"/root/{name}",
    }
    restored = closing_notes(**of_restore)
    assert f"这台服务器是从备份恢复的：{name}，2026-12-19T03:30:00Z 做的。" in restored
    assert "那以后登出、移除的设备又能登录" in restored
    assert "让所有设备重新登录：/opt/usir/bin/logout-all" in restored
    ended = closing_notes(**of_restore, LOGOUT_ALL="1")
    assert "所有设备都要重新登录。" in ended
    assert "又能登录" not in ended


def test_the_closing_notes_after_new_secrets(tmp_path: Path) -> None:
    old = "/opt/usir/secrets/backup_key.old-20261222T130000Z"
    made = closing_notes(NEW_SECRETS="1", NEW_BACKUP_KEY="1", OLD_BACKUP_KEY=old)
    assert f"以前的备份只有旧的密钥解得开：{old}" in made
    assert "还没有让所有设备重新登录的话：/opt/usir/bin/logout-all" in made
    assert "现在就做一个新的：/opt/usir/bin/backup" in made
    assert "这些是别家给的" not in made and "目录" not in made
    # What a provider issued is named with its option, if there is any.
    given = ("synapse/smtp_password", "synapse/sms_token", "push/apns_key.p8")
    for name in (*given, "backup_copy_secret"):
        (tmp_path / "secrets" / name).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / "secrets" / name).write_text("x")
    made = closing_notes(NEW_SECRETS="1", LOGOUT_ALL="1", HOME_DIR=str(tmp_path))
    assert (
        "再把新的交给 sudo usir-admin upgrade：SMTP 密码（--smtp-password-file）、"
        "短信网关的令牌（--sms-token-file）、苹果推送的密钥（--push-apns-key-file）、"
        "云存储的密钥（--backup-copy-secret-file）\n"
    ) in made
    assert "旧的密钥解得开" not in made and "logout-all" not in made
    assert "换掉了" not in closing_notes()


def test_install_copies_the_backup_script_and_notes_the_key() -> None:
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert 'install -m 0755 "$here/backup.sh" "$HOME_DIR/bin/backup"' in install
    assert "echo \"USIR_BACKUP_KEY='1'\"" in install
    backup = (DEPLOY / "backup.sh").read_text(encoding="utf-8")
    assert backup.startswith("#!/usr/bin/env bash\n# SPDX-License-Identifier: AGPL-3.0-only\n")
    assert os.access(DEPLOY / "backup.sh", os.X_OK)
