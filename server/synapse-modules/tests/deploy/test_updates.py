# SPDX-License-Identifier: AGPL-3.0-only
"""How a server learns of a newer version (docs/adr/0019-newer-versions.md) and whom it writes
to: the options of install.sh, and that release.json, RELEASES.md and the pinned images say
the same.

What install.sh writes is read here by the module's own parser, as in test_official.py.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

import pytest
import yaml

from tests.deploy.scripts import (
    DEPLOY,
    SUMMARY,
    YAML_CONSTANTS,
    bash,
    configure,
    constants,
    summary,
)
from usir_synapse.auth.mail import parse_operator_email
from usir_synapse.auth.updates import UpdatesConfig, installed_release, parse_updates_config

REPO = DEPLOY.parents[1]
SMTP = "mail.example.org"
OPERATOR = "operator@example.org"
#: What it says of the third kind of letter.
MACHINE = "磁盘、备份或者证书要你处理时"


def _constant(name: str) -> str:
    return constants("install.sh", name).split("=", 1)[1]


REPOSITORY, BRANCH, RELEASE_FILE = map(_constant, YAML_CONSTANTS)
RAW = f"https://raw.githubusercontent.com/{REPOSITORY}/{BRANCH}/"
PAGE = f"https://github.com/{REPOSITORY}/blob/{BRANCH}/"


def settings(home: Path, *options: str, smtp_host: str = "") -> dict[str, Any]:
    """The ``auth`` section that install.sh writes with these options."""
    done = configure(home, *options, smtp_host=smtp_host)
    assert done.returncode == 0, done.stderr
    config = yaml.safe_load((home / "config" / "server.yaml").read_text(encoding="utf-8"))
    (module,) = config["modules"]
    return dict(module["config"]["auth"])


def configured(home: Path, *options: str, smtp_host: str = "") -> UpdatesConfig | None:
    updates = settings(home, *options, smtp_host=smtp_host).get("updates")
    return None if updates is None else parse_updates_config(updates)


def operator(home: Path, *options: str, smtp_host: str = "") -> str | None:
    """Whom the server writes to."""
    auth = settings(home, *options, smtp_host=smtp_host)
    if "operator_email" not in auth:
        return None
    assert "email" in auth  # the module does not start without a mail server, then
    return parse_operator_email(auth["operator_email"])


def address() -> str:
    """Where a server of this version looks. The release keys decide it (see
    ``test_the_update_address_follows_the_release_keys``), and the other tests hold before
    the project has them and after."""
    asked = bash("install.sh", ("update_url",), "update_url")
    assert asked.returncode == 0, asked.stderr
    return asked.stdout


# -- the options -------------------------------------------------------------------------


def test_a_server_looks_for_newer_versions_unless_told_not_to(tmp_path: Path) -> None:
    looks = UpdatesConfig(address())
    assert configured(tmp_path) == looks
    assert configured(tmp_path, "--update-check", "no") is None
    # The next run keeps it, with nothing given again.
    assert configured(tmp_path) is None
    assert configured(tmp_path, "--update-check", "yes") == looks


def test_the_update_address_follows_the_release_keys() -> None:
    """Without release keys the daily check reads the unsigned release.json; once the project
    has keys it reads the signed release manifest instead (ADR 0022). update_url is the one
    place write_server_yaml and bin/selfcheck take the address from."""
    without = bash("install.sh", ("update_url",), "RELEASE_KEYS=()\nupdate_url")
    assert without.returncode == 0, without.stderr
    assert without.stdout == RAW + RELEASE_FILE
    with_keys = bash("install.sh", ("update_url",), "RELEASE_KEYS=('k')\nupdate_url")
    assert with_keys.returncode == 0, with_keys.stderr
    assert with_keys.stdout == RAW + "server/deploy/signed-release.json"


def test_the_operator_is_written_to_when_there_is_a_mail_server(tmp_path: Path) -> None:
    assert operator(tmp_path, "--operator-email", OPERATOR, smtp_host=SMTP) == OPERATOR
    assert operator(tmp_path, smtp_host=SMTP) == OPERATOR
    # An empty value takes the address away.
    assert operator(tmp_path, "--operator-email", "", smtp_host=SMTP) is None
    assert operator(tmp_path, smtp_host=SMTP) is None


def test_the_address_goes_with_the_mail_server(tmp_path: Path) -> None:
    """The module does not start with an address and no mail server: --no-smtp takes both."""
    assert operator(tmp_path, "--operator-email", OPERATOR, smtp_host=SMTP) == OPERATOR
    assert operator(tmp_path) is None
    assert OPERATOR not in (tmp_path / ".env").read_text(encoding="utf-8")
    assert operator(tmp_path, smtp_host=SMTP) is None


def test_the_address_and_the_look_for_newer_versions_are_apart(tmp_path: Path) -> None:
    """The server writes about new reports, too."""
    options = ("--operator-email", OPERATOR, "--update-check", "no")
    auth = settings(tmp_path, *options, smtp_host=SMTP)
    assert auth["operator_email"] == OPERATOR and "updates" not in auth
    auth = settings(tmp_path, "--update-check", "yes", smtp_host=SMTP)
    assert auth["operator_email"] == OPERATOR and set(auth["updates"]) == {"url"}
    auth = settings(tmp_path, "--operator-email", "", smtp_host=SMTP)
    assert "operator_email" not in auth and set(auth["updates"]) == {"url"}


@pytest.mark.parametrize(
    ("said", "smtp", "address", "looks"),
    [
        (f"缺安全更新、有新的举报，{MACHINE}，发到 {OPERATOR}", SMTP, OPERATOR, "yes"),
        (f"有新的举报，{MACHINE}，发到 {OPERATOR}", SMTP, OPERATOR, "no"),
        ("不发。缺安全更新、有新的举报、磁盘快满时想收到，加上 --operator-email", SMTP, "", "yes"),
        (
            "没有设置邮件服务器，发不了。有没有新的举报，磁盘和备份怎样，请自己到网页后台看",
            "",
            "",
            "yes",
        ),
    ],
)
def test_the_summary_says_what_the_operator_hears_of(
    said: str, smtp: str, address: str, looks: str
) -> None:
    """Whoever installs a server learns there that nobody writes to them, and what to do."""
    text = summary(SMTP_HOST=smtp, OPERATOR_EMAIL=address, UPDATE_CHECK=looks)
    assert f"  给你的邮件：{said}\n" in text


#: usir-admin as far as install.sh needs it here: how often it ran, what it could read from
#: the terminal, and $SAYS.
ADMIN = """#!/bin/sh
echo "$*" >>"$CALLS"
if read -r typed; then echo "read: $typed" >>"$CALLS"; fi
printf '%s\\n' "$SAYS"
exit "$STATUS"
"""
TAKEN = "给 operator@example.org 寄了一封，邮件服务器收下了。\n几分钟里没有收到的，先看垃圾邮件。"
FAILED = "usir-admin：给 operator@example.org 的信没有寄成：连不上邮件服务器"


def tried(
    home: Path, *options: str, address: str = OPERATOR, says: str = TAKEN, status: int = 0
) -> tuple[list[str], str]:
    """The calls of usir-admin when install.sh ends after these options, and its last words."""
    admin, calls = home / "bin" / "usir-admin", home / "calls"
    admin.parent.mkdir(exist_ok=True)
    admin.write_text(ADMIN)
    admin.chmod(0o755)
    calls.write_text("")
    done = bash(
        "install.sh",
        ("parse_args", "try_operator_email", "summary"),
        "declare -A ARG=()\nparse_args " + " ".join(f"'{option}'" for option in options) + "\n"
        "try_operator_email\nsummary",
        # Nothing may read this: from a terminal, it would hang there.
        stdin="typed by the operator\n",
        env={
            **SUMMARY,
            **{"CHECK_ONLY": "0", "RESTORE_FILE": "", "BACKUP_KEY": "", "SMTP_PASSWORD_FILE": ""},
            "HOME_DIR": str(home),
            "SMTP_HOST": SMTP,
            "OPERATOR_EMAIL": address,
            "CALLS": str(calls),
            "SAYS": says,
            "STATUS": str(status),
        },
    )
    assert done.returncode == 0, done.stderr
    return calls.read_text().splitlines(), done.stdout


@pytest.mark.parametrize(
    "options",
    [
        ("--operator-email", OPERATOR),
        ("--smtp-host", SMTP),
        ("--smtp-port", "2525"),
        ("--smtp-security", "tls"),
        ("--smtp-user", "codes"),
        ("--smtp-user", ""),
        ("--smtp-password-file", "/root/smtp-password"),
        ("--mail-from", "codes@example.org"),
    ],
)
def test_the_operator_gets_an_email_once_anything_about_mail_is_set(
    tmp_path: Path, options: tuple[str, ...]
) -> None:
    calls, said = tried(tmp_path, *options)
    assert calls == ["test-email"]
    assert (
        f"{MACHINE}，发到 {OPERATOR}\n"
        "    给 operator@example.org 寄了一封，邮件服务器收下了。\n"
        "    几分钟里没有收到的，先看垃圾邮件。\n"
    ) in said


def test_an_email_that_does_not_go_out_does_not_spoil_the_install(tmp_path: Path) -> None:
    calls, said = tried(tmp_path, "--operator-email", OPERATOR, says=FAILED, status=1)
    assert calls == ["test-email"]
    assert "\n    给 operator@example.org 的信没有寄成：连不上邮件服务器\n" in said
    # Nor does a mail server that keeps it waiting until `timeout` ends it.
    _, said = tried(tmp_path, "--operator-email", OPERATOR, says="", status=124)
    assert "没有寄成：邮件服务器一分钟里没有答完。再试一次：usir-admin test-email\n" in said


@pytest.mark.parametrize(
    ("options", "address"),
    [
        ((), OPERATOR),
        (("--update-check", "no", "--sms-url", "https://sms.example.org/"), OPERATOR),
        # Nobody to write to, or no longer.
        (("--smtp-host", SMTP), ""),
        (("--operator-email", ""), ""),
    ],
)
def test_no_email_to_the_operator_otherwise(
    tmp_path: Path, options: tuple[str, ...], address: str
) -> None:
    calls, said = tried(tmp_path, *options, address=address)
    assert calls == []
    assert "寄了一封" not in said


def test_no_email_to_the_operator_from_a_backup(tmp_path: Path) -> None:
    """The server that it is from may still run, and this one be there to practise."""
    backup, key = tmp_path / "backup.tar.age", tmp_path / "key"
    for file in (backup, key):
        file.write_text("x")
    restore = ("--restore", str(backup), "--backup-key", str(key))
    calls, said = tried(tmp_path, *restore, "--smtp-password-file", "/root/smtp-password")
    assert calls == []
    assert "寄了一封" not in said


@pytest.mark.parametrize(
    ("options", "smtp_host", "says"),
    [
        (("--update-check", "maybe"), "", "--update-check"),
        (("--update-check", ""), "", "--update-check"),
        (("--operator-email", OPERATOR), "", "--smtp-host"),
        (("--operator-email", "operator"), SMTP, "--operator-email"),
        (("--operator-email", f"Operator <{OPERATOR}>"), SMTP, "--operator-email"),
        (("--operator-email", f'{OPERATOR}"'), SMTP, "--operator-email"),
        (("--operator-email", f"{OPERATOR}\nurl: x"), SMTP, "--operator-email"),
    ],
)
def test_what_the_options_do_not_take(
    tmp_path: Path, options: tuple[str, ...], smtp_host: str, says: str
) -> None:
    done = configure(tmp_path, *options, smtp_host=smtp_host)
    assert done.returncode == 2
    assert says in done.stderr
    assert not (tmp_path / "config" / "server.yaml").exists()


@pytest.mark.parametrize("address", ["a@b", ".@.", "%+-_@-", "a..b.@example..org", "0@0"])
def test_the_module_takes_every_address_that_the_script_takes(address: str) -> None:
    """Otherwise the server would not start."""
    pattern = re.search(
        r"^email_address\(\) \{ \[\[ \$1 =~ (\S+) \]\]; \}$",
        (DEPLOY / "install.sh").read_text(encoding="utf-8"),
        re.M,
    )
    assert pattern is not None
    assert re.search(pattern.group(1), address)
    assert parse_operator_email(address) == address


# -- the release -------------------------------------------------------------------------


def test_the_file_a_server_asks_for_is_the_one_it_compares_with() -> None:
    package = Path(__file__).resolve().parents[2] / "usir_synapse"
    assert package / "release.json" == REPO / RELEASE_FILE


def test_a_component_is_not_upgraded_without_a_new_release() -> None:
    """The versions in release.json are those of the pinned images. If this fails, an image
    was changed: write the release down (RELEASES.md says how), so that the operators of
    other servers hear of it."""
    compose = (DEPLOY / "compose.yaml").read_text(encoding="utf-8")
    dockerfile = (DEPLOY / "synapse" / "Dockerfile").read_text(encoding="utf-8")
    images = [
        *re.findall(r"^    image: ([^\s$]+)$", compose, re.M),
        *re.findall(r"^FROM (\S+)$", dockerfile, re.M),
    ]
    pinned = {}
    for image in images:
        found = re.fullmatch(r"(?:\S+/)?([a-z-]+):v?([0-9.]+)(?:-alpine)?@sha256:\S+", image)
        assert found is not None, image
        pinned[found.group(1)] = found.group(2)
    release = json.loads((REPO / RELEASE_FILE).read_text(encoding="utf-8"))
    assert release["components"] == pinned


def _entries() -> list[tuple[int, str, bool]]:
    text = (DEPLOY / "RELEASES.md").read_text(encoding="utf-8")
    headings = re.findall(r"^## (第 .*)$", text, re.M)
    entries = []
    for heading in headings:
        entry = re.fullmatch(r"第 ([0-9]+) 版（([0-9-]{10})(，安全更新)?）", heading)
        assert entry is not None, heading
        entries.append((int(entry.group(1)), entry.group(2), entry.group(3) is not None))
    return entries


def test_the_list_of_releases_ends_with_this_one() -> None:
    entries = _entries()
    own = installed_release()
    assert entries[0][:2] == (own.release, own.date)
    numbers = [number for number, _, _ in entries]
    assert numbers == list(range(own.release, 0, -1))
    assert own.security == max((number for number, _, closed in entries if closed), default=0)
    dates = [date for _, date, _ in entries]
    assert dates == sorted(dates, reverse=True)


def test_the_email_leads_to_what_is_there() -> None:
    texts = REPO / Path(RELEASE_FILE).parent / "auth" / "texts"
    for language in ("zh", "en"):
        text = (texts / f"update_email.{language}.txt").read_text(encoding="utf-8")
        # The one on the server, which knows the keys of the next release. Nobody is sent to
        # download a script, which would bring keys of its own (ADR 0022, item 4).
        assert "\n\nsudo usir-admin upgrade\n\n" in text
        assert re.findall(r"https://\S+", text) == [f"{PAGE}server/deploy/RELEASES.md"]
    assert (REPO / "server/deploy/RELEASES.md").is_file()
