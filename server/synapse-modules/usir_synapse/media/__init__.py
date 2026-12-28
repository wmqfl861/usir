# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.media (WP2): file claims, quotas and expiry. Never decrypts anything.

The server cannot tell which community or message an encrypted file belongs to, so the
app declares it before uploading and the module counts the declarations.

- ``claims``: ``/_usir/client/v1/media/{declare,confirm,release,usage,list}``, and the
  operator's list of a community's files, ``/_usir/admin/v1/communities/{id}/media``.
- ``uploads``: Synapse's upload callbacks: declared sizes, the system category.
- ``deletions``: a file goes when the message it was sent with is deleted.
- ``expiry``: unconfirmed claims, files that go with their messages, system files, the
  pictures of deleted accounts, and the claims of communities this server no longer holds.
- ``store``: the tables (``migrations/``, prefix ``usir_media_``).

``setup`` returns the ``Media``; ``UsirModule`` calls its ``start``.
"""

from __future__ import annotations

import logging
from collections.abc import Mapping
from typing import TYPE_CHECKING, Any

from usir_synapse.common.router import Access, Group
from usir_synapse.common.tunables import TunableError
from usir_synapse.media.claims import Claims, Limits
from usir_synapse.media.deletions import Deletions
from usir_synapse.media.expiry import DAY_MS, Expiry, ExpiryStats, Periods
from usir_synapse.media.store import Store
from usir_synapse.media.uploads import Uploads

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

OWNER = "wp2"
MB = 1024 * 1024
GB = 1024 * MB
#: The periodic task looks this often whether the expiry check is due.
TICK_MS = 5_000
EXPIRY_TASK = "media_expiry"
#: Used when the package that owns the tunable is not enabled.
FALLBACKS = {
    "retention.day_ms": DAY_MS,
    "retention.dm_days": 3,
    "community.retention_default_days": 90,
    "community.retention_max_days": 365,
}


class Media:
    def __init__(self, ctx: ModuleContext) -> None:
        self.ctx = ctx
        t = ctx.tunables
        t.define(
            "media.max_file_bytes",
            100 * MB,
            doc="Largest declared file, in bytes; at most Synapse's max_upload_size counts.",
            minimum=1,
            maximum=10 * GB,
        )
        t.define(
            "media.community_bytes",
            2 * GB,
            doc="File space of one community on this server: its members here, in bytes.",
            minimum=0,
            maximum=10_000 * GB,
        )
        t.define(
            "media.member_bytes",
            500 * MB,
            doc="Files one member may hold in one community, in bytes.",
            minimum=0,
            maximum=10_000 * GB,
        )
        t.define(
            "media.account_bytes",
            5 * GB,
            doc="Files one account may hold on this server, in bytes.",
            minimum=0,
            maximum=10_000 * GB,
        )
        t.define(
            "media.claim_ttl_s",
            86400,
            doc="A claim not confirmed within this many seconds expires and its file goes.",
            minimum=5,
            maximum=7 * 86400,
        )
        t.define(
            "media.system_max_file_bytes",
            20 * MB,
            doc="Largest upload without a declaration (the system category), in bytes.",
            minimum=0,
            maximum=10 * GB,
        )
        t.define(
            "media.system_daily_bytes",
            GB,
            doc="Uploads without a declaration one account may make per day, in bytes.",
            minimum=0,
            maximum=10_000 * GB,
        )
        t.define(
            "media.system_days",
            30,
            doc="Days after which an upload without a declaration is deleted.",
            minimum=1,
            maximum=3650,
            lowering_deletes=True,
        )
        t.define(
            "media.expiry_interval_s",
            600,
            doc="How often expired claims and files are deleted, in seconds.",
            minimum=5,
            maximum=86400,
        )
        self.store = Store(ctx.api)
        self.expiry = Expiry(
            ctx.api, ctx.admin, self.store, ctx.rooms, periods=self.periods, clock_ms=ctx.clock_ms
        )
        self.claims = Claims(
            ctx.api,
            ctx.admin,
            self.store,
            ctx.rooms,
            ctx.usage,
            limits=self.limits,
            clock_ms=ctx.clock_ms,
            delete_file=self.expiry.delete_file,
        )
        self.deletions = Deletions(
            ctx.admin,
            self.store,
            delete_file=self.expiry.delete_file,
            later=ctx.tasks.later,
            clock_ms=ctx.clock_ms,
        )
        self.uploads = Uploads(
            self.store,
            system_max_file=lambda: int(t.get("media.system_max_file_bytes")),
            system_daily=lambda: int(t.get("media.system_daily_bytes")),
            day_ms=lambda: self._other("retention.day_ms"),
            clock_ms=ctx.clock_ms,
        )
        #: What Synapse itself takes at most. Unit tests have no homeserver.
        hs = getattr(ctx.api, "_hs", None)
        self._max_upload: int | None = None if hs is None else hs.config.media.max_upload_size
        self._last_run_ms: int | None = None
        self.last_run: ExpiryStats | None = None

    def _other(self, key: str) -> int:
        """A tunable of another sub-package, or its default when that one is off."""
        try:
            return int(self.ctx.tunables.get(key))
        except TunableError:
            return FALLBACKS[key]

    def limits(self) -> Limits:
        t = self.ctx.tunables
        max_file = int(t.get("media.max_file_bytes"))
        return Limits(
            max_file=max_file if self._max_upload is None else min(max_file, self._max_upload),
            community=int(t.get("media.community_bytes")),
            member=int(t.get("media.member_bytes")),
            account=int(t.get("media.account_bytes")),
            claim_ttl_ms=int(t.get("media.claim_ttl_s")) * 1000,
        )

    def periods(self) -> Periods:
        t = self.ctx.tunables
        longest = self._other("community.retention_max_days")
        return Periods(
            claim_ttl_ms=int(t.get("media.claim_ttl_s")) * 1000,
            day_ms=self._other("retention.day_ms"),
            dm_days=self._other("retention.dm_days"),
            community_default_days=min(self._other("community.retention_default_days"), longest),
            community_max_days=longest,
            system_days=int(t.get("media.system_days")),
        )

    def server_limits(self) -> dict[str, int]:
        """What server_info says: client-community.yaml, x-usir-server-info."""
        return {"max_file_bytes": self.limits().max_file}

    def register(self) -> None:
        ctx = self.ctx
        routes = (
            ("POST", "/media/declare", self.claims.declare),
            ("POST", "/media/confirm", self.claims.confirm),
            ("POST", "/media/release", self.claims.release),
            ("GET", "/media/usage", self.claims.usage),
            ("GET", "/media/list", self.claims.list),
        )
        for method, path, handler in routes:
            ctx.router.add(Group.CLIENT, method, path, handler, access=Access.USER, owner=OWNER)
        # In admin-governance.yaml (WP10's), answered here: the claims are this package's.
        ctx.router.add(
            Group.ADMIN,
            "GET",
            "/communities/{space_id}/media",
            self.claims.operator_list,
            access=Access.ADMIN,
            owner=OWNER,
        )
        ctx.api.register_media_repository_callbacks(
            is_user_allowed_to_upload_media_of_size=self.uploads.is_user_allowed_to_upload_media_of_size
        )
        ctx.api.register_spam_checker_callbacks(
            check_media_file_for_spam=self.uploads.check_media_file_for_spam
        )
        ctx.api.register_third_party_rules_callbacks(
            on_new_event=self.deletions.on_new_event,
            on_user_deactivation_status_changed=self.on_user_deactivation_status_changed,
        )
        ctx.server_info.provide("limits", self.server_limits, owner=OWNER)
        ctx.hooks.account_deactivated.register(OWNER, self.account_deactivated)
        ctx.hooks.community_dissolved.register(OWNER, self.community_dissolved)
        ctx.hooks.media_deleted.register(OWNER, self.media_deleted)

    async def start(self) -> None:
        if self.ctx.tasks.runs_periodic_tasks:
            self.ctx.tasks.every(EXPIRY_TASK, TICK_MS, self.tick)

    async def tick(self) -> None:
        interval_ms = int(self.ctx.tunables.get("media.expiry_interval_s")) * 1000
        last = self._last_run_ms
        if last is None or self.ctx.clock_ms() - last >= interval_ms:
            await self.run()

    async def run(self) -> ExpiryStats:
        self._last_run_ms = self.ctx.clock_ms()
        stats = await self.expiry.run()
        stats.deleted = await self.deletions.sweep(self.ctx.clock_ms() - self.periods().day_ms)
        self.last_run = stats
        if stats != ExpiryStats():
            logger.info(
                "media expiry: %d unconfirmed claims, %d files with their messages, %d system"
                " files, %d claims of communities no longer here, %d files of messages deleted"
                " before, %d pictures that their profile no longer shows",
                stats.unconfirmed,
                stats.expired,
                stats.system,
                stats.released,
                stats.deleted,
                stats.replaced,
            )
        return stats

    async def on_user_deactivation_status_changed(
        self, user_id: str, deactivated: bool, by_admin: bool
    ) -> None:
        """Synapse's callback, when the owner deletes the account and when the operator does."""
        if deactivated:
            await self.account_deactivated(user_id)

    async def account_deactivated(self, user_id: str) -> None:
        """An account is gone: its pictures count as not confirmed from then on, so that the
        next runs delete them like an upload that was given up, within a day. The files it
        sent stay with their messages. ``auth`` says so once more for a deletion that a stop
        interrupted."""
        pictures = await self.store.unconfirm_pictures(user_id)
        if pictures:
            logger.info("the %d pictures of a deleted account go within a day", pictures)

    async def media_deleted(self, server_name: str, media_id: str) -> None:
        """Governance deleted a file of this server: its claim goes and the quota is free."""
        if server_name == self.ctx.api.server_name and await self.store.forget_media(media_id):
            logger.info("released the claim of a file deleted by governance")

    async def community_dissolved(self, space_id: str) -> None:
        """A community was dissolved, here or on its own server: its files on this server
        go and the quota is free. Told of the same one again, it finds nothing left."""
        released = await self.expiry.release_community(space_id)
        if released:
            logger.info("released %d claims of a dissolved community", released)


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> Media:
    """Define tunables, add the routes, register the upload callbacks and the hook."""
    if config:
        raise ValueError(f"usir_synapse.media takes no options yet: {sorted(config)}")
    media = Media(ctx)
    media.register()
    return media
