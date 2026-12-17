# SPDX-License-Identifier: AGPL-3.0-only
"""Guard rails on the files of the installed server (server/deploy/).

install.sh itself runs against Docker (see server/deploy/README.md); these checks keep
the properties that the install relies on from slipping in an edit: the Synapse version
the modules are tested with, no development package, the pages of the backend, the
privacy rules of the ingress proxy, the relay and the logs, and where each service listens.
"""

from __future__ import annotations

import logging
import logging.config
import os
import re
import shutil
import subprocess
from pathlib import Path
from typing import Any

import pytest
import yaml

from usir_synapse.governance.evidence import EvidenceKey

DEPLOY = Path(__file__).resolve().parents[3] / "deploy"
MODULES = Path(__file__).resolve().parents[2]


def load(name: str) -> Any:
    return yaml.safe_load((DEPLOY / name).read_text(encoding="utf-8"))


def test_the_image_is_the_synapse_the_modules_are_tested_with() -> None:
    pinned = re.search(
        r"^matrix-synapse==(\S+)$",
        (MODULES / "requirements-dev.txt").read_text(encoding="utf-8"),
        re.MULTILINE,
    )
    assert pinned is not None
    dockerfile = (DEPLOY / "synapse" / "Dockerfile").read_text(encoding="utf-8")
    base = re.search(r"^FROM matrixdotorg/synapse:v(\S+)@sha256:[0-9a-f]{64}$", dockerfile, re.M)
    assert base is not None, "the base image is pinned by tag and digest"
    assert base.group(1) == pinned.group(1)
    # Only the built pages and the release package go in, and the build proves the dev
    # package is absent.
    copies = [line for line in dockerfile.splitlines() if line.startswith("COPY")]
    assert copies == [
        f"COPY admin-ui {ADMIN_UI_DIR}",
        "COPY usir_synapse /usr/local/lib/usir/usir_synapse",
    ]
    assert "find_spec('usir_synapse_dev') is None" in dockerfile


ADMIN_UI_DIR = "/usr/local/share/usir/admin"


def server_yaml(home: Path, **variables: str) -> Any:
    """config/server.yaml as install.sh writes it, by its own function."""
    script = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    function = re.search(r"^write_server_yaml\(\) \{$.*?^\}$", script, re.M | re.S)
    assert function is not None
    (home / "config").mkdir()
    env = {"HOME_DIR": str(home), "DOMAIN": "hs1.example.org", "SMTP_HOST": "", **variables}
    bash = shutil.which("bash")
    assert bash is not None
    subprocess.run(  # noqa: S603 - a fixed script with test values
        [bash, "-euc", f"{function.group(0)}\nwrite_server_yaml"],
        env={**env, "PATH": os.environ.get("PATH", "")},
        check=True,
    )
    return yaml.safe_load((home / "config" / "server.yaml").read_text(encoding="utf-8"))


def test_the_backend_pages_are_in_the_image_where_governance_reads_them(
    tmp_path: Path,
) -> None:
    dockerfile = (DEPLOY / "synapse" / "Dockerfile").read_text(encoding="utf-8")
    # governance does not start without index.html, so the build stops first.
    assert f"RUN test -f {ADMIN_UI_DIR}/index.html" in dockerfile
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert 'build_admin_ui "$context/admin-ui"' in install
    assert '-f "$root/web/admin/Dockerfile"' in install
    (module,) = server_yaml(tmp_path)["modules"]
    assert module["module"] == "usir_synapse.UsirModule"
    assert module["config"]["governance"] == {
        "admin_ui_dir": ADMIN_UI_DIR,
        "evidence_key_path": "/run/usir/evidence_key",
    }


