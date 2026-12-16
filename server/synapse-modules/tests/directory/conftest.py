# SPDX-License-Identifier: AGPL-3.0-only
"""Lets the directory tests import their fakes, ``wp10_directory_fakes``."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
