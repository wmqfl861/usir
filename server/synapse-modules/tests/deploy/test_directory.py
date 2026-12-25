# SPDX-License-Identifier: AGPL-3.0-only
"""The community directory on the official server (docs/adr/0024-official-directory.md):
what install.sh writes for it with --directory-domain, how compose.yaml runs it, and its
site at the ingress proxy.

The directory itself has its tests in server/directory; tests/e2e/wp1/two_servers.sh
installs one and uses it from two servers. Its part in the backup is in test_backup.py, its
image in test_images.py.
"""

from __future__ import annotations

import re
import tomllib
from pathlib import Path
from typing import Any

import pytest
import yaml

from tests.deploy.scripts import (
    DEPLOY,
    NO_OFFICIAL_SETTINGS,
    ROOT,
    bash,
    configure,
    constants,
    functions,
)
from usir_synapse.directory import parse_settings
from usir_synapse.governance.assertions import AssertionKey

DOMAIN = "hs1.example.org"
DIRECTORY = "directory.example.org"
PUSH = "push.example.org"
KEY = "secrets/synapse/directory_assertion_key"
#: What there is of it in config/ besides the site.
FILES = ("directory.toml", "directory-pg_hba.conf", "directory-init.sql")
COMPOSE = yaml.safe_load((DEPLOY / "compose.yaml").read_text(encoding="utf-8"))


def env(home: Path) -> dict[str, str]:
    lines = (home / ".env").read_text(encoding="utf-8")
    return dict(re.findall(r"^([A-Z_]+)='(.*)'$", lines, re.M))


def module(home: Path) -> Any:
    config = yaml.safe_load((home / "config/server.yaml").read_text(encoding="utf-8"))
    (entry,) = config["modules"]
    return entry["config"]


def site(home: Path) -> str:
    return (home / "config/directory.caddy").read_text(encoding="utf-8")


def service_config(home: Path) -> dict[str, Any]:
    return tomllib.loads((home / "config/directory.toml").read_text(encoding="utf-8"))


# -- the option --------------------------------------------------------------------------


def test_a_server_without_a_directory_has_none_of_it(tmp_path: Path) -> None:
    done = configure(tmp_path)
    assert done.returncode == 0, done.stderr
    assert all(line.startswith("#") for line in site(tmp_path).splitlines())
    assert not [name for name in FILES if (tmp_path / "config" / name).exists()]
    stored = env(tmp_path)
    assert stored["USIR_DIRECTORY_DOMAIN"] == stored["USIR_DIRECTORY_IMAGE"] == ""
    assert stored["COMPOSE_PROFILES"] == ""


def test_a_directory_on_this_server(tmp_path: Path) -> None:
    done = configure(tmp_path, "--directory-domain", "Directory.example.org")
    assert done.returncode == 0, done.stderr

    # The server uses it, and its backend signs for it.
    settings = module(tmp_path)
    assert parse_settings(settings["directory"]).url == f"https://{DIRECTORY}"
    path = settings["governance"]["directory_assertion_key_path"]
    assert path == "/run/usir/directory_assertion_key"
    key = AssertionKey.parse((tmp_path / KEY).read_text(encoding="ascii"))

    # The directory knows that backend, and the way to this server.
    config = service_config(tmp_path)
    assert config.pop("admin") == {
        "issuer": DOMAIN,
        "audience": DIRECTORY,
        "origins": [f"https://{DOMAIN}"],
        "keys": {key.key_id: key.public_key},
    }
    assert config.pop("fetch") == {"own_server": {"name": DOMAIN, "via": "host.docker.internal"}}
    base = (DEPLOY / "directory/directory.toml").read_text(encoding="utf-8")
    assert config == tomllib.loads(base)
    assert site(tmp_path) == (DEPLOY / "ingress/directory.caddy").read_text(encoding="utf-8")

    # What is derived from the name is not written down: it goes with the name.
    stored = env(tmp_path)
    assert (stored["USIR_DIRECTORY_DOMAIN"], stored["USIR_DIRECTORY_URL"]) == (DIRECTORY, "")
    assert (stored["USIR_DIRECTORY_ADMIN"], stored["COMPOSE_PROFILES"]) == ("no", "directory")
    assert re.fullmatch(r"usir-directory:[0-9a-f]{12}", stored["USIR_DIRECTORY_IMAGE"])
    # No secret is in what everyone on the machine can read.
    secret = (tmp_path / KEY).read_text(encoding="ascii").strip()
    readable = [tmp_path / ".env", *(tmp_path / "config").iterdir()]
    assert not [file for file in readable if secret in file.read_text(encoding="utf-8")]

    # The next run keeps it, and a push gateway next to it.
    before = {name: (tmp_path / "config" / name).read_bytes() for name in FILES}
    assert configure(tmp_path, "--push-domain", PUSH).returncode == 0
    assert {name: (tmp_path / "config" / name).read_bytes() for name in FILES} == before
    assert env(tmp_path)["COMPOSE_PROFILES"] == "push,directory"

    # An empty value takes it away. The key stays: a directory that comes back knows it.
    none = ("--directory-domain", "", "--directory-url", "")
    assert configure(tmp_path, *none, "--push-domain", "").returncode == 0
    assert "directory" not in module(tmp_path)
    assert all(line.startswith("#") for line in site(tmp_path).splitlines())
    assert not [name for name in FILES if (tmp_path / "config" / name).exists()]
    assert env(tmp_path)["COMPOSE_PROFILES"] == ""
    assert (tmp_path / KEY).read_text(encoding="ascii").strip() == secret


