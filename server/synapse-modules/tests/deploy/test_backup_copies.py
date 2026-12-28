# SPDX-License-Identifier: AGPL-3.0-only
"""Each backup is stored in the cloud too (install.sh --backup-copy-url): what is written down
of it, and how bin/backup has it done. The program that does it is in test_copy_backup.py; all
of it together, with a bucket behind HTTPS, runs in tests/e2e/wp1/two_servers.sh.
"""

from __future__ import annotations

import re
import subprocess
from pathlib import Path

import pytest

from tests.deploy.scripts import DEPLOY, bash, configure, summary
from tests.deploy.test_backup import DOMAIN, fake_age, made, make_install, noted, run_backup
from tests.deploy.test_official import module
from usir_synapse.governance.condition import BACKUP, COPY

__all__ = ["fake_age"]  # a fixture

URL = "https://my-backups.s3.eu-central-1.amazonaws.com"
OTHER = "https://s3.example.org:9000/my-backups"
NONE = {"URL": "", "KEY_ID": "", "KEEP": "", "REGION": ""}


@pytest.fixture
def secret(tmp_path: Path) -> str:
    file = tmp_path / "secret"
    file.write_text("not/a+real/key\n", encoding="utf-8")
    return str(file)


def settings(home: Path, *options: str) -> dict[str, str]:
    """What is in .env after a run with these options."""
    done = configure(home, *options)
    assert done.returncode == 0, done.stderr
    text = (home / ".env").read_text(encoding="utf-8")
    return dict(re.findall(r"^USIR_BACKUP_COPY_([A-Z_]+)='(.*)'$", text, re.M))


def test_the_bucket_stays_until_the_operator_changes_it(tmp_path: Path, secret: str) -> None:
    home = tmp_path / "home"
    stored = home / "secrets/backup_copy_secret"
    assert settings(home) == NONE
    assert "backup_copies" not in module(home)["governance"]

    key = ("--backup-copy-key-id", "AKIA123", "--backup-copy-secret-file", secret)
    given = {**NONE, "URL": URL, "KEY_ID": "AKIA123"}
    assert settings(home, "--backup-copy-url", f"{URL}/", *key) == given
    assert stored.read_text(encoding="utf-8") == "not/a+real/key\n"
    assert stored.stat().st_mode & 0o777 == 0o400
    assert "not/a+real/key" not in (home / ".env").read_text(encoding="utf-8")
    assert module(home)["governance"]["backup_copies"] is True

    more = ("--backup-copy-keep", "30", "--backup-copy-region", "eu-central-1")
    assert settings(home, *more) == {**given, "KEEP": "30", "REGION": "eu-central-1"}
    assert settings(home) == {**given, "KEEP": "30", "REGION": "eu-central-1"}
    # A typo in the address does not take the key along, and the region is not that of another.
    assert settings(home, "--backup-copy-url", OTHER) == {**given, "URL": OTHER, "KEEP": "30"}
    assert stored.exists()

    assert settings(home, "--backup-copy-url", "") == NONE
    assert not stored.exists()
    assert "backup_copies" not in module(home)["governance"]


@pytest.mark.parametrize(
    ("options", "says"),
    [
        (("--backup-copy-key-id", "AKIA123"), "要和 --backup-copy-url 一起给"),
        (("--backup-copy-secret-file", "{secret}"), "要和 --backup-copy-url 一起给"),
        (("--backup-copy-url", "http://s3.example.org/b"), "要是 https 的网址"),
        (("--backup-copy-url", "s3://my-backups"), "要是 https 的网址"),
        (("--backup-copy-url", "https://id:key@s3.example.org/b"), "要是 https 的网址"),
        (("--backup-copy-url", "https://s3.example.org/b/daily"), "要是 https 的网址"),
        (("--backup-copy-url", "https://s3.example.org/b?key=1"), "要是 https 的网址"),
        (("--backup-copy-url", URL), "要和 --backup-copy-key-id 一起给"),
        (("--backup-copy-url", URL, "--backup-copy-key-id", "a/b"), "--backup-copy-key-id 一起给"),
        (("--backup-copy-url", URL, "--backup-copy-key-id", "AKIA123"), "存着这把密钥的文件"),
        (("{given}", "--backup-copy-secret-file", "/nowhere"), "读不到 --backup-copy-secret-file"),
        (("{given}", "--backup-copy-keep", "0"), "--backup-copy-keep 要是 1 到 9999"),
        (("{given}", "--backup-copy-region", "eu central"), "--backup-copy-region 要是区域"),
    ],
)
def test_what_is_no_bucket_or_has_no_key_is_refused(
    tmp_path: Path, secret: str, options: tuple[str, ...], says: str
) -> None:
    given = ["--backup-copy-url", URL, "--backup-copy-key-id", "A"]
    given += ["--backup-copy-secret-file", secret]
    if options[0] == "{given}":
        options = (*given, *options[1:])
    home = tmp_path / "home"
    done = configure(home, *(option.replace("{secret}", secret) for option in options))
    assert done.returncode == 2 and says in done.stderr
    assert not (home / ".env").exists()


