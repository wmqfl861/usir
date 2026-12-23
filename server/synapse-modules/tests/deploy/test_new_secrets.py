# SPDX-License-Identifier: AGPL-3.0-only
"""install.sh --new-secrets: the day a backup and its key are in other hands.

The whole of it on an installed server, with Synapse, Caddy and coturn taking the new
ones up, is in tests/e2e/wp1/backup_restore.sh.
"""

from __future__ import annotations

import json
import re
import subprocess
import time
from pathlib import Path

import pytest
import yaml
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.serialization import Encoding, NoEncryption, PrivateFormat
from signedjson.key import (
    encode_verify_key_base64,
    generate_signing_key,
    get_verify_key,
    write_signing_keys,
)
from synapse.config.key import KeyConfig

from tests.deploy.scripts import DEPLOY, NO_OFFICIAL_SETTINGS, bash, configure

DOMAIN = "hs1.example.org"

#: What only the containers of the server share: another one breaks nothing but the calls
#: and the back office links of that moment.
RENEWED = {
    "secrets/turn_stats_coturn_password",
    "secrets/synapse/admin_link_key",
    "secrets/synapse/directory_assertion_key",
    "secrets/synapse/form_secret",
    "secrets/synapse/macaroon_secret_key",
    "secrets/synapse/turn_cli_password",
    "secrets/synapse/turn_secret",
    "secrets/synapse/turn_stats_password",
}
#: What stays, each for its reason (server/deploy/README.md).
KEPT = {
    "secrets/postgres_password",  # PostgreSQL keeps its own copy, on this machine only
    "secrets/synapse/pgpass",  # the same password
    "secrets/synapse/identity_key",  # the hashes of the addresses and numbers
    "secrets/synapse/evidence_key",  # the reports sealed with it
    "secrets/synapse/sms_token",  # these three are the providers' to end
    "secrets/push/fcm_service_account.json",
    "secrets/push/apns_key.p8",
    "secrets/push/vapid_private_key.pem",  # every phone's subscription is tied to it
}


def secrets(home: Path) -> dict[str, bytes]:
    return {
        str(path.relative_to(home)): path.read_bytes()
        for path in (home / "secrets").rglob("*")
        if path.is_file()
    }


def test_what_is_replaced_and_what_stays(tmp_path: Path) -> None:
    """An official server, which has every secret there is. One that a later version adds
    belongs in one of the two lists."""
    token, fcm, apns = tmp_path / "token", tmp_path / "fcm.json", tmp_path / "apns.p8"
    token.write_text("not-a-real-token\n", encoding="utf-8")
    fcm.write_text(
        json.dumps({"type": "service_account", "project_id": "example-push-1", "private_key": "x"}),
        encoding="utf-8",
    )
    apns.write_bytes(
        ec.generate_private_key(ec.SECP256R1()).private_bytes(
            Encoding.PEM, PrivateFormat.PKCS8, NoEncryption()
        )
    )
    home = tmp_path / "home"
    done = configure(
        home,
        *("--sms-url", "https://sms.example.org/v1/send", "--sms-token-file", str(token)),
        *("--directory-url", "https://directory.example.org", "--directory-admin", "yes"),
        *("--push-domain", "push.example.org", "--push-fcm-key-file", str(fcm)),
        *("--push-apns-key-file", str(apns)),
        *("--push-apns-key-id", "ABCDE12345", "--push-apns-team-id", "TEAM567890"),
    )
    assert done.returncode == 0, done.stderr
    # PostgreSQL and Synapse have run: their secrets are bound to this data.
    (home / "data/postgres/PG_VERSION").write_text("17\n", encoding="utf-8")
    (home / "data/synapse/media_store").mkdir()
    before = secrets(home)
    assert set(before) == RENEWED | KEPT

    assert configure(home).returncode == 0
    assert secrets(home) == before  # an upgrade replaces nothing

    done = configure(home, "--new-secrets")
    assert done.returncode == 0, done.stderr
    after = secrets(home)
    assert set(after) == set(before)
    assert {name for name in after if after[name] != before[name]} == RENEWED
    assert {(home / name).stat().st_mode & 0o777 for name in after} == {0o400}


def test_not_together_with_check() -> None:
    done = bash(
        "install.sh",
        ("usage", "parse_args"),
        "CHECK_ONLY=0 LOGOUT_ALL=0 NEW_SECRETS=0 RESTORE_FILE='' BACKUP_KEY=''\n"
        "declare -A ARG=()\nparse_args --new-secrets --check",
    )
    assert done.returncode == 2
    assert "--new-secrets 和 --check 不能一起用" in done.stderr


# -- the signing key and the certificates ---------------------------------------------------------


def signing_key(path: Path, version: str) -> str:
    """A new signing key in ``path`` as Synapse writes it; its public half."""
    key = generate_signing_key(version)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="ascii") as file:
        write_signing_keys(file, (key,))
    return encode_verify_key_base64(get_verify_key(key))


