# SPDX-License-Identifier: AGPL-3.0-only
"""tools/ci/doc_tables.py finds the rows of tables that GitHub does not show in full."""

from pathlib import Path

import pytest

from doc_tables import cells, check, main

HEAD = "| 威胁 | 缓解 |\n| --- | :---: |\n"


def found(tmp_path: Path, text: str) -> list[tuple[int, str]]:
    (tmp_path / "page.md").write_text(text, encoding="utf-8")
    return [(line, what.split(";")[0]) for _, line, what in check(["page.md"], tmp_path)]


def test_the_tables_of_the_repository_are_shown_in_full() -> None:
    assert main([]) == 0


def test_a_row_after_an_empty_line(tmp_path: Path) -> None:
    # What #1253 had.
    text = f"{HEAD}| T31 | 有 |\n\n| T32 | 没有 |\n| T33 | 没有 |\n\n## 剩余风险\n"
    assert found(tmp_path, text) == [(5, "this row is in no table")]


def test_a_table_needs_its_head(tmp_path: Path) -> None:
    assert found(tmp_path, "| 威胁 | 缓解 |\n| T1 | 有 |\n") == [(1, "this row is in no table")]
    assert found(tmp_path, "| 威胁 | 缓解 |\n| --- |\n| T1 | 有 |\n") == [(1, "this row is in no table")]
    assert found(tmp_path, f"上面一段。\n{HEAD}| T1 | 有 |\n\n- 单子里的：\n\n  | 甲 | 乙 |\n  | --- | --- |\n") == []


@pytest.mark.parametrize(
    ("row", "count"),
    [
        ("| a | b |", 2),
        ("| a | b", 2),
        ("| | |", 2),
        # What contracts/CHANGELOG.md had: a bar divides cells in code as well.
        ("| `config get|set` | b |", 3),
        (r"| `config get\|set` | b |", 2),
        # Here the first backslash escapes the second one, and not the bar.
        (r"| a\\| b |", 2),
    ],
)
def test_a_bar_divides_cells_unless_it_is_escaped(row: str, count: int) -> None:
    assert cells(row) == count


def test_a_row_with_more_cells_than_the_table_has(tmp_path: Path) -> None:
    text = f"{HEAD}| `get|set` | 有 |\n| 少一格 |\n"
    assert found(tmp_path, text) == [(3, "the last 1 cell(s) are not shown")]


def test_code_is_not_looked_at(tmp_path: Path) -> None:
    assert found(tmp_path, f"```\n| 不是表格\n```\n\n{HEAD}| T1 | 有 |\n```\n| 也不是\n```\n") == []
