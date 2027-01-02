# SPDX-License-Identifier: AGPL-3.0-only
"""Guard rails on the files of the installed server (server/deploy/).

install.sh itself runs against Docker (see server/deploy/README.md); these checks keep
the properties that the install relies on from slipping in an edit: the Synapse version
the modules are tested with, no development package, the pages of the backend, the
privacy rules of the ingress proxy, the relay and the logs, and where each service listens.
"""

from __future__ import annotations

import base64
import hashlib
import logging
import logging.config
import os
import re
import shutil
import subprocess
from fnmatch import fnmatch
from pathlib import Path
from typing import Any

import pytest
import yaml
from synapse.api import urls
from synapse.config.homeserver import HomeServerConfig

from tests.deploy.scripts import NO_OFFICIAL_SETTINGS, YAML_CONSTANTS, constants, functions
from usir_synapse import UsirModule
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi
from usir_synapse.community.rules import Limits
from usir_synapse.governance.console import PATH as CONSOLE
from usir_synapse.governance.evidence import EvidenceKey
from usir_synapse.governance.ingress import PATH as FEDERATION_CHECK
from usir_synapse.relay.traffic import TRAFFIC_PATTERN, parse_traffic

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
    (home / "config").mkdir()
    env = {
        "HOME_DIR": str(home),
        "DOMAIN": "hs1.example.org",
        "SMTP_HOST": "",
        **NO_OFFICIAL_SETTINGS,
        **variables,
    }
    written_by = "\n".join(
        [
            constants("install.sh", *YAML_CONSTANTS, "RELEASE_KEYS"),
            functions("install.sh", "old_signing_keys", "update_url", "write_server_yaml"),
        ]
    )
    bash = shutil.which("bash")
    assert bash is not None
    subprocess.run(  # noqa: S603 - a fixed script with test values
        [bash, "-euc", f"{written_by}\nwrite_server_yaml"],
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
        "watch_host": ["hs1.example.org"],
    }


@pytest.mark.parametrize("site", ["www.example.org", "hs1.example.org"])
def test_the_module_watches_the_certificate_of_every_name_that_the_proxy_answers_to(
    tmp_path: Path, site: str
) -> None:
    others = {"PUSH_DOMAIN": "push.example.org", "DIRECTORY_DOMAIN": "directory.example.org"}
    (module,) = server_yaml(tmp_path, SITE_DOMAIN=site, **others)["modules"]
    watched = module["config"]["governance"]["watch_host"]
    # The website may have the server's own name.
    assert watched == list(dict.fromkeys(["hs1.example.org", *others.values(), site]))
    # Each one has a site of the proxy's; the module takes them as they are.
    for variable in ("USIR_DOMAIN", *(f"USIR_{name}" for name in (*others, "SITE_DOMAIN"))):
        sites = [path.read_text(encoding="utf-8") for path in (DEPLOY / "ingress").iterdir()]
        assert any(re.search(rf"^{{\${variable}}} {{$", text, re.M) for text in sites), variable
    api = FakeModuleApi()
    config = {"subpackages": ["governance"], "governance": {"watch_host": watched}}
    UsirModule(UsirModule.parse_config(config), api, http=FakeAdminApi(api))  # type: ignore[arg-type]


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
    # Not on the host's network: test_push.py and test_directory.py.
    apart = {"push", "directory", "directory-db"}
    names = {"db", "synapse", "ingress", "port443", "turn", "turn-stats"}
    assert set(services) == names | apart
    for name, service in services.items():
        assert name in apart or service["network_mode"] == "host", name
        assert name in apart or "ports" not in service, name
        assert service["restart"] == "unless-stopped", name
        assert service["logging"]["driver"] == "local", name
        built_here = name in ("synapse", "directory")
        assert built_here or re.search(r"@sha256:[0-9a-f]{64}$", service["image"]), name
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
    assert "./secrets/turn-stats.conf:/etc/valkey/valkey.conf:ro" in compose
    assert "POSTGRES_PASSWORD_FILE" in compose and "POSTGRES_PASSWORD:" not in compose


