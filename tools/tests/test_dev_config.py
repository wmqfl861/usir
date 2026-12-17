# SPDX-License-Identifier: AGPL-3.0-only
"""The dev homeservers run the configuration baseline.

compose.yaml loads baseline.yaml first and common.yaml, limits-<mode>.yaml and
hs<N>.yaml after it. A later file replaces whole top-level keys, so a key that
one of them shares with baseline.yaml drops every baseline setting under it.
Only the loose rate limits replace the baseline's on purpose.
"""

from pathlib import Path

import yaml

DEV = Path(__file__).resolve().parents[2] / "server" / "deploy" / "dev"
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
