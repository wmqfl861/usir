# SPDX-License-Identifier: AGPL-3.0-only
"""Every setting that the console lists says in Chinese what it does (ADR 0007, item 9).

The console shows a tunable with the page's own words, ``TUNABLE_LABELS`` of
web/admin/src/strings.ts, or, where it has none, with the ``doc`` that its sub-package
wrote. Whoever adds a tunable either writes that ``doc`` in Chinese or adds a label.
"""

from __future__ import annotations

import re
from pathlib import Path

from usir_synapse import UsirModule
from usir_synapse.auth.admin import config_body
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi

STRINGS = Path(__file__).parents[4] / "web/admin/src/strings.ts"
CHINESE = re.compile(r"[\u4e00-\u9fff]")


def listed() -> dict[str, str]:
    """The tunables of the whole module that ``GET /config`` lists, with their notes."""
    api = FakeModuleApi()
    module = UsirModule(UsirModule.parse_config(None), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    values = config_body(module.ctx.tunables)["values"]
    return {key: entry["description"] for key, entry in values.items()}


def labels() -> dict[str, str]:
    source = STRINGS.read_text(encoding="utf-8")
    block = re.search(r"^export const TUNABLE_LABELS\b[^\n]*= \{\n(.*?)^\};$", source, re.M | re.S)
    assert block is not None
    entries = re.findall(r'^  "([a-z0-9_.]+)":\s+"([^"\n]+)",$', block[1], re.M)
    assert len(entries) == len(re.findall(r'^  "', block[1], re.M)), "a label this cannot read"
    return dict(entries)


def test_the_console_describes_every_setting_in_chinese() -> None:
    texts = {**listed(), **labels()}
    english = sorted(key for key, text in texts.items() if not CHINESE.search(text))
    assert not english, (
        f"{', '.join(english)}: write the doc in Chinese, or a label in web/admin/src/strings.ts"
    )


def test_no_label_is_left_of_a_setting_that_is_gone() -> None:
    assert labels().keys() <= listed().keys()