def test_from_a_directory_elsewhere_to_one_here_and_back(tmp_path: Path) -> None:
    elsewhere = ("--directory-url", "https://elsewhere.example.net")
    assert configure(tmp_path, *elsewhere, "--directory-admin", "yes").returncode == 0
    assert configure(tmp_path, "--directory-domain", DIRECTORY).returncode == 0
    assert module(tmp_path)["directory"]["url"] == f"https://{DIRECTORY}"
    # Not both at once: which of the two would people search?
    both = configure(tmp_path, *elsewhere)
    assert both.returncode == 2 and '--directory-domain ""' in both.stderr
    assert configure(tmp_path, "--directory-domain", "", *elsewhere).returncode == 0
    assert module(tmp_path)["directory"]["url"] == elsewhere[1]
    # The old answer, whether the backend manages the one elsewhere, is not kept.
    assert "directory_assertion_key_path" not in module(tmp_path)["governance"]


@pytest.mark.parametrize(
    "options",
    [
        ("--directory-domain", "directory"),
        ("--directory-domain", DOMAIN),
        ("--directory-domain", f"https://{DIRECTORY}"),
        ("--directory-domain", f"{DIRECTORY}:8443"),
        ("--directory-domain", "192.0.2.1"),
        ("--push-domain", PUSH, "--directory-domain", PUSH),
        ("--directory-domain", DIRECTORY, "--directory-url", f"https://{DIRECTORY}"),
        ("--directory-domain", DIRECTORY, "--directory-admin", "yes"),
    ],
)
def test_wrong_values_stop_before_anything_is_written(
    tmp_path: Path, options: tuple[str, ...]
) -> None:
    done = configure(tmp_path, *options)
    assert done.returncode == 2, done.stdout + done.stderr
    assert "--directory-domain" in done.stderr
    assert not list((tmp_path / "config").iterdir())


def test_the_settings_are_ones_the_directory_has() -> None:
    """Its configuration refuses a name it does not know, and would not start. The example,
    which the directory's own tests read, has every one of them."""
    example = (ROOT / "server/directory/config/example.toml").read_text(encoding="utf-8")
    # The two sections that are only for some are comments in there.
    optional = re.findall(r"^# (\[.*\]|[a-z0-9_]+ = .*)$", example, re.M)
    known = tomllib.loads(example)
    for section, values in tomllib.loads("\n".join(optional)).items():
        known.setdefault(section, {}).update(values)

    def unknown(config: dict[str, Any], names: dict[str, Any], above: str = "") -> list[str]:
        found = []
        for name, value in config.items():
            if name not in names:
                found.append(above + name)
            elif isinstance(value, dict) and above + name != "admin.keys":
                found += unknown(value, names[name], f"{above}{name}.")
        return found

    written = """
[fetch.own_server]
name = "a"
via = "b"
[admin]
issuer = "a"
audience = "b"
origins = []
keys = {}
"""
    install = functions("install.sh", "write_directory_config", "directory_admin_section")
    assert set(re.findall(r'^([a-z]+) = "|"([a-z]+) = ', install, re.M)) == {
        ("name", ""),
        ("via", ""),
        ("", "issuer"),
        ("", "audience"),
        ("", "origins"),
    }
    base = (DEPLOY / "directory/directory.toml").read_text(encoding="utf-8")
    assert unknown(tomllib.loads(base + written), known) == []