def test_the_database_wants_the_password_over_tcp() -> None:
    """initdb's own pg_hba.conf lets anyone on 127.0.0.1 in without a password; on the
    host's network that is every program on the machine, the relay's included."""
    db = load("compose.yaml")["services"]["db"]
    assert "hba_file=/etc/usir/pg_hba.conf" in db["command"]
    assert "./config/pg_hba.conf:/etc/usir/pg_hba.conf:ro" in db["volumes"]
    rules = [
        line.split()
        for line in (DEPLOY / "postgres" / "pg_hba.conf").read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.startswith("#")
    ]
    # Without the password only the socket inside the container, that is docker exec.
    assert rules == [
        ["local", "all", "all", "trust"],
        ["host", "all", "all", "127.0.0.1/32", "scram-sha-256"],
    ]
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert 'install -m 0644 "$here/postgres/pg_hba.conf" "$HOME_DIR/config/pg_hba.conf"' in install


def test_the_database_plans_for_ssds_and_short_recursions() -> None:
    """In the development environment as well: nobody would measure the other one."""
    dev = load("dev/compose.yaml")["services"]
    for db in (load("compose.yaml")["services"]["db"], dev["hs1-db"], dev["hs2-db"]):
        assert {"random_page_cost=1.1", "recursive_worktable_factor=1"} <= set(db["command"])


def test_the_database_logs_no_statements_and_no_values() -> None:
    """PostgreSQL's defaults write an error with its whole statement and the row it is
    about; tests/e2e/wp1/two_servers.sh looks at what an installed server writes."""
    db = load("compose.yaml")["services"]["db"]
    assert {"log_min_error_statement=panic", "log_error_verbosity=terse"} <= set(db["command"])


def test_a_restore_moves_every_stream_of_a_sync_token_ahead() -> None:
    """The streams of after-restore.sql against Synapse's code: one that a new version adds
    is moved too, or belongs with those below, which no device has a position in."""
    import synapse

    in_no_token = {
        "cache_invalidation_stream_seq",
        "e2e_cross_signing_keys_sequence",
        "events_backfill_stream_seq",  # runs backwards
        "pushers_sequence",
        "un_partial_stated_event_stream_sequence",
    }
    stores = Path(synapse.__file__).parent / "storage" / "databases" / "main"
    streams = {
        name
        for path in stores.glob("*.py")
        for name in re.findall(r'sequence_name="(\w+)"', path.read_text(encoding="utf-8"))
    }
    sql = (DEPLOY / "postgres" / "after-restore.sql").read_text(encoding="utf-8")
    moved = re.findall(r"^    '(\w+)',?$", sql, re.M)
    assert len(moved) == len(set(moved)) == 12
    assert set(moved) == streams - in_no_token
    # Which streams a token has a position in; typing starts again, groups are no more.
    from synapse.types import StreamKeyType

    assert len(StreamKeyType) - 1 == len(moved)


def test_a_restore_has_the_devices_of_others_asked_for_anew() -> None:
    """The tables that after-restore.sql goes by, against Synapse's code: the device lists it
    keeps, and those of them it asks for anew."""
    from synapse.storage.databases.main import devices

    sql = (DEPLOY / "postgres" / "after-restore.sql").read_text(encoding="utf-8")
    marks = re.search(r"^INSERT INTO (\w+) \((\w+), (\w+)\)\nSELECT .*\nFROM (\w+)$", sql, re.M)
    assert marks is not None
    stale, user, since, kept = marks.groups()
    store = Path(devices.__file__).read_text(encoding="utf-8")
    assert re.search(
        rf'table="{stale}",\s+keyvalues={{"{user}": user_id}},\s+values={{}},'
        rf'\s+insertion_values={{"{since}": self.clock.time_msec\(\)}},',
        store,
    )
    assert re.search(rf'table="{kept}",\s+column="{user}",', store)


