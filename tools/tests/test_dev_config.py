# SPDX-License-Identifier: AGPL-3.0-only
"""The dev homeservers run the configuration baseline and get their module keys.

compose.yaml loads baseline.yaml first and common.yaml, limits-<mode>.yaml and
hs<N>.yaml after it. A later file replaces whole top-level keys, so a key that
one of them shares with baseline.yaml drops every baseline setting under it.
Only the loose rate limits replace the baseline's on purpose.

tools/dev/env.sh makes the keys of the U社 module in .local/<key>_hs<N>; each one
is mounted into both Synapse containers, installed under /data/usir/ by their
entrypoint and named there by common.yaml.
"""

import re
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
DEV = ROOT / "server" / "deploy" / "dev"
LATER = ["common.yaml", "limits-loose.yaml", "limits-baseline.yaml", "hs1.yaml", "hs2.yaml"]
LOOSE_LIMITS = {"rc_invites", "rc_joins", "rc_joins_per_room", "rc_login", "rc_message"}


def _keys(name: str) -> set[str]:
    return set(yaml.safe_load((DEV / "synapse" / name).read_text(encoding="utf-8")) or {})


def test_the_baseline_is_loaded_first() -> None:
    compose = (DEV / "compose.yaml").read_text(encoding="utf-8")
    loaded = [line.split()[-1] for line in compose.splitlines() if "--config-path" in line]
    assert loaded == [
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
