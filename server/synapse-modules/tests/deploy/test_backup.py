# SPDX-License-Identifier: AGPL-3.0-only
"""server/deploy/backup.sh and the backup parts of install.sh, without Docker.

What a backup may hold (its listing before unpacking and the files after), what goes
into the archive, a whole backup and unpack with stand-ins for Docker and age, which
backups ``--keep`` leaves, when install.sh backs up before an upgrade and the way back
after a failed one, where a restore may write and what it moves into place, and the
backup key. Each test runs single functions of the scripts with bash. The whole round
trip (backup, restore, upgrade) runs against a real install in
``tests/e2e/wp1/backup_restore.sh``.
"""

from __future__ import annotations

import hashlib
import os
import re
import shutil
import subprocess
import tarfile
from pathlib import Path

import pytest

DEPLOY = Path(__file__).resolve().parents[3] / "deploy"
BASH = shutil.which("bash")
TAR = shutil.which("tar") or "tar"
DOMAIN = "hs1.example.org"


def functions(script: str, *names: str) -> str:
    text = (DEPLOY / script).read_text(encoding="utf-8")
    found = []
    for name in names:
        function = re.search(rf"^{name}\(\) \{{$.*?^\}}$", text, re.M | re.S) or re.search(
            rf"^{name}\(\) \{{ .*\}}$", text, re.M
        )
        assert function is not None, name
        found.append(function.group(0))
    return "\n".join(found)


def constants(script: str, *names: str) -> str:
    text = (DEPLOY / script).read_text(encoding="utf-8")
    found = []
    for name in names:
        line = re.search(rf"^{name}=.*$", text, re.M)
        assert line is not None, name
        found.append(line.group(0))
    return "\n".join(found)


def bash(
    script: str,
    names: tuple[str, ...],
    body: str,
    *,
    stdin: str | None = None,
    env: dict[str, str] | None = None,
    cwd: Path | None = None,
    bin_dir: Path | None = None,
) -> subprocess.CompletedProcess[str]:
    """``body`` after the functions ``names`` of ``script``, with chown left out.

    ``bin_dir`` comes first in PATH: the stand-ins for age and age-keygen.
    """
    assert BASH is not None
    known = ("FORMAT", "MARGIN_KB") if script == "backup.sh" else ()
    program = "\n".join(
        [
            "set -euo pipefail",
            "chown() { :; }",
            'say() { printf "==> %s\\n" "$*"; }',
            'warn() { printf "注意：%s\\n" "$*" >&2; }',
            'die() { printf "错误：%s\\n" "$1" >&2; exit "${2:-1}"; }',
            constants(script, *known),
            functions(script, *names),
            body,
        ]
    )
    path = os.environ.get("PATH", "")
    if bin_dir is not None:
        path = f"{bin_dir}{os.pathsep}{path}"
    return subprocess.run(  # noqa: S603 - a fixed script with test values
        [BASH, "-c", program],
        input=stdin,
        capture_output=True,
        text=True,
        env={"PATH": path, **(env or {})},
        cwd=cwd,
        check=False,
    )


# -- stand-ins for age ------------------------------------------------------------------

FAKE_AGE = r"""#!/usr/bin/env bash
# Stands in for age: the "encrypted" file is the plain one. A key file that says
# WRONG opens nothing. With AGE_SECOND set, every decryption after the first gives
# that file instead: a backup that changed between two reads.
set -eu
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
  cat >"$out"
  exit 0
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

LISTING_FUNCTIONS = ("entries_of_listing", "check_entries", "check_listing")


def check_listing(listing: str) -> subprocess.CompletedProcess[str]:
    return bash("backup.sh", LISTING_FUNCTIONS, "check_listing", stdin=listing)


def test_a_backups_listing_passes() -> None:
    done = check_listing(LISTING)
    assert done.returncode == 0, done.stderr
    assert done.stdout == "10\n"  # regular files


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
    done = bash("backup.sh", names, "check_manifest", stdin="format=usir-server-backup-2\n")
    assert done.returncode == 1
    assert "不认识这个备份的格式" in done.stderr
    done = bash("backup.sh", names, "check_manifest", stdin="format=usir-server-backup-1\n")
    assert done.returncode == 1
    assert "没有服务器名" in done.stderr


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
        ("entries_of_tree", "check_entries"),
        f'entries_of_tree "{root}" | check_entries',
    )


def test_what_was_unpacked_passes_the_same_check(tmp_path: Path) -> None:
    done = check_tree(unpacked_tree(tmp_path / "into"))
    assert done.returncode == 0, done.stderr
    assert done.stdout == "7\n"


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
        env={"HOME_DIR": str(home), "STAGE": str(stage)},
    )
    assert done.returncode == 0, done.stderr
    assert_a_backups_members(members(tarball))
    # What backup.sh writes, --unpack takes.
    assert check_listing(tar_listing(tarball)).returncode == 0


# -- a whole backup, with stand-ins for Docker and age -------------------------------------

BACKUP_FUNCTIONS = (
    "setting",
    "take_lock",
    "cleanup",
    "clear_leftovers",
    "psql_value",
    "start_database",
    "free_kb",
    "need_space",
    "check_room_for_dump",
    "write_manifest",
    "dump_database",
    "set_parts",
    "archive",
    "write_archive",
    "prune",
    "backup",
)


def compose_stand_in(calls: Path, *, running: bool = True, dump: bool = True) -> str:
    """docker compose as backup.sh calls it: the database answers, pg_dump writes."""
    ps = "echo db-container" if running else ":"
    pg_dump = "printf 'PGDMP fake dump'" if dump else "return 1"
    return f"""
