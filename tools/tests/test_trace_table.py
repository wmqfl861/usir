# SPDX-License-Identifier: AGPL-3.0-only
from pathlib import Path

import pytest

import trace_table
from trace_table import gate_failures, load, split_row

HEAD = """# 04 账号与身份

说明文字。

| 编号 | 需求 | 范围 | 负责 | 测试或验收记录 |
| --- | --- | --- | --- | --- |
"""


def write(tmp_path: Path, rows: str, name: str = "04-accounts.md", head: str = HEAD) -> Path:
    trace_dir = tmp_path / "docs" / "trace"
    trace_dir.mkdir(parents=True, exist_ok=True)
    (trace_dir / "README.md").write_text("# 需求追踪表\n", encoding="utf-8")
    (trace_dir / name).write_text(head + rows, encoding="utf-8")
    return trace_dir


def errors_of(tmp_path: Path, rows: str, **kw: str) -> list[str]:
    trace_dir = write(tmp_path, rows, **kw)
    return load(trace_dir, tmp_path)[1]


def test_the_repository_table_is_valid() -> None:
    rows, errors = load()
    assert errors == []
    assert len(rows) > 300
    assert {r.scope for r in rows} <= set(trace_table.SCOPES)


def test_split_row_handles_escapes() -> None:
    row = r"| R04-01 | a \| b | 首版 | wp1 |  |"
    assert split_row(row) == ["R04-01", "a | b", "首版", "wp1", ""]
    assert split_row(r"| x \\ | y |") == ["x \\", "y"]
    assert split_row("not a row") is None


def test_a_valid_table(tmp_path: Path) -> None:
    (tmp_path / "server").mkdir()
    (tmp_path / "server" / "test_x.py").write_text("", encoding="utf-8")
    rows = (
        "| R04-01 | 常规注册 | 首版 | wp1, wp7 | `server/test_x.py::test_login` |\n"
        "| R04-02 | 说明的一段 | 说明 | - |  |\n"
        "| R04-05 | 后续的功能 | 后续 | - |  |\n"
        "| R04-07 | 待定的事 | 待确认 | wp1 |  |\n"
    )
    trace_dir = write(tmp_path, rows)
    parsed, errors = load(trace_dir, tmp_path)
    assert errors == []
    assert [r.id for r in parsed] == ["R04-01", "R04-02", "R04-05", "R04-07"]
    assert parsed[0].owners == ("wp1", "wp7")
    assert parsed[0].lead == "wp1"


@pytest.mark.parametrize(
    ("row", "message"),
    [
        ("| R4-1 | x | 首版 | wp1 |  |", "bad ID"),
        ("| R05-01 | x | 首版 | wp1 |  |", "belongs in the file of section 05"),
        ("| R04-01 |  | 首版 | wp1 |  |", "no requirement text"),
        ("| R04-01 | x | 首发 | wp1 |  |", "scope"),
        ("| R04-01 | x | 首版 | wp11 |  |", "not wp0 to wp10"),
        ("| R04-01 | x | 首版 | wp1, wp1 |  |", "owner twice"),
        ("| R04-01 | x | 首版 | - |  |", "no owner"),
        ("| R04-01 | x | 说明 | wp1 |  |", "owner must be '-'"),
        ("| R04-01 | x | 说明 | - | `a/b.py` |", "no tests"),
        ("| R04-01 | x | 首版 | wp1 | `missing/test_x.py::t` |", "does not exist"),
        ("| R04-01 | x | 首版 | wp1 |", "cells"),
    ],
)
def test_row_errors(tmp_path: Path, row: str, message: str) -> None:
    errors = errors_of(tmp_path, row + "\n")
    assert any(message in e for e in errors), errors


def test_ids_must_increase_and_be_unique(tmp_path: Path) -> None:
    rows = "".join(f"| {rid} | x | 说明 | - |  |\n" for rid in ("R04-02", "R04-02", "R04-01"))
    errors = errors_of(tmp_path, rows)
    assert sum("is not after the previous row" in e for e in errors) == 2
    assert any("R04-02 appears 2 times" in e for e in errors)


def test_file_name_title_and_header(tmp_path: Path) -> None:
    assert any("file names" in e for e in errors_of(tmp_path, "", name="04-账号.md"))
    bad_title = HEAD.replace("# 04 账号与身份", "# 账号与身份")
    assert any("first line" in e for e in errors_of(tmp_path, "", head=bad_title))
    bad_header = HEAD.replace("| 测试或验收记录 |", "| 测试 |")
    assert any("the header is" in e for e in errors_of(tmp_path, "", head=bad_header))


def test_one_table_per_file(tmp_path: Path) -> None:
    rows = "| R04-01 | x | 说明 | - |  |\n\n| a | b |\n"
    assert any("one table per file" in e for e in errors_of(tmp_path, rows))


def test_gates(tmp_path: Path) -> None:
    rows = (
        "| R04-01 | a | 首版 | wp1 | 计划：登录的集成测试 |\n"
        "| R04-02 | b | 首版 | wp4 |  |\n"
        "| R04-03 | c | 首版 | wp7 | docs/status/wp7.md 的验收记录 |\n"
        "| R04-04 | d | 后续 | wp7 |  |\n"
    )
    parsed, errors = load(write(tmp_path, rows), tmp_path)
    assert errors == []
    assert [r.id for r in gate_failures(parsed, "g1")] == ["R04-02"]
    assert [r.id for r in gate_failures(parsed, "g3")] == ["R04-01", "R04-02"]
