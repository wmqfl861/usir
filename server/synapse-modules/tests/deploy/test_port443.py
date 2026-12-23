# SPDX-License-Identifier: AGPL-3.0-only
"""Guard rails on how the ingress proxy and the relay share TCP 443 (ADR 0021).

HAProxy itself runs in ``tests/e2e/wp1/two_servers.sh`` and in every install; these keep
what the threat model wp1-relay (T12 to T15) relies on: who may say what a client's
address is, that none is logged, and what the program in front may do.
"""

from __future__ import annotations

import os
import re
import subprocess
from pathlib import Path

import pytest
import yaml

from tests.deploy.scripts import DEPLOY


def config() -> dict[str, list[str]]:
    """The sections of haproxy.cfg with their lines."""
    sections: dict[str, list[str]] = {}
    lines: list[str] = []
    for line in (DEPLOY / "port443/haproxy.cfg").read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if line.startswith("\t"):
            lines.append(line.strip())
        else:
            lines = sections[line] = []
    return sections


def caddy_lines(name: str) -> list[str]:
    text = (DEPLOY / "ingress" / name).read_text(encoding="utf-8")
    return [line for line in text.splitlines() if line and not line.lstrip().startswith("#")]


HAPROXY = config()
SERVICES = yaml.safe_load((DEPLOY / "compose.yaml").read_text(encoding="utf-8"))["services"]
SOCKET = "/run/usir/https.sock"


def test_the_first_byte_says_whose_a_connection_is() -> None:
    frontend = HAPROXY["frontend port443"]
    # Every request to the relay is a STUN message, and those start with a zero byte.
    assert [line for line in frontend if "backend" in line] == [
        "use_backend relay if { req.payload(0,1) -m bin 00 }",
        "default_backend ingress",
    ]
    # HAProxy waits for that byte: without it every connection would go to the default.
    assert {
        "tcp-request inspect-delay 10s",
        "tcp-request content accept if { req.len gt 0 }",
    } <= set(frontend)
    # The relay does not know the PROXY protocol; the ingress proxy needs the address.
    assert HAPROXY["backend relay"] == ["server coturn 127.0.0.1:3478"]
    assert HAPROXY["backend ingress"] == ["server caddy unix@/https.sock send-proxy-v2"]


def test_no_client_says_its_own_address_and_none_is_logged() -> None:
    assert set(HAPROXY) == {
        "global",
        "defaults",
        "frontend port443",
        "backend relay",
        "backend ingress",
    }
    assert HAPROXY["defaults"][0] == "mode tcp"
    words = {word for lines in HAPROXY.values() for line in lines for word in line.split()}
    assert not words & {"accept-proxy", "accept-netscaler-cip", "http", "stats"}
    assert not [word for word in words if "log" in word]


def test_the_ingress_proxy_believes_the_address_on_that_socket_only() -> None:
    lines = [line.strip() for line in caddy_lines("Caddyfile")]
    start = lines.index(f"servers unix/{SOCKET}|0222 {{")
    # The header comes before TLS. On port 80 it would be the client's own word.
    assert lines[start + 1 : start + 7] == [
        "protocols h1 h2",
        "listener_wrappers {",
        "proxy_protocol {",
        "timeout 5s",
        "}",
        "tls",
    ]
    assert lines.count("proxy_protocol {") == 1
    assert "servers {" in lines  # port 80 has settings of its own


def test_no_other_program_has_the_socket() -> None:
    """On 127.0.0.1 instead every program on this machine could claim any address."""
    mounted = {
        name: volume
        for name, service in SERVICES.items()
        for volume in service["volumes"]
        if volume.startswith("port443:")
    }
    directory = os.path.dirname(SOCKET)
    assert mounted == dict.fromkeys(("ingress", "port443"), f"port443:{directory}")
    # HAProxy sees nothing but that directory.
    assert f"chroot {directory}" in HAPROXY["global"]


