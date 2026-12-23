# SPDX-License-Identifier: AGPL-3.0-only
from pathlib import Path

from adr_numbers import index_differences, main, read_records


def record(folder: Path, name: str, number: str, title: str = "标题", status: str = "提议") -> None:
    (folder / name).write_text(f"# {number} {title}\n\n- 状态：{status}\n- 日期：2026-12-23\n", encoding="utf-8")


def test_the_records_of_the_repository_have_numbers_of_their_own() -> None:
    assert main([]) == 0


def test_a_number_is_taken_once(tmp_path: Path) -> None:
    record(tmp_path, "0014-local-archive.md", "0014")
    record(tmp_path, "0015-app-ui-foundation.md", "0015")
    assert read_records(tmp_path)[1] == []
    # What two pull requests did at the same time (#560 and #593).
    record(tmp_path, "0015-key-rotation.md", "0015")
    (error,) = read_records(tmp_path)[1]
    assert error.startswith("0015 is taken more than once (0015-app-ui-foundation.md, 0015-key-rotation.md)")


def test_the_name_and_the_heading_go_with_the_number(tmp_path: Path) -> None:
    (tmp_path / "README.md").write_text("# 架构决定记录\n", encoding="utf-8")
    (tmp_path / "0000-template.md").write_text("# NNNN 标题\n", encoding="utf-8")
    # Some records start with the SPDX line.
    (tmp_path / "0001-first.md").write_text(
        "<!-- SPDX-License-Identifier: AGPL-3.0-only -->\n\n# 0001 第一份\n\n- 状态：已采纳\n", encoding="utf-8"
    )
    records, errors = read_records(tmp_path)
    assert [(r.number, r.title, r.status) for r in records] == [("0001", "第一份", "已采纳")]
    assert errors == []

    # Renamed, and the heading forgotten.
    record(tmp_path, "0017-renamed.md", "0015")
    record(tmp_path, "18-short.md", "18")
    (tmp_path / "0019-empty.md").write_text("", encoding="utf-8")
    assert [e.split(":")[0] for e in read_records(tmp_path)[1]] == ["0017-renamed.md", "0019-empty.md", "18-short.md"]


def test_the_index_is_compared_with_the_records(tmp_path: Path) -> None:
    record(tmp_path, "0001-first.md", "0001", "第一份", "已采纳（“影响”里的一处改由 [0002](0002-second.md) 决定）")
    record(tmp_path, "0002-second.md", "0002", "第二份：甲 | 乙")
    records, errors = read_records(tmp_path)
    assert errors == []
    head = "| 编号 | 标题 | 状态 |\n| --- | --- | --- |\n"
    first = "| [0001](0001-first.md) | 第一份 | 已采纳 |\n"
    second = "| [0002](0002-second.md) | 第二份：甲 | 乙 | 提议 |\n"
    reserved = "| 0003 | 第三份（wp3） | 占号 |\n"
    assert index_differences(records, head + first + second + reserved) == []

    assert index_differences(records, head + first + reserved) == ["0002-second.md has no row"]
    assert index_differences(records, head + second + first) == ["the rows are not in the order of their numbers"]
    assert index_differences(records, head + first + second + second) == ["0002 has two rows"]
    assert index_differences(records, head + first.replace("已采纳", "提议") + second) == [
        "0001: the status is '提议', in the record '已采纳'"
    ]
    # A record that is merged still has the row of its reserved number.
    assert [d.split(" is ")[0] for d in index_differences(records, head + first + "| 0002 | 第二份 | 占号 |\n")] == [
        "0002: the link",
        "0002: the title",
        "0002: the status",
    ]
    assert index_differences(records, head + first + second + "| [0003](0003-gone.md) | 没有了 | 提议 |\n") == [
        "0003: there is no such record, and it is not 占号"
    ]
