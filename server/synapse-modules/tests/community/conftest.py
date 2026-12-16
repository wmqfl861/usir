# SPDX-License-Identifier: AGPL-3.0-only
"""Lets the community tests import their simulated server, ``wp2_fakes``."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
