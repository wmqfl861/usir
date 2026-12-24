# SPDX-License-Identifier: AGPL-3.0-only
"""There is one U社 for every country, on both systems, and that is all it is called."""

import plistlib
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUNNER = ROOT / "app/ios/Runner"

#: How a second edition would be told from this one.
EDITIONS = re.compile(
    r"(海外|国际|国内|大陆|中国)版|(overseas|international|global|mainland|china) (edition|version)",
    re.IGNORECASE,
)


def test_both_systems_show_the_same_name() -> None:
    assert plistlib.loads((RUNNER / "Info.plist").read_bytes())["CFBundleDisplayName"] == "U社"
    languages = list(RUNNER.glob("*.lproj/InfoPlist.strings"))
    assert len(languages) == 2
    for strings in languages:
        assert "CFBundle" not in strings.read_text(encoding="utf-8"), "a name for one language"

    manifest = (ROOT / "app/android/app/src/main/AndroidManifest.xml").read_text(encoding="utf-8")
    assert 'android:label="${label}"' in manifest
    # The app for measurements stands beside the real one on a tester's phone.
    build = (ROOT / "app/android/app/build.gradle.kts").read_text(encoding="utf-8")
    assert 'manifestPlaceholders["label"] = if (measuring) "U社测量" else "U社"' in build


def test_no_text_speaks_of_another_edition() -> None:
    texts = [*ROOT.glob("app/lib/**/*.arb"), *ROOT.glob("web/site/content/**/*.md")]
    texts += [*ROOT.glob("web/site/src/**/*.ts"), *ROOT.glob("web/site/tools/*.ts")]
    assert len(texts) > 50
    for text in texts:
        found = EDITIONS.search(text.read_text(encoding="utf-8"))
        assert found is None, f"{text.relative_to(ROOT)}: {found}"