compose() {{
  echo "$*" >>"{calls}"
  case "$*" in
    *"ps -q --status running db"*) {ps} ;;
    *"up -d --wait"*|*"stop db"*) ;;
    *pg_table_size*) echo 64 ;;
    *"SHOW server_version"*) echo 18.1 ;;
    *pg_dump*) {pg_dump} ;;
    *) echo "unexpected: compose $*" >&2; return 1 ;;
  esac
}}
"""


def run_backup(
    tmp_path: Path,
    bin_dir: Path,
    *,
    dest: str = "",
    keep: str = "",
    running: bool = True,
    dump: bool = True,
    free: str = "echo 99999999",
    cwd: Path | None = None,
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    home = tmp_path / "usir"
    if not home.exists():
        make_install(home)
    calls = tmp_path / "compose-calls"
    calls.touch()
    done = bash(
        "backup.sh",
        BACKUP_FUNCTIONS,
        compose_stand_in(calls, running=running, dump=dump)
        + f"free_kb() {{ {free}; }}\nSTAGE='' PARTIAL='' STOP_DB=0 UNPACKING=''\nbackup",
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


def test_a_stopped_database_is_started_and_stopped_again(tmp_path: Path, fake_age: Path) -> None:
    done, calls = run_backup(tmp_path, fake_age, running=False)
    assert done.returncode == 0, done.stderr
    assert "数据库没有在运行" in done.stdout
    assert [call for call in calls if call.startswith(("up ", "stop "))] == [
        "up -d --wait --wait-timeout 300 db",
        "stop db",
    ]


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
    ours = home / "backups" / f".usir-backup-{DOMAIN}-20261201T000000Z.tar.age.partial"
    theirs = home / "backups" / ".usir-backup-hs2.example.org-20261201T000000Z.tar.age.partial"
    ours.write_text("x")
    theirs.write_text("x")
    done, _ = run_backup(tmp_path, fake_age)
    assert done.returncode == 0, done.stderr
    assert "清掉上次没有做完的备份留下的临时文件" in done.stdout
    assert not stage.exists() and not ours.exists()
    assert theirs.exists()  # another server's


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


# -- --unpack and --verify, with the stand-in for age ----------------------------------------

UNPACK_FUNCTIONS = (
    "entries_of_listing",
    "entries_of_tree",
    "check_entries",
    "check_listing",
    "manifest_value",
    "check_manifest",
    "list",
    "check_key",
    "cleanup",
    "unpack",
)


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
    tmp_path: Path, bin_dir: Path, backup: Path, *, key: Path | None = None, **env: str
) -> tuple[subprocess.CompletedProcess[str], Path]:
    into = tmp_path / "into"
    into.mkdir(exist_ok=True)
    key = key or fake_key(tmp_path / "backup_key")
    done = bash(
        "backup.sh",
        UNPACK_FUNCTIONS,
        "STAGE='' PARTIAL='' STOP_DB=0 UNPACKING=''\nunpack",
        env={"UNPACK": str(backup), "INTO": str(into), "KEY": str(key), **env},
        bin_dir=bin_dir,
    )
    return done, into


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
    done = bash(
        "backup.sh",
        (*UNPACK_FUNCTIONS, "verify"),
        "verify",
        env={"VERIFY": str(backup), "KEY": str(fake_key(tmp_path / "k")), "HOME_DIR": "/nowhere"},
        bin_dir=fake_age,
    )
    assert done.returncode == 0, done.stderr
    assert f"备份没有问题：{DOMAIN}， 做的，7 个文件" in done.stdout  # no created= in the test's
    assert f"  SHA-256 {hashlib.sha256(backup.read_bytes()).hexdigest()}\n" in done.stdout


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
        ("set_parts", "archive", "write_archive"),
        f'set_parts\nwrite_archive "{backup}"',
        env={"HOME_DIR": str(home), "STAGE": str(stage), "RECIPIENTS": str(recipient)},
    )
    assert made.returncode == 0, made.stderr
    assert b"PGDMP" not in backup.read_bytes() and b"identity" not in backup.read_bytes()
    verified = bash(
        "backup.sh",
        (*UNPACK_FUNCTIONS, "verify"),
        "verify",
        env={"VERIFY": str(backup), "KEY": str(key), "HOME_DIR": str(home)},
    )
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
    (tmp_path / "into2").mkdir()
    refused = bash(
        "backup.sh",
        UNPACK_FUNCTIONS,
        "STAGE='' PARTIAL='' STOP_DB=0 UNPACKING=''\nunpack",
        env={"UNPACK": str(backup), "INTO": str(tmp_path / "into2"), "KEY": str(other)},
    )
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
        ("--to", "--to 后面要跟一个值"),
        ("--restore f", "不认识的选项 --restore"),
    ],
)
def test_backup_options(args: str, message: str) -> None:
    done = bash(
        "backup.sh",
        ("usage", "parse_args"),
        f"DEST='' KEEP='' VERIFY='' UNPACK='' INTO='' KEY='' HOME_DIR=/opt/usir\nparse_args {args}",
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
        ("prune",),
        "prune",
        env={"DEST": str(dest), "KEEP": "2", "DOMAIN": DOMAIN},
    )
    assert done.returncode == 0, done.stderr
    assert sorted(p.name for p in dest.iterdir()) == sorted([*ours[-2:], *others, "before-upgrade"])
    assert done.stdout.count("删掉较早的备份") == 3


# -- install.sh: the backup before an upgrade --------------------------------------------------


FAKE_BACKUP = """#!/usr/bin/env bash
# Stands in for backup.sh: records its arguments and writes one backup.
printf '%s\\n' "$*" >>"$CALLS"
while [ $# -gt 0 ]; do
  case $1 in --to) to=$2 ;; esac
  shift
