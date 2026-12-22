# SPDX-License-Identifier: AGPL-3.0-only
"""The options of install.sh for the official server: Google, Apple, SMS, the directory.

What install.sh writes for them, by its own functions, is read here by the module's own
parsers, so that an option of the script that the module does not take fails a test and
not the start of a server.
"""

from __future__ import annotations

import subprocess
from pathlib import Path
from typing import Any

import pytest
import yaml

from tests.deploy.scripts import bash, functions
from usir_synapse.auth.oidc import parse_provider
from usir_synapse.auth.sms import MAX_SIGNATURE, SmsConfig, parse_sms_config
from usir_synapse.directory import parse_settings
from usir_synapse.governance import OPTIONS as GOVERNANCE_OPTIONS
from usir_synapse.governance.assertions import AssertionKey

GOOGLE = "1-web.apps.googleusercontent.com,1-ios.apps.googleusercontent.com"
APPLE = "org.example.app,org.example.app.web"
SMS = "https://sms.example.org/v1/send"
DIRECTORY = "https://directory.example.org"
FUNCTIONS = (
    "parse_args",
    "stored",
    "pick",
    "plain",
    "https_url",
    "sms_url",
    "client_ids",
    "sms_signature",
    "load_official_settings",
    "new_hex",
    "new_token",
    "new_base64_key",
    "ensure_secret",
    "ensure_secrets",
    "write_server_yaml",
    "write_env",
)
#: What load_settings and the steps before leave for the functions above.
OTHER_SETTINGS = """
declare -A ARG=()
CHECK_ONLY=0 NO_SMTP=0 NO_BACKUP=0 RESTORE_FILE="" BACKUP_KEY="" SMS_TOKEN_FILE=""
DOMAIN=hs1.example.org TLS=acme PUBLIC_IP=203.0.113.7 RELAY_IP=203.0.113.7 IMAGE=i REVISION=r
SMTP_HOST="" SMTP_PORT="" SMTP_SECURITY="" SMTP_USER="" SMTP_PASSWORD_FILE="" MAIL_FROM=""
POSTGRES_UID=70
"""


def install(home: Path, *options: str) -> subprocess.CompletedProcess[str]:
    """One run of install.sh with these options, as far as its settings go."""
    for part in ("config", "data/postgres", "data/synapse", "secrets/synapse"):
        (home / part).mkdir(parents=True, exist_ok=True)
    quoted = " ".join(f"'{option}'" for option in options)
    return bash(
        "install.sh",
        FUNCTIONS,
        f"{OTHER_SETTINGS}\nparse_args {quoted}\nload_official_settings\n"
        "ensure_secrets\nwrite_server_yaml\nwrite_env",
        env={"HOME_DIR": str(home)},
    )


def module(home: Path) -> Any:
    config = yaml.safe_load((home / "config" / "server.yaml").read_text(encoding="utf-8"))
    (entry,) = config["modules"]
    return entry["config"]


def test_a_server_without_them_has_none_of_it(tmp_path: Path) -> None:
    done = install(tmp_path)
    assert done.returncode == 0, done.stderr
    config = module(tmp_path)
    assert set(config["auth"]) == {"identity_key_path", "admin_link_key_path"}
    assert "directory" not in config
    assert set(config["governance"]) == {"admin_ui_dir", "evidence_key_path"}
    assert not (tmp_path / "secrets/synapse/directory_assertion_key").exists()


def test_the_module_takes_what_the_options_write(tmp_path: Path) -> None:
    token = tmp_path / "token"
    token.write_text("not-a-real-token\n", encoding="utf-8")
    home = tmp_path / "home"
    options = (
        *("--google-client-ids", GOOGLE, "--apple-client-ids", APPLE),
        *("--sms-url", SMS, "--sms-token-file", str(token), "--sms-signature", "示例公司"),
        *("--directory-url", f"{DIRECTORY}/", "--directory-admin", "yes"),
    )
    done = install(home, *options)
    assert done.returncode == 0, done.stderr
    config = module(home)
    assert parse_provider("google", config["auth"]["google"]).client_ids == tuple(GOOGLE.split(","))
    assert parse_provider("apple", config["auth"]["apple"]).client_ids == tuple(APPLE.split(","))
    assert parse_settings(config["directory"]).url == DIRECTORY
    # The secrets are files of their own, not in what everyone on the machine can read.
    secrets = home / "secrets/synapse"
    assert config["auth"]["sms"].pop("token_path") == "/run/usir/sms_token"
    assert parse_sms_config(config["auth"]["sms"]) == SmsConfig("webhook", SMS, None, "示例公司")
    assert (secrets / "sms_token").read_text(encoding="utf-8") == "not-a-real-token\n"
    assert (secrets / "sms_token").stat().st_mode & 0o777 == 0o400
    governance = config["governance"]
    assert set(governance) <= GOVERNANCE_OPTIONS
    assert governance["directory_assertion_key_path"] == "/run/usir/directory_assertion_key"
    key = (secrets / "directory_assertion_key").read_text(encoding="ascii")
    AssertionKey.parse(key)
    readable = (home / ".env").read_text(encoding="utf-8") + str(config)
    assert "not-a-real-token" not in readable and key.strip() not in readable

    # The next run keeps all of it, with nothing given again.
    assert install(home).returncode == 0
    assert module(home)["auth"]["sms"].pop("token_path") == "/run/usir/sms_token"
    again = module(home)
    again["auth"]["sms"].pop("token_path")
    assert again == config
    assert (secrets / "directory_assertion_key").read_text(encoding="ascii") == key

    # And empty values take it away again: the token too, the assertion key stays.
    off = ("--google-client-ids", "", "--apple-client-ids", "", "--sms-url", "")
    assert install(home, *off, "--directory-url", "").returncode == 0
    without = module(home)
    assert set(without["auth"]) == {"identity_key_path", "admin_link_key_path"}
    assert "directory" not in without
    assert "directory_assertion_key_path" not in without["governance"]
    assert not (secrets / "sms_token").exists()
    assert (secrets / "directory_assertion_key").exists()