def baseline_config(tmp_path: Path) -> HomeServerConfig:
    """The baseline as Synapse itself reads it."""
    settings = load("dev/synapse/baseline.yaml") | {
        "server_name": "hs1.example.org",
        "signing_key": "ed25519 1 " + base64.b64encode(bytes(32)).decode().rstrip("="),
        "macaroon_secret_key": "not-a-secret",
        "media_store_path": str(tmp_path),
    }
    config = HomeServerConfig()
    config.parse_config_dict(settings, "", "")
    return config


def test_copies_of_other_servers_files_expire_and_this_servers_files_do_not(
    tmp_path: Path,
) -> None:
    """R06-37, R05-04. A copy goes when nobody looked at it for three days; this server's
    own files are the module's to delete."""
    assert "media_retention" not in load("synapse/production.yaml")  # loaded after it
    media = baseline_config(tmp_path).media
    assert media.media_retention_remote_media_lifetime_ms == 3 * 24 * 3600 * 1000
    assert media.media_retention_local_media_lifetime_ms is None


def test_what_was_deleted_is_out_of_the_database_after_a_day(tmp_path: Path) -> None:
    """Synapse keeps the original of a deleted message for a week by itself (issue #863)."""
    assert "redaction_retention_period" not in load("synapse/production.yaml")  # loaded after it
    assert baseline_config(tmp_path).server.redaction_retention_period == 24 * 3600 * 1000


def test_synapse_purges_no_room_by_itself(tmp_path: Path) -> None:
    """The module does, which knows what kind of room it is. Synapse has a job for every room
    when none is written down, so there is one, and it is for none."""
    assert "retention" not in load("synapse/production.yaml")  # loaded after it
    retention = baseline_config(tmp_path).retention
    assert retention.retention_enabled and retention.retention_purge_jobs
    for job in retention.retention_purge_jobs:
        # A job is for rooms that keep messages for longer than the one and up to the other.
        assert None is not job.shortest_max_lifetime == job.longest_max_lifetime


def test_an_account_can_fetch_all_files_of_a_full_community(tmp_path: Path) -> None:
    """Whoever joins one on another server looks through what is there (issue #1205)."""
    settings = load("synapse/production.yaml")  # loaded after it
    assert not [key for key in settings if key.startswith("remote_media_download")]
    limit = baseline_config(tmp_path).ratelimiting.remote_media_downloads
    api = FakeModuleApi()
    config = UsirModule.parse_config({"subpackages": ["media"]})
    tunables = UsirModule(config, api, http=FakeAdminApi(api)).ctx.tunables
    community = tunables.get("media.community_bytes")
    assert isinstance(community, int) and limit.burst_count >= community > 0


def test_an_account_gets_into_three_full_communities_in_a_row(tmp_path: Path) -> None:
    """Each takes an invite into the space and into every channel."""
    assert "rc_invites" not in load("synapse/production.yaml")
    limit = baseline_config(tmp_path).ratelimiting.rc_invites_per_user
    assert limit.burst_count >= 3 * (Limits().max_channels + 1) > 40


def test_a_server_that_was_away_is_tried_again_soon() -> None:
    from synapse.federation.sender.per_destination_queue import CATCHUP_RETRY_INTERVAL

    assert "federation" not in load("dev/synapse/baseline.yaml")
    federation, default = HomeServerConfig().federation, HomeServerConfig().federation
    federation.read_config({"federation": load("synapse/production.yaml")["federation"]})
    default.read_config({})
    assert federation.destination_min_retry_interval_ms == 60_000
    # Once it waits for longer than this, it stops to keep in memory what is to be sent there.
    assert CATCHUP_RETRY_INTERVAL == 3_600_000
    assert CATCHUP_RETRY_INTERVAL < federation.destination_max_retry_interval_ms <= 7_200_000
    assert federation.max_long_retry_delay_ms == 10_000
    assert tries_for_ms(federation) == pytest.approx(tries_for_ms(default), rel=0.05)