def test_the_evidence_key_is_one_governance_reads() -> None:
    """The key that seals the content of checked reports (WP10), made like the identity
    key: once, readable by Synapse's account only."""
    script = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert 'ensure_secret "$synapse/evidence_key" new_base64_key "$u" "$u"' in script
    generator = re.search(r"^new_base64_key\(\) \{.*\}$", script, re.M)
    assert generator is not None
    bash = shutil.which("bash")
    assert bash is not None
    made = subprocess.run(  # noqa: S603 - a fixed script
        [bash, "-euc", f"{generator.group(0)}\nnew_base64_key"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    EvidenceKey.parse(made)  # raises unless it is base64 of at least 32 bytes


def test_every_service_uses_the_hosts_network_and_pinned_images() -> None:
    services = load("compose.yaml")["services"]
    assert set(services) == {"db", "synapse", "ingress", "turn"}
    for name, service in services.items():
        assert service["network_mode"] == "host", name
        assert "ports" not in service, name
        assert service["restart"] == "unless-stopped", name
        assert service["logging"]["driver"] == "local", name
        image = service["image"]
        assert name == "synapse" or re.search(r"@sha256:[0-9a-f]{64}$", image), name
    # PostgreSQL and Synapse are reachable on the loopback interface only.
    assert "listen_addresses=127.0.0.1" in services["db"]["command"]
    listeners = load("synapse/production.yaml")["listeners"]
    assert [listener["bind_addresses"] for listener in listeners] == [["127.0.0.1"]]
    assert all(listener["x_forwarded"] is False for listener in listeners)


def test_secrets_come_from_files_only() -> None:
    production = load("synapse/production.yaml")
    assert production["allow_secrets_in_config"] is False
    assert production["trusted_key_servers"] == []
    assert production["report_stats"] is False
    compose = (DEPLOY / "compose.yaml").read_text(encoding="utf-8")
    assert "./secrets/synapse:/run/usir:ro" in compose
    assert "./secrets/turnserver.conf:/etc/coturn/turnserver.conf:ro" in compose
    assert "POSTGRES_PASSWORD_FILE" in compose and "POSTGRES_PASSWORD:" not in compose


def test_synapse_logs_no_requests() -> None:
    config = load("synapse/log.config")
    assert config["loggers"]["synapse.access"]["level"] == "ERROR"
    assert config["root"]["level"] == "WARNING"


def test_synapse_logs_no_addresses() -> None:
    config = load("synapse/log.config")
    assert config["handlers"]["console"]["filters"] == ["redact_addresses"]
    # What dictConfig makes of the filter, without changing the logging of the tests.
    made = logging.config.DictConfigurator({}).configure_filter(
        config["filters"]["redact_addresses"]
    )
    record = logging.LogRecord("synapse.x", logging.WARNING, "x", 1, "to %s", ("192.0.2.1",), None)
    assert made.filter(record) and record.getMessage() == "to <address>"


CADDYFILE = (DEPLOY / "ingress" / "Caddyfile").read_text(encoding="utf-8")
CADDY_LINES = [line.strip() for line in CADDYFILE.splitlines() if not line.strip().startswith("#")]


@pytest.mark.parametrize(
    "line",
    [
        "admin off",
        # Only certificate management reaches the log: a failed request would be
        # logged with the client's address (seen on Caddy 2.11).
        "include tls",
        "protocols h1 h2",
        "@admin path /_synapse/admin /_synapse/admin/*",
        "@client_address path /_usir/client/v1/auth/* /_usir/public/*",
        "header_up X-Usir-Client-Address {remote_host}",
        "header_up -X-Usir-Client-Address",
        "header_up -X-Forwarded-For",
        "header_up -Forwarded",
        "header_up -X-Real-IP",
        "issuer acme",
    ],
)
def test_the_ingress_proxy_keeps_the_rules(line: str) -> None:
    assert line in CADDY_LINES


def test_the_client_address_is_sent_on_two_path_groups_only() -> None:
    assert sum("{remote_host}" in line for line in CADDY_LINES) == 1
    assert CADDY_LINES.count("import no_forwarding_headers") == 2


def test_the_proxy_answers_the_server_well_known_itself() -> None:
    # Passed on to Synapse it would fail while Synapse restarts, and a server that
    # has just started would then try port 8448 for an hour.
    start = CADDY_LINES.index("handle /.well-known/matrix/server {")
    block = CADDY_LINES[start : CADDY_LINES.index("}", start)]
    assert block[1:] == [
        "header Content-Type application/json",
        'respond `{"m.server":"{$USIR_DOMAIN}:443"}` 200',
    ]
    # Before the catch-all handle that passes everything else on.
    assert start < CADDY_LINES.index("handle {")


TURN = {
    line.strip()
    for line in (DEPLOY / "coturn" / "turnserver.conf").read_text(encoding="utf-8").splitlines()
    if line.strip() and not line.startswith("#")
}


@pytest.mark.parametrize(
    "line",
    [
        "use-auth-secret",
        "no-tcp-relay",
        "no-cli",
        "no-multicast-peers",
        "no-stdout-log",
        "simple-log",
        "log-file=/dev/null",
        "denied-peer-ip=10.0.0.0-10.255.255.255",
        "denied-peer-ip=127.0.0.0-127.255.255.255",
        "denied-peer-ip=169.254.0.0-169.254.255.255",
        "denied-peer-ip=172.16.0.0-172.31.255.255",
        "denied-peer-ip=192.168.0.0-192.168.255.255",
        "denied-peer-ip=100.64.0.0-100.127.255.255",
        "denied-peer-ip=::1",
        "denied-peer-ip=fc00::-fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        "denied-peer-ip=fe80::-febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        "min-port=49152",
        "max-port=49999",
    ],
)
def test_the_relay_keeps_the_rules(line: str) -> None:
    assert line in TURN


def test_the_relay_turns_its_log_off_before_anything_else() -> None:
    text = (DEPLOY / "coturn" / "turnserver.conf").read_text(encoding="utf-8")
    options = [line for line in text.splitlines() if line.strip() and not line.startswith("#")]
    # Before any other line: a warning about a later line would open a default log file.
    assert options[:3] == ["no-stdout-log", "simple-log", "log-file=/dev/null"]
    assert "no-dtls" not in options  # not an option of coturn 4.19: only a warning


def test_the_relay_allows_no_private_range_and_holds_no_secret() -> None:
    assert not any(line.startswith("allowed-peer-ip") for line in TURN)
    # install.sh appends realm, the secret and external-ip per server.
    assert not any(line.startswith(("static-auth-secret", "realm=")) for line in TURN)
