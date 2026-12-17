# SPDX-License-Identifier: AGPL-3.0-only
"""Lets the retention tests use the simulated server of the community tests, ``wp2_fakes``."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "community"))