def tries_for_ms(config: Any) -> int:
    """How long it goes on with what it is just sending (``MatrixFederationHttpClient``)."""
    pauses = [4**n * 1000 for n in range(1, config.max_long_retries + 1)]
    return sum(min(pause, config.max_long_retry_delay_ms) for pause in pauses)


def test_synapse_logs_no_requests() -> None:
    config = load("synapse/log.config")
    assert config["loggers"]["synapse.access"]["level"] == "ERROR"
    assert config["root"]["level"] == "WARNING"


def logged(logger: str, message: str, *args: object) -> str:
    """What the filters of log.config leave of a warning."""
    config = load("synapse/log.config")
    # What dictConfig makes of the filters, without changing the logging of the tests.
    configurator = logging.config.DictConfigurator({})
    record = logging.LogRecord(logger, logging.WARNING, "x", 1, message, args, None)
    for name in config["handlers"]["console"]["filters"]:
        assert configurator.configure_filter(config["filters"][name]).filter(record)
    return record.getMessage()


def test_synapse_logs_no_addresses_and_no_push_keys() -> None:
    names = load("synapse/log.config")["handlers"]["console"]["filters"]
    # These two first: the other filters write the arguments into the message.
    assert names[:2] == ["redact_content", "redact_pushers"]
    assert names[2:] == ["redact_database_errors", "redact_addresses"]
    assert logged("synapse.x", "to %s", "192.0.2.1") == "to <address>"
    pusher = "@alice:hs1.example.org/org.usir.app.android/a-push-key"
    failed = logged(
        "synapse.push.httppusher", "Failed to push data to %s: %s", pusher, OSError("192.0.2.1")
    )
    assert failed == "Failed to push data to <pusher>: <address>"


def test_synapse_logs_no_content_of_requests() -> None:
    warning = "Unable to parse JSON from %s %s response: %s (%s)"
    left = logged("synapse.http.servlet", warning, "PUT", "/x", "Expecting ','", b'{"body": "x"')
    assert left == "Unable to parse JSON from PUT /x response: Expecting ',' (<content>)"


def test_synapse_logs_no_values_of_a_database_error() -> None:
    error = (
        'duplicate key ... "t"\nDETAIL:  Key (user_id)=(@alice:hs1.example.org) already exists.\n'
    )
    assert logged("synapse.storage.txn", "retrying: %s", error) == (
        'retrying: duplicate key ... "t"\nDETAIL: <values>'
    )


CADDYFILE = (DEPLOY / "ingress" / "Caddyfile").read_text(encoding="utf-8")
CADDY_LINES = [line.strip() for line in CADDYFILE.splitlines() if not line.strip().startswith("#")]
#: The rest of the server's site: nothing, or, with the website under the same name, that.
CATCH_ALL = "import rest_{$USIR_SITE_HERE:no}"


def addresses(name: str) -> list[str]:
    """The patterns of a named matcher that looks at the path only."""
    (line,) = [line for line in CADDY_LINES if line.startswith(f"@{name} path ")]
    return line.split()[2:]


@pytest.mark.parametrize(
    "line",
    [
        "admin off",
        # Only certificate management reaches the log: a failed request would be
        # logged with the client's address (seen on Caddy 2.11).
        "include tls",
        "protocols h1 h2",
        "@internal path /_synapse/admin /_synapse/admin/* /_usir/internal /_usir/internal/*",
        "not remote_ip 127.0.0.1 ::1 {$USIR_ADMIN_FROM:0.0.0.0/0 ::/0}",
        "@federation path /_matrix/federation/*",
        "@client_address path /_usir/client/v1/auth/* /_usir/public/*",
        "header @sandboxed >Content-Security-Policy"
        " \"sandbox; default-src 'none'; frame-ancestors 'none'\"",
        "header_up X-Usir-Client-Address {remote_host}",
        "header_up -X-Usir-Client-Address",
        "header_up -X-Forwarded-For",
        "header_up -Forwarded",
        "header_up -X-Real-IP",
    ],
)
def test_the_ingress_proxy_keeps_the_rules(line: str) -> None:
    assert line in CADDY_LINES


