# SPDX-License-Identifier: AGPL-3.0-only
"""The directory as the app sees it: /_usir/client/v1/directory/* (C3).

The app never talks to the directory. These routes forward a search, or serve the
categories, from this server's own address and without the account: the directory
learns neither who searches nor from where (contracts/http/client-governance.yaml).

- ``categories``: a copy refreshed every hour, in the background once there is one;
  the last copy is served while the directory is unreachable, 503 only before the first.
- ``search``: the fields of SearchQuery are checked here and forwarded, nothing else.
  Each account may search ``SEARCH_LIMIT``. Cards of communities on servers this
  server blocks or does not interoperate with, and of communities it blocks, are left
  out, as ``ctx.policy`` answers (governance installs it): so a page can hold fewer
  cards than the directory sent, even none, and the app keeps paging while there is a
  ``next_cursor``.
"""

from __future__ import annotations

import logging
import re
from collections.abc import Callable
from typing import Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import USIR_DIRECTORY_UNAVAILABLE
from usir_synapse.common.errors import UsirError
from usir_synapse.common.policy import PolicyDecider
from usir_synapse.common.ratelimit import AddressRateLimiter, Limit, RateLimitedError
from usir_synapse.common.router import Call
from usir_synapse.common.tasks import Tasks
from usir_synapse.directory.client import Answer, DirectoryClient, DirectoryUnavailable
from usir_synapse.directory.listing import CATEGORY_KEY_RE

logger = logging.getLogger(__name__)

CATEGORIES_TTL_MS = 60 * 60 * 1000
#: Without a copy, a failed fetch is not tried again for this long: users get 503 at once.
CATEGORIES_RETRY_MS = 30_000
CATEGORIES_TASK = "directory_categories"
#: A search box sends a request per pause in typing.
SEARCH_LIMIT = Limit(per_second=1.0, burst=20)
#: What the directory answers 429 with, when it says nothing.
DIRECTORY_RETRY_DEFAULT_MS = 10_000

MAX_Q = 100
MAX_TAG = 32
MAX_LANG = 35
MAX_CURSOR = 512
MAX_CATEGORY_NAME = 64
_LANG_RE = re.compile(r"[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*")


def _invalid(message: str) -> SynapseError:
    return SynapseError(400, message, Codes.INVALID_PARAM)


def _unavailable() -> UsirError:
    return UsirError(USIR_DIRECTORY_UNAVAILABLE, "the directory is unavailable")


def parse_query(body: dict[str, Any]) -> dict[str, str]:
    """The SearchQuery fields of the body, checked; unknown fields are dropped.

    Errors never echo what was sent: Synapse logs their messages.
    """
    v = body.get("v")
    if v is None:
        raise SynapseError(400, "v is missing", Codes.MISSING_PARAM)
    if not isinstance(v, int) or isinstance(v, bool) or v < 1:
        raise _invalid("v must be a positive integer")
    query: dict[str, str] = {}
    for name in ("q", "category", "tag", "lang", "cursor"):
        value = body.get(name)
        if value is None:
            continue
        if not isinstance(value, str) or any("\ud800" <= c <= "\udfff" for c in value):
            raise _invalid(f"{name} must be text")
        if value.strip():
            query[name] = value
    if len(query.get("q", "")) > MAX_Q:
        raise _invalid("q is longer than 100 characters")
    if "category" in query and not CATEGORY_KEY_RE.fullmatch(query["category"]):
        raise _invalid("category is not a category key")
    if len(query.get("tag", "")) > MAX_TAG or "\x00" in query.get("tag", ""):
        raise _invalid("tag is longer than 32 characters or holds U+0000")
    if "lang" in query and (len(query["lang"]) > MAX_LANG or not _LANG_RE.fullmatch(query["lang"])):
        raise _invalid("lang is not a language tag")
    if len(query.get("cursor", "")) > MAX_CURSOR:
        raise _invalid("cursor is not valid")
    return query


def _categories_body(body: dict[str, Any]) -> dict[str, Any] | None:
    """The Categories answer, checked, or None when it does not match the contract."""
    version = body.get("version")
    categories = body.get("categories")
    if not isinstance(version, int) or isinstance(version, bool) or version < 1:
        return None
    if not isinstance(categories, list):
        return None
    for entry in categories:
        if not isinstance(entry, dict):
            return None
        key, names = entry.get("key"), entry.get("names")
        if not isinstance(key, str) or not CATEGORY_KEY_RE.fullmatch(key):
            return None
        if not isinstance(names, dict):
            return None
        if not {"zh-Hans", "en"} <= set(names) or not all(
            isinstance(n, str) and len(n) <= MAX_CATEGORY_NAME for n in names.values()
        ):
            return None
    return {"v": 1, "version": version, "categories": categories}


