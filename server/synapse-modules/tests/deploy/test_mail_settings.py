# SPDX-License-Identifier: AGPL-3.0-only
"""The mail server of a server (the --smtp options of install.sh): how the connection to it is
encrypted, and at which port."""

from __future__ import annotations

import subprocess
from pathlib import Path

import pytest

from tests.deploy.scripts import SETTINGS, bash

FIRST = ("--domain", "hs1.example.org", "--smtp-host", "mail.example.org")
SENDER = ("--mail-from", "codes@example.org")
#: What the options start from.
NOTHING = """
declare -A ARG=()
CHECK_ONLY=0 NO_SMTP=0 NO_BACKUP=0 LOGOUT_ALL=0 NEW_SECRETS=0 DEFAULT_INVITES=5
RESTORE_FILE="" BACKUP_KEY="" SMS_TOKEN_FILE="" SMTP_PASSWORD_FILE="" BACKUP_COPY_SECRET_FILE=""
"""


def load(home: Path, *options: str) -> subprocess.CompletedProcess[str]:
    """Prints how it encrypts and the port, as one run of install.sh takes them."""
    quoted = " ".join(f"'{option}'" for option in options)
    return bash(
        "install.sh",
        (*SETTINGS, "mail_port", "load_settings"),
        f"{NOTHING}parse_args {quoted}\nload_settings\n"
        'printf "%s %s" "$SMTP_SECURITY" "$SMTP_PORT"',
        env={"HOME_DIR": str(home)},
    )


@pytest.mark.parametrize(
    ("options", "leaves"),
    [
        ((), "starttls 587"),
        (("--smtp-security", "tls"), "tls 465"),
        (("--smtp-security", "tls", "--smtp-port", "587"), "tls 587"),
        (("--smtp-port", "2525"), "starttls 2525"),
    ],
)
def test_the_port_of_a_new_server(tmp_path: Path, options: tuple[str, ...], leaves: str) -> None:
    done = load(tmp_path, *FIRST, *SENDER, *options)
    assert (done.returncode, done.stdout) == (0, leaves), done.stderr


@pytest.mark.parametrize(
    ("before", "options", "leaves"),
    [
        ("starttls 587", (), "starttls 587"),
        ("starttls 587", ("--smtp-host", "mx.example.org"), "starttls 587"),
        # Only the way to encrypt is new: with the old port there would be no connection.
        ("starttls 587", ("--smtp-security", "tls"), "tls 465"),
        ("tls 465", ("--smtp-security", "starttls"), "starttls 587"),
        ("starttls 587", ("--smtp-security", "tls", "--smtp-port", "587"), "tls 587"),
        # A port that the operator once chose stays.
        ("starttls 2525", ("--smtp-security", "tls"), "tls 2525"),
        ("tls 587", (), "tls 587"),
        ("tls 587", ("--smtp-security", "tls"), "tls 587"),
        ("starttls 465", ("--smtp-security", "tls"), "tls 465"),
    ],
)
def test_the_port_at_an_upgrade(
    tmp_path: Path, before: str, options: tuple[str, ...], leaves: str
) -> None:
    security, port = before.split()
    (tmp_path / ".env").write_text(
        "USIR_DOMAIN='hs1.example.org'\nUSIR_SMTP_HOST='mail.example.org'\n"
        f"USIR_SMTP_PORT='{port}'\nUSIR_SMTP_SECURITY='{security}'\n"
        "USIR_MAIL_FROM='codes@example.org'\n",
        encoding="utf-8",
    )
    done = load(tmp_path, *options)
    assert (done.returncode, done.stdout) == (0, leaves), done.stderr


@pytest.mark.parametrize("security", ["none", "ssl", ""])
def test_codes_are_not_sent_in_the_clear(tmp_path: Path, security: str) -> None:
    done = load(tmp_path, *FIRST, *SENDER, "--smtp-security", security)
    assert (done.returncode, done.stdout) == (2, "")
    assert "--smtp-security" in done.stderr
