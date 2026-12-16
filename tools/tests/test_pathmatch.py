# SPDX-License-Identifier: AGPL-3.0-only
import pytest

from pathmatch import compile_pattern, matches


@pytest.mark.parametrize(
    ("pattern", "path", "expected"),
    [
        ("**", "README.md", True),
        ("**", "a/b/c.txt", True),
        ("core/", "core/usir-dm/src/lib.rs", True),
        ("core/", "core", False),
        ("core/", "corex/a", False),
        ("core/usir-dm", "core/usir-dm/src/lib.rs", True),
        ("core/usir-dm", "core/usir-dm", True),
        ("core/usir-dm", "core/usir-dmx/lib.rs", False),
        ("docs/status/wp1.md", "docs/status/wp1.md", True),
        ("docs/status/wp1.md", "docs/status/wp10.md", False),
        ("docs/verification/01-*", "docs/verification/01-login.md", True),
        ("docs/verification/01-*", "docs/verification/010-x.md", False),
        ("docs/verification/01-*", "docs/verification/01-x/y.md", False),
        ("app/**/l10n/", "app/lib/features/chat/l10n/zh.arb", True),
        ("app/**/l10n/", "app/l10n/zh.arb", True),
        ("a?c", "abc", True),
        ("a?c", "a/c", False),
        ("/LICENSE", "LICENSE", True),
    ],
)
def test_matches(pattern: str, path: str, expected: bool) -> None:
    assert matches(pattern, path) is expected


@pytest.mark.parametrize("pattern", ["", " core/", "core/ "])
def test_invalid_patterns(pattern: str) -> None:
    with pytest.raises(ValueError):
        compile_pattern(pattern)
