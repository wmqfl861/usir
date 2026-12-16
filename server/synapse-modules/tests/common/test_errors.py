# SPDX-License-Identifier: AGPL-3.0-only
"""Errors carry registered codes, registered parameters and the registered status."""

from __future__ import annotations

import pytest
from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common import error_codes as ec
from usir_synapse.common.errors import (
    CALLBACK_ERRCODE_FIELD,
    UsirError,
    callback_rejection,
    retry_after_header,
)


def test_usir_error_uses_the_registry() -> None:
    e = UsirError(ec.USIR_AUTH_CODE_INVALID, attempts_left=2)
    assert isinstance(e, SynapseError)
    assert e.code == ec.ERROR_CODES[ec.USIR_AUTH_CODE_INVALID].http
    assert e.errcode == "USIR_AUTH_CODE_INVALID"
    assert e.error_dict(None) == {
        "errcode": "USIR_AUTH_CODE_INVALID",
        "error": "USIR_AUTH_CODE_INVALID",
        "attempts_left": 2,
    }
    assert e.headers is None


def test_retry_after_becomes_a_header() -> None:
    e = UsirError(ec.USIR_SERVICE_UNAVAILABLE, "down", retry_after_ms=1500)
    assert e.error_dict(None)["retry_after_ms"] == 1500
    assert e.headers == {"Retry-After": "2"}
    assert retry_after_header(0) == {"Retry-After": "0"}
    assert retry_after_header(None) is None
    assert retry_after_header(True) is None


def test_unregistered_codes_and_parameters_are_bugs() -> None:
    with pytest.raises(ValueError, match="not registered"):
        UsirError("USIR_NOT_A_CODE")
    with pytest.raises(ValueError, match="no parameters"):
        UsirError(ec.USIR_AUTH_CODE_INVALID, secret="x")
    with pytest.raises(ValueError, match="callback"):
        UsirError(ec.USIR_ROOM_NOT_ALLOWED)


def test_callback_rejections() -> None:
    assert callback_rejection(ec.USIR_ROOM_NOT_ALLOWED) == (
        Codes.FORBIDDEN,
        {CALLBACK_ERRCODE_FIELD: "USIR_ROOM_NOT_ALLOWED"},
    )
    errcode, fields = callback_rejection(ec.USIR_DM_REQUEST_LIMIT_EXCEEDED, retry_after_ms=10)
    assert errcode == Codes.LIMIT_EXCEEDED
    assert fields == {
        CALLBACK_ERRCODE_FIELD: "USIR_DM_REQUEST_LIMIT_EXCEEDED",
        "retry_after_ms": 10,
    }
    with pytest.raises(ValueError, match="UsirError"):
        callback_rejection(ec.USIR_AUTH_CODE_INVALID)
    with pytest.raises(ValueError, match="no parameters"):
        callback_rejection(ec.USIR_ROOM_NOT_ALLOWED, reason="x")


@pytest.mark.parametrize("code", sorted(ec.ERROR_CODES))
def test_every_registered_code_can_be_raised(code: str) -> None:
    info = ec.ERROR_CODES[code]
    params = {name: 1 for name in info.params}
    if info.via_callback:
        errcode, fields = callback_rejection(code, **params)
        assert fields[CALLBACK_ERRCODE_FIELD] == code
        assert errcode == (Codes.LIMIT_EXCEEDED if info.retry else Codes.FORBIDDEN)
    else:
        e = UsirError(code, **params)
        assert (e.code, e.errcode) == (info.http, code)