def test_no_path_gets_past_the_rules_with_dots() -> None:
    # Caddy resolves a path before it compares it, and passes it on as it was sent.
    rule = "@dots vars_regexp {path} "
    dots = re.compile(next(line for line in CADDY_LINES if line.startswith(rule))[len(rule) :])
    for path in ("/_matrix/federation/v1/send/../../../../x", "/a/..", "/..", "/../a"):
        assert dots.search(path), path
    for path in ("/x/a..b", "/x/@..:usir.test", "/x/...", "/x/..y", "/x/y..", "/x/./y"):
        assert not dots.search(path), path
    # The first of the handles of the server's site, of which only one is taken.
    first = CADDY_LINES.index("{$USIR_DOMAIN} {")
    while not CADDY_LINES[first].startswith("handle "):
        first += 1
    assert CADDY_LINES[first] == "handle @dots {"
    refused = CADDY_LINES[first + 1 : CADDY_LINES.index("}", first)]
    start = CADDY_LINES.index("handle @internal {")
    assert refused == CADDY_LINES[start + 1 : CADDY_LINES.index("}", start)]


def test_the_client_address_is_sent_on_two_path_groups_only() -> None:
    assert sum("{remote_host}" in line for line in CADDY_LINES) == 1
    # Every way to Synapse drops the forwarding headers, and all but that one the address.
    to_synapse = [line for line in CADDY_LINES if line.endswith(" 127.0.0.1:8008 {")]
    assert len(to_synapse) == 4
    assert CADDY_LINES.count("import no_forwarding_headers") == 4
    assert CADDY_LINES.count("header_up -X-Usir-Client-Address") == 3


def test_the_module_is_asked_before_a_federation_request_is_passed_on() -> None:
    # docs/adr/0004-server-blocking.md, item 6; its smoke test in the dev environment
    # tries the ways to spell a path.
    start = CADDY_LINES.index("handle @federation {")
    asks = CADDY_LINES.index("forward_auth 127.0.0.1:8008 {")
    passes_on = CADDY_LINES.index("reverse_proxy 127.0.0.1:8008 {", start)
    assert start < asks < passes_on
    question = CADDY_LINES[asks + 1 : CADDY_LINES.index("}", asks)]
    assert question == [
        f"uri {FEDERATION_CHECK}",
        "header_up -X-Usir-Client-Address",
        "header_up -X-Forwarded-Method",
        "header_up -X-Forwarded-Uri",
        "import no_forwarding_headers",
    ]
    # Before the rest is passed on, without asking.
    assert passes_on < CADDY_LINES.index("handle @served {")


def test_nothing_else_of_synapse_is_passed_on() -> None:
    # Its web pages would have the same origin as the back end (/admin/).
    passed_on = [*addresses("federation"), *addresses("client_address"), *addresses("served")]

    def answers(path: str) -> bool:
        return any(fnmatch(path, pattern) for pattern in passed_on)

    of_synapse = {
        value for name, value in vars(urls).items() if re.fullmatch(r"[A-Z0-9_]+_PREFIX", name)
    }
    unasked = {urls.STATIC_PREFIX, urls.SYNAPSE_CLIENT_API_PREFIX}
    assert unasked < of_synapse
    assert {prefix for prefix in of_synapse if answers(f"{prefix}/x")} == of_synapse - unasked
    modules = [*(f"{group.value}/x" for group in Group), CONSOLE, f"{CONSOLE}/assets/index.js"]
    for path in (*modules, "/.well-known/matrix/client", "/.well-known/matrix/server"):
        assert answers(path), path
    for path in ("/", "/health", "/_synapse/admin/v1/users", "/_synapse/mas/x", "/_matrix/x"):
        assert not answers(path), path
    # Nothing comes after it but what the website has, or no website.
    assert CADDY_LINES.index("handle @served {") < CADDY_LINES.index(CATCH_ALL)
    start = CADDY_LINES.index("(rest_no) {")
    refused = CADDY_LINES.index("handle @internal {")
    assert CADDY_LINES[start + 1] == "handle {"
    assert CADDY_LINES[start + 2 : start + 4] == CADDY_LINES[refused + 1 : refused + 3]