def renew(
    tmp_path: Path, *, new_secrets: str = "1", stops: bool = True
) -> tuple[subprocess.CompletedProcess[str], list[str], Path]:
    """renew_identity with a stand-in for docker compose that records its calls."""
    home = tmp_path / "usir"
    for part in ("config", "secrets", "data/synapse", "data/caddy/caddy/certificates"):
        (home / part).mkdir(parents=True, exist_ok=True)
    (home / "data/caddy/caddy/certificates/old.key").write_text("old\n", encoding="utf-8")
    calls = tmp_path / "compose-calls"
    calls.touch()
    stop = ":" if stops else "return 1"
    done = bash(
        "install.sh",
        (
            "old_signing_keys",
            "update_url",
            "write_server_yaml",
            "signing_key_public",
            "renew_identity",
        ),
        f'compose() {{ echo "$*" >>"{calls}"; {stop}; }}\nrenew_identity',
        env={
            "HOME_DIR": str(home),
            "DOMAIN": DOMAIN,
            "NEW_SECRETS": new_secrets,
            "SMTP_HOST": "",
            **NO_OFFICIAL_SETTINGS,
        },
    )
    return done, calls.read_text(encoding="utf-8").splitlines(), home


def test_the_old_signing_key_stays_known_with_the_time_it_ended(tmp_path: Path) -> None:
    key = tmp_path / "usir" / "data" / "synapse" / f"{DOMAIN}.signing.key"
    known = {}
    for version in ("a_AbCd", "a_wxyz"):  # and once more, years later
        known[f"ed25519:{version}"] = signing_key(key, version)
        before = time.time_ns() // 1_000_000
        done, calls, home = renew(tmp_path)
        assert done.returncode == 0, done.stderr
        # Stopped first: what Synapse signs after the time written down does not count.
        # It makes the new key when it starts, and Caddy its certificates.
        assert calls[-1] == "stop synapse ingress"
        assert not key.exists()
        assert list((home / "data/caddy").iterdir()) == []

        config = yaml.safe_load((home / "config/server.yaml").read_text(encoding="utf-8"))
        old = KeyConfig.read_old_signing_keys(None, config["old_signing_keys"])  # type: ignore[arg-type]
        assert {name: encode_verify_key_base64(each) for name, each in old.items()} == known
        assert before <= old[f"ed25519:{version}"].expired <= time.time_ns() // 1_000_000
        assert config["database"]["name"] == "psycopg2"  # the rest is as before
    listed = home / "secrets" / "old_signing_keys"
    assert listed.stat().st_mode & 0o777 == 0o600
    assert len(listed.read_text(encoding="ascii").splitlines()) == 2


def test_nothing_happens_without_the_option(tmp_path: Path) -> None:
    key = tmp_path / "usir" / "data" / "synapse" / f"{DOMAIN}.signing.key"
    signing_key(key, "a_AbCd")
    done, calls, home = renew(tmp_path, new_secrets="0")
    assert (done.returncode, calls) == (0, [])
    assert key.exists() and list((home / "data/caddy").iterdir())
    assert not (home / "secrets/old_signing_keys").exists()


@pytest.mark.parametrize("failing", ["the key", "the stop"])
def test_a_failure_leaves_the_key_and_the_certificates(tmp_path: Path, failing: str) -> None:
    key = tmp_path / "usir" / "data" / "synapse" / f"{DOMAIN}.signing.key"
    signing_key(key, "a_AbCd")
    if failing == "the key":
        key.write_text("ed25519 a_AbCd not-a-seed\n", encoding="ascii")
    done, calls, home = renew(tmp_path, stops=failing != "the stop")
    assert done.returncode == 1
    assert "签名密钥和证书没有换" in done.stderr
    assert len(calls) == (0 if failing == "the key" else 1)  # still running
    assert key.exists() and list((home / "data/caddy").iterdir())
    assert not (home / "secrets/old_signing_keys").exists()


def test_a_line_that_is_no_old_key_does_not_reach_the_configuration(tmp_path: Path) -> None:
    """A forged backup could hold anything: only the lines written here are taken (T44)."""
    old = tmp_path / "secrets" / "old_signing_keys"
    old.parent.mkdir()
    good = f"ed25519:a_AbCd {'A' * 43} 1798000000000"
    for bad in (
        f'ed25519:a": {{}}, "x {"A" * 43} 1798000000000',
        f"ed25519:a_AbCd {'A' * 42} 1798000000000",
        f"ed25519:a_AbCd {'A' * 43} 1798000000000 }}",
        "modules: []",
    ):
        old.write_text(f"{good}\n{bad}\n", encoding="utf-8")
        done = bash(
            "install.sh",
            ("old_signing_keys", "update_url", "write_server_yaml"),
            "write_server_yaml",
            env={"HOME_DIR": str(tmp_path), "DOMAIN": DOMAIN, **NO_OFFICIAL_SETTINGS},
        )
        assert done.returncode == 1
        assert "有一行不是以前的签名公钥" in done.stderr
        assert not (tmp_path / "config" / "server.yaml").exists()


def test_the_new_key_is_in_place_before_the_server_starts() -> None:
    script = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    main = re.search(r"^main\(\) \{$.*?^\}$", script, re.M | re.S)
    assert main is not None
    steps = [line.strip() for line in main.group(0).splitlines()]
    # The backup before an upgrade goes to the new key, and nothing of what is replaced is
    # missing should it fail; a restored database is there before the keys are renewed.
    order = ("ensure_backup_key", "backup_before_upgrade", "ensure_secrets")
    order += ("write_server_yaml", "write_env", "restore_database", "renew_identity", "start")
    found = [steps.index(step) for step in order]
    assert found == sorted(found)
