# SPDX-License-Identifier: AGPL-3.0-only
"""Errors carry registered codes, registered parameters and the registered status."""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common import error_codes as ec
from usir_synapse.common.errors import (
    RETRY_PARAM,
    UsirError,
    callback_rejection,
    retry_after_header,
)

CALLBACK_VECTORS = (
    Path(__file__).resolve().parents[4] / "contracts/testvectors/errors/callback.json"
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


def test_the_retry_time_becomes_a_header() -> None:
    assert RETRY_PARAM == "retry_in_ms"
    e = UsirError(ec.USIR_SERVICE_UNAVAILABLE, "down", retry_in_ms=1500)
    assert e.error_dict(None)["retry_in_ms"] == 1500
    assert "retry_after_ms" not in e.error_dict(None)
    assert e.headers == {"Retry-After": "2"}
    assert retry_after_header(0) == {"Retry-After": "0"}
    assert retry_after_header(None) is None
    assert retry_after_header(True) is None


def test_unregistered_codes_and_parameters_are_bugs() -> None:
    with pytest.raises(ValueError, match="not registered"):
        UsirError("USIR_NOT_A_CODE")
    with pytest.raises(ValueError, match="no parameters"):
        UsirError(ec.USIR_AUTH_CODE_INVALID, secret="x")
    with pytest.raises(ValueError, match="no parameters"):
        UsirError(ec.USIR_SERVICE_UNAVAILABLE, retry_after_ms=1)


def test_callback_rejections_put_the_code_into_errcode() -> None:
    assert callback_rejection(ec.USIR_ROOM_NOT_ALLOWED) == (
        Codes.FORBIDDEN,
        {"errcode": "USIR_ROOM_NOT_ALLOWED"},
    )
    errcode, fields = callback_rejection(ec.USIR_DM_REQUEST_LIMIT_EXCEEDED, retry_in_ms=10)
    assert errcode == Codes.FORBIDDEN  # never M_LIMIT_EXCEEDED: the SDK would retry by itself
    assert fields == {"errcode": "USIR_DM_REQUEST_LIMIT_EXCEEDED", "retry_in_ms": 10}
    with pytest.raises(ValueError, match="UsirError"):
        callback_rejection(ec.USIR_AUTH_CODE_INVALID)
    with pytest.raises(ValueError, match="no parameters"):
        callback_rejection(ec.USIR_ROOM_NOT_ALLOWED, reason="x")


def test_check_event_allowed_raises_a_usir_error_with_status_403() -> None:
    e = UsirError(ec.USIR_COMMUNITY_INVALID_STATE, "rejected", event_type="org.usir.community")
    assert (e.code, e.errcode) == (403, "USIR_COMMUNITY_INVALID_STATE")
    assert e.error_dict(None) == {
        "errcode": "USIR_COMMUNITY_INVALID_STATE",
        "error": "rejected",
        "event_type": "org.usir.community",
    }


def _callback_cases() -> list[dict]:
    return json.loads(CALLBACK_VECTORS.read_text(encoding="utf-8"))["cases"]


@pytest.mark.parametrize("case", _callback_cases(), ids=lambda case: case["id"])
def test_the_helpers_produce_what_the_vectors_say(case: dict) -> None:
    # contracts/testvectors/errors/callback.json; the integration test checks Synapse's part.
    expect = case["expect"]
    if "returns" in case["module"]:
        errcode, fields = callback_rejection(expect["errcode"], **expect["params"])
        assert [errcode.value, fields] == case["module"]["returns"]
        merged = {"errcode": errcode.value, "error": case["response"]["error"], **fields}
        assert merged == case["response"]
    else:
        raised = case["module"]["raises"]
        e = UsirError(raised["errcode"], raised["error"], **raised["additional_fields"])
        assert e.code == raised["http"] == case["status"]
        assert e.error_dict(None) == case["response"]


@pytest.mark.parametrize("code", sorted(ec.ERROR_CODES))
def test_every_registered_code_can_be_raised(code: str) -> None:
    info = ec.ERROR_CODES[code]
    params = {name: 1 for name in info.params}
    if info.via_callback:
        errcode, fields = callback_rejection(code, **params)
        assert (errcode, fields["errcode"]) == (Codes.FORBIDDEN, code)
        assert info.http == 403
    e = UsirError(code, **params)
    assert (e.code, e.errcode) == (info.http, code)
