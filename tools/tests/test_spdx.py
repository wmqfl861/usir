# SPDX-License-Identifier: AGPL-3.0-only
from pathlib import Path

from spdx import check, identifier_of, needs_identifier


def test_identifier_is_found_in_the_header() -> None:
    assert identifier_of("#!/bin/sh\n# SPDX-License-Identifier: AGPL-3.0-only\n") == "AGPL-3.0-only"
    assert identifier_of("// SPDX-License-Identifier: MPL-2.0\n") == "MPL-2.0"
    assert identifier_of("/* SPDX-License-Identifier: MIT OR Apache-2.0 */") == "MIT OR Apache-2.0"
    assert identifier_of("\n" * 20 + "# SPDX-License-Identifier: AGPL-3.0-only") is None


def test_only_source_files_need_an_identifier() -> None:
    assert needs_identifier("core/a.rs")
    assert needs_identifier("server/deploy/dev/synapse/log.config")
    assert not needs_identifier("README.md")
    assert not needs_identifier("contracts/events/x.schema.json")


def test_check(tmp_path: Path) -> None:
    (tmp_path / "ok.py").write_text("# SPDX-License-Identifier: AGPL-3.0-only\n")
    (tmp_path / "missing.rs").write_text("fn main() {}\n")
    (tmp_path / "other.ts").write_text("// SPDX-License-Identifier: MIT\n")
    (tmp_path / "notes.md").write_text("no header\n")
    missing, other = check(["ok.py", "missing.rs", "other.ts", "notes.md", "deleted.py"], tmp_path)
    assert missing == ["missing.rs"]
    assert other == [("other.ts", "MIT")]


def test_every_tracked_source_file_has_an_identifier() -> None:
    import subprocess

    root = Path(__file__).resolve().parents[2]
    files = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()
    missing, _ = check(files, root)
    assert missing == []
