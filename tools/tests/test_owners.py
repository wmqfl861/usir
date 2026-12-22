# SPDX-License-Identifier: AGPL-3.0-only
from pathlib import Path

import pytest

from gitdiff import Change, parse_name_status_z
from owners import (
    OwnersError,
    check_changes,
    load_owners,
    parse_owners,
    render_summary,
    wp_from_title,
    wp_of_pull_request,
)

REPO = Path(__file__).resolve().parents[2]
REPO_OWNERS = REPO / "OWNERS.yaml"

SAMPLE = """
version: 1
caretakers:
  wp5: wp0
paths:
  - pattern: "**"
    owner: wp0
  - pattern: core/
    owner: wp3
  - pattern: core/usir-dm/
    owner: wp5
  - pattern: core/Cargo.lock
    owner: shared
"""


def test_last_matching_rule_wins() -> None:
    owners = parse_owners(SAMPLE)
    assert owners.owner_of("README.md") == "wp0"
    assert owners.owner_of("core/usir-store/src/lib.rs") == "wp3"
    assert owners.owner_of("core/usir-dm/src/lib.rs") == "wp5"
    assert owners.owner_of("core/Cargo.lock") == "shared"


def test_caretaker_is_responsible_until_the_owner_starts() -> None:
    owners = parse_owners(SAMPLE)
    assert owners.responsible_for("core/usir-dm/src/lib.rs") == "wp0"
    assert owners.may_change("wp0", "core/usir-dm/src/lib.rs")
    assert owners.may_change("wp5", "core/usir-dm/src/lib.rs")
    assert not owners.may_change("wp3", "core/usir-dm/src/lib.rs")
    assert not owners.may_change("wp0", "core/usir-store/src/lib.rs")


def test_shared_files_may_be_changed_by_anyone() -> None:
    owners = parse_owners(SAMPLE)
    assert all(owners.may_change(f"wp{n}", "core/Cargo.lock") for n in range(11))


CONSUMERS = """
version: 1
paths:
  - pattern: "**"
    owner: wp0
  - pattern: contracts/events/dm/
    owner: wp5
    consumers: [wp1, wp3]
  - pattern: contracts/events/dm/org.usir.dm.nudge.schema.json
    owner: wp5
  - pattern: contracts/events/*/README.md
    owner: wp0
"""


def test_consumers_come_from_the_rule_that_decides_the_owner() -> None:
    owners = parse_owners(CONSUMERS)
    assert owners.consumers_of("contracts/events/dm/org.usir.dm.schema.json") == ("wp1", "wp3")
    # A later rule without consumers does not inherit those of an earlier one.
    assert owners.consumers_of("contracts/events/dm/org.usir.dm.nudge.schema.json") == ()
    assert owners.consumers_of("contracts/events/dm/README.md") == ()
    assert owners.consumers_of("README.md") == ()


@pytest.mark.parametrize(
    "text",
    [
        "version: 2\npaths: [{pattern: '**', owner: wp0}]",
        "version: 1\npaths: []",
        "version: 1\npaths: [{pattern: core/, owner: wp3}]",
        "version: 1\npaths: [{pattern: '**', owner: wp11}]",
        "version: 1\npaths: [{pattern: '**', owner: wp0}, {pattern: '**', owner: wp1}]",
        "version: 1\ncaretakers: {wp1: wp1}\npaths: [{pattern: '**', owner: wp0}]",
        "version: 1\ncaretakers: {wp1: wp2, wp2: wp0}\npaths: [{pattern: '**', owner: wp0}]",
        "version: 1\npaths: [{pattern: '**', owner: wp0, extra: 1}]",
        "version: 1\nextra: 1\npaths: [{pattern: '**', owner: wp0}]",
        "version: 1\npaths: [{pattern: '**', owner: wp0, consumers: wp1}]",
        "version: 1\npaths: [{pattern: '**', owner: wp0, consumers: [wp11]}]",
        "version: 1\npaths: [{pattern: '**', owner: wp0, consumers: [shared]}]",
        "version: 1\npaths: [{pattern: '**', owner: wp0, consumers: [wp1, wp1]}]",
        "version: 1\npaths: [{pattern: '**', owner: wp0, consumers: [wp1, wp0]}]",
    ],
)
def test_invalid_owners_files(text: str) -> None:
    with pytest.raises(OwnersError):
        parse_owners(text)


