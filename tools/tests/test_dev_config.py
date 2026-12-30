# SPDX-License-Identifier: AGPL-3.0-only
"""The dev homeservers run the configuration baseline and get their module keys.

compose.yaml loads baseline.yaml first and common.yaml, limits-<mode>.yaml and
hs<N>.yaml after it. A later file replaces whole top-level keys, so a key that
one of them shares with baseline.yaml drops every baseline setting under it.
Only the loose rate limits replace the baseline's on purpose.

tools/dev/env.sh makes the keys of the U社 module in .local/<key>_hs<N>; each one
is mounted into both Synapse containers, installed under /data/usir/ by their
entrypoint and named there by common.yaml. The entrypoint also fills in what
common.yaml leaves open.

hs3 is the exception (WP10): a Matrix server without the U社 module, with a whole
configuration of its own, which starts only when named.
"""

import ipaddress
import re
import subprocess
from pathlib import Path
from typing import Any

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[2]
DEV = ROOT / "server" / "deploy" / "dev"
LATER = ["common.yaml", "limits-loose.yaml", "limits-baseline.yaml", "hs1.yaml", "hs2.yaml"]
LOOSE_LIMITS = {"rc_invites", "rc_joins", "rc_joins_per_room", "rc_login", "rc_message"}


def _keys(name: str) -> set[str]:
    return set(yaml.safe_load((DEV / "synapse" / name).read_text(encoding="utf-8")) or {})


def _compose() -> dict[str, Any]:
    return yaml.safe_load((DEV / "compose.yaml").read_text(encoding="utf-8"))


def _services() -> dict[str, Any]:
    return _compose()["services"]


def _loaded(service: str) -> list[str]:
    """The configuration files of the service's Synapse, in the order it loads them."""
    words = _services()[service]["entrypoint"][-1].split()
    return [words[i + 1] for i, word in enumerate(words) if word == "--config-path"]


@pytest.mark.parametrize("service", ["hs1", "hs2"])
def test_the_baseline_is_loaded_first(service: str) -> None:
    assert _loaded(service) == [
        "/config/baseline.yaml",
        "/data/common.yaml",
        "/config/limits-${USIR_DEV_LIMITS:-loose}.yaml",
        "/config/$${USIR_HS}.yaml",
    ]


def test_no_later_file_replaces_a_key_of_the_baseline() -> None:
    baseline = _keys("baseline.yaml")
    for name in LATER:
        allowed = LOOSE_LIMITS if name == "limits-loose.yaml" else set()
        replaced = sorted((baseline & _keys(name)) - allowed)
        assert not replaced, (
            f"{name} replaces {replaced} of baseline.yaml, so the dev servers lose the"
            " baseline's settings there: move them into that file (integration on-call)"
        )


def test_every_module_key_reaches_both_servers() -> None:
    env_sh = (ROOT / "tools" / "dev" / "env.sh").read_text(encoding="utf-8")
    loops = re.findall(r"^\s*for key in ([a-z_ ]+); do$", env_sh, re.M)
    assert len(loops) == 1, "ensure_module_keys in env.sh should have one `for key in` loop"
    keys = loops[0].split()
    compose = (DEV / "compose.yaml").read_text(encoding="utf-8")
    common = (DEV / "synapse" / "common.yaml").read_text(encoding="utf-8")
    for key in keys:
        assert f"install -D -m 0400 /run/usir/{key} /data/usir/{key}" in compose, (
            f"the Synapse entrypoint in compose.yaml does not install {key}"
        )
        for hs in ("hs1", "hs2"):
            mount = f"./.local/{key}_{hs}:/run/usir/{key}:ro"
            assert mount in compose, f"compose.yaml does not mount {key} into {hs}: {mount}"
        assert f": /data/usir/{key}\n" in common, f"common.yaml does not use /data/usir/{key}"


def _module(tmp_path: Path, constants: Path, limits: str = "loose") -> dict[str, Any]:
    """What a server loads for the module of U社 from its copy of common.yaml. The entrypoint
    makes that; here the same commands do."""
    script = _services()["hs1"]["entrypoint"][-1]
    script = script[script.index("constant() {") : script.index("&& chown ")]
    for name, value in (
        ("$$", "$"),
        ("${USIR_DEV_LIMITS:-loose}", limits),
        ("/modules/usir_synapse/common/constants.py", str(constants)),
        ("/config/common.yaml", str(DEV / "synapse" / "common.yaml")),
        ("/data/common.yaml", str(tmp_path / "common.yaml")),
    ):
        assert name in script
        script = script.replace(name, value)
    environment = {"PATH": "/usr/bin:/bin", "USIR_TURN_PORT": "3478"}
    subprocess.run(["sh", "-c", script], env=environment, check=True)
    text = (tmp_path / "common.yaml").read_text(encoding="utf-8")
    filled = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
    assert not re.search(r"@[A-Z_]+@", filled)
    (module,) = [m for m in yaml.safe_load(text)["modules"] if m["module"] == "usir_synapse.UsirModule"]
    return module["config"]


