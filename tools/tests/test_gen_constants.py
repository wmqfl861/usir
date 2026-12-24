# SPDX-License-Identifier: AGPL-3.0-only
import shutil
from pathlib import Path

import pytest

import gen_constants
from gen_constants import Constant, ConstantsError, generate, load, render_dart, render_rust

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
        assert f" {gen_constants._camel(c.name)} =" in dart
        assert f"export const {c.name.upper()}" in ts
    for text in outputs.values():
        assert "SPDX-License-Identifier: AGPL-3.0-only" in text.splitlines()[0]
        assert "@generated" in text.splitlines()[1]


def test_xcode_and_swift_get_only_what_the_app_uses_there() -> None:
    values = {c.name: c.value for c in load(ROOT / gen_constants.SOURCE)}
    outputs = generate(ROOT)
    xcode = outputs[Path("app/ios/Flutter/Constants.xcconfig")]
    swift = outputs[Path("app/rust_builder/ios/Core/Constants.swift")]
    assert [line for line in xcode.splitlines() if "=" in line] == [
        f"WEBSITE_DOMAIN = {values['website_domain']}",
        f"APP_ID = {values['app_id']}",
    ]
    assert [line.strip() for line in swift.splitlines() if "=" in line] == [f'static let appId = "{values["app_id"]}"']


def test_values_reach_the_output() -> None:
    outputs = generate(ROOT)
    assert 'pub const NAMESPACE: &str = "org.usir";' in outputs[next(iter(gen_constants.TARGETS))]


def test_long_values_in_rust_are_broken_like_rustfmt_does() -> None:
    rust = render_rust(
        [
            Constant(name="short", value="a", doc="Fits."),
            Constant(name="long", value="b" * 100, doc="Longer than a line."),
            Constant(name="few", value=("c" * 33, "d" * 33), doc="72 columns between the brackets."),
            Constant(name="many", value=("e" * 34, "f" * 33), doc="One more."),
        ]
    )
    assert 'pub const SHORT: &str = "a";\n' in rust
    assert f'pub const LONG: &str =\n    "{"b" * 100}";\n' in rust
    assert f'pub const FEW: &[&str] = &["{"c" * 33}", "{"d" * 33}"];\n' in rust
    assert f'pub const MANY: &[&str] = &[\n    "{"e" * 34}",\n    "{"f" * 33}",\n];\n' in rust


def test_long_values_in_dart_are_broken_like_its_formatter_does() -> None:
    dart = render_dart(
        [
            Constant(name="a_full_line", value="b" * 43, doc="80 columns."),
            Constant(name="a_long_line", value="c" * 44, doc="One more."),
            Constant(name="few", value=("d" * 14, "e" * 15), doc="80 columns."),
            Constant(name="many", value=("f" * 14, "g" * 15), doc="One more."),
        ]
    )
    assert f"  static const String aFullLine = '{'b' * 43}';\n" in dart
    assert f"  static const String aLongLine =\n      '{'c' * 44}';\n" in dart
    assert f"  static const List<String> few = <String>['{'d' * 14}', '{'e' * 15}'];\n" in dart
    assert f"  static const List<String> many = <String>[\n    '{'f' * 14}',\n    '{'g' * 15}',\n  ];\n" in dart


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
        "version: 1\nconstants: [{name: a, value: b, doc: c, placeholder: 1}]",
        "version: 1\nconstants: [{name: a, value: b, doc: c, extra: d}]",
    ],
)
def test_malformed_sources_are_rejected(tmp_path: Path, body: str) -> None:
    (tmp_path / "contracts").mkdir()
    (tmp_path / "contracts" / "constants.yaml").write_text(body)
    with pytest.raises(ConstantsError):
        generate(tmp_path)


def test_nothing_is_released_with_a_placeholder(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    (tmp_path / "contracts").mkdir()
    source = tmp_path / "contracts" / "constants.yaml"
    source.write_text(
        "version: 1\nconstants: [{name: a, value: b, doc: C.}, {name: d, value: e, doc: F., placeholder: true}]"
    )
    assert [c.doc for c in load(source)] == ["C.", "F. A placeholder."]
    assert gen_constants.main(["--root", str(tmp_path), "--release"]) == 1
    assert capsys.readouterr().err == "still a placeholder: d\n"
    source.write_text("version: 1\nconstants: [{name: a, value: b, doc: C., placeholder: false}]")
    assert gen_constants.main(["--root", str(tmp_path), "--release"]) == 0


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