# -- how it runs -------------------------------------------------------------------------


def mounts(service: dict[str, Any]) -> dict[str, tuple[str, bool]]:
    """Where each thing is in the container, and whether it can only read it."""
    found = {}
    for volume in service["volumes"]:
        source, target, *mode = volume.split(":")
        found[source] = (target, mode == ["ro"])
    return found


def test_the_directory_runs_apart_from_the_other_services() -> None:
    service = COMPOSE["services"]["directory"]
    port = constants("install.sh", "DIRECTORY_PORT").partition("=")[2]
    # Only where install.sh turns the profile on.
    assert service["profiles"] == ["directory"]
    # Its requests go where a server says: not from the host's network, where they would
    # reach the services on 127.0.0.1, nor from the push gateway's.
    assert service["networks"] == ["directory"] and "network_mode" not in service
    assert set(COMPOSE["networks"]) == {"push", "directory"}
    assert service["ports"] == [f"127.0.0.1:{port}:{port}"]
    config = tomllib.loads((DEPLOY / "directory/directory.toml").read_text(encoding="utf-8"))
    assert config["server"]["listen"] == f"0.0.0.0:{port}"
    # The image's own user, without any rights, which writes nothing.
    assert "user" not in service and service["read_only"] is True
    assert service["cap_drop"] == ["ALL"]
    assert service["security_opt"] == ["no-new-privileges:true"]
    assert mounts(service) == {
        "./config/directory.toml": ("/etc/usir-directory/config.toml", True),
        "directory-socket": ("/var/run/postgresql", True),
    }
    # This machine by a name, which [fetch.own_server] has.
    assert service["extra_hosts"] == ["host.docker.internal:host-gateway"]


def test_its_database_has_no_network_and_no_password() -> None:
    service = COMPOSE["services"]["directory-db"]
    assert service["profiles"] == ["directory"]
    assert service["image"] == COMPOSE["services"]["db"]["image"]
    assert service["network_mode"] == "none" and "ports" not in service
    assert "listen_addresses=" in service["command"]
    uid = constants("install.sh", "POSTGRES_UID").partition("=")[2]
    assert service["user"] == f"{uid}:{uid}" and service["read_only"] is True
    assert service["cap_drop"] == ["ALL"]
    assert service["security_opt"] == ["no-new-privileges:true"]
    assert mounts(service) == {
        "./data/directory-db": ("/var/lib/postgresql", False),
        "./config/directory-pg_hba.conf": ("/etc/usir/pg_hba.conf", True),
        "./config/directory-init.sql": ("/docker-entrypoint-initdb.d/directory.sql", True),
        "directory-socket": ("/var/run/postgresql", False),
    }
    # Whoever has the socket is let in: nobody else has it.
    others = [
        name
        for name, other in COMPOSE["services"].items()
        if any(volume.startswith("directory-socket:") for volume in other["volumes"])
    ]
    assert sorted(others) == ["directory", "directory-db"]
    assert "hba_file=/etc/usir/pg_hba.conf" in service["command"]
    text = (DEPLOY / "directory/pg_hba.conf").read_text(encoding="utf-8")
    rules = [line.split() for line in text.splitlines() if line and not line.startswith("#")]
    # As its own user, which owns its one database; as the superuser only from inside.
    assert rules == [
        ["local", "directory", "directory", "trust"],
        ["local", "all", "postgres", "peer"],
    ]
    url = tomllib.loads((DEPLOY / "directory/directory.toml").read_text(encoding="utf-8"))
    assert url["database"]["url"].startswith(
        "postgres://directory@localhost/directory?host=/var/run"
    )
    # Nothing of what is in it goes into the log.
    quiet = {"log_min_error_statement=panic", "log_error_verbosity=terse"}
    assert quiet <= set(service["command"])


def test_this_server_finds_it_on_this_machine() -> None:
    """Whether or not the machine gets through to its own public address. The directory
    knows those requests by 127.0.0.1: they are the searches of all users of this server."""
    synapse = COMPOSE["services"]["synapse"]
    assert synapse["extra_hosts"] == ["${USIR_DIRECTORY_DOMAIN:-localhost}:127.0.0.1"]
    config = tomllib.loads((DEPLOY / "directory/directory.toml").read_text(encoding="utf-8"))
    assert config["limits"] == {"unlimited_callers": ["127.0.0.1"]}
    assert config["server"]["trusted_proxy_hops"] == 1


