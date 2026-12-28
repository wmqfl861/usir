# SPDX-License-Identifier: AGPL-3.0-only
"""install.sh on a machine that is not as it should be, what a first install hands out,
and what an upgrade clears away."""

from __future__ import annotations

import subprocess
from pathlib import Path

import pytest

from tests.deploy.scripts import NO_OFFICIAL_SETTINGS, bash, constants

DOMAIN = "hs1.example.org"
LINK = f"https://{DOMAIN}/admin/#link=made-up.token"
CODES = ("7GQK-M2XR-A9WE", "HTV4-PZ3N-C6BD")
#: bin/usir-admin: what it prints, and where, is that of auth/admin_cli.py.
ADMIN = f"""#!/bin/sh
echo "$*" >>"$CALLS"
case $1 in
  invite) printf '%s\\n' {" ".join(CODES)} ;;
  link)
    [ -z "${{LINK_FAILS:-}}" ] || {{ echo 'no key' >&2; exit 2; }}
    echo '{LINK}'
    echo '在浏览器里打开。有效到 2026-12-22 15:45 UTC，只能用一次。' >&2 ;;
esac
"""


def program(path: Path, text: str) -> None:
    path.write_text(text)
    path.chmod(0o755)


# -- another program installs packages ----------------------------------------------------

#: What apt-get says while another one holds its locks (apt 2.4 and 2.8).
LISTS_LOCKED = (
    "E: Could not get lock /var/lib/apt/lists/lock. It is held by process 812 (apt-get)\n"
    "E: Unable to lock directory /var/lib/apt/lists/"
)
DPKG_LOCKED = (
    "E: Could not get lock /var/lib/dpkg/lock-frontend."
    " It is held by process 954 (unattended-upgr)\n"
    "E: Unable to acquire the dpkg frontend lock (/var/lib/dpkg/lock-frontend),"
    " is another process using it?"
)


def apt(tmp_path: Path, answers: list[tuple[int, str]], wait: int = 900) -> tuple[int, str, str]:
    """apt_get with an apt-get that gives these answers, one a call: the status, what was
    said, and the calls and pauses in between."""
    calls = tmp_path / "calls"
    calls.write_text("")
    for number, (status, text) in enumerate(answers, 1):
        (tmp_path / f"answer{number}").write_text(f"{text}\n" if text else "")
        (tmp_path / f"status{number}").write_text(str(status))
    program(
        tmp_path / "apt-get",
        """#!/bin/sh
echo "$LC_ALL $DEBIAN_FRONTEND $*" >>"$HERE/calls"
number=$(grep -c apt-list "$HERE/calls")
echo 'Reading package lists...'
cat "$HERE/answer$number" >&2
exit "$(cat "$HERE/status$number")"
""",
    )
    done = bash(
        "install.sh",
        ("apt_get",),
        f"""
APT_WAIT_S={wait}
sleep() {{ echo "sleep $1" >>"$HERE/calls"; SECONDS=$((SECONDS + $1)); }}
apt_get install -y apt-list
""",
        env={"HERE": str(tmp_path)},
        bin_dir=tmp_path,
    )
    return done.returncode, done.stdout + done.stderr, calls.read_text()


CALL = "C noninteractive -qq install -y apt-list\n"


def test_apt_get_waits_for_another_program_that_installs_packages(tmp_path: Path) -> None:
    status, said, calls = apt(tmp_path, [(100, LISTS_LOCKED), (100, DPKG_LOCKED), (0, "")])
    assert status == 0
    # Said once; not what apt-get said, nor its progress.
    assert said.count("==> ") == 1 and "等它做完" in said
    assert "Could not get lock" not in said and "Reading" not in said
    assert calls == CALL + "sleep 5\n" + CALL + "sleep 5\n" + CALL


def test_apt_get_does_not_wait_for_ever(tmp_path: Path) -> None:
    status, said, calls = apt(tmp_path, [(100, DPKG_LOCKED)] * 4, wait=12)
    assert status == 100
    assert "unattended-upgr" in said
    assert calls.count(CALL) == 4