done
mkdir -p "$to"
: >"$to/usir-backup-hs1.example.org-20261217T040000Z.tar.age"
"""


def install_for_upgrade(
    tmp_path: Path, *, installed: str | None, data: bool = True, can_restore: bool = True
) -> tuple[Path, Path]:
    home, here = tmp_path / "usir", tmp_path / "deploy"
    (home / "data" / "postgres").mkdir(parents=True)
    if data:
        (home / "data" / "postgres" / "18").mkdir()
    if installed is not None:
        (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\nUSIR_REVISION='{installed}'\n")
    if can_restore:
        (home / "bin").mkdir()
        (home / "bin" / "backup").write_text("#!/bin/sh\n")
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
) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    home, here = install_for_upgrade(
        tmp_path, installed=installed, data=data, can_restore=can_restore
    )
    return run_upgrade(
        tmp_path, home, here, revision=revision, no_backup=no_backup, restore=restore
    )


OLD = "a" * 40
NEW = "b" * 40


@pytest.mark.parametrize("can_restore", [True, False])
def test_an_upgrade_to_another_version_backs_up_first(tmp_path: Path, can_restore: bool) -> None:
    done, calls = upgrade(tmp_path, installed=OLD, revision=NEW, can_restore=can_restore)
    assert done.returncode == 0, done.stderr
    home = tmp_path / "usir"
    assert calls == [f"--home {home} --to {home}/backups/before-upgrade --keep 2"]
    made = f"{home}/backups/before-upgrade/usir-backup-{DOMAIN}-20261217T040000Z.tar.age"
    # The version installed so far can restore once it has put backup.sh into bin/.
    assert f"backup={made} from={OLD} can_restore={int(can_restore)}" in done.stdout
    assert "aaaaaaaaaaaa → bbbbbbbbbbbb" in done.stdout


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
    moved = re.fullmatch(rf"  cd {home} && docker compose down && mv {home} (\S+)", hint[1])
    assert moved is not None
    moved_to = moved.group(1)
    assert re.fullmatch(rf"{re.escape(str(home))}\.failed-\d{{8}}T\d{{6}}Z", moved_to)
    assert hint == [
        "要回到升级前的版本：先把这次的安装移开，再用升级前的备份恢复",
        f"  cd {home} && docker compose down && mv {home} {moved_to}",
        f"  sudo bash install.sh --restore {moved_to}/backups/before-upgrade/"
        f"usir-backup-{DOMAIN}-20261217T040000Z.tar.age \\",
        f"    --backup-key {moved_to}/secrets/backup_key --home {home} --ref {OLD}",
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
    calls = tmp_path / "compose-calls"
    return bash(
        "install.sh",
        ("check_restore_target",),
        f'compose() {{ echo "$*" >>"{calls}"; }}\ncheck_restore_target\necho ok',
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
    (home / ".env").write_text(f"USIR_DOMAIN='{DOMAIN}'\n")
    refused = restore_target(home, tmp_path)
    assert refused.returncode == 2
    assert "不是空的" in refused.stderr
    assert (home / ".env").exists()


def test_a_half_done_restore_is_cleared_and_done_again(tmp_path: Path) -> None:
    home = tmp_path / "usir"
    for name in (".restore/db.dump", ".env", "secrets/synapse/identity_key", "data/synapse/x"):
        (home / name).parent.mkdir(parents=True, exist_ok=True)
        (home / name).write_text("x")
    done = restore_target(home, tmp_path)
    assert done.returncode == 0, done.stderr
    assert "上次的恢复没有做完" in done.stdout
    assert list(home.iterdir()) == []


@pytest.mark.parametrize("inside", ["backup", "key"])
def test_the_backup_and_its_key_stay_out_of_the_home(tmp_path: Path, inside: str) -> None:
    home = tmp_path / "usir"
    (home / ".restore").mkdir(parents=True)
    (home / "secrets").mkdir()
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
    assert there.exists()  # nothing was cleared


FAKE_UNPACK = """#!/usr/bin/env bash
# Stands in for backup.sh --unpack FILE --key KEY --into DIR: copies a prepared tree.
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
    [
        ("another server name", 2, "服务器名不能改"),
        ("settings of another server", 1, "这个备份不能用"),
        ("no signing key", 1, "签名密钥"),
        ("a server running", 1, "还在运行"),
    ],
)
def test_what_a_restore_refuses(
    tmp_path: Path, fake_age: Path, case: str, status: int, message: str
) -> None:
    tree = unpacked_tree(tmp_path / "tree")
    if case == "settings of another server":
        (tree / ".env").write_text("USIR_DOMAIN='hs2.example.org'\n")
    if case == "no signing key":
        (tree / "data" / "synapse" / f"{DOMAIN}.signing.key").unlink()
    done = unpack_backup(
        tmp_path,
        fake_age,
        domain="HS2.example.org" if case == "another server name" else "",
        running="3f2a1b" if case == "a server running" else "",
        tree=tree,
    )
    assert done.returncode == status
    assert message in done.stderr
    assert not (tmp_path / "usir" / "secrets").exists()  # nothing moved into place