def test_another_sms_gateway_never_gets_the_token_of_the_last(tmp_path: Path) -> None:
    token = tmp_path / "token"
    token.write_text("not-a-real-token\n", encoding="utf-8")
    home = tmp_path / "home"
    assert install(home, "--sms-url", SMS, "--sms-token-file", str(token)).returncode == 0
    assert install(home, "--sms-signature", "示例公司", "--sms-url", SMS).returncode == 0
    assert (home / "secrets/synapse/sms_token").exists()
    assert install(home, "--sms-url", "http://127.0.0.1:9000/send").returncode == 0
    assert not (home / "secrets/synapse/sms_token").exists()
    sms = module(home)["auth"]["sms"]
    assert parse_sms_config(sms) == SmsConfig(
        "webhook", "http://127.0.0.1:9000/send", None, "示例公司"
    )


@pytest.mark.parametrize(
    ("options", "says"),
    [
        (("--google-client-ids", "a,,b"), "--google-client-ids"),
        (("--google-client-ids", "a,b,a"), "--google-client-ids"),
        (("--google-client-ids", 'a","b'), "--google-client-ids"),
        (("--apple-client-ids", "org.example app"), "--apple-client-ids"),
        (("--apple-client-ids", ",".join(f"id{n}" for n in range(21))), "--apple-client-ids"),
        (("--sms-url", "http://sms.example.org/send"), "--sms-url"),
        (("--sms-url", "http://127.0.0.1.example.org/send"), "--sms-url"),
        (("--sms-url", f"{SMS}?token=x"), "--sms-url"),
        (("--sms-url", "https://user:x@sms.example.org/send"), "--sms-url"),
        (("--sms-url", "https://sms.example.org:99999/send"), "--sms-url"),
        (("--sms-url", SMS, "--sms-signature", "字"), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", "字" * (MAX_SIGNATURE + 1)), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", "【示例】"), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", "示 例"), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", '示例"'), "--sms-signature"),
        (("--sms-url", SMS, "--sms-token-file", "/nowhere"), "--sms-token-file"),
        (("--sms-token-file", "/nowhere"), "--sms-url"),
        (("--sms-signature", "示例公司"), "--sms-url"),
        (("--directory-url", "http://directory.example.org"), "--directory-url"),
        (("--directory-url", "directory.example.org"), "--directory-url"),
        (("--directory-admin", "yes"), "--directory-url"),
        (("--directory-url", DIRECTORY, "--directory-admin", "on"), "--directory-admin"),
    ],
)
def test_wrong_values_stop_before_anything_is_written(
    tmp_path: Path, options: tuple[str, ...], says: str
) -> None:
    done = install(tmp_path, *options)
    assert done.returncode == 2
    assert says in done.stderr
    assert not list((tmp_path / "config").iterdir())
    assert not list((tmp_path / "secrets/synapse").iterdir())


def test_the_longest_signature_counts_characters_in_any_locale(tmp_path: Path) -> None:
    done = install(tmp_path, "--sms-url", SMS, "--sms-signature", "字" * MAX_SIGNATURE)
    assert done.returncode == 0, done.stderr
    assert parse_sms_config(module(tmp_path)["auth"]["sms"]).signature == "字" * MAX_SIGNATURE


def test_the_directorys_section_names_this_server() -> None:
    """What the closing notes give for the directory's configuration (config/example.toml
    of server/directory), with the key line of the module's own command."""
    line = AssertionKey(bytes(32)).directory_line()
    done = bash(
        "install.sh",
        ("directory_admin_section",),
        f"compose() {{ printf '%s\\n' '{line}'; }}\ndirectory_admin_section",
        env={"DOMAIN": "example.org", "DIRECTORY_URL": "https://Directory.example.org:8443/d"},
    )
    import tomllib

    assert tomllib.loads(done.stdout) == {
        "admin": {
            "issuer": "example.org",
            "audience": "directory.example.org",
            "origins": ["https://example.org"],
            "keys": tomllib.loads(line),
        }
    }
    command = functions("install.sh", "directory_admin_section")
    assert "usir_synapse.governance.assertions /run/usir/directory_assertion_key" in command
