# SPDX-License-Identifier: AGPL-3.0-only
"""Errors with the registered USIR_ codes of contracts/errors/.

Every USIR_ error reaches the client the same way, as contracts/errors/README.md
describes: the USIR_ code is the ``errcode`` and the registered parameters are
top-level fields. Two ways out:

- ``UsirError``: raise it from a /_usir handler, or from ``check_event_allowed`` to
  reject an event a user of this server sends (codes registered ``via: callback``).
  The HTTP status and the allowed parameters come from the registry.
- ``callback_rejection``: return it from the spam checker callbacks
  ``user_may_create_room``, ``user_may_invite``, ``user_may_join_room`` and
  ``check_event_for_spam``. Synapse answers HTTP 403 and puts the fields after its
  own, so the USIR_ code replaces M_FORBIDDEN. ``user_may_send_state_event`` and
  ``check_media_file_for_spam`` drop the fields: reject state events in
  ``check_event_allowed`` instead.

Both rely on Synapse behaviour that is not documented; the integration test pins it
against contracts/testvectors/errors/callback.json.
"""

from __future__ import annotations

import math
from typing import Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import ERROR_CODES, ErrorCodeInfo

#: Parameter of the retry time of USIR_ codes. Not retry_after_ms, which ruma drops
#: for every code except M_LIMIT_EXCEEDED.
RETRY_PARAM = "retry_in_ms"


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
    """An error with a registered code.

    ``UsirError(USIR_AUTH_CODE_INVALID, attempts_left=2)`` answers with the registered
    HTTP status and ``{"errcode": "USIR_AUTH_CODE_INVALID", "error": ..., "attempts_left": 2}``.
    With a ``retry_in_ms`` parameter the response also carries ``Retry-After``. The
    message is for developers only and is logged by Synapse: never put personal data in it.
    """

    def __init__(self, code: str, msg: str | None = None, **params: Any) -> None:
        info = _registered(code)
        _check_params(info, params)
        super().__init__(
            info.http,
            msg or code,
            errcode=code,
            additional_fields=params or None,
            headers=retry_after_header(params.get(RETRY_PARAM)),
        )
        self.params = dict(params)


def retry_after_header(retry_ms: Any) -> dict[str, str] | None:
    """``Retry-After`` in whole seconds, rounded up, for a retry time in milliseconds."""
    if not isinstance(retry_ms, int) or isinstance(retry_ms, bool):
        return None
    return {"Retry-After": str(max(0, math.ceil(retry_ms / 1000)))}


def callback_rejection(code: str, **params: Any) -> tuple[Codes, dict[str, Any]]:
    """What a spam checker callback returns to reject an action with a registered code.

    Synapse raises ``SynapseError(403, <its message>, errcode=M_FORBIDDEN,
    additional_fields=<the dict>)``, and the ``errcode`` in the dict wins.
    """
    info = _registered(code)
    if not info.via_callback:
        raise ValueError(f"{code} is not registered with 'via: callback': raise UsirError instead")
    _check_params(info, params)
    return Codes.FORBIDDEN, {"errcode": code, **params}