def test_apt_get_fails_at_once_for_any_other_reason(tmp_path: Path) -> None:
    status, said, calls = apt(tmp_path, [(100, "E: Unable to locate package apt-list")])
    assert (status, said) == (100, "E: Unable to locate package apt-list\n")
    assert calls == CALL


def test_apt_get_passes_on_what_it_could_not_read(tmp_path: Path) -> None:
    problem = "W: Failed to fetch https://download.docker.com/linux/ubuntu/dists/noble/InRelease"
    chatter = "debconf: delaying package configuration, since apt-utils is not installed"
    status, said, _ = apt(tmp_path, [(0, f"{chatter}\n{problem}")])
    assert (status, said) == (0, f"{problem}\n")


# -- Docker ---------------------------------------------------------------------------


@pytest.mark.parametrize("at_boot", ["enabled", "disabled", "not-found", None])
def test_the_operators_own_docker_should_start_with_the_machine(
    tmp_path: Path, at_boot: str | None
) -> None:
    program(tmp_path / "docker", "#!/bin/sh\n")
    if at_boot is not None:  # else there is no systemd
        program(tmp_path / "systemctl", '#!/bin/sh\necho "$AT_BOOT"\n[ "$AT_BOOT" = enabled ]\n')
    done = bash(
        "install.sh",
        ("ensure_docker",),
        "ensure_docker\necho goes on",
        env={"AT_BOOT": at_boot or ""},
        bin_dir=tmp_path,
    )
    assert (done.returncode, done.stdout) == (0, "goes on\n")
    assert ("systemctl enable docker" in done.stderr) is (at_boot == "disabled")


# -- ports ----------------------------------------------------------------------------

#: ss -Hlnp of iproute2 6.1: a web server with two workers on IPv4 and IPv6, a program of
#: another container, whose name ss does not know, and a port that only ends the same.
LISTENING = {
    "--tcp": """\
LISTEN 0 511 0.0.0.0:80 0.0.0.0:* users:(("nginx",pid=812,fd=6),("nginx",pid=811,fd=6))
LISTEN 0 511 [::]:80 [::]:* users:(("nginx",pid=812,fd=7),("nginx",pid=811,fd=7))
LISTEN 0 4096 *:443 *:*
LISTEN 0 4096 127.0.0.1:15432 0.0.0.0:* users:(("other",pid=9,fd=3))
""",
    "--udp": 'UNCONN 0 0 0.0.0.0:3478 0.0.0.0:* users:(("turnserver",pid=77,fd=5))\n',
}


def test_the_programs_that_hold_a_port_are_named(tmp_path: Path) -> None:
    for protocol, lines in LISTENING.items():
        (tmp_path / protocol).write_text(lines)
    program(tmp_path / "ss", '#!/bin/sh\n[ "$1" = -Hlnp ] && cat "$HERE/$2"\n')
    program(tmp_path / "docker", "#!/bin/sh\n")
    done = bash(
        "install.sh",
        ("port_taken", "check_ports"),
        f"{constants('install.sh', 'TCP_PORTS', 'UDP_PORTS')}\ncheck_ports",
        env={"HERE": str(tmp_path), "PUSH_DOMAIN": "", "DIRECTORY_DOMAIN": ""},
        bin_dir=tmp_path,
    )
    assert done.returncode == 1
    assert "占用：TCP 80（nginx）、TCP 443、UDP 3478（turnserver）。" in done.stderr


# -- images ---------------------------------------------------------------------------