def test_another_key_id_wants_its_own_key(tmp_path: Path, secret: str) -> None:
    home = tmp_path / "home"
    key = ("--backup-copy-key-id", "AKIA123", "--backup-copy-secret-file", secret)
    settings(home, "--backup-copy-url", URL, *key)
    done = configure(home, "--backup-copy-key-id", "AKIA456")
    assert done.returncode == 2 and "存着这把密钥的文件" in done.stderr
    assert settings(home)["KEY_ID"] == "AKIA123"


def test_the_closing_notes_say_where_the_backups_go() -> None:
    alone = summary(BACKUP_DAILY="03:30", BACKUP_KEEP="5")
    assert "请复制到另一台机器上，或者让它每次再存一份到云存储" in alone
    both = summary(BACKUP_DAILY="03:30", BACKUP_KEEP="5", BACKUP_COPY_URL=OTHER)
    assert "再存一份到 s3.example.org:9000，那里留最新的 5 个" in both
    assert "请复制到另一台机器上" not in both
    more = summary(BACKUP_COPY_URL=URL, BACKUP_COPY_KEEP="30")
    assert f"再存一份到 {URL[8:]}，那里留最新的 30 个" in more


# -- bin/backup -------------------------------------------------------------------------------


def docker(calls: Path, *, sends: str = "return 0", busy: bool | None = None) -> str:
    """docker as backup.sh calls it by itself: one argument a line. ``sends``: what comes of
    sending; ``busy``: whether the last time is not over yet, or only its container left."""
    left = "return 1" if busy is None else f"echo {str(busy).lower()}"
    return f"""
docker() {{
  case "$1 $2" in
    "container inspect") {left} ;;
    "rm -f") echo "$3" >"{calls}.removed" ;;
    "run --rm") printf '%s\\n' "$@" >"{calls}"; {sends} ;;
    *) echo "unexpected: docker $*" >&2; return 1 ;;
  esac
}}
here={DEPLOY}
"""


def with_bucket(home: Path, **more: str) -> Path:
    make_install(home)
    more = {"BACKUP_COPY_URL": OTHER, "BACKUP_COPY_KEY_ID": "AKIA123", **more}
    with (home / ".env").open("a", encoding="utf-8") as env:
        env.write("USIR_SYNAPSE_IMAGE='usir-synapse:abc'\n")
        env.writelines(f"USIR_{name}='{value}'\n" for name, value in more.items())
    return home


def test_each_backup_goes_to_the_bucket_as_well(tmp_path: Path, fake_age: Path) -> None:
    home, calls = with_bucket(tmp_path / "usir", BACKUP_COPY_REGION="r1"), tmp_path / "docker"
    done, statements = run_backup(tmp_path, fake_age, home=home, then=docker(calls))
    assert done.returncode == 0, done.stderr
    assert "==> 再存一份到 s3.example.org:9000\n" in done.stdout
    assert "请把备份复制到另一台机器上" not in done.stdout
    arguments = calls.read_text(encoding="utf-8").splitlines()
    assert arguments[-5:] == ["python", "usir-synapse:abc", "-I", "/copy_backup.py", "send"]
    values = {arguments[i + 1] for i, option in enumerate(arguments) if option == "--env"}
    assert values == {
        f"USIR_COPY_URL={OTHER}",
        "USIR_COPY_REGION=r1",
        "USIR_COPY_KEY_ID=AKIA123",
        f"USIR_COPY_DOMAIN={DOMAIN}",
        "USIR_COPY_KEEP=7",
    }
    # It sees the backups, the key and itself, and can change none of them.
    mounts = [arguments[i + 1] for i, option in enumerate(arguments) if option == "--mount"]
    found = dict(re.findall(r"type=bind,source=([^,]+),target=([^,]+),readonly", "\n".join(mounts)))
    assert len(mounts) == 3 and found == {
        f"{home}/backups": "/backups",
        f"{home}/secrets/backup_copy_secret": "/run/usir/backup_copy_secret",
        f"{DEPLOY}/copy_backup.py": "/copy_backup.py",
    }
    # The module reads of both that they are from the same time.
    first, second = noted(statements)
    assert f"'{BACKUP}'" in first and first.replace(BACKUP, COPY) == second


