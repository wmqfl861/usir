# SPDX-License-Identifier: AGPL-3.0-only
"""Lets the governance tests import their shared fakes, ``wp10_report_fakes``."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