def test_no_page_but_the_back_end_runs_a_script() -> None:
    # Among what is passed on are pages, for a login in a browser, and the files of others:
    # what is opened as a page has the same address as the back end, but not its origin.
    sandboxed = addresses("sandboxed")
    passed_on = [*addresses("federation"), *addresses("client_address"), *addresses("served")]
    free = [path for path in passed_on if not any(fnmatch(path, rule) for rule in sandboxed)]
    assert free == [CONSOLE, f"{CONSOLE}/*"]


def test_the_back_end_is_there_for_the_addresses_named_only() -> None:
    start = CADDY_LINES.index("(admin_from) {")
    paths, _, end = CADDY_LINES[start + 2 : start + 5]
    assert CADDY_LINES[start + 1] == "@admin_not_from_here {" and end == "}"
    # All of it: what is passed on of the back end's pages and of its interface.
    matcher, *covered = paths.split()
    assert matcher == "path"
    assert {path for path in addresses("served") if "admin" in path} < set(covered)
    for path in (CONSOLE, f"{CONSOLE}/assets/index.js", f"{Group.ADMIN.value}/x"):
        assert any(fnmatch(path, pattern) for pattern in covered), path
    # The others get what they get for an address that does not exist.
    assert CADDY_LINES[start + 5] == "handle @admin_not_from_here {"
    refused = CADDY_LINES.index("handle @internal {")
    assert CADDY_LINES[start + 6 : start + 8] == CADDY_LINES[refused + 1 : refused + 3]
    # It comes before anything is passed on.
    (rule,) = [at for at, line in enumerate(CADDY_LINES) if line == "import admin_from"]
    assert CADDY_LINES.index("{$USIR_DOMAIN} {") < rule < CADDY_LINES.index("handle @federation {")
    # An empty setting is given to the proxy as the default: everybody.
    ingress = load("compose.yaml")["services"]["ingress"]
    assert ingress["environment"]["USIR_ADMIN_FROM"] == "${USIR_ADMIN_FROM:-0.0.0.0/0 ::/0}"


def test_both_ingress_proxies_have_the_same_rules() -> None:
    dev = (DEPLOY / "dev" / "ingress" / "Caddyfile").read_text(encoding="utf-8")
    dev = dev.replace("{$USIR_UPSTREAM}", "127.0.0.1:8008")

    def rules(text: str, start: str, end: str) -> str:
        return text[text.index(start) : text.index(end)]

    for part in (
        ("\t# Every rule below ", "\t# Federation goes to port 443."),
        ("\t@internal path ", "\t@client_address path "),
        ("\t# Synapse has web pages of its own. ", "\thandle @served {"),
    ):
        assert rules(dev, *part) == rules(CADDYFILE, *part)
    admin_from = CADDYFILE[CADDYFILE.index("(admin_from) {\n") :]
    assert admin_from[: admin_from.index("\n}\n")] in dev
    # Here without a website.
    nothing = CADDYFILE[CADDYFILE.index("(rest_no) {\n") :].split("\n")[1:5]
    assert dev.endswith("\n".join(["", *nothing, "}", ""]))


def test_every_ingress_proxy_turns_off_the_startup_storage_clean() -> None:
    # Caddy clears empty folders from its storage at startup, which on a first start can be
    # the one it has just made for a certificate (the certificate then comes a minute late,
    # and a first Let's Encrypt one is signed twice, one of the few allowed per name a week).
    # It happens seldom, so a lost line would not show in a run: check all three proxies.
    for caddyfile in (
        DEPLOY / "ingress" / "Caddyfile",
        DEPLOY / "dev" / "ingress" / "Caddyfile",
        DEPLOY / "dev" / "ingress" / "Caddyfile.plain",
    ):
        assert "storage_clean_interval off" in caddyfile.read_text(encoding="utf-8"), caddyfile