@pytest.mark.parametrize("reachable", [True, False])
def test_images_are_pulled_before_anything_stops(tmp_path: Path, reachable: bool) -> None:
    program(
        tmp_path / "docker",
        """#!/bin/sh
echo "$*" >>"$HERE/calls"
case "$1 $2" in
  "compose --project-directory") printf '%s\\n' "$IMAGE" caddy:2@sha256:1 postgres:18@sha256:2 ;;
  "image inspect") [ "$3" = caddy:2@sha256:1 ] ;;
  "pull --quiet") [ -n "$REACHABLE" ] || { echo '429 Too Many Requests' >&2; exit 1; } ;;
esac
""",
    )
    done = bash(
        "install.sh",
        ("compose", "pull_images"),
        f"{constants('install.sh', 'NO_DOWNLOAD')}\npull_images",
        env={
            "HERE": str(tmp_path),
            "HOME_DIR": str(tmp_path),
            "IMAGE": "usir-synapse:aaaaaaaaaaaa",
            "REACHABLE": "1" if reachable else "",
        },
        bin_dir=tmp_path,
    )
    calls = (tmp_path / "calls").read_text().splitlines()
    # Neither the one built here nor one that is there already.
    assert [call for call in calls if call.startswith("pull")] == [
        "pull --quiet postgres:18@sha256:2"
    ]
    assert done.returncode == (0 if reachable else 1)
    assert ("镜像 postgres:18@sha256:2 没有下载下来" in done.stderr) is not reachable
    assert ("装不上时怎么办" in done.stderr) is not reachable


# -- the end of an install ------------------------------------------------------------


def finish(home: Path, **env: str) -> tuple[subprocess.CompletedProcess[str], list[str]]:
    """issue_first_access and the closing notes; and the calls of usir-admin."""
    admin = home / "bin" / "usir-admin"
    admin.parent.mkdir(exist_ok=True)
    admin.write_text(ADMIN)
    admin.chmod(0o755)
    calls = home / "calls"
    calls.write_text("")
    settings = {
        "HOME_DIR": str(home),
        "CALLS": str(calls),
        "DOMAIN": DOMAIN,
        "TLS": "acme",
        "PUBLIC_IP": "192.0.2.10",
        "SMTP_HOST": "",
        "INVITES": "2",
        "NEW_BACKUP_KEY": "0",
        "RESTORED": "",
        "NEW_SECRETS": "0",
        **NO_OFFICIAL_SETTINGS,
    }
    done = bash(
        "install.sh",
        ("issue_first_access", "summary"),
        'FIRST_INVITES="" FIRST_LINK=""\nissue_first_access\nsummary',
        env={**settings, **env},
    )
    assert done.returncode == 0, done.stderr
    return done, calls.read_text().splitlines()


def test_the_first_install_hands_out_invite_codes_and_a_login_link(tmp_path: Path) -> None:
    done, calls = finish(tmp_path)
    assert calls == [
        "invite create --count 2 --max-uses 1 --days 30 --name install",
        "link --name install --minutes 15",
    ]
    lines = done.stdout.splitlines()
    codes = lines.index("第一批邀请码，每个能用 1 次，30 天内有效。只显示这一次：")
    assert lines[codes + 1 : codes + 3] == [f"  {code}" for code in CODES]
    link = lines.index("后台的登录链接，在浏览器里打开。15 分钟内有效，只能用一次，只显示这一次：")
    assert lines[link + 1] == f"  {LINK}"
    # What the command says about the link on standard error would stand alone there.
    assert done.stderr == ""

    # An upgrade, or a server from a backup, which brings the mark with it.
    done, calls = finish(tmp_path)
    assert calls == []
    assert "只显示这一次" not in done.stdout and "#link=" not in done.stdout


def test_no_invite_codes_asked_for_still_opens_the_backend(tmp_path: Path) -> None:
    done, calls = finish(tmp_path, INVITES="0")
    assert calls == ["link --name install --minutes 15"]
    assert "第一批邀请码" not in done.stdout
    assert f"  {LINK}\n" in done.stdout


@pytest.mark.parametrize("times", [1, 2])
def test_a_link_that_cannot_be_made_does_not_spoil_the_install(tmp_path: Path, times: int) -> None:
    for _ in range(times):
        done, _ = finish(tmp_path, LINK_FAILS="1")
    assert "后台的登录链接，在浏览器里打开" not in done.stdout
    assert "U社 服务器装好了" in done.stdout
    assert ("usir-admin link --name install" in done.stderr) is (times == 1)


