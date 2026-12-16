# SPDX-License-Identifier: AGPL-3.0-only
import shutil
from pathlib import Path

import pytest

import gen_constants
from gen_constants import ConstantsError, generate, load

ROOT = Path(__file__).resolve().parents[2]


def test_generated_files_are_up_to_date() -> None:
    assert gen_constants.main(["--check"]) == 0


def test_every_language_gets_every_constant() -> None:
    constants = load(ROOT / gen_constants.SOURCE)
    outputs = generate(ROOT)
    rust, python, dart, ts = (outputs[p] for p in gen_constants.TARGETS)
    for c in constants:
        assert f"pub const {c.name.upper()}" in rust
        assert f"{c.name.upper()}: Final" in python
        assert f" {gen_constants._camel(c.name)} = " in dart
        assert f"export const {c.name.upper()}" in ts
    for text in outputs.values():
        assert "SPDX-License-Identifier: AGPL-3.0-only" in text.splitlines()[0]
        assert "@generated" in text.splitlines()[1]


def test_values_reach_the_output() -> None:
    outputs = generate(ROOT)
    assert 'pub const NAMESPACE: &str = "org.usir";' in outputs[next(iter(gen_constants.TARGETS))]


@pytest.mark.parametrize(
    "body",
    [
        "version: 2\nconstants: [{name: a, value: b, doc: c}]",
        "version: 1\nconstants: []",
        "version: 1\nconstants: [{name: BadName, value: b, doc: c}]",
        "version: 1\nconstants: [{name: a, value: 'has\"quote', doc: c}]",
        "version: 1\nconstants: [{name: a, value: b, doc: c}, {name: a, value: d, doc: e}]",
        "version: 1\nconstants: [{name: a, value: [], doc: c}]",
        "version: 1\nconstants: [{name: a, value: b}]",
        "version: 1\nconstants: [{name: a, value: 3, doc: c}]",
    ],
)
def test_malformed_sources_are_rejected(tmp_path: Path, body: str) -> None:
    (tmp_path / "contracts").mkdir()
    (tmp_path / "contracts" / "constants.yaml").write_text(body)
    with pytest.raises(ConstantsError):
        generate(tmp_path)


def test_check_detects_stale_files(tmp_path: Path) -> None:
    shutil.copytree(ROOT / "contracts", tmp_path / "contracts")
    assert gen_constants.main(["--root", str(tmp_path), "--check"]) == 1
    assert gen_constants.main(["--root", str(tmp_path)]) == 0
    assert gen_constants.main(["--root", str(tmp_path), "--check"]) == 0
