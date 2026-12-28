# SPDX-License-Identifier: AGPL-3.0-only
"""tools/ci/doc_links.py finds the links between documents that lead nowhere, and the tests
that documents name and nobody has."""

import subprocess
from pathlib import Path

import pytest

from doc_links import check, check_tests, headings, main, name_of


def write(root: Path, name: str, text: str) -> str:
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return name


def test_what_the_documents_of_the_repository_point_to_is_there() -> None:
    assert main([]) == 0


def test_a_file_that_is_not_there(tmp_path: Path) -> None:
    write(tmp_path, "docs/adr/0027-push-on-android.md", "# 0027\n")
    page = write(
        tmp_path,
        "docs/stores/forms.md",
        "# 表\n\n[在](../adr/0027-push-on-android.md)，[目录](../adr/)，[顶上](/docs/adr/0027-push-on-android.md)\n"
        # What #1229 had.
        "一处对，一处不对：[在](../adr/0027-push-on-android.md)、[不在](../adr/0027-android-push-channels.md)\n",
    )
    assert check([page], tmp_path) == [
        (page, 4, "../adr/0027-android-push-channels.md: there is no such file"),
    ]


def test_a_heading_that_is_not_there(tmp_path: Path) -> None:
    write(tmp_path, "guide.md", "# 指南\n\n## 截图、图标和宣传图\n\n```sh\n# 注释不是标题\n```\n")
    write(tmp_path, "run.sh", "# 截图\n")
    page = write(
        tmp_path,
        "page.md",
        "## 这里\n\n[a](guide.md#截图图标和宣传图) [b](guide.md#截图) [c](#这里) [d](#那里) "
        "[e](guide.md#注释不是标题) [f](guide.md#%E6%8C%87%E5%8D%97) [g](run.sh#L1)\n",
    )
    assert [(line, what.split(":")[0]) for _, line, what in check([page], tmp_path)] == [
        (3, "guide.md#截图"),
        (3, "#那里"),
        (3, "guide.md#注释不是标题"),
    ]


def test_neither_code_nor_a_website_is_looked_at(tmp_path: Path) -> None:
    page = write(
        tmp_path,
        "page.md",
        "写成 `[文字](missing.md)` 或 ``[`x`](missing.md)``，[外面](https://example.org/missing) [信](mailto:a@example.org)\n"
        "\n- 例子：\n\n  ```md\n  [文字](missing.md)\n  ```\n\n~~~\n```\n[文字](missing.md)\n~~~\n\n"
        "[`代码`也能是链接的文字](missing.md)\n",
    )
    assert check([page], tmp_path) == [(page, 14, "missing.md: there is no such file")]


@pytest.mark.parametrize(
    ("heading", "name"),
    [
        ("截图、图标和宣传图", "截图图标和宣传图"),
        ("第 1 步：名字写进仓库", "第-1-步名字写进仓库"),
        ("`usir-admin upgrade` 的用法（第二版）", "usir-admin-upgrade-的用法第二版"),
        ("See [the guide](guide.md) - again", "see-the-guide---again"),
        ("snake_case & more", "snake_case--more"),
    ],
)
def test_the_name_that_github_gives_a_heading(heading: str, name: str) -> None:
    assert name_of(heading) == name


def test_the_same_heading_twice() -> None:
    assert headings("# A\n## 测试\n## 测试 ##\n### 测试\n#没有空格\n") == {"a", "测试", "测试-1", "测试-2"}


def test_a_test_that_is_not_there(tmp_path: Path) -> None:
    subprocess.run(["git", "init", "--quiet", str(tmp_path)], check=True)
    write(tmp_path, "server/tests/auth/test_logins.py", "class TestLogins:\n    def test_a(self): ...\n\ndef test_ab(): ...\n")
    write(tmp_path, "server/tests/dm/test_logins.py", "async def test_b(): ...\n# test_c came before.\n")
    write(tmp_path, "core/src/lib.rs", "mod tests {\n    #[test]\n    fn it_works() {}\n}\n")
    names = [
        "server/tests/auth/test_logins.py::TestLogins::test_a",
        "test_logins.py::test_b",  # One of the two has it.
        "core/src/lib.rs::tests::it_works()",
        "auth/test_logins.py::test_b",
        "test_logins.py::test_c",
        "gins.py::test_a",
        "core/src/main.rs::it_works",
    ]
    text = "".join(f"| R04-01 | `{name}` |\n" for name in names) + "\n```sh\npytest `x.py::test_x`\n```\n"
    # A type is no test, and neither is an address.
    text += "`usir_core::App`、`fe80::/10`、x.py::test_x\n"
    page = write(tmp_path, "docs/trace/04-accounts.md", text)
    past = write(tmp_path, "docs/status/wp1.md", "`x.py::test_x`\n")
    assert check_tests([page, past], tmp_path) == [
        (page, 4, "auth/test_logins.py: the file has no test test_b"),
        (page, 5, "test_logins.py: the file has no test test_c"),
        (page, 6, "gins.py: there is no such file"),
        (page, 7, "core/src/main.rs: there is no such file"),
    ]
