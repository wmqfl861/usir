# SPDX-License-Identifier: AGPL-3.0-only
"""Who may open the back end (install.sh --admin-from): the addresses that an operator
names, as the script writes them down. The rule that the ingress proxy makes of them is in
test_deploy_files.py, and how the self-check looks at it in test_selfcheck.py.
"""

from __future__ import annotations

import ipaddress
import re
from collections.abc import Iterator
from pathlib import Path

import pytest

from tests.deploy.scripts import NO_OFFICIAL_SETTINGS, bash, configure


def named(home: Path) -> str:
    env = (home / ".env").read_text(encoding="utf-8")
    (line,) = re.findall(r"^USIR_ADMIN_FROM='(.*)'$", env, re.M)
    return line


def test_the_back_end_is_for_everybody_unless_addresses_are_named(tmp_path: Path) -> None:
    def configured(*options: str) -> str:
        done = configure(tmp_path, *options)
        assert done.returncode == 0, done.stderr
        return named(tmp_path)

    assert configured() == ""
    office = "203.0.113.7 2001:db8:1::/48"
    assert configured("--admin-from", "203.0.113.7, 2001:DB8:1::/48,") == office
    # The next run keeps them, with nothing given again.
    assert configured() == office
    # Others take their place, and an empty value takes them away.
    assert configured("--admin-from", "198.51.100.0/24") == "198.51.100.0/24"
    assert configured("--admin-from", "") == ""
    assert configured() == ""


@pytest.mark.parametrize(
    ("given", "says"),
    [
        ("example.org", "：example.org"),
        ("203.0.113.7,example.org", "：example.org"),
        # Everybody, whatever else is named.
        ("203.0.113.7,0.0.0.0/0", "：0.0.0.0/0"),
        ("::/0", "：::/0"),
        # Python reads these. The proxy does not, or not as they are meant.
        ("203.0.113.0/024", "：203.0.113.0/024"),
        ("fe80::1%eth0", "：fe80::1%eth0"),
        ("::ffff:203.0.113.7", "：::ffff:203.0.113.7"),
        ("203.0.113.0/255.255.255.0", "：203.0.113.0/255.255.255.0"),
        ("203.0.113.1-9", "：203.0.113.1-9"),
        # No glob of the shell, and nothing of the Caddyfile.
        ("*", "：*"),
        ("203.0.113.7 }", "：}"),
        ("{env.PATH}", "：{env.path}"),
        (",".join(f"203.0.113.{last}" for last in range(51)), "最多写 50 个"),
    ],
)
def test_what_is_no_address_is_refused(tmp_path: Path, given: str, says: str) -> None:
    done = configure(tmp_path, "--admin-from", given)
    assert done.returncode == 2
    assert "--admin-from" in done.stderr and says in done.stderr
    assert not (tmp_path / ".env").exists()


def almost(address: str) -> Iterator[str]:
    """The address and everything that is one character away from it."""
    yield address
    for at in range(len(address) + 1):
        yield address[:at] + address[at + 1 :]
        for other in "012a:./":
            yield address[:at] + other + address[at:]


def reads(text: str) -> bool:
    """Whether Python reads it, as the self-check does, in a form that Caddy reads too."""
    try:
        network = ipaddress.ip_network(text, strict=False)
    except ValueError:
        return False
    if network.version == 6 and "." in text:
        return False
    return re.search(r"/(0|$)", text) is None


def test_every_address_is_told_from_what_is_none() -> None:
    texts = {
        text
        for address in (
            *("203.0.113.7", "10.0.0.0/8", "255.255.255.255/32", "100.0.0.1"),
            *("::", "::1", "1::", "2001:db8:1::/48", "fe80::a:b/128", "1:2:3:4:5:6:7:8"),
            *("1:2:3:4:5:6:7::", "::2:3:4:5:6:7:8", "abcd:ef01:2345:6789:abcd:ef01:2345:6789"),
        )
        for text in almost(address)
    }
    done = bash(
        "install.sh",
        ("valid_ipv4", "ip_range"),
        'while IFS= read -r one; do if ip_range "$one"; then echo "$one"; fi; done',
        stdin="".join(f"{text}\n" for text in sorted(texts)),
    )
    assert done.returncode == 0, done.stderr
    taken = set(done.stdout.splitlines())
    assert taken == {text for text in texts if reads(text)}
    assert len(taken) > 300 and len(texts - taken) > 300


def test_the_closing_notes_say_who_may_open_the_back_end() -> None:
    def summary(addresses: str) -> str:
        done = bash(
            "install.sh",
            ("summary",),
            "summary",
            env={
                **NO_OFFICIAL_SETTINGS,
                **{"HOME_DIR": "/opt/usir", "DOMAIN": "hs1.example.org", "TLS": "acme"},
                **{"PUBLIC_IP": "192.0.2.10", "SMTP_HOST": "", "RESTORED": ""},
                **{"NEW_BACKUP_KEY": "0", "NEW_SECRETS": "0", "LOGOUT_ALL": "0"},
                **{"FIRST_INVITES": "", "FIRST_LINK": "", "ADMIN_FROM": addresses},
            },
        )
        assert done.returncode == 0, done.stderr
        return done.stdout

    assert "只有这些地址打得开：203.0.113.7 2001:db8:1::/48。" in summary(
        "203.0.113.7 2001:db8:1::/48"
    )
    assert "打得开" not in summary("")
