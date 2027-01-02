# SPDX-License-Identifier: AGPL-3.0-only
"""People do things at random in the communities of a real server, and everything has to be as
they decided. The same people every time; ``wp2_people`` tells how to run others, for longer.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from wp2_people import STORY, live

pytestmark = pytest.mark.integration


def test_everything_is_as_people_decided(tmp_path: Path) -> None:
    try:
        live(tmp_path, seed=8, steps=60)
    finally:
        print((tmp_path / STORY).read_text(encoding="utf-8"))  # shown when it fails
