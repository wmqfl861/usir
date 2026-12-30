# SPDX-License-Identifier: AGPL-3.0-only
"""install.sh's openssl verify of a signed release manifest, against the same vectors as
the module's reader (contracts/testvectors/server-release/manifest.json).

install.sh need only agree on accept/reject; the exact reason is the module's to report
(ManifestError.reason). The two are the two halves of ADR 0022, item 6.
"""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import subprocess
import tarfile
import threading
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

import pytest
import yaml

from tests.deploy.scripts import ROOT, bash
from tests.deploy.scripts import constants as sh_constants
from usir_synapse.common import constants as module_constants
from usir_synapse.common import signing

VECTORS = json.loads(
    (ROOT / "contracts" / "testvectors" / "server-release" / "manifest.json").read_text(
        encoding="utf-8"
    )
)
_VERIFY = (
    "release_unb64",
    "release_pubkey_pem",
    "release_verify_sig",
    "release_split",
    "release_verified",
    "release_tail_int",
    "verify_manifest",
)
_BOOTSTRAP = ("fetch", "bootstrap_signed", "release_tail_int", "release_hex", "release_size")


def accepts(text: str, trusted: list[str], *, env: dict[str, str] | None = None) -> bool:
    keys = " ".join(f"'{key}'" for key in trusted)
    result = bash(
        "install.sh",
        _VERIFY,
        f'RELEASE_KEYS=({keys})\nm=$(cat)\nif verify_manifest "$m"; then echo OK; else echo NO; fi',
        stdin=text,
        env=env,
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() in {"OK", "NO"}, result.stdout
    return result.stdout.strip() == "OK"


@pytest.mark.parametrize("case", VECTORS["read"], ids=lambda c: c["id"])
def test_install_sh_agrees_with_the_module(case: dict[str, Any]) -> None:
    if "manifest" in case:
        assert accepts(case["text"], case["trusted"]), "should be accepted"
    else:
        assert not accepts(case["text"], case["trusted"]), f"should be refused ({case['error']})"


def _keyargs(trusted: list[str]) -> str:
    return " ".join(f"'{key}'" for key in trusted)


@pytest.mark.parametrize("vid", ["signed", "keys-changed-once"])
def test_fields_are_read_from_the_verified_manifest(vid: str) -> None:
    """bootstrap_signed reads release/security/commit/archive_sha256/archive_size from what
    verify_manifest checked (RELEASE_FIELDS): release and security by their last match, so a
    change of keys in next_keys cannot shadow them; the others by the first, as they sort before
    next_keys. Checked on a plain manifest and on one whose keys were changed."""
    case = next(c for c in VECTORS["read"] if c["id"] == vid)
    man = case["manifest"]
    result = bash(
        "install.sh",
        (*_VERIFY, "release_hex", "release_size"),
        f"RELEASE_KEYS=({_keyargs(case['trusted'])})\nm=$(cat)\n"
        'verify_manifest "$m" || { echo FAIL >&2; exit 1; }\n'
        'printf "%s %s %s %s %s" "$(release_tail_int "$RELEASE_FIELDS" release)"'
        ' "$(release_tail_int "$RELEASE_FIELDS" security)"'
        ' "$(release_hex "$RELEASE_FIELDS" archive_sha256)"'
        ' "$(release_size "$RELEASE_FIELDS")"'
        ' "$(release_hex "$RELEASE_FIELDS" commit)"',
        stdin=case["text"],
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout == (
        f"{man['release']} {man['security']} {man['archive_sha256']} {man['archive_size']}"
        f" {man['commit']}"
    )


def test_the_manifests_own_release_wins_over_one_in_next_keys() -> None:
    """release and security sort after next_keys, so release_tail_int reads the manifest's own
    last value, never a copy that a change of keys carries earlier in the text (the module reads
    the top-level field the same way). Not reachable without the project's own key, but the two
    readers must agree. commit and archive_sha256 sort before next_keys, so first match."""
    fields = (
        '{"archive_sha256":"' + "a" * 64 + '","commit":"' + "c" * 40 + '",'
        '"release":999,"sig":"x"}],"release":7,"security":0}'
    )
    result = bash(
        "install.sh",
        ("release_tail_int", "release_hex"),
        'f=$(cat)\nprintf "%s %s %s %s" "$(release_tail_int "$f" release)"'
        ' "$(release_tail_int "$f" security)"'
        ' "$(release_hex "$f" commit)" "$(release_hex "$f" archive_sha256)"',
        stdin=fields,
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout == f"7 0 {'c' * 40} {'a' * 64}"


def test_persist_release_keeps_the_signed_manifest(tmp_path: Path) -> None:
    home = tmp_path / "home"
    home.mkdir()
    manifest = tmp_path / "m.json"
    manifest.write_text('{"release":7}\n', encoding="utf-8")
    result = bash(
        "install.sh",
        ("persist_release",),
        "persist_release",
        env={"HOME_DIR": str(home), "USIR_SIGNED_MANIFEST": str(manifest)},
    )
    assert result.returncode == 0, result.stderr
    saved = home / "signed-release.json"
    assert saved.read_text(encoding="utf-8") == '{"release":7}\n'
    assert oct(saved.stat().st_mode)[-3:] == "644"


def test_persist_release_clears_a_stale_one_when_unsigned(tmp_path: Path) -> None:
    home = tmp_path / "home"
    home.mkdir()
    (home / "signed-release.json").write_text("old", encoding="utf-8")
    result = bash(
        "install.sh", ("persist_release",), "persist_release", env={"HOME_DIR": str(home)}
    )
    assert result.returncode == 0, result.stderr
    assert not (home / "signed-release.json").exists()


def _route(options: str, keys: tuple[str, ...]) -> str:
    keyarr = " ".join(f"'{key}'" for key in keys)
    result = bash(
        "install.sh",
        ("bootstrap",),
        f"RELEASE_KEYS=({keyarr})\n"
        'bootstrap_ref() { echo "ref $1"; exit 0; }\n'
        'bootstrap_signed() { echo "signed [$1]"; exit 0; }\n'
        f"bootstrap {options}",
    )
    assert result.returncode == 0, result.stderr
    return result.stdout.strip()


def test_without_keys_or_options_it_installs_main() -> None:
    assert _route("--domain x", ()) == "ref main"


def test_with_keys_it_installs_the_signed_release() -> None:
    assert _route("--domain x", ("key",)) == "signed []"


def test_from_forces_a_signed_install_even_without_keys_here() -> None:
    assert _route("--from /tmp/rel", ()) == "signed [/tmp/rel]"


def test_ref_installs_an_unsigned_version() -> None:
    assert _route("--ref abc123", ("key",)) == "ref abc123"


@pytest.mark.parametrize("option", ["--ref", "--from"])
def test_a_checkout_installs_itself(option: str) -> None:
    """In the repository install.sh installs the source next to it. Another version asked for
    with these two is refused, not ignored. What bootstrap has downloaded gets the same options
    again, and there they have been followed."""
    given = {"RESTORE_FILE": "", "BACKUP_KEY": "", "HOME_DIR": "/opt/usir"} | dict.fromkeys(
        ("LOGOUT_ALL", "NEW_SECRETS", "CHECK_ONLY"), "0"
    )
    here = bash("install.sh", ("parse_args",), f"parse_args {option} x", env=given)
    assert here.returncode == 2
    assert f"{option} 在仓库里运行时不能用" in here.stderr
    downloaded = given | {"USIR_SOURCE_TMP": "/downloaded"}
    there = bash("install.sh", ("parse_args",), f"parse_args {option} x", env=downloaded)
    assert there.returncode == 0, there.stderr


def test_release_keys_match_across_installsh_yaml_and_the_module() -> None:
    """install.sh's RELEASE_KEYS, contracts/constants.yaml's server_release_keys, and the
    module's SERVER_RELEASE_KEYS carry the same public keys (ADR 0022, item 7). All empty
    until the project makes them; this catches adding the keys to one place only."""
    line = sh_constants("install.sh", "RELEASE_KEYS")
    inside = line[line.index("(") + 1 : line.rindex(")")].strip()
    from_sh = [key.strip("\"'") for key in inside.split()] if inside else []
    cfg = yaml.safe_load((ROOT / "contracts" / "constants.yaml").read_text(encoding="utf-8"))
    from_yaml = next(
        (c["value"] for c in cfg["constants"] if c["name"] == "server_release_keys"), []
    )
    from_module = list(getattr(module_constants, "SERVER_RELEASE_KEYS", ()) or [])
    assert from_sh == list(from_yaml) == from_module


# ---- usir-admin upgrade and bin/upgrade (ADR 0022, item 4) ------------------------


def test_home_reaches_the_signed_bootstrap() -> None:
    """--home tells the signed bootstrap where the server is, for the downgrade check and
    the reinstall; the usir-admin wrapper passes it when it runs `upgrade`."""
    result = bash(
        "install.sh",
        ("bootstrap",),
        "RELEASE_KEYS=('key')\n"
        'bootstrap_signed() { echo "home=$2"; exit 0; }\n'
        "bootstrap --home /opt/here --domain x",
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "home=/opt/here"


def test_home_defaults_to_the_install_location() -> None:
    result = bash(
        "install.sh",
        ("bootstrap",),
        "RELEASE_KEYS=('key')\n"
        'bootstrap_signed() { echo "home=$2"; exit 0; }\n'
        "bootstrap --domain x",
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "home=/opt/usir"


def _signed_from(
    installed: int | None, new: int, tmp_path: Path
) -> subprocess.CompletedProcess[str]:
    """Run bootstrap_signed from a local release numbered ``new``, with ``installed`` (or
    nothing) already at home. verify_manifest is stubbed; the signature is tested above."""
    rel = tmp_path / "rel"
    rel.mkdir()
    (rel / "signed-release.json").write_text(f'{{"release":{new}}}\n', encoding="utf-8")
    home = tmp_path / "home"
    home.mkdir()
    if installed is not None:
        (home / "signed-release.json").write_text(f'{{"release":{installed}}}\n', encoding="utf-8")
    return bash(
        "install.sh",
        _BOOTSTRAP,
        "RELEASE_KEYS=('key')\nverify_manifest() { RELEASE_FIELDS=$1; return 0; }\n"
        f'bootstrap_signed "{rel}" "{home}"\n',
    )


def test_upgrade_refuses_a_release_older_than_the_one_installed(tmp_path: Path) -> None:
    result = _signed_from(5, 3, tmp_path)
    assert result.returncode != 0
    assert "第 5 版" in result.stderr and "第 3 版" in result.stderr, result.stderr


def test_upgrade_allows_a_newer_release(tmp_path: Path) -> None:
    # Past the guard it dies only because the local release carries no package here.
    result = _signed_from(3, 5, tmp_path)
    assert result.returncode != 0
    assert "退回" not in result.stderr, result.stderr
    assert "usir-server-5.tar.gz" in result.stderr, result.stderr


def test_a_first_install_has_no_release_to_compare(tmp_path: Path) -> None:
    result = _signed_from(None, 5, tmp_path)
    assert result.returncode != 0
    assert "退回" not in result.stderr, result.stderr
    assert "usir-server-5.tar.gz" in result.stderr, result.stderr


def test_usir_admin_runs_upgrade_on_the_host(tmp_path: Path) -> None:
    """The wrapper sends `upgrade` to bin/upgrade on the host; every other command goes
    into the Synapse container."""
    home = tmp_path / "home"
    (home / "bin").mkdir(parents=True)
    (home / "bin" / "upgrade").write_text('#!/bin/sh\necho "UPGRADE $*"\n', encoding="utf-8")
    (home / "bin" / "upgrade").chmod(0o755)
    binpath = tmp_path / "binpath"
    binpath.mkdir()
    (binpath / "docker").write_text('#!/bin/sh\necho "DOCKER $*"\n', encoding="utf-8")
    (binpath / "docker").chmod(0o755)
    result = bash(
        "install.sh",
        ("write_admin_command",),
        "ln() { :; }\nwrite_admin_command\n"
        f'PATH="{binpath}:$PATH" sh "{home}/bin/usir-admin" upgrade --from /x\n'
        f'PATH="{binpath}:$PATH" sh "{home}/bin/usir-admin" link\n',
        env={"HOME_DIR": str(home)},
    )
    assert result.returncode == 0, result.stderr
    assert f"UPGRADE --home {home} --from /x" in result.stdout, result.stdout
    assert "DOCKER compose" in result.stdout, result.stdout
    assert result.stdout.count("UPGRADE") == 1 and result.stdout.count("DOCKER") == 1


def test_copy_files_keeps_the_installer_as_bin_upgrade() -> None:
    text = (ROOT / "server" / "deploy" / "install.sh").read_text(encoding="utf-8")
    assert 'install -m 0755 "$here/install.sh" "$HOME_DIR/bin/upgrade"' in text


class Published:
    """A release as the project publishes it, signed with a key of the test's own: the module's
    signer, so the two halves of ADR 0022 meet on a release that is not a fixed vector."""

    def __init__(self, tmp_path: Path) -> None:
        seed = bytes(range(32))
        self.key = signing.b64url(signing.public_key_of(seed))
        self.dir = tmp_path / "rel"
        self.dir.mkdir()
        self.home = tmp_path / "home"
        self.home.mkdir()
        self.package = self.dir / "usir-server-7.tar.gz"
        script = b'#!/usr/bin/env bash\necho "PACKAGE-INSTALL rev=$USIR_SOURCE_REVISION args=$*"\n'
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as tar:
            info = tarfile.TarInfo("usir-server-7/server/deploy/install.sh")
            info.size = len(script)
            info.mode = 0o755
            tar.addfile(info, io.BytesIO(script))
        self.package.write_bytes(buffer.getvalue())
        manifest = {
            "ctx": "usir:server-release:v1",
            "release": 7,
            "security": 0,
            "date": "2026-12-23",
            "commit": "a" * 40,
            "archive_sha256": hashlib.sha256(buffer.getvalue()).hexdigest(),
            "archive_size": len(buffer.getvalue()),
            "install_sha256": "b" * 64,
        }
        text = signing.canonical_json(signing.sign(manifest, seed)).decode("utf-8") + "\n"
        (self.dir / "signed-release.json").write_text(text, encoding="utf-8")

    def install(self, source: str) -> subprocess.CompletedProcess[str]:
        """What install.sh does with --from ``source``, or without it: then curl brings the
        files from where GitHub has them, and nothing from anywhere else."""
        return bash(
            "install.sh",
            (*_VERIFY, *_BOOTSTRAP),
            f"""RELEASE_KEYS=('{self.key}')
curl() {{
  case $2 in
    {RAW}server/deploy/signed-release.json) cat "{self.dir}/signed-release.json" ;;
    {DOWNLOAD}server-v7/usir-server-7.tar.gz) cat "{self.package}" ;;
    *) return 22 ;;
  esac
}}
bootstrap_signed "{source}" "{self.home}" --domain x
""",
        )


RAW = "https://raw.githubusercontent.com/wmqfl861/usir/main/"
DOWNLOAD = "https://github.com/wmqfl861/usir/releases/download/"


@pytest.mark.parametrize("local", [True, False], ids=["from-a-directory", "from-github"])
def test_signed_bootstrap_installs_a_verified_release(tmp_path: Path, local: bool) -> None:
    """End to end: a real signed release (openssl-verified against its key), its package's size
    and SHA-256 checked, unpacked, and the package's install.sh run with the source revision
    from the manifest and the options of this run."""
    release = Published(tmp_path)
    result = release.install(str(release.dir) if local else "")
    assert result.returncode == 0, result.stderr
    assert f"PACKAGE-INSTALL rev={'a' * 40} args=--domain x\n" in result.stdout, result.stdout


@pytest.mark.parametrize(
    ("change", "local", "remote"),
    [
        ("longer", "代码包的大小和清单不符", "给的比应有的大"),
        ("shorter", "代码包的大小和清单不符", "代码包的大小和清单不符"),
        ("other", "代码包的 SHA-256 和清单不符", "代码包的 SHA-256 和清单不符"),
    ],
)
def test_a_package_that_is_not_the_signed_one_is_not_unpacked(
    tmp_path: Path, change: str, local: str, remote: str
) -> None:
    release = Published(tmp_path)
    data = release.package.read_bytes()
    release.package.write_bytes(
        {"longer": data + b"\0", "shorter": data[:-1], "other": data[:-1] + b"\1"}[change]
    )
    for source, says in ((str(release.dir), local), ("", remote)):
        result = release.install(source)
        assert result.returncode == 1 and says in result.stderr, result.stderr
        assert "PACKAGE-INSTALL" not in result.stdout


class _Downloads(BaseHTTPRequestHandler):
    """/<n>: n bytes, of a size not said before. /endless: bytes until the other side has gone."""

    def do_GET(self) -> None:
        name = self.path.removeprefix("/")
        self.send_response(404 if name == "missing" else 200)
        self.end_headers()
        with contextlib.suppress(OSError):
            if name.isdigit():
                self.wfile.write(b"x" * int(name))
            while name == "endless":
                self.wfile.write(b"x" * 65536)

    def log_message(self, *_: object) -> None: ...


@pytest.fixture
def downloads() -> Iterator[str]:
    server = ThreadingHTTPServer(("127.0.0.1", 0), _Downloads)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    yield f"http://127.0.0.1:{server.server_port}"
    server.shutdown()
    thread.join()
    server.server_close()


@pytest.mark.parametrize(
    ("name", "works", "size"),
    [
        ("0", True, 0),
        ("10", True, 10),
        ("11", False, 11),
        ("endless", False, 11),
        ("missing", False, 0),
    ],
)
def test_a_download_has_a_limit(
    tmp_path: Path, downloads: str, name: str, works: bool, size: int
) -> None:
    """What comes is checked only when it is there: by then a server that goes on sending
    would have filled the disk."""
    file = tmp_path / "file"
    result = bash("install.sh", ("fetch",), f'fetch {downloads}/{name} "{file}" 10')
    assert (result.returncode == 0) is works, result.stderr
    assert file.stat().st_size == size
    assert ("给的比应有的大，过了 10 字节就不再下载" in result.stderr) is (size == 11)