@pytest.mark.parametrize("directory", ["", DIRECTORY])
def test_nothing_of_it_is_left_running_when_the_option_is_gone(
    tmp_path: Path, directory: str
) -> None:
    done = bash(
        "install.sh",
        ("start",),
        """
container_images() { :; }
compose() { echo "compose $*" >>"$CALLS"; }
docker() { echo "docker $*" >>"$CALLS"; }
start
""",
        env={
            **NO_OFFICIAL_SETTINGS,
            "CALLS": str(tmp_path / "calls"),
            "HOME_DIR": str(tmp_path),
            "DIRECTORY_DOMAIN": directory,
        },
    )
    assert done.returncode == 0, done.stderr
    assert ("社群目录" in done.stdout) is bool(directory)
    made = (tmp_path / "calls").read_text().splitlines()
    calls = [line for line in made if "directory" in line]
    # Its data stays, for when the option comes back.
    assert calls == (
        []
        if directory
        else [
            "compose --profile directory rm --stop --force directory directory-db",
            "docker network rm usir_directory",
            "docker volume rm usir_directory-socket",
        ]
    )
    assert made[-1].startswith("compose up -d ")


@pytest.mark.parametrize(
    ("running", "directory", "stops"),
    [
        ("", "", ""),
        ("", DIRECTORY, "TCP 8090"),
        ("usir", DIRECTORY, "TCP 8090"),
        ("usir directory", DIRECTORY, ""),
    ],
)
def test_its_port_is_checked_when_it_is_new(running: str, directory: str, stops: str) -> None:
    done = bash(
        "install.sh",
        ("port_taken", "check_ports"),
        f"""
{constants("install.sh", "TCP_PORTS", "UDP_PORTS", "PUSH_PORT", "DIRECTORY_PORT")}
docker() {{
  local wanted=usir
  [[ $* != *service=directory* ]] || wanted=directory
  if [[ " {running} " == *" $wanted "* ]]; then echo container; fi
}}
ss() {{ [[ $* != *--tcp* ]] || echo "LISTEN 0 511 127.0.0.1:8090 0.0.0.0:* "; }}
check_ports
""",
        env={"PUSH_DOMAIN": "", "DIRECTORY_DOMAIN": directory},
    )
    assert done.returncode == (1 if stops else 0), done.stderr
    assert (f"{stops}。" in done.stderr) if stops else done.stderr == ""


# -- its site ----------------------------------------------------------------------------


def test_the_ingress_proxy_gets_the_name_and_the_site() -> None:
    ingress = COMPOSE["services"]["ingress"]
    assert "./config/directory.caddy:/etc/caddy/directory.caddy:ro" in ingress["volumes"]
    assert ingress["environment"]["USIR_DIRECTORY_DOMAIN"] == "${USIR_DIRECTORY_DOMAIN:-}"
    caddyfile = (DEPLOY / "ingress/Caddyfile").read_text(encoding="utf-8")
    assert "\nimport directory.caddy\n" in caddyfile


@pytest.mark.parametrize(
    "line",
    [
        "{$USIR_DIRECTORY_DOMAIN} {",
        "import tls_{$USIR_TLS}",
        "import admin_from",
        "@api path /v1/* /admin/v1/*",
        "max_size 1MiB",
        "reverse_proxy 127.0.0.1:8090 {",
    ],
)
def test_the_site_has_the_two_apis_and_nothing_else(line: str) -> None:
    text = (DEPLOY / "ingress/directory.caddy").read_text(encoding="utf-8")
    lines = [one.strip() for one in text.splitlines() if not one.strip().startswith("#")]
    assert lines.count(line) == 1
    assert text.count("reverse_proxy") == 1 and "log" not in " ".join(lines)
    # Only the first that fits is taken. What has a way out in its path, and who may not
    # open the backend, is refused before anything is passed on, as at the server itself.
    order = [lines.index(rule) for rule in ("handle @dots {", "import admin_from", "handle @api {")]
    assert order == sorted(order)
    server = (DEPLOY / "ingress/Caddyfile").read_text(encoding="utf-8").splitlines()
    (dots,) = [line for line in lines if line.startswith("@dots ")]
    assert f"\t{dots}" in server
    refused = [one.strip() for one in server if one.strip().startswith('respond `{"errcode"')]
    answers = [line for line in lines if line.startswith("respond")]
    assert len(answers) == 2 and {*answers} == {*refused}
    # The caller's address is the one the proxy sees. What the client says of it goes
    # nowhere: Caddy puts its own X-Forwarded-For in the place of the client's.
    removed = {one.removeprefix("header_up -") for one in lines if one.startswith("header_up")}
    assert removed == {"X-Forwarded-Proto", "X-Forwarded-Host", "Forwarded", "X-Real-IP"}