def test_the_proxy_answers_the_server_well_known_itself() -> None:
    # Passed on to Synapse it would fail while Synapse restarts, and a server that
    # has just started would then try port 8448 for an hour.
    start = CADDY_LINES.index("handle /.well-known/matrix/server {")
    block = CADDY_LINES[start : CADDY_LINES.index("}", start)]
    assert block[1:] == [
        "header Content-Type application/json",
        'respond `{"m.server":"{$USIR_DOMAIN}:443"}` 200',
    ]
    # Before the rest of /.well-known/matrix/ is passed on.
    assert start < CADDY_LINES.index("handle @served {")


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
        # The command line, for the traffic cap: on 127.0.0.1 only (ADR 0011).
        "cli",
        "cli-ip=127.0.0.1",
        "cli-port=5766",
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
    # install.sh appends realm, the secrets and external-ip per server.
    assert not any(
        line.startswith(("static-auth-secret", "realm=", "cli-password", "redis-statsdb"))
        for line in TURN
    )


# -- the relay's traffic cap (ADR 0011) ------------------------------------------------

STATS = [
    line.strip()
    for line in (DEPLOY / "coturn" / "stats.conf").read_text(encoding="utf-8").splitlines()
    if line.strip() and not line.startswith("#")
]


def test_the_relays_statistics_listen_on_127_0_0_1_and_keep_nothing() -> None:
    assert STATS[:3] == ["bind 127.0.0.1", "port 6390", "protected-mode yes"]
    for line in ('save ""', "appendonly no", "databases 1"):
        assert line in STATS
    # Without a password: PING (the health check), nothing else. No user with a
    # password is in the template: install.sh appends them with their hashes.
    users = [line for line in STATS if line.startswith("user ")]
    assert users == ["user default on nopass resetchannels resetkeys -@all +ping"]
    service = load("compose.yaml")["services"]["turn-stats"]
    assert service["command"] == ["valkey-server", "/etc/valkey/valkey.conf"]
    assert "6390" in service["healthcheck"]["test"]
    assert load("compose.yaml")["services"]["turn"]["depends_on"] == {
        "turn-stats": {"condition": "service_healthy"}
    }


def run_install_function(name: str, home: Path, **variables: str) -> None:
    """One function of install.sh, with chown left out (the tests are not root)."""
    script = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    function = re.search(rf"^{name}\(\) \{{$.*?^\}}$", script, re.M | re.S)
    assert function is not None
    bash = shutil.which("bash")
    assert bash is not None
    env = {
        "HOME_DIR": str(home),
        "PATH": os.environ.get("PATH", ""),
        "COTURN_GID": "65534",
        "VALKEY_UID": "999",
        **variables,
    }
    constants = re.search(r"^TRAFFIC_PATTERN=.*$", script, re.M)
    assert constants is not None
    subprocess.run(  # noqa: S603 - a fixed script with test values
        [
            bash,
            "-euc",
            f"chown() {{ :; }}\nhere={DEPLOY}\n{constants.group(0)}\n{function.group(0)}\n{name}",
        ],
        env=env,
        check=True,
    )


def install_secrets(home: Path) -> dict[str, str]:
    (home / "secrets" / "synapse").mkdir(parents=True)
    values = {
        "turn_stats_coturn_password": "coturn-password-0123456789abcdef",
        "synapse/turn_stats_password": "module-password-0123456789abcdef",
        "synapse/turn_cli_password": "cli-password-0123456789abcdef",
        "synapse/turn_secret": "turn-secret-0123456789abcdef",
    }
    for name, value in values.items():
        (home / "secrets" / name).write_text(value + "\n")
    return values


