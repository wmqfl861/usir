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


# ---------------------------------------------------------------------------
# Error codes (contracts/errors/)

ERRORS_OK = """\
version: 1
domain: sample
owner: wp1
prefix: USIR_SAMPLE_
errors:
  - code: USIR_SAMPLE_FIRST
    http: 400
    doc: first
  - code: USIR_SAMPLE_SECOND
    http: 403
    doc: second
    params: [retry_in_ms]
    retry: true
    via: callback
"""

SHARED_TAKES_SAMPLE_CODE = """\
version: 1
domain: shared
owner: wp1
prefix: USIR_
errors:
  - code: USIR_SAMPLE_THIRD
    http: 400
    doc: third
"""

SECOND_FILE_SAME_PREFIX = """\
version: 1
domain: copy
owner: wp1
prefix: USIR_SAMPLE_
errors:
  - code: USIR_SAMPLE_THIRD
    http: 400
    doc: third
"""


def _errors_dir(tmp_path: Path, files: dict[str, str]) -> Path:
    directory = tmp_path / "errors"
    directory.mkdir()
    for name, body in files.items():
        (directory / name).write_text(body)
    return directory


def test_error_codes_load(tmp_path: Path) -> None:
    errors = gen_constants.load_errors(_errors_dir(tmp_path, {"sample.yaml": ERRORS_OK}))
    assert [e.code for e in errors] == ["USIR_SAMPLE_FIRST", "USIR_SAMPLE_SECOND"]
    first, second = errors
    assert (first.http, first.params, first.retry, first.via_callback) == (400, (), False, False)
    assert (second.http, second.params, second.retry, second.via_callback) == (
        403,
        ("retry_in_ms",),
        True,
        True,
    )
    assert (second.domain, second.owner) == ("sample", "wp1")


@pytest.mark.parametrize(
    "files",
    [
        {},
        {"other.yaml": ERRORS_OK},
        {"sample.yaml": ERRORS_OK.replace("version: 1", "version: 2")},
        {"sample.yaml": ERRORS_OK.replace("owner: wp1", "owner: wp11")},
        {"sample.yaml": ERRORS_OK.replace("prefix: USIR_SAMPLE_", "prefix: SAMPLE_")},
        {"sample.yaml": ERRORS_OK.replace("USIR_SAMPLE_FIRST", "USIR_OTHER_FIRST")},
        {"sample.yaml": ERRORS_OK.replace("USIR_SAMPLE_FIRST", "USIR_SAMPLE_first")},
        {"sample.yaml": ERRORS_OK.replace("USIR_SAMPLE_SECOND", "USIR_SAMPLE_FIRST")},
        {"sample.yaml": ERRORS_OK.replace("http: 400", "http: 200")},
        {"sample.yaml": ERRORS_OK.replace("http: 400", "http: true")},
        {"sample.yaml": ERRORS_OK.replace("doc: first", "doc: ''")},
        {"sample.yaml": ERRORS_OK.replace("[retry_in_ms]", "[RetryAfter]")},
        {"sample.yaml": ERRORS_OK.replace("[retry_in_ms]", "[retry_in_ms, retry_in_ms]")},
        {"sample.yaml": ERRORS_OK.replace("retry: true", "retry: later")},
        {"sample.yaml": ERRORS_OK.replace("via: callback", "via: header")},
        {"sample.yaml": ERRORS_OK.replace("http: 403", "http: 429")},
        {"sample.yaml": ERRORS_OK.replace("    doc: first\n", "    doc: first\n    extra: 1\n")},
        {"sample.yaml": ERRORS_OK.replace("errors:\n", "extra: 1\nerrors:\n")},
        {"sample.yaml": ERRORS_OK, "copy.yaml": SECOND_FILE_SAME_PREFIX},
        {"sample.yaml": ERRORS_OK, "shared.yaml": SHARED_TAKES_SAMPLE_CODE},
    ],
)
def test_malformed_error_files_are_rejected(tmp_path: Path, files: dict[str, str]) -> None:
    with pytest.raises(ConstantsError):
        gen_constants.load_errors(_errors_dir(tmp_path, files))


@pytest.mark.parametrize("name", sorted(gen_constants.RESERVED_PARAMS))
def test_parameters_that_ruma_drops_are_refused(tmp_path: Path, name: str) -> None:
    # ruma parses these names as standard fields and drops them for USIR_ codes
    # (contracts/errors/README.md), so the core library would never see them.
    body = ERRORS_OK.replace("[retry_in_ms]", f"[{name}]")
    with pytest.raises(ConstantsError, match="ruma drops"):
        gen_constants.load_errors(_errors_dir(tmp_path, {"sample.yaml": body}))


def test_registered_parameters_avoid_the_names_ruma_drops() -> None:
    errors = gen_constants.load_errors(ROOT / gen_constants.ERRORS_DIR)
    assert all(not set(e.params) & gen_constants.RESERVED_PARAMS for e in errors)
    retrying = [e for e in errors if "retry_in_ms" in e.params]
    assert {"USIR_DM_REQUEST_LIMIT_EXCEEDED", "USIR_SERVICE_UNAVAILABLE"} <= {e.code for e in retrying}


def test_every_language_gets_every_error_code() -> None:
    errors = gen_constants.load_errors(ROOT / gen_constants.ERRORS_DIR)
    outputs = generate(ROOT)
    rust, python, dart, ts = (outputs[p] for p in gen_constants.ERROR_TARGETS)
    for e in errors:
        assert f'pub const {e.code}: &str = "{e.code}";' in rust
        assert f'{e.code}: Final = "{e.code}"' in python
        assert f"'{e.code}'" in dart
        assert f'export const {e.code} = "{e.code}";' in ts
    assert rust.count("    ErrorCodeInfo {") == len(errors)
    assert python.count(": ErrorCodeInfo(") == len(errors)
    # The development login codes the dev module returns are registered.
    assert {"USIR_DEV_BAD_REQUEST", "USIR_DEV_INVALID_LOCALPART"} <= {e.code for e in errors}


def test_generated_python_error_table_is_importable() -> None:
    path = next(p for p in gen_constants.ERROR_TARGETS if p.suffix == ".py")
    namespace: dict[str, object] = {}
    exec(compile(generate(ROOT)[path], str(path), "exec"), namespace)  # noqa: S102
    table = namespace["ERROR_CODES"]
    assert table["USIR_ROOM_NOT_ALLOWED"].via_callback is True
    assert table["USIR_SERVICE_UNAVAILABLE"].retry is True
    assert table["USIR_SERVICE_UNAVAILABLE"].params == ("retry_in_ms",)
