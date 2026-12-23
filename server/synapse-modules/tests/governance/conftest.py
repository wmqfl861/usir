# SPDX-License-Identifier: AGPL-3.0-only
"""Lets the governance tests import their shared fakes, ``wp10_report_fakes``, and holds
every answer they get from the module against its contract."""

import sys
from pathlib import Path
from typing import Any

import pytest
from synapse.api.errors import SynapseError

from tests import contracts
from usir_synapse.common.router import Group, Router

sys.path.insert(0, str(Path(__file__).resolve().parent))


@pytest.fixture(autouse=True)
def answers_are_in_the_contracts(monkeypatch: pytest.MonkeyPatch) -> None:
    dispatch = Router.dispatch

    async def checked(self: Router, group: Group, request: Any) -> Any:
        method, path = request.method.decode(), request.path.decode()
        try:
            answer = await dispatch(self, group, request)
        except SynapseError as e:
            contracts.check(method, path, e.code, e.error_dict(None))
            raise
        if answer is not None:
            contracts.check(method, path, *answer)
        return answer

    monkeypatch.setattr(Router, "dispatch", checked)
