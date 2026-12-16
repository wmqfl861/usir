# SPDX-License-Identifier: AGPL-3.0-only
from __future__ import annotations

import pytest

from tests.auth.harness import Server, make_server


@pytest.fixture
def server() -> Server:
    return make_server()
