#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""The two servers of the development environment without containers, for a Mac.

    servers.py <directory> -- <command>...

Starts hs1.usir.test and hs2.usir.test, the proxies in front of them, their relays, the inbox
and the stand-ins of server/deploy/dev/ as programs of this machine, at the ports that
tools/dev/env.sh gives them, runs the command and ends them again. What they keep goes into the
directory, and there ca.crt, which signs their certificates.

Needs Python 3.13 with server/synapse-modules/requirements-dev.txt, caddy, mailpit and turnserver
(coturn) in the path, both names at 127.0.0.1 in /etc/hosts, and the right to listen at port 443,
which everybody has on a Mac. The directory of communities starts only when $USIR_DIRECTORY names
its program (`cargo build` in server/directory/); it needs initdb and postgres in the path.

Not as in the containers: the servers keep their data in SQLite, and the pages of the back end
are not there.
"""

import base64
import os
import re
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
DEV = ROOT / "server/deploy/dev"
MODULES = ROOT / "server/synapse-modules"
NOBODY = "nobody"
KEYS = ["identity_key", "admin_link_key", "evidence_key", "directory_assertion_key"]


def configuration(number: int, home: Path, ca: Path) -> list[Path]:
    """The files with which Synapse starts there, in their order."""
    port = 8007 + number
    (home / "usir").mkdir(parents=True)
    for key in KEYS:
        write(home / "usir" / key, base64.b64encode(secrets.token_bytes(32)).decode())
    write(home / "usir/turn_secret", secrets.token_urlsafe(32))

    # As the entrypoint in compose.yaml has it.
    text = (DEV / "synapse/common.yaml").read_text(encoding="utf-8")
    constants = (MODULES / "usir_synapse/common/constants.py").read_text(encoding="utf-8")
    for name in ["GOOGLE_WEB_CLIENT_ID", "APPLE_SERVICES_ID"]:
        value = re.search(rf'^{name}: Final = "(.*)"$', constants, re.MULTILINE)[1]
        text = re.sub(rf"^ *- {re.escape(value)} # @stand-in@\n", "", text, flags=re.MULTILINE)
        text = text.replace(f"@{name}@", value)
    text = re.sub(r"^.*# @limits=(?!loose@).*\n", "", text, flags=re.MULTILINE)
    text = text.replace("@TURN_PORT@", str(3477 + number))

    text = text.replace("/data/ingress-ca.crt", str(ca)).replace("/data/", f"{home}/")
    text = text.replace("/config/", f"{DEV}/synapse/")
    text = text.replace("http://fakes:8090", "http://127.0.0.1:8090")
    common = yaml.safe_load(text)
    common["listeners"][0].update(port=port, bind_addresses=["127.0.0.1"])
    common["ip_range_whitelist"] = ["127.0.0.0/8"]
    module = common["modules"][1]["config"]
    module["admin_api_base_url"] = f"http://127.0.0.1:{port}"
    module["trusted_proxies"] = ["127.0.0.1"]
    module["auth"]["email"]["smtp_host"] = "127.0.0.1"
    module["directory"]["url"] = "http://127.0.0.1:8092"
    del module["governance"]["admin_ui_dir"]
    write(home / "common.yaml", yaml.safe_dump(common, allow_unicode=True))

    own = yaml.safe_load((DEV / f"synapse/hs{number}.yaml").read_text(encoding="utf-8"))
    own["signing_key_path"] = str(home / "signing.key")
    own["database"] = {"name": "sqlite3", "args": {"database": str(home / "homeserver.db")}}
    write(home / "own.yaml", yaml.safe_dump(own))
    dev = DEV / "synapse"
    files = [dev / "baseline.yaml", home / "common.yaml", dev / "limits-loose.yaml"]
    return [*files, home / "own.yaml"]


def write(path: Path, text: str) -> None:
    path.write_text(text, encoding="utf-8")
    path.chmod(0o600)


def relay(number: int, home: Path) -> Path:
    """The configuration of the relay of a server. The phones are on this machine, too."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as way:
        way.connect(("192.0.2.1", 9))  # That sends nothing.
        own = way.getsockname()[0]
    first = 49120 + 40 * number
    text = (DEV / "coturn/turnserver.conf").read_text(encoding="utf-8")
    for old, new in [
        ("listening-port=3478", f"listening-port={3477 + number}"),
        ("min-port=49160", f"min-port={first}"),
        ("max-port=49199", f"max-port={first + 39}"),
        ("allowed-peer-ip=10.231.0.0-10.231.0.255", f"allowed-peer-ip={own}"),
    ]:
        assert old in text, old
        text = text.replace(old, new)
    secret = (home / "usir/turn_secret").read_text(encoding="utf-8")
    text += f"listening-ip=127.0.0.1\nrelay-ip={own}\npidfile={home / 'relay.pid'}\n"
    text += f"realm={name(number)}\nstatic-auth-secret={secret}\n"
    path = home / "turnserver.conf"
    write(path, text)
    return path


def proxy(state: Path) -> Path:
    """The configuration of one proxy in front of both servers."""
    text = (DEV / "ingress/Caddyfile").read_text(encoding="utf-8")
    both = "https://{$USIR_SERVER_NAME}, https://127.0.0.1 {"
    general, site = text.split(both)
    for number in [1, 2]:
        own = site.replace("{$USIR_SERVER_NAME}", name(number))
        general += f"https://{name(number)} {{"
        general += own.replace("{$USIR_UPSTREAM}", f"127.0.0.1:{8007 + number}")
    path = state / "Caddyfile"
    write(path, general)
    return path