#: docker as far as the clearing away needs it: the containers of the server are the lines
#: of $CONTAINERS, the images it built those of $BUILT; it keeps an image in use.
DOCKER = """#!/bin/sh
echo "$*" >>"$CALLS"
case "$1 $2" in
  "ps -aq") awk '{print NR}' "$CONTAINERS" ;;
  "inspect --format") cat "$CONTAINERS" ;;
  "image ls") sed -n "/^$5:/p" "$BUILT" ;;
  "image rm") ! grep -Fqx "$3" "$CONTAINERS" || { echo 'conflict' >&2; exit 1; } ;;
esac
"""


def test_an_upgrade_removes_the_images_only_the_version_before_used(tmp_path: Path) -> None:
    docker = tmp_path / "bin" / "docker"
    docker.parent.mkdir()
    docker.write_text(DOCKER)
    docker.chmod(0o755)
    before = [
        "usir-synapse:aaaaaaaaaaaa",
        "postgres:18-alpine@sha256:1111",
        "caddy:2.11.9@sha256:2222",
        "matrixdotorg/sygnal:v0.17.0@sha256:3333",
        "usir-directory:cccccccccccc",
    ]
    # Synapse and PostgreSQL are new, Caddy stays, the push gateway was switched off.
    after = [
        "usir-synapse:bbbbbbbbbbbb",
        "postgres:18-alpine@sha256:4444",
        "caddy:2.11.9@sha256:2222",
        "usir-directory:dddddddddddd",
    ]
    containers, built, calls = (tmp_path / name for name in ("containers", "built", "calls"))
    built.write_text(
        "usir-synapse:aaaaaaaaaaaa\nusir-synapse:bbbbbbbbbbbb\nusir-synapse:older\n"
        "usir-directory:cccccccccccc\nusir-directory:dddddddddddd\n"
        "usir-site:eeeeeeeeeeee\nusir-site:ffffffffffff\n"
    )
    containers.write_text("".join(f"{image}\n" for image in before))
    done = bash(
        "install.sh",
        ("container_images", "remove_old_images"),
        f"""
OLD_IMAGES=$(container_images)
printf '%s\\n' {" ".join(after)} >"$CONTAINERS"
: >"$CALLS"
remove_old_images
""",
        env={
            "CONTAINERS": str(containers),
            "BUILT": str(built),
            "CALLS": str(calls),
            # No container is made of this one: publish-site needs it the next time.
            "SITE_IMAGE": "usir-site:ffffffffffff",
        },
        bin_dir=docker.parent,
    )
    assert (done.returncode, done.stderr) == (0, "")
    removed = [line for line in calls.read_text().splitlines() if line.startswith("image rm")]
    assert sorted(set(removed)) == [
        "image rm matrixdotorg/sygnal:v0.17.0@sha256:3333",
        "image rm postgres:18-alpine@sha256:1111",
        "image rm usir-directory:cccccccccccc",
        "image rm usir-site:eeeeeeeeeeee",
        "image rm usir-synapse:aaaaaaaaaaaa",
        "image rm usir-synapse:older",
    ]
    # Not the cache of the build just done, which makes the next one short.
    assert calls.read_text().splitlines()[-1] == "builder prune --force --filter until=168h"


def test_a_first_install_has_no_images_to_remove(tmp_path: Path) -> None:
    docker = tmp_path / "docker"
    docker.write_text(DOCKER)
    docker.chmod(0o755)
    for name in ("containers", "built", "calls"):
        (tmp_path / name).write_text("")
    done = bash(
        "install.sh",
        ("container_images", "remove_old_images"),
        """
OLD_IMAGES=$(container_images)
echo usir-synapse:aaaaaaaaaaaa | tee "$BUILT" >"$CONTAINERS"
remove_old_images
""",
        env={
            "SITE_IMAGE": "",
            **{name.upper(): str(tmp_path / name) for name in ("containers", "built", "calls")},
        },
        bin_dir=tmp_path,
    )
    assert (done.returncode, done.stderr) == (0, "")
    assert "image rm" not in (tmp_path / "calls").read_text()
