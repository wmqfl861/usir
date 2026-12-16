# SPDX-License-Identifier: AGPL-3.0-only
"""Errors with the registered USIR_ codes of contracts/errors/.

Two ways out, as contracts/errors/README.md describes:

- ``UsirError`` for the /_usir HTTP APIs: the HTTP status and the allowed parameters
  come from the registry, parameters become top-level fields of the error body.
- ``callback_rejection`` for Synapse callbacks (spam checker and friends), which can
  only answer with a standard Matrix code and always answer HTTP 403: the USIR_ code
  travels in the field ``org.usir.errcode``.
"""

from __future__ import annotations

import math
from typing import Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import ERROR_CODES, ErrorCodeInfo

#: Field that carries the USIR_ code when a Synapse callback rejected a request.
CALLBACK_ERRCODE_FIELD = "org.usir.errcode"


def _registered(code: str) -> ErrorCodeInfo:
    info = ERROR_CODES.get(code)
    if info is None:
        raise ValueError(f"{code} is not registered in contracts/errors/")
    return info


def _check_params(info: ErrorCodeInfo, params: dict[str, Any]) -> None:
    unknown = sorted(set(params) - set(info.params))
    if unknown:
        registered = list(info.params)
        raise ValueError(f"{info.code} has no parameters {unknown}; registered: {registered}")


class UsirError(SynapseError):
    """An error of a /_usir API with a registered code.

    ``UsirError(USIR_AUTH_CODE_INVALID, attempts_left=2)`` answers with the registered
    HTTP status and ``{"errcode": "USIR_AUTH_CODE_INVALID", "error": ..., "attempts_left": 2}``.
    With a ``retry_after_ms`` parameter the response also carries ``Retry-After``, as
    Synapse's own rate limit errors do. The message is for developers only and is logged
    by Synapse: never put personal data in it.
    """

    def __init__(self, code: str, msg: str | None = None, **params: Any) -> None:
        info = _registered(code)
        if info.via_callback:
            raise ValueError(f"{code} is returned by Synapse callbacks: use callback_rejection()")
        _check_params(info, params)
        super().__init__(
            info.http,
            msg or code,
            errcode=code,
            additional_fields=params or None,
            headers=retry_after_header(params.get("retry_after_ms")),
        )
        self.params = dict(params)


def retry_after_header(retry_after_ms: Any) -> dict[str, str] | None:
    """``Retry-After`` in whole seconds, rounded up, for a ``retry_after_ms`` value."""
    if not isinstance(retry_after_ms, int) or isinstance(retry_after_ms, bool):
        return None
    return {"Retry-After": str(max(0, math.ceil(retry_after_ms / 1000)))}


def callback_rejection(code: str, **params: Any) -> tuple[Codes, dict[str, Any]]:
    """What a Synapse callback returns to reject an action with a registered code.

    Synapse turns it into HTTP 403 with ``errcode`` M_FORBIDDEN, or M_LIMIT_EXCEEDED for
    codes registered with ``retry: true``, plus ``org.usir.errcode`` and the parameters.
    """
    info = _registered(code)
    if not info.via_callback:
        raise ValueError(f"{code} is not registered with 'via: callback': raise UsirError instead")
    _check_params(info, params)
    errcode = Codes.LIMIT_EXCEEDED if info.retry else Codes.FORBIDDEN
    return errcode, {CALLBACK_ERRCODE_FIELD: code, **params}