def test_the_same_server_name_in_capitals_is_the_same(tmp_path: Path, fake_age: Path) -> None:
    done = unpack_backup(tmp_path, fake_age, domain="HS1.Example.org")
    assert done.returncode == 0, done.stderr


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
        f"CHECK_ONLY=0 NO_SMTP=0 NO_BACKUP=0 RESTORE_FILE='' BACKUP_KEY='' HOME_DIR=/opt/usir\n"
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
        "CHECK_ONLY=0 NO_SMTP=0 NO_BACKUP=0 RESTORE_FILE='' BACKUP_KEY='' HOME_DIR=/opt/usir\n"
        "declare -A ARG=()\n"
        "parse_args --restore backup.tar.age --backup-key ./backup_key --no-backup\n"
        'echo "$RESTORE_FILE|$BACKUP_KEY|$NO_BACKUP"',
        cwd=tmp_path,
    )
    assert done.returncode == 0, done.stderr
    assert done.stdout == f"{tmp_path}/backup.tar.age|{tmp_path}/backup_key|1\n"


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


def ensure_backup_key(home: Path, bin_dir: Path) -> subprocess.CompletedProcess[str]:
    return bash(
        "install.sh",
        ("stored", "ensure_backup_key"),
        'NEW_BACKUP_KEY=0\nensure_backup_key\necho "new=$NEW_BACKUP_KEY"',
        env={"HOME_DIR": str(home)},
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


def test_install_copies_the_backup_script_and_notes_the_key() -> None:
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert 'install -m 0755 "$here/backup.sh" "$HOME_DIR/bin/backup"' in install
    assert "echo \"USIR_BACKUP_KEY='1'\"" in install
    backup = (DEPLOY / "backup.sh").read_text(encoding="utf-8")
    assert backup.startswith("#!/usr/bin/env bash\n# SPDX-License-Identifier: AGPL-3.0-only\n")
    assert os.access(DEPLOY / "backup.sh", os.X_OK)