CONSTANTS = ROOT / "server/synapse-modules/usir_synapse/common/constants.py"


def test_the_servers_take_the_client_ids_that_the_app_logs_in_with(tmp_path: Path) -> None:
    # As long as the constants are placeholders the app has the IDs of the stand-in. The module
    # refuses a list that names one twice.
    google = ["dev-android.apps.googleusercontent.com", "dev-web.apps.googleusercontent.com"]
    apple = ["org.usir.dev", "org.usir.dev.web"]
    text = CONSTANTS.read_text(encoding="utf-8")
    for app_google, app_apple in ((google[1], apple[1]), ("1-a.apps.googleusercontent.com", "a.b.web")):
        for name, value in (("GOOGLE_WEB_CLIENT_ID", app_google), ("APPLE_SERVICES_ID", app_apple)):
            text, found = re.subn(rf'(?m)^({name}: Final = )".*"$', rf'\1"{value}"', text)
            assert found == 1, name
        (tmp_path / "constants.py").write_text(text, encoding="utf-8")
        auth = _module(tmp_path, tmp_path / "constants.py")["auth"]
        for provider, dev, app in (("google", google, app_google), ("apple", apple, app_apple)):
            ids = auth[provider]["client_ids"]
            assert len(ids) == len(set(ids))
            assert set(ids) == {*dev, app}


@pytest.mark.parametrize("limits", ["loose", "baseline"])
def test_the_servers_can_read_what_they_load(tmp_path: Path, limits: str) -> None:
    assert _module(tmp_path, CONSTANTS, limits)["auth"]["google"]["client_ids"]


def test_the_two_servers_never_swap_addresses() -> None:
    # The end-to-end tests restart both at once. With addresses from the pool, each can
    # come back with the other's, and the directory asks the wrong server for a while.
    pool = _compose()["networks"]["usir-dev"]["ipam"]["config"][0]["ip_range"]
    fixed = [_services()[s]["networks"]["usir-dev"]["ipv4_address"] for s in ("hs1", "hs2")]
    assert len(set(fixed)) == 2
    assert not any(ipaddress.ip_address(a) in ipaddress.ip_network(pool) for a in fixed)


def test_hs3_has_neither_the_module_nor_its_keys() -> None:
    assert _loaded("hs3") == ["/config/hs3.yaml", "/config/limits-loose.yaml"]
    assert "modules" not in _keys("hs3.yaml") | _keys("limits-loose.yaml")
    hs3 = _services()["hs3"]
    mounted = [volume.split(":")[0] for volume in hs3["volumes"]]
    assert mounted == ["./synapse", "hs3-data", "ingress-data"]
    assert "environment" not in hs3, "PYTHONPATH is how hs1 and hs2 find the modules"
    assert "/run/usir" not in hs3["entrypoint"][-1]


def test_hs3_runs_the_images_of_hs1_and_only_when_named() -> None:
    services = _services()
    for service, like in (("hs3", "hs1"), ("hs3-ingress", "hs1-ingress")):
        assert services[service]["image"] == services[like]["image"]
        assert services[service]["profiles"] == ["hs3"]
    assert services["hs3"]["ports"] == ["127.0.0.1:8010:8008"]
    assert "ports" not in services["hs3-ingress"]


def test_env_sh_does_not_forget_what_starts_only_when_named() -> None:
    env_sh = (ROOT / "tools" / "dev" / "env.sh").read_text(encoding="utf-8")
    everything = re.search(r"^compose_all\(\) \{\n(.*?)^\}", env_sh, re.M | re.S)
    assert everything, "env.sh should have compose_all()"
    profiles = {p for service in _services().values() for p in service.get("profiles", [])}
    assert set(re.findall(r"--profile (\S+)", everything.group(1))) == profiles
    for command in ("down", "reset", "ps", "logs"):
        branch = re.search(rf"^  {command}\)\n(.*?)^    ;;", env_sh, re.M | re.S)
        assert branch and re.match(r"\s*compose_all ", branch.group(1)), command