@pytest.mark.parametrize("name", ["Caddyfile", "push.caddy", "directory.caddy"])
def test_every_site_is_behind_it_and_redirects_from_port_80(name: str) -> None:
    lines = caddy_lines(name)
    # What starts in the first column: the sites, {global options} and (snippets).
    sites = {
        line.removesuffix(" {"): lines[number + 1].strip()
        for number, line in enumerate(lines)
        if re.match(r"(http://|\{\$)\S+ \{$", line)
    }
    own = {site: first for site, first in sites.items() if not site.startswith("http://")}
    assert own and set(own.values()) == {"import port443"}
    for site in own:
        assert sites[f"http://{site}"] == "import to_https"
    if name == "Caddyfile":
        text = "\n".join(line.strip() for line in lines)
        assert f"(port443) {{\nbind unix/{SOCKET}|0222\n}}" in text
        assert "(to_https) {\nredir https://{host}{uri} 308\n}" in text


def test_it_keeps_no_rights_once_it_has_the_port() -> None:
    service = SERVICES["port443"]
    assert {"user haproxy", "group haproxy"} <= set(HAPROXY["global"])
    assert service["cap_drop"] == ["ALL"]
    # To take the port, to shut itself in and to become that user.
    assert sorted(service["cap_add"]) == ["NET_BIND_SERVICE", "SETGID", "SETUID", "SYS_CHROOT"]
    assert service["security_opt"] == ["no-new-privileges:true"]
    assert service["read_only"] is True
    assert service["volumes"] == [
        "./config/haproxy.cfg:/usr/local/etc/haproxy/haproxy.cfg:ro",
        "./config/haproxy.sh:/usr/local/etc/haproxy/start.sh:ro",
        f"port443:{os.path.dirname(SOCKET)}",
    ]
    install = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    for source, name in (("haproxy.cfg", "haproxy.cfg"), ("start.sh", "haproxy.sh")):
        assert f'install -m 0644 "$here/port443/{source}" "$HOME_DIR/config/{name}"' in install


def start(
    directory: Path,
    *,
    ipv6: bool = False,
    port_taken: int = 0,
    memory_kb: int = 2_000_000,
    most_files: int | None = None,
) -> list[str]:
    """What port443/start.sh runs and says, with stand-ins for the programs in it.
    ``port_taken``: how often it finds port 443 in use."""
    assert SERVICES["port443"]["entrypoint"] == ["/bin/sh", "/usr/local/etc/haproxy/start.sh"]
    assert "command" not in SERVICES["port443"]
    script = (DEPLOY / "port443/start.sh").read_text(encoding="utf-8")
    addresses, memory, said, tries = (
        directory / name for name in ("if_inet6", "meminfo", "said", "tries")
    )
    for path, stand_in in (("/proc/net/if_inet6", addresses), ("/proc/meminfo", memory)):
        assert path in script
        script = script.replace(path, str(stand_in))
    if ipv6:
        addresses.touch()
    memory.write_text(f"MemTotal:{memory_kb:15} kB\nMemFree:  1 kB\n", encoding="utf-8")
    tries.write_text("." * port_taken, encoding="utf-8")
    values = " ".join(f"{name}=${{USIR_{name}-}}" for name in ("IPV6", *LIMITS))
    stand_ins = {
        "haproxy": f'echo "haproxy $* {values}" >>{said}',
        "sleep": f'echo "sleep $*" >>{said}',
        # One dot less each time; the port is free when none is left.
        "nc": f'[ "$*" = "-z 127.0.0.1 443" ] && read -r left <{tries}; '
        f'[ -n "$left" ] && echo "${{left#.}}" >{tries}',
    }
    for name, does in stand_ins.items():
        (directory / name).write_text(f"#!/bin/sh\n{does}\n", encoding="utf-8")
        (directory / name).chmod(0o755)
    limit = f"ulimit -n {most_files}\n" if most_files else ""
    printed = subprocess.run(  # noqa: S603 - as in the container, but for the names above
        ["/bin/sh", "-c", limit + script],
        env={"PATH": str(directory)},
        check=True,
        capture_output=True,
        text=True,
    )
    assert printed.stderr == ""
    return printed.stdout.splitlines() + said.read_text(encoding="utf-8").splitlines()


