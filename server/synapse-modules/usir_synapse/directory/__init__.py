# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.directory (WP10): the community directory as this server takes part (C6).

- ``listing``: ``GET /_usir/public/v1/listing/{space_id}``, the card and the create
  event that the directory pulls.
- ``asks`` and ``removal``: how this server shows the directory that a submission is its
  own, and what it then hears about a community that the directory's operators removed.
- ``submitter``: tells the directory when a community's listing data changes, and once
  a day for every listed community (``POST /v1/submit``).
- ``answers``: what the directory said about a community, for its owner
  (``GET /_usir/client/v1/directory/communities/{space_id}``) and the operators
  (``GET /_usir/admin/v1/listed_communities``).
- ``forwarder``: ``/_usir/client/v1/directory/categories`` and ``/search`` for the app,
  forwarded without the account and the address; search results leave out what
  ``ctx.policy`` refuses.
- ``client``: the directory's /v1 API, with time and size limits. How asking it goes is
  noted in ``ctx.deliveries``, for ``governance`` to tell the operator.

Configuration, the ``directory`` section of the module config::

    directory:
      url: https://directory.usir.example   # the directory; leave it out for none

Without ``url`` this server takes no part: no listing route (so ``/version`` does not
show the feature ``listing``), no submissions, ``server_info.directory`` is false, the
app's directory routes answer 503 ``USIR_DIRECTORY_UNAVAILABLE`` and the operators' list
is empty. With it, the
``governance`` sub-package must be enabled too: it serves ``/_usir/public/v1/version``,
which the directory asks before it lists a community.

``setup`` returns the ``Directory``; ``UsirModule`` calls its ``start``.

Tables start with ``usir_directory_``; upgrade scripts go in ``migrations/`` (see
``usir_synapse.common.migrations``). Talks to other sub-packages only through ``common``.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any
from urllib.parse import urlsplit

from usir_synapse.common.deliveries import Outbox, Service
from usir_synapse.common.http import TimedHttpSender
from usir_synapse.common.router import Access, Group
from usir_synapse.common.service import HttpSender
from usir_synapse.directory.answers import Answers
from usir_synapse.directory.asks import Asks
from usir_synapse.directory.client import DirectoryClient
from usir_synapse.directory.forwarder import Forwarder
from usir_synapse.directory.listing import ListingEndpoint, Listings, ModuleSpaces, Spaces
from usir_synapse.directory.submitter import SUBMIT_TICK_MS, SubmissionStore, Submitter

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

OWNER = "wp10"
LISTING_ROUTE = "/listing/{space_id}"
CATEGORIES_ROUTE = "/directory/categories"
SEARCH_ROUTE = "/directory/search"
COMMUNITY_ROUTE = "/directory/communities/{space_id}"
LISTED_ROUTE = "/listed_communities"
#: Searches and categories: users wait for them.
REQUEST_TIMEOUT_MS = 10_000
#: The directory pulls before it answers a submission, for up to 15 seconds.
SUBMIT_TIMEOUT_MS = 25_000
#: A page of 20 cards is a few tens of KiB.
MAX_ANSWER_BYTES = 256 * 1024


@dataclass(frozen=True)
class DirectorySettings:
    url: str | None = None


def parse_settings(config: Mapping[str, Any]) -> DirectorySettings:
    unknown = sorted(set(config) - {"url"})
    if unknown:
        raise ValueError(f"usir_synapse.directory has no options {unknown}; it takes: url")
    url = config.get("url")
    if url is None:
        return DirectorySettings()
    try:
        parts = urlsplit(url) if isinstance(url, str) else None
    except ValueError:
        parts = None
    if (
        parts is None
        or parts.scheme not in ("http", "https")
        or not parts.hostname
        or parts.username is not None
        or parts.password is not None
        or parts.query
        or parts.fragment
    ):
        raise ValueError(
            "directory.url must be the directory's base URL, like https://directory.usir.example"
        )
    return DirectorySettings(url.rstrip("/"))


