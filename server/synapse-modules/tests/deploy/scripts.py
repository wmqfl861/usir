# SPDX-License-Identifier: AGPL-3.0-only
"""Single functions of the scripts in server/deploy/, run with bash and test values."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

MODULES = Path(__file__).resolve().parents[2]
DEPLOY = MODULES.parent / "deploy"
ROOT = MODULES.parents[1]
BASH = shutil.which("bash")
#: What load_update_settings, load_backup_settings, load_backup_copy_settings, load_admin_from,
#: load_official_settings, load_push_settings, load_directory_settings and load_site_settings of
#: install.sh leave when none of their options is given.
NO_OFFICIAL_SETTINGS = {
    "OPERATOR_EMAIL": "",
    "UPDATE_CHECK": "yes",
    "BACKUP_DAILY": "",
    "BACKUP_KEEP": "",
    "BACKUP_COPY_URL": "",
    "BACKUP_COPY_KEY_ID": "",
    "BACKUP_COPY_KEEP": "",
    "BACKUP_COPY_REGION": "",
    "DELAYED_EVENTS": "",
    "ADMIN_FROM": "",
    "GOOGLE_CLIENT_IDS": "",
    "APPLE_CLIENT_IDS": "",
    "SMS_URL": "",
    "SMS_SIGNATURE": "",
    "DIRECTORY_SETTING": "",
    "DIRECTORY_URL": "",
    "DIRECTORY_ADMIN": "no",
    "DIRECTORY_DOMAIN": "",
    "DIRECTORY_IMAGE": "",
    "SITE_DOMAIN": "",
    "SITE_GOOGLE_CLIENT_ID": "",
    "SITE_APPLE_CLIENT_ID": "",
    "SITE_IMAGE": "",
    "PUSH_DOMAIN": "",
}


#: The constants of install.sh that write_server_yaml uses.
YAML_CONSTANTS = ("REPOSITORY", "DEFAULT_REF", "RELEASE_FILE")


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


# The constants of each script that its functions use.
CONSTANTS = {
    "backup.sh": (
        "FORMAT",
        "FORMAT_OFFICIAL",
        "MARGIN_KB",
        "BEFORE_UPGRADE_DAYS",
        "LOCK_WAIT",
        "NOT_COPIED",
        "KNOWN_OWNERS",
        "KNOWN_GROUPS",
        "RESTORE_MARK",
    ),
    "logout-all.sh": ("RESTORE_MARK",),
    "install.sh": (
        *YAML_CONSTANTS,
        "RESTORE_MARK",
        "RESTORED_SETTINGS",
        "INVITE_DAYS",
        "LINK_MINUTES",
        "SYNAPSE_UID",
        "PUSH_UID",
        "DEFAULT_PUSH_APP_ID",
        "DEFAULT_PUSH_ENDPOINTS",
        "DIRECTORY_BUILD_MB",
        "UNITS",
        "BACKUP_CRON",
        "SYSCTL",
        "CONGESTION",
        "DEFAULT_HOME",
        "RELEASE_KEYS",
        "RELEASE_CTX",
        "RELEASE_KEYS_CTX",
    ),
}


def own_start(script: str) -> str:
    """The umask and the language that a script sets before anything else."""
    text = (DEPLOY / script).read_text(encoding="utf-8")
    lines = re.findall(r"^(?:umask [0-7]{3}|export LC_ALL=\S+)$", text, re.M)
    assert [line.split()[0] for line in lines] == ["umask", "export"], script
    return "\n".join(lines)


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

    The functions run with the script's own umask and language. ``bin_dir`` comes first in
    PATH: the stand-ins for age and age-keygen.
    """
    assert BASH is not None
    known = CONSTANTS.get(script, ())
    program = "\n".join(
        [
            "set -euo pipefail",
            own_start(script),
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


#: What the summary of install.sh reads, after an installation with none of the options.
SUMMARY = {
    **NO_OFFICIAL_SETTINGS,
    **{"HOME_DIR": "/opt/usir", "DOMAIN": "hs1.example.org", "TLS": "acme"},
    **{"PUBLIC_IP": "192.0.2.10", "SMTP_HOST": "", "RESTORED": ""},
    **{"NEW_BACKUP_KEY": "0", "NEW_SECRETS": "0", "LOGOUT_ALL": "0"},
    **{"FIRST_INVITES": "", "FIRST_LINK": "", "MAIL_TRIED": ""},
}


def summary(**settings: str) -> str:
    """What install.sh says at the end of an installation with these settings."""
    done = bash("install.sh", ("summary",), "summary", env={**SUMMARY, **settings})
    assert done.returncode == 0, done.stderr
    return done.stdout


#: The options of the official server, and what install.sh writes for them.
SETTINGS = (
    "parse_args",
    "stored",
    "pick",
    "domain_name",
    "plain",
    "email_address",
    "load_update_settings",
    "load_backup_settings",
    "load_backup_copy_settings",
    "valid_ipv4",
    "ip_range",
    "load_admin_from",
    "https_url",
    "sms_url",
    "client_ids",
    "decided",
    "client_ids_of",
    "sms_signature",
    "load_official_settings",
    "apns_key",
    "push_endpoints",
    "load_push_settings",
    "official_directory",
    "load_directory_settings",
    "one_of",
    "load_site_settings",
    "new_hex",
    "new_token",
    "new_base64_key",
    "new_vapid_key",
    "put_secret",
    "ensure_secret",
    "renewable_secret",
    "ensure_secrets",
    "ensure_push_secrets",
    "fingerprint",
    "directory_revision",
    "build_directory_image",
    "site_revision",
    "build_site_image",
    "old_signing_keys",
    "update_url",
    "write_server_yaml",
    "write_push_config",
    "admin_key_line",
    "directory_admin_section",
    "write_directory_config",
    "write_site_config",
    "write_env",
    "vapid_public_key",
    "built_in",
    "push_summary",
)
#: What load_settings and the steps before leave for the functions above.
_OTHER_SETTINGS = f"""
declare -A ARG=()
CHECK_ONLY=0 NO_SMTP=0 NO_BACKUP=0 LOGOUT_ALL=0 NEW_SECRETS=0
RESTORE_FILE="" BACKUP_KEY="" SMS_TOKEN_FILE="" BACKUP_COPY_SECRET_FILE=""
DOMAIN=hs1.example.org TLS=acme PUBLIC_IP=203.0.113.7 RELAY_IP=203.0.113.7 IMAGE=i REVISION=r
SMTP_HOST="" SMTP_PORT="" SMTP_SECURITY="" SMTP_USER="" SMTP_PASSWORD_FILE="" MAIL_FROM=""
POSTGRES_UID=70 here={DEPLOY} root={ROOT} DIRECTORY_IMAGE="" SITE_IMAGE="" BUILD_PROXY=()
# Every image is there already, and what runs in one runs here.
docker() {{
  case "$1 $2 ${{*: -1}}" in
    "image inspect "*) ;;
    "run --rm /etc/ssl/certs/ca-certificates.crt") printf %s "$ROOT_CERTIFICATES" ;;
    "run --rm "*) PYTHONPATH={MODULES} {sys.executable} -W ignore::RuntimeWarning:runpy \\
      -m usir_synapse.governance.assertions "$HOME_DIR/secrets/synapse/directory_assertion_key" ;;
    *) die "docker $*" ;;
  esac
}}
"""


#: The root certificates in the server's image.
ROOT_CERTIFICATES = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n"


def configure(
    home: Path,
    *options: str,
    smtp_host: str = "",
    roots: str = ROOT_CERTIFICATES,
    source: Path = ROOT,
) -> subprocess.CompletedProcess[str]:
    """One run of install.sh with these options, as far as its settings go. Its options for
    the mail server are not among them: ``smtp_host`` is what they leave. ``roots`` is what
    the server's image has for root certificates, ``source`` where the version to install is."""
    parts = ("config", "data/postgres", "data/synapse", "secrets/synapse", "secrets/push")
    for part in parts:  # prepare_home, which only root can run
        (home / part).mkdir(parents=True, exist_ok=True)
    quoted = " ".join(f"'{option}'" for option in options)
    return bash(
        "install.sh",
        SETTINGS,
        f"{_OTHER_SETTINGS}\nSMTP_HOST='{smtp_host}' root='{source}'\nparse_args {quoted}\n"
        "load_update_settings\nload_backup_settings\nload_backup_copy_settings\n"
        "load_admin_from\nload_official_settings\nload_push_settings\n"
        "load_directory_settings\nload_site_settings\nensure_secrets\n"
        "build_directory_image\nbuild_site_image\nwrite_server_yaml\nwrite_push_config\n"
        "write_directory_config\nwrite_site_config\nwrite_env\n"
        'if [ -n "$PUSH_DOMAIN" ]; then push_summary; fi',
        env={"HOME_DIR": str(home), "ROOT_CERTIFICATES": roots},
    )