LIMITS = ("FILES", "CONNECTIONS", "CONNECTIONS_OF_ONE")
RUNS = "haproxy -db -f /usr/local/etc/haproxy/haproxy.cfg"
#: On a server with 2 GB of memory: 7812 connections, 1953 of one address.
SMALL = "FILES=15625 CONNECTIONS=7812 CONNECTIONS_OF_ONE=1953"


@pytest.mark.parametrize("ipv6", [True, False])
def test_it_listens_on_ipv6_where_there_is_ipv6(tmp_path: Path, ipv6: bool) -> None:
    """Without IPv6 it would not start with the second address; with IPv6 and without the
    address, phones that take the AAAA record would not get in."""
    assert HAPROXY["frontend port443"][:4] == [
        "bind 0.0.0.0:443",
        ".if defined(USIR_IPV6)",
        "bind [::]:443 v6only",
        ".endif",
    ]
    assert start(tmp_path, ipv6=ipv6) == [f"{RUNS} IPV6={'1' if ipv6 else ''} {SMALL}"]


def test_it_waits_while_caddy_answers_the_certificate_authority_itself(tmp_path: Path) -> None:
    """On the first start Caddy may be quicker. HAProxy would give up at once."""
    # Once more than it sleeps: it also looks before it says so.
    assert start(tmp_path, port_taken=4) == [
        "Port 443 is in use. Waiting until it is free.",
        *["sleep 0.2"] * 3,
        f"{RUNS} IPV6= {SMALL}",
    ]
    # Until then the service is not healthy, though something answers on the port.
    check = SERVICES["port443"]["healthcheck"]["test"]
    assert check == ["CMD-SHELL", "pidof haproxy && nc -z 127.0.0.1 443"]


@pytest.mark.parametrize(
    ("memory_kb", "most_files", "limits"),
    [
        (2_000_000, None, SMALL),
        (4_000_000, 1000, "FILES=1000 CONNECTIONS=500 CONNECTIONS_OF_ONE=125"),
    ],
)
def test_connections_fill_neither_the_memory_nor_one_address_all_of_them(
    tmp_path: Path, memory_kb: int, most_files: int | None, limits: str
) -> None:
    """Threat model wp1-relay, T13. One connection for every 256 KB, of which it takes 50;
    fewer where the container may not open as many files. HAProxy needs two for each."""
    (runs,) = start(tmp_path, memory_kb=memory_kb, most_files=most_files)
    assert runs.endswith(limits)
    # A limit above what the container may have would not start; without one HAProxy
    # would take all that it may have.
    assert 'fd-hard-limit "${USIR_FILES}"' in HAPROXY["global"]
    assert not [line for line in HAPROXY["global"] if line.startswith(("maxconn", "ulimit"))]
    assert [line for line in HAPROXY["frontend port443"] if "sc0" in line or "stick" in line] == [
        'stick-table type ipv6 size "${USIR_CONNECTIONS}" expire 10s store conn_cur',
        "tcp-request connection track-sc0 src,ipmask(32,64)",
        'tcp-request connection reject if { sc0_conn_cur gt "${USIR_CONNECTIONS_OF_ONE}" }',
    ]


def test_caddy_answers_the_certificate_authority_on_the_ports_of_the_host() -> None:
    """With an ACME issuer in the site it would try to on the site's socket, and get no
    certificate."""
    for name in ("Caddyfile", "push.caddy", "directory.caddy"):
        lines = [line.strip() for line in caddy_lines(name)]
        assert not [line for line in lines if line.startswith(("issuer", "default_bind"))]
    # And of the CAs that Caddy knows only the one that the self-check explains.
    caddyfile = [line.strip() for line in caddy_lines("Caddyfile")]
    assert "acme_ca https://acme-v02.api.letsencrypt.org/directory" in caddyfile
    start = caddyfile.index("(tls_acme) {")
    assert caddyfile[start + 1] == "}"


def test_the_connections_of_phones_that_are_gone_end() -> None:
    """Threat model wp1-relay, T13. The ingress proxy, which would find out itself, sees
    only the connection from HAProxy."""
    keepalive = ["option clitcpka", "clitcpka-idle 300s", "clitcpka-intvl 15s", "clitcpka-cnt 9"]
    assert set(keepalive) <= set(HAPROXY["defaults"])
