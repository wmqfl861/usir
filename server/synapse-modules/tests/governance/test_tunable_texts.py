# SPDX-License-Identifier: AGPL-3.0-only
"""Every setting that the console lists says what it does, in both languages of the console
(ADR 0007, item 9).

The console shows a tunable with its own words, ``TUNABLE_LABELS`` of
web/admin/src/texts/zh.ts or en.ts, or, where the language has none, with the ``doc`` that
the sub-package wrote. Whoever adds a tunable writes a label for each language that the
``doc`` is not in.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

from usir_synapse import UsirModule
from usir_synapse.auth.admin import config_body
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi

TEXTS = Path(__file__).parents[4] / "web/admin/src/texts"
CHINESE = re.compile(r"[\u4e00-\u9fff]")

in_both_languages = pytest.mark.parametrize("language", ["zh", "en"])


def listed() -> dict[str, str]:
    """The tunables of the whole module that ``GET /config`` lists, with their notes."""
    api = FakeModuleApi()
    module = UsirModule(UsirModule.parse_config(None), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    values = config_body(module.ctx.tunables)["values"]
    return {key: entry["description"] for key, entry in values.items()}


def labels(language: str) -> dict[str, str]:
    source = (TEXTS / f"{language}.ts").read_text(encoding="utf-8")
    block = re.search(r"^export const TUNABLE_LABELS\b[^\n]*= \{\n(.*?)^\};$", source, re.M | re.S)
    assert block is not None
    entries = re.findall(r'^  "([a-z0-9_.]+)":\s+"([^"\n]+)",$', block[1], re.M)
    assert len(entries) == len(re.findall(r'^  "', block[1], re.M)), "a label this cannot read"
    return dict(entries)


@in_both_languages
def test_the_console_describes_every_setting_in_its_language(language: str) -> None:
    texts = {**listed(), **labels(language)}
    chinese = {key for key, text in texts.items() if CHINESE.search(text.replace("U社", ""))}
    wrong = texts.keys() - chinese if language == "zh" else chinese
    assert not wrong, (
        f"{', '.join(sorted(wrong))}: write a label in web/admin/src/texts/{language}.ts"
    )


@in_both_languages
def test_no_label_is_left_of_a_setting_that_is_gone(language: str) -> None:
    assert labels(language).keys() <= listed().keys()
