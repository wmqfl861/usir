# SPDX-License-Identifier: AGPL-3.0-only
"""The directory's /v1 API as this server calls it (contracts/http/directory.yaml).

Requests carry only what the contract names: for a submission the server name, the space
ID and the secret that shows whose it is (``asks``), the fields of SearchQuery for a
search. Never an account, never the address of a user, never a token.
"""

from __future__ import annotations

import json
import logging
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.deliveries import CONNECT, MESSAGE, Outbox
from usir_synapse.common.service import HttpSender

logger = logging.getLogger(__name__)

SUBMIT_PATH = "/v1/submit"
SEARCH_PATH = "/v1/search"
CATEGORIES_PATH = "/v1/categories"
_JSON_HEADERS = {"Content-Type": "application/json"}
#: What the contract has it answer: whatever else comes, with a fault of its own for one, or
#: from somebody else who answers in its place, is none of the directory.
_STATUSES = frozenset({200, 202, 400, 403, 413, 429})


class DirectoryUnavailable(Exception):
    """No usable answer: unreachable, too slow, too large, or not a JSON object."""


@dataclass(frozen=True)
class Answer:
    status: int
    #: The body as a JSON object; empty when it was not one.
    body: dict[str, Any]

    @property
    def errcode(self) -> str | None:
        value = self.body.get("errcode")
        return value if isinstance(value, str) else None

    @property
    def retry_after_ms(self) -> int | None:
        value = self.body.get("retry_after_ms")
        if isinstance(value, int) and not isinstance(value, bool) and value >= 0:
            return value
        return None


class DirectoryClient:
    """``sender`` for searches and categories, ``submit_sender`` for submissions, which
    wait for the directory's pull and so need a longer time limit. ``asked``: where what
    becomes of each request is noted down."""

    def __init__(
        self, base_url: str, sender: HttpSender, submit_sender: HttpSender, asked: Outbox
    ) -> None:
        self.base_url = base_url.rstrip("/")
        self.asked = asked
        self._sender = sender
        self._submit_sender = submit_sender

    async def submit(self, server_name: str, space_id: str, ask: str) -> Answer:
        body = {"v": 1, "server_name": server_name, "space_id": space_id, "ask": ask}
        return await self._call(self._submit_sender, "POST", SUBMIT_PATH, body)

    async def search(self, query: dict[str, Any]) -> Answer:
        return await self._call(self._sender, "POST", SEARCH_PATH, {"v": 1, **query})

    async def categories(self) -> Answer:
        return await self._call(self._sender, "GET", CATEGORIES_PATH, None)

    async def _call(
        self, sender: HttpSender, method: str, path: str, body: dict[str, Any] | None
    ) -> Answer:
        data = None if body is None else json.dumps(body, ensure_ascii=False).encode()
        headers = _JSON_HEADERS if data is not None else {}
        try:
            response = await sender.send(method, self.base_url + path, dict(headers), data)
        except Exception as e:
            # Twisted's connection errors name the host and address: type only.
            logger.warning("directory %s %s failed: %s", method, path, type(e).__name__)
            self.asked.failed(CONNECT, type(e).__name__)
            raise DirectoryUnavailable(type(e).__name__) from None
        parsed = _json_object(response.body)
        if parsed is not None and response.code in _STATUSES:
            self.asked.taken()
        else:
            self.asked.failed(MESSAGE, f"HTTP {response.code}")
        if response.code < 300 and parsed is None:
            logger.warning("directory %s %s answered %d without JSON", method, path, response.code)
            raise DirectoryUnavailable("not JSON")
        return Answer(response.code, parsed or {})


def _json_object(raw: bytes) -> dict[str, Any] | None:
    try:
        value = json.loads(raw.decode("utf-8"), parse_constant=_no_constants)
    except (UnicodeDecodeError, ValueError, RecursionError):
        return None
    return value if isinstance(value, dict) else None


def _no_constants(name: str) -> Any:
    raise ValueError(f"{name} is not JSON")


def clamp_retry_ms(value: int | None, *, default_ms: int, max_ms: int) -> int:
    """A retry time the directory asked for, kept between one second and ``max_ms``."""
    if value is None:
        return default_ms
    return max(1000, min(value, max_ms))