def test_the_repository_owners_file_is_valid() -> None:
    owners = load_owners(REPO_OWNERS)
    assert owners.owner_of("contracts/events/dm/org.usir.dm.schema.json") == "wp5"
    assert "wp3" in owners.consumers_of("contracts/events/dm/org.usir.dm.schema.json")
    assert owners.owner_of("contracts/errors/dev.yaml") == "wp1"
    assert owners.owner_of("contracts/http/README.md") == "wp0"
    assert owners.owner_of("server/synapse-modules/usir_synapse/common/error_codes.py") == "shared"
    assert owners.owner_of("README.md") == "wp0"
    assert owners.owner_of("core/usir-types/src/constants.rs") == "wp0"
    assert owners.owner_of("core/usir-types/src/lib.rs") == "wp3"
    assert owners.owner_of("server/synapse-modules/usir_synapse/media/x.py") == "wp2"
    assert owners.owner_of("server/synapse-modules/usir_synapse/auth/x.py") == "wp1"
    assert owners.owner_of("server/deploy/dev/compose.yaml") == "wp0"
    assert owners.owner_of("server/deploy/selfhost/compose.yaml") == "wp1"
    assert owners.owner_of("docs/status/wp10.md") == "wp10"
    assert owners.owner_of("docs/status/wp1.md") == "wp1"
    assert owners.owner_of("docs/verification/16-p2p-matrix.md") == "wp5"
    assert owners.owner_of(".github/workflows/ci.yml") == "wp0"
    assert owners.owner_of("contracts/CHANGELOG.md") == "shared"


def test_an_interface_object_its_mock_and_their_tests_have_one_owner() -> None:
    owners = load_owners(REPO_OWNERS)
    objects = sorted(path.stem for path in (REPO / "core/usir-ffi/src/api").glob("*.rs"))
    assert {"chats", "community", "security"} <= set(objects)
    for name in objects:
        found = {
            path: owners.owner_of(path)
            for path in (
                f"core/usir-ffi/src/api/{name}.rs",
                f"app/lib/core_api/mock/mock_{name}.dart",
                f"app/test/mock_core/mock_{name}_test.dart",
                f"app/test/mock_core/mock_{name}_more_test.dart",
                f"app/test/host_core/{name}_test.dart",
            )
        }
        assert len(set(found.values())) == 1, found
    for path in ("mock_core/shell_test.dart", "mock_core/goldens/x.png", "host_core/shell_test.dart"):
        assert owners.owner_of(f"app/test/{path}") == "wp7"


@pytest.mark.parametrize(
    ("title", "wp"),
    [
        ("feat(wp5): 送达确认的汇总帧", "wp5"),
        ("fix(wp10)!: 修正目录分页", "wp10"),
        ("chore(wp0): 仓库骨架", "wp0"),
    ],
)
def test_wp_from_title(title: str, wp: str) -> None:
    assert wp_from_title(title) == wp


@pytest.mark.parametrize(
    "title",
    ["送达确认", "feat: 送达确认", "feat(core): x", "feat(wp11): x", "feature(wp1): x", "feat(wp1):x"],
)
def test_titles_without_a_work_package_are_rejected(title: str) -> None:
    with pytest.raises(OwnersError):
        wp_from_title(title)


def test_branch_must_agree_with_the_title() -> None:
    assert wp_of_pull_request("feat(wp5): x", "wp5/ack") == "wp5"
    assert wp_of_pull_request("feat(wp5): x", "claude/project-thread-abc") == "wp5"
    with pytest.raises(OwnersError):
        wp_of_pull_request("feat(wp5): x", "wp3/ack")


def test_check_flags_foreign_files_and_respects_the_label() -> None:
    owners = parse_owners(SAMPLE)
    changes = [
        Change("M", "core/usir-store/src/lib.rs"),
        Change("R", "core/usir-dm/new.rs", "core/usir-store/old.rs"),
        Change("M", "core/Cargo.lock"),
    ]
    result = check_changes(owners, "wp5", changes, frozenset())
    assert result.foreign == {"wp3": ["core/usir-store/src/lib.rs", "core/usir-store/old.rs"]}
    assert not result.ok
    assert "cross-wp" in render_summary(result, "test")
    labelled = check_changes(owners, "wp5", changes, frozenset({"cross-wp"}))
    assert labelled.ok


def test_check_passes_for_own_files() -> None:
    owners = parse_owners(SAMPLE)
    result = check_changes(owners, "wp3", [Change("A", "core/usir-store/src/a.rs")], frozenset())
    assert result.ok and not result.foreign


def test_parse_name_status_z() -> None:
    out = "M\0a.txt\0R087\0old.txt\0new.txt\0D\0gone.txt\0A\0文档.md\0"
    assert parse_name_status_z(out) == [
        Change("M", "a.txt"),
        Change("R", "new.txt", "old.txt"),
        Change("D", "gone.txt"),
        Change("A", "文档.md"),
    ]
    assert Change("R", "new.txt", "old.txt").paths == ("old.txt", "new.txt")