def _search_body(body: dict[str, Any], policy: PolicyDecider) -> dict[str, Any] | None:
    """The SearchResult answer with the cards that name a community this server deals
    with, or None."""
    items = body.get("items")
    cursor = body.get("next_cursor")
    if not isinstance(items, list) or (cursor is not None and not isinstance(cursor, str)):
        return None
    cards = [
        card
        for card in items
        if isinstance(card, dict)
        and isinstance(card.get("server_name"), str)
        and isinstance(card.get("space_id"), str)
        and policy.server_allowed(card["server_name"])
        and not policy.community_blocked(card["space_id"])
    ]
    result: dict[str, Any] = {"v": 1, "items": cards}
    if cursor is not None:
        result["next_cursor"] = cursor
    return result


class Forwarder:
    """``client`` is None when this server has no directory: everything answers 503."""

    def __init__(
        self,
        client: DirectoryClient | None,
        limiter: AddressRateLimiter,
        tasks: Tasks,
        clock_ms: Callable[[], int],
        policy: PolicyDecider,
    ) -> None:
        self._client = client
        self._limiter = limiter
        self._tasks = tasks
        self._clock_ms = clock_ms
        self._policy = policy
        self._categories: dict[str, Any] | None = None
        self._fetched_ms = 0
        self._failed_ms: int | None = None
        self._refreshing = False

    # -- GET /_usir/client/v1/directory/categories ---------------------------------

    async def categories(self, call: Call) -> tuple[int, dict[str, Any]]:
        if self._client is None:
            raise _unavailable()
        now = self._clock_ms()
        if self._categories is None:
            if self._failed_ms is None or now - self._failed_ms >= CATEGORIES_RETRY_MS:
                await self.refresh()
            if self._categories is None:
                raise _unavailable()
        elif now - self._fetched_ms >= CATEGORIES_TTL_MS and not self._refreshing:
            self._refreshing = True
            self._tasks.later(CATEGORIES_TASK, 0, self._background_refresh)
        return 200, self._categories

    async def _background_refresh(self) -> None:
        try:
            await self.refresh()
        finally:
            self._refreshing = False

    async def refresh(self) -> None:
        """Fetches the categories, whether or not there is a copy."""
        if self._client is None:
            return
        try:
            answer = await self._client.categories()
        except DirectoryUnavailable:
            answer = None
        body = _categories_body(answer.body) if answer and answer.status == 200 else None
        now = self._clock_ms()
        if body is None:
            if answer is not None:
                logger.warning("the directory answered categories with %d", answer.status)
            self._failed_ms = now
            if self._categories is not None:
                # Serve the old copy and ask again in CATEGORIES_RETRY_MS, not every time.
                self._fetched_ms = now - CATEGORIES_TTL_MS + CATEGORIES_RETRY_MS
            return
        self._categories = body
        self._fetched_ms = now
        self._failed_ms = None

    # -- POST /_usir/client/v1/directory/search -------------------------------------

    async def search(self, call: Call) -> tuple[int, dict[str, Any]]:
        if call.user_id is None:  # the route needs an access token
            raise SynapseError(401, "access token required", Codes.MISSING_TOKEN)
        query = parse_query(call.json())
        if self._client is None:
            raise _unavailable()
        await self._limiter.check("directory.search", call.user_id, SEARCH_LIMIT)
        try:
            answer = await self._client.search(query)
        except DirectoryUnavailable:
            raise _unavailable() from None
        return 200, self._search_result(answer)

    def _search_result(self, answer: Answer) -> dict[str, Any]:
        if answer.status == 200:
            body = _search_body(answer.body, self._policy)
            if body is not None:
                return body
            logger.warning("the directory answered a search without SearchResult")
            raise _unavailable()
        if answer.status == 400:
            # Everything but the cursor is checked here: the directory did not take it.
            raise _invalid("the directory did not accept the search (cursor)")
        if answer.status == 429:
            raise RateLimitedError(answer.retry_after_ms or DIRECTORY_RETRY_DEFAULT_MS)
        logger.warning("the directory answered a search with %d", answer.status)
        raise _unavailable()
