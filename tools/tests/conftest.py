# SPDX-License-Identifier: AGPL-3.0-only
import sys
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS / "ci"))
sys.path.insert(0, str(TOOLS))