@pytest.mark.parametrize(
    ("given", "keep"),
    [({"BACKUP_KEEP": "14"}, "14"), ({"BACKUP_KEEP": "14", "BACKUP_COPY_KEEP": "30"}, "30")],
)
def test_as_many_stay_there_as_here_unless_told_otherwise(
    tmp_path: Path, fake_age: Path, given: dict[str, str], keep: str
) -> None:
    home, calls = with_bucket(tmp_path / "usir", **given), tmp_path / "docker"
    done, _ = run_backup(tmp_path, fake_age, home=home, then=docker(calls))
    assert done.returncode == 0, done.stderr
    assert f"\nUSIR_COPY_KEEP={keep}\n" in calls.read_text(encoding="utf-8")


def test_what_a_crash_left_is_not_in_the_way(tmp_path: Path, fake_age: Path) -> None:
    home, calls = with_bucket(tmp_path / "usir"), tmp_path / "docker"
    done, _ = run_backup(tmp_path, fake_age, home=home, then=docker(calls, busy=False))
    assert done.returncode == 0, done.stderr
    arguments = calls.read_text(encoding="utf-8").splitlines()
    removed = Path(f"{calls}.removed").read_text(encoding="utf-8").strip()
    assert removed == arguments[arguments.index("--name") + 1]


def test_a_backup_for_another_directory_does_not(tmp_path: Path, fake_age: Path) -> None:
    """Such as the one before an upgrade."""
    home, calls = with_bucket(tmp_path / "usir"), tmp_path / "docker"
    elsewhere = str(tmp_path / "disk")
    done, _ = run_backup(tmp_path, fake_age, home=home, dest=elsewhere, then=docker(calls))
    assert done.returncode == 0, done.stderr
    assert not calls.exists() and "请把备份复制到另一台机器上" in done.stdout


@pytest.mark.parametrize("busy", [True, False])
def test_a_backup_that_did_not_get_there_is_a_backup_all_the_same(
    tmp_path: Path, fake_age: Path, busy: bool
) -> None:
    home, calls = with_bucket(tmp_path / "usir"), tmp_path / "docker"
    fails = docker(calls, sends="echo 它回答 403 >&2; return 1", busy=busy or None)
    done, statements = run_backup(tmp_path, fake_age, home=home, then=fails)
    (_, new) = made(home / "backups")
    assert f"备份写好了：{new}" in done.stdout
    assert calls.exists() is not busy
    assert not (busy and Path(f"{calls}.removed").exists())
    assert ("上一次的还没有存完" if busy else "它回答 403\n注意：备份做好了") in done.stderr
    (statement,) = noted(statements)
    assert COPY not in statement
    # systemd takes that for a success, or it would have another one made, and another.
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert f"\nSuccessExitStatus={done.returncode}\n" in install and done.returncode == 3


@pytest.mark.parametrize("running", [True, False])
def test_no_other_backup_has_to_wait_while_it_is_sent(
    tmp_path: Path, fake_age: Path, running: bool
) -> None:
    """Unless this one has started the database, which it stops when it is through."""
    home, calls = with_bucket(tmp_path / "usir"), tmp_path / "docker"
    tries = f'flock -n "{home}/backups/.lock" true && echo 没有锁住 || echo 锁着'
    then = docker(calls, sends=tries)
    done, _ = run_backup(tmp_path, fake_age, home=home, running=running, then=then)
    assert done.returncode == 0, done.stderr
    assert done.stdout.splitlines()[-1] == ("没有锁住" if running else "锁着")


def copy_check(home: Path, calls: Path) -> subprocess.CompletedProcess[str]:
    body = f"{docker(calls, sends='echo 有 3 个')}\nparse_args --copy-check\nmain --copy-check"
    names = ("setting", "copy_host", "copy_tool", "parse_args", "main")
    alone = "installed_home() { :; }\nid() { echo 0; }\nage() { :; }\nage-keygen() { :; }\n"
    unset = "DEST='' KEEP='' VERIFY='' UNPACK='' INTO='' KEY='' COPY_CHECK=0\n"
    return bash("backup.sh", names, alone + unset + body, env={"HOME_DIR": str(home)})


def test_the_operator_can_try_it_without_a_backup(tmp_path: Path) -> None:
    home, calls = with_bucket(tmp_path / "usir"), tmp_path / "docker"
    done = copy_check(home, calls)
    assert (done.returncode, done.stdout, done.stderr) == (0, "有 3 个\n", "")
    arguments = calls.read_text(encoding="utf-8")
    assert arguments.endswith("\ncheck\n") and "/backups," not in arguments
    calls.unlink()
    make_install(tmp_path / "without")
    done = copy_check(tmp_path / "without", calls)
    assert done.returncode == 2 and "没有设置过云存储" in done.stderr
    assert not calls.exists()