def directory(state: Path) -> Path:
    """The configuration of the directory of communities, as tools/dev/env.sh writes it. Makes
    the place of its database, too."""
    database = state / "database"
    database.mkdir()
    if os.getuid() == 0:
        shutil.chown(database, NOBODY)
    initdb = ["initdb", "--pgdata", database, "--username", "directory", "--auth", "trust",
              "--encoding", "UTF8", "--no-locale", "--no-sync"]
    subprocess.run(initdb, check=True, stdout=subprocess.DEVNULL, cwd=database, **unprivileged())
    key = subprocess.run(
        [sys.executable, "-m", "usir_synapse.governance.assertions",
         state / "hs2/usir/directory_assertion_key"],
        env=os.environ | {"PYTHONPATH": str(MODULES)}, check=True, capture_output=True, text=True,
    ).stdout
    text = (ROOT / "server/directory/config/dev-compose.toml").read_text(encoding="utf-8")
    text = text.replace("0.0.0.0:8090", "127.0.0.1:8092")
    text = text.replace("directory-db:5432/directory", "127.0.0.1:5433/postgres")
    text = text.replace("http://hs1:8008", "http://127.0.0.1:8008")
    text = text.replace("http://hs2:8008", "http://127.0.0.1:8009")
    text += f"""
[admin]
issuer = "{name(2)}"
audience = "directory"
origins = ["http://127.0.0.1:8009"]

[admin.keys]
{key}"""
    path = state / "directory.toml"
    write(path, text)
    return path


def unprivileged() -> dict[str, str]:
    """PostgreSQL does not run as root."""
    return {"user": NOBODY} if os.getuid() == 0 else {}


def name(number: int) -> str:
    return f"hs{number}.usir.test"


def answers(url: str, seconds: float) -> None:
    """Waits until something answers there. While a simulator starts, a Mac takes many seconds
    for the smallest answer."""
    end = time.monotonic() + seconds
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    while True:
        try:
            opener.open(url, timeout=60).close()
            return
        except OSError as error:
            if time.monotonic() > end:
                sys.exit(f"error: nothing answers at {url}: {error}")
            time.sleep(0.3)


def main() -> int:
    at = sys.argv.index("--")
    state = Path(sys.argv[1]).resolve()
    state.mkdir()
    environment = {k: v for k, v in os.environ.items() if not k.lower().endswith("_proxy")}
    programs = []

    def start(name: str, *command: object, user: str | None = None, **more: str) -> None:
        log = open(state / f"{name}.log", "wb")  # noqa: SIM115
        programs.append(
            subprocess.Popen(
                [str(part) for part in command],
                env=environment | more,
                cwd=state,
                stdin=subprocess.DEVNULL,
                stdout=log,
                stderr=subprocess.STDOUT,
                start_new_session=True,
                user=user,
            )
        )

    try:
        start("mail", "mailpit", "--smtp", "127.0.0.1:1025", "--listen", "127.0.0.1:8025",
              MP_DISABLE_VERSION_CHECK="true", MP_SMTP_DISABLE_RDNS="true", MP_ENABLE_CHAOS="true")
        start("stand-ins", sys.executable, "-u", DEV / "fakes/fakes.py",
              FAKES_BASE_URL="http://127.0.0.1:8090")
        start("proxy", "caddy", "run", "--config", proxy(state), "--adapter", "caddyfile",
              XDG_DATA_HOME=str(state), XDG_CONFIG_HOME=str(state), USIR_SERVER_NAME=name(1))
        answers("http://127.0.0.1:2080/health", 180)
        ca = state / "caddy/pki/authorities/local/root.crt"
        (state / "ca.crt").write_bytes(ca.read_bytes())
        for number in [1, 2]:
            files = configuration(number, state / f"hs{number}", state / "ca.crt")
            start(f"hs{number}", sys.executable, "-m", "synapse.app.homeserver",
                  *[part for file in files for part in ("--config-path", file)],
                  PYTHONPATH=str(MODULES), PYTHONDONTWRITEBYTECODE="1")
            start(f"relay{number}", "turnserver", "-c", relay(number, state / f"hs{number}"))
        for url in ["http://127.0.0.1:8025/readyz", "http://127.0.0.1:8090/_fake/health",
                    "http://127.0.0.1:8008/health", "http://127.0.0.1:8009/health"]:
            answers(url, 180)
        if program := os.environ.get("USIR_DIRECTORY"):
            path = directory(state)
            start("database", "postgres", "-D", state / "database", "-h", "127.0.0.1", "-p", "5433",
                  "-k", "", "-c", "fsync=off", **unprivileged())
            start("directory", program, "--config", path)
            answers("http://127.0.0.1:8092/health", 180)
        for program in programs:
            if program.poll() is not None:
                sys.exit(f"error: {program.args[0]} has ended")
        return subprocess.run(sys.argv[at + 1 :], check=False).returncode
    finally:
        for program in reversed(programs):
            try:
                os.killpg(program.pid, signal.SIGTERM)
                program.wait(20)
            except (ProcessLookupError, PermissionError, subprocess.TimeoutExpired) as error:
                print(f"{program.args[0]} has not ended: {error}", file=sys.stderr)


if __name__ == "__main__":
    sys.exit(main())