def test_the_relays_statistics_get_two_users_by_the_hashes_of_their_passwords(
    tmp_path: Path,
) -> None:
    secrets = install_secrets(tmp_path)
    run_install_function("write_stats_config", tmp_path)
    written = (tmp_path / "secrets" / "turn-stats.conf").read_text(encoding="utf-8")
    assert oct((tmp_path / "secrets" / "turn-stats.conf").stat().st_mode & 0o777) == "0o400"
    lines = [line for line in written.splitlines() if line and not line.startswith("#")]
    assert lines[: len(STATS)] == STATS
    coturn = hashlib.sha256(secrets["turn_stats_coturn_password"].encode()).hexdigest()
    module = hashlib.sha256(secrets["synapse/turn_stats_password"].encode()).hexdigest()
    pattern = f"&{TRAFFIC_PATTERN}"
    assert lines[len(STATS) :] == [
        f"user coturn on #{coturn} resetchannels {pattern} resetkeys"
        " -@all +publish +select +ping +auth",
        f"user usir on #{module} resetchannels {pattern} resetkeys"
        " -@all +psubscribe +punsubscribe +ping +auth",
    ]
    for value in secrets.values():
        assert value not in written


def test_the_relay_gets_the_passwords_of_its_command_line_and_its_statistics(
    tmp_path: Path,
) -> None:
    secrets = install_secrets(tmp_path)
    this_server = {"DOMAIN": "hs1.example.org", "RELAY_IP": "192.0.2.10", "NAT": "0"}
    run_install_function("write_turn_config", tmp_path, **this_server)
    written = (tmp_path / "secrets" / "turnserver.conf").read_text(encoding="utf-8")
    appended = written.split("# ---- This server (install.sh) ----\n", 1)[1].splitlines()
    assert appended == [
        "realm=hs1.example.org",
        # A client that came in by port 443 is on 127.0.0.1 for the relay (ADR 0021).
        "relay-ip=192.0.2.10",
        f"static-auth-secret={secrets['synapse/turn_secret']}",
        f"cli-password={secrets['synapse/turn_cli_password']}",
        'redis-statsdb="ip=127.0.0.1 port=6390 user=coturn'
        f' password={secrets["turn_stats_coturn_password"]} dbname=0 connect_timeout=30"',
    ]


def test_the_relay_is_offered_in_the_order_to_try_it(tmp_path: Path) -> None:
    """client-auth.yaml says so to the apps; the last is for networks that let nothing out
    but the ports of the web."""
    (module,) = server_yaml(tmp_path)["modules"]
    assert module["config"]["relay"]["uris"] == [
        "turn:hs1.example.org:3478?transport=udp",
        "turn:hs1.example.org:3478?transport=tcp",
        "turn:hs1.example.org:443?transport=tcp",
    ]


def test_the_module_reads_the_relays_statistics_and_command_line(tmp_path: Path) -> None:
    (module,) = server_yaml(tmp_path)["modules"]
    traffic = module["config"]["relay"]["traffic"]
    assert traffic == {
        "stats": {"port": 6390, "password_path": "/run/usir/turn_stats_password"},
        "cli": {"port": 5766, "password_path": "/run/usir/turn_cli_password"},
    }
    # The same ports and files as the relay, the statistics and the self-check.
    assert "cli-port=5766" in TURN and "port 6390" in STATS
    selfcheck = (DEPLOY / "selfcheck.py").read_text(encoding="utf-8")
    assert "STATS_PORT, CLI_PORT = 6390, 5766" in selfcheck
    for endpoint in traffic.values():
        assert f'"{endpoint["password_path"]}"' in selfcheck
        secret = tmp_path / endpoint["password_path"].rsplit("/", 1)[1]
        secret.write_text("a-password-0123456789\n")
        endpoint["password_path"] = str(secret)
    parsed = parse_traffic(traffic)
    assert (parsed.stats.port, parsed.stats.user, parsed.cli.port) == (6390, "usir", 5766)
    assert parsed.stats.host == parsed.cli.host == "127.0.0.1"
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert f"TRAFFIC_PATTERN='{TRAFFIC_PATTERN}'" in install