class Directory:
    def __init__(
        self,
        ctx: ModuleContext,
        settings: DirectorySettings,
        *,
        sender: HttpSender | None = None,
        spaces: Spaces | None = None,
    ) -> None:
        if settings.url is not None and "governance" not in ctx.config.subpackages:
            raise ValueError(
                "usir_synapse.directory needs the governance sub-package: it serves"
                " /_usir/public/v1/version, which the directory asks before it lists"
            )
        self.ctx = ctx
        self.settings = settings
        self.listings = Listings(
            ctx.api.server_name, spaces or ModuleSpaces(ctx.api), ctx.rooms, ctx.clock_ms
        )
        self.asks: Asks | None = None
        self.client: DirectoryClient | None = None
        self.submitter: Submitter | None = None
        if settings.url is not None:
            self.asks = Asks(ctx.api, settings.url)
            self.client = DirectoryClient(
                settings.url,
                sender
                or TimedHttpSender(
                    ctx.api, timeout_ms=REQUEST_TIMEOUT_MS, max_bytes=MAX_ANSWER_BYTES
                ),
                sender
                or TimedHttpSender(
                    ctx.api, timeout_ms=SUBMIT_TIMEOUT_MS, max_bytes=MAX_ANSWER_BYTES
                ),
                Outbox(ctx.clock_ms),
            )
            self.submitter = Submitter(
                server_name=ctx.api.server_name,
                listings=self.listings,
                client=self.client,
                asks=self.asks,
                store=SubmissionStore(ctx.api),
                tasks=ctx.tasks,
                clock_ms=ctx.clock_ms,
            )
        self.answers = Answers(
            self.listings,
            self.submitter,
            None if settings.url is None else urlsplit(settings.url).hostname,
        )
        self.forwarder = Forwarder(
            self.client, ctx.limiter, ctx.tasks, ctx.clock_ms, policy=ctx.policy
        )
        if self.client is not None:
            ctx.deliveries.directory = Service(self.client.asked, self.forwarder.refresh)

    @property
    def enabled(self) -> bool:
        return self.client is not None

    def register(self) -> None:
        ctx = self.ctx
        router = ctx.router
        if self.submitter is not None and self.asks is not None:
            endpoint = ListingEndpoint(self.listings, ctx.limiter, self.asks)
            router.add(
                Group.PUBLIC, "GET", LISTING_ROUTE, endpoint, access=Access.NONE, owner=OWNER
            )
            ctx.api.register_third_party_rules_callbacks(on_new_event=self.submitter.on_new_event)
            ctx.hooks.community_dissolved.register(OWNER, self.submitter.changed)
        router.add(
            Group.CLIENT,
            "GET",
            CATEGORIES_ROUTE,
            self.forwarder.categories,
            access=Access.USER,
            owner=OWNER,
        )
        router.add(
            Group.CLIENT,
            "POST",
            SEARCH_ROUTE,
            self.forwarder.search,
            access=Access.USER,
            owner=OWNER,
        )
        router.add(
            Group.CLIENT,
            "GET",
            COMMUNITY_ROUTE,
            self.answers.for_owner,
            access=Access.USER,
            owner=OWNER,
        )
        router.add(
            Group.ADMIN,
            "GET",
            LISTED_ROUTE,
            self.answers.for_operators,
            access=Access.ADMIN,
            owner=OWNER,
        )
        ctx.server_info.provide("directory", lambda: self.enabled, owner=OWNER)

    async def start(self) -> None:
        if self.submitter is not None and self.ctx.tasks.runs_periodic_tasks:
            self.ctx.tasks.every("directory_submit_tick", SUBMIT_TICK_MS, self.submitter.flush)


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> Directory:
    """Read the settings, add the routes, register the callback and the hook."""
    directory = Directory(ctx, parse_settings(config))
    directory.register()
    return directory
