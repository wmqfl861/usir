# SPDX-License-Identifier: AGPL-3.0-only
"""Synapse's upload callbacks: a declared file must have its declared size, and an
undeclared one falls into the system category.

Synapse asks two things during an upload, and neither question names both the account
and the address:

- ``is_user_allowed_to_upload_media_of_size(user, size)``, before reading the body (no
  address). An account with a declared file of exactly this size still to come is let
  through: the address check follows. Anything else is a system-category upload: at
  most ``media.system_max_file_bytes``, and the account's system uploads of the day
  must stay within ``media.system_daily_bytes``. Refused: 413 ``M_TOO_LARGE``.
- ``check_media_file_for_spam(file, info)``, once the file is stored (the address, no
  account). A claimed address must hold the declared size, else the file is refused
  and deleted (Synapse answers 400 ``M_UNKNOWN`` to every refusal, so the app checks
  sizes before uploading); the claim then counts as uploaded. A file without a claim
  is recorded as a system file, deleted after ``media.system_days``, and refused when
  larger than the system maximum (an upload let through on another declaration's
  size cannot be a larger system file).

Thumbnails, copies of other servers' files and URL previews pass untouched.
"""

from __future__ import annotations

import logging
import os
from collections.abc import Callable
from typing import Any

from synapse.api.errors import Codes
from synapse.module_api import NOT_SPAM

from usir_synapse.media.store import DECLARED, Store

logger = logging.getLogger(__name__)


class Uploads:
    def __init__(
        self,
        store: Store,
        *,
        system_max_file: Callable[[], int],
        system_daily: Callable[[], int],
        day_ms: Callable[[], int],
        clock_ms: Callable[[], int],
    ) -> None:
        self._store = store
        self._system_max_file = system_max_file
        self._system_daily = system_daily
        self._day_ms = day_ms
        self._clock_ms = clock_ms

    async def is_user_allowed_to_upload_media_of_size(self, user_id: str, size: int) -> bool:
        if await self._store.open_claim_of_size(user_id, size):
            return True
        if size > self._system_max_file():
            return False
        day_ms = self._day_ms()
        day_ts = self._clock_ms() // day_ms * day_ms
        allowed = await self._store.add_system_bytes(user_id, day_ts, size, self._system_daily())
        return allowed

    async def check_media_file_for_spam(self, file_wrapper: Any, file_info: Any) -> Any:
        if (
            getattr(file_info, "server_name", None) is not None
            or getattr(file_info, "thumbnail", None) is not None
            or getattr(file_info, "url_cache", False)
        ):
            return NOT_SPAM
        media_id = str(file_info.file_id)
        size = os.path.getsize(file_wrapper.path)
        now = self._clock_ms()
        claim = await self._store.claim_for_media(media_id)
        if claim is not None:
            if claim.state != DECLARED or claim.size != size:
                logger.info("refused an upload that does not match its declaration")
                return Codes.FORBIDDEN
            await self._store.mark_uploaded(claim.claim_id, now)
            return NOT_SPAM
        if size > self._system_max_file():
            logger.info("refused an undeclared upload above the system maximum")
            return Codes.FORBIDDEN
        await self._store.add_system_file(media_id, size, now)
        return NOT_SPAM