# -- the closing notes -------------------------------------------------------------------


def summary(**settings: str) -> str:
    done = bash(
        "install.sh",
        ("directory_admin_section", "directory_summary", "new_secrets_summary", "summary"),
        'admin_key_line() { echo \'"k1" = "key"\'; }\n'
        'official_directory() { printf %s "${OFFICIAL:-}"; }\n'
        "summary",
        env={
            **NO_OFFICIAL_SETTINGS,
            "HOME_DIR": "/opt/usir",
            "DOMAIN": DOMAIN,
            "TLS": "acme",
            "PUBLIC_IP": "192.0.2.10",
            "SMTP_HOST": "",
            "NEW_BACKUP_KEY": "0",
            "RESTORED": "",
            "NEW_SECRETS": "0",
            "OLD_BACKUP_KEY": "",
            "LOGOUT_ALL": "0",
            "FIRST_INVITES": "",
            "FIRST_LINK": "",
            **settings,
        },
    )
    assert done.returncode == 0, done.stderr
    return done.stdout


def test_the_closing_notes_say_how_other_servers_use_it() -> None:
    url = f"https://{DIRECTORY}"
    here = summary(DIRECTORY_DOMAIN=DIRECTORY, DIRECTORY_URL=url, DIRECTORY_ADMIN="yes")
    assert f"--directory-url {url}" in here and "[admin]" not in here
    # The configuration of one elsewhere is for its operator to change.
    settings = {"DIRECTORY_SETTING": url, "DIRECTORY_URL": url}
    elsewhere = summary(**settings, DIRECTORY_ADMIN="yes")
    assert '    [admin]\n    issuer = "hs1.example.org"\n' in elsewhere
    assert '    [admin.keys]\n    "k1" = "key"\n' in elsewhere
    assert "[admin]" not in summary(**settings)


def test_the_closing_notes_about_the_projects_directory() -> None:
    official = f"https://directory.{DOMAIN}"
    # On a server that was told nothing: whose it is, and how to do without.
    used = summary(DIRECTORY_URL=official, OFFICIAL=official)
    assert official in used and '--directory-url ""' in used
    # Where it runs: the others find it by its name, so it has to have that one.
    here = {"DIRECTORY_ADMIN": "yes", "OFFICIAL": official}
    right = summary(DIRECTORY_DOMAIN=f"directory.{DOMAIN}", DIRECTORY_URL=official, **here)
    assert "别的服务器不用设置就连它" in right and "--directory-url" not in right
    wrong = summary(DIRECTORY_DOMAIN=PUSH, DIRECTORY_URL=f"https://{PUSH}", **here)
    assert f"官方的目录要装在 directory.{DOMAIN}" in wrong
    # One of somebody's own may have any name.
    own = {**here, "OFFICIAL": "https://directory.example.net"}
    assert "官方" not in summary(DIRECTORY_DOMAIN=PUSH, DIRECTORY_URL=f"https://{PUSH}", **own)


def test_the_closing_notes_after_new_secrets_say_where_the_new_key_has_to_go() -> None:
    directory = {"DIRECTORY_URL": f"https://{DIRECTORY}", "DIRECTORY_ADMIN": "yes"}
    here = summary(NEW_SECRETS="1", DIRECTORY_DOMAIN=DIRECTORY, **directory)
    assert "这台服务器上的目录已经只认新的" in here
    elsewhere = summary(NEW_SECRETS="1", **directory)
    assert "把上面的 [admin] 一节放进目录的配置" in elsewhere
    without = summary(NEW_SECRETS="1", DIRECTORY_URL=f"https://{DIRECTORY}")
    assert "给目录签断言的密钥也换了" not in without
