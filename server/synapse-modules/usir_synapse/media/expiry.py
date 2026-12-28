# SPDX-License-Identifier: AGPL-3.0-only
"""What makes a file go, checked every ``media.expiry_interval_s``.

- A claim not confirmed within ``media.claim_ttl_s`` of its declaration expires; its
  file, if it arrived, is deleted and the quota is free again.
- A file in a chat channel goes when the channel's messages from the time of its
  upload are purged here: upload time plus the channel's retention on this server (the
  days its ``m.room.retention`` states, tightened to ``community.retention_max_days``,
  the same rule as ``retention.policy``), or when the channel is deleted here with all
  its messages. A DM file goes after ``retention.dm_days``. Group files, the files of
  announcements and pictures (of a community, of a member there, of a profile) do not
  expire.
- A system-category file goes ``media.system_days`` after its upload.
- A file goes when the message it was sent with is deleted, at once or, when that went
  unnoticed, with one of the next runs (``deletions``).
- The picture of a profile goes within a day once the profile shows another one, or none.
  The app gives it up at once itself (``release``), but a new phone may not know of it.
- The pictures of a deleted account, in its profile and in single communities, count as
  not confirmed from then on, and go like those of the first point.
- Every claim of a community that was dissolved is released as soon as this server knows
  (the ``community_dissolved`` hook: ``community`` for one of this server, ``retention``
  for another server's), and so is every claim of one that this server no longer holds:
  what that missed. A community that this server's users merely left keeps its files, as
  group files stay until the community deletes them; Synapse then keeps the copy of the
  space without its state.

Days are days of ``retention.day_ms``, which only tests shorten. Files are deleted
through the local admin API; one this server no longer has counts as deleted.
"""

from __future__ import annotations

import logging
from collections.abc import Callable, Iterable, Mapping
from dataclasses import dataclass
from typing import Any, Protocol

from usir_synapse.common.rooms import RoomKind, RoomKinds
from usir_synapse.common.service import AdminApiError
from usir_synapse.media import store as st

logger = logging.getLogger(__name__)

DAY_MS = 86_400_000
BATCH = 200
#: Profiles that one run looks at, each about once a day.
PROFILES = 1000
#: Instead of the days that a channel states: it is gone.
GONE = 0
CREATE = "m.room.create"
RETENTION = "m.room.retention"


class _Api(Protocol):
    server_name: str

    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> Mapping[tuple[str, str], Any]: ...

    async def get_profile_for_user(self, localpart: str) -> Any: ...


class _Admin(Protocol):
    async def delete_media(self, server_name: str, media_id: str) -> None: ...

    async def room_members(self, room_id: str) -> list[str]: ...


@dataclass(frozen=True)
class Periods:
    claim_ttl_ms: int
    day_ms: int
    dm_days: int
    community_default_days: int
    community_max_days: int
    system_days: int


@dataclass
class ExpiryStats:
    unconfirmed: int = 0
    expired: int = 0
    system: int = 0
    released: int = 0
    #: Files of messages whose deletion went unnoticed until this run.
    deleted: int = 0
    #: Pictures that their profile no longer shows.
    replaced: int = 0


def stated_days(state: Mapping[tuple[str, str], Any]) -> int | None:
    """Days a channel's ``m.room.retention`` states, if its creator wrote it."""
    create = state.get((CREATE, ""))
    event = state.get((RETENTION, ""))
    if create is None or event is None or event.sender != create.sender:
        return None
    lifetime = event.content.get("max_lifetime")
    if isinstance(lifetime, bool) or not isinstance(lifetime, int) or lifetime < DAY_MS:
        return None
    return lifetime // DAY_MS


class Expiry:
    def __init__(
        self,
        api: _Api,
        admin: _Admin,
        store: st.Store,
        kinds: RoomKinds,
        *,
        periods: Callable[[], Periods],
        clock_ms: Callable[[], int],
    ) -> None:
        self._api = api
        self._admin = admin
        self._store = store
        self._kinds = kinds
        self._periods = periods
        self._clock_ms = clock_ms

    async def delete_file(self, claim: st.Claim) -> None:
        """Release a claim: its file goes if it arrived under the claim, then the claim."""
        if claim.state != st.DECLARED:
            await self._delete_media(claim.media_id)
        await self._store.delete_claim(claim.claim_id)

    async def _delete_media(self, media_id: str) -> None:
        try:
            await self._admin.delete_media(self._api.server_name, media_id)
        except AdminApiError as e:
            if e.code != 404:
                raise

    async def run(self) -> ExpiryStats:
        stats = ExpiryStats()
        periods = self._periods()
        now = self._clock_ms()
        await self._unconfirmed(now - periods.claim_ttl_ms, stats)
        await self._by_retention(now, periods, stats)
        await self._system(now - periods.system_days * periods.day_ms, stats)
        await self._replaced_pictures(now - periods.day_ms, stats)
        await self._gone_communities(stats)
        await self._store.forget_system_days(now - 2 * periods.day_ms)
        return stats

    async def _unconfirmed(self, declared_before: int, stats: ExpiryStats) -> None:
        while claims := await self._store.unconfirmed_before(declared_before, BATCH):
            for claim in claims:
                await self.delete_file(claim)
                stats.unconfirmed += 1
            if len(claims) < BATCH:
                return

    async def _by_retention(self, now: int, periods: Periods, stats: ExpiryStats) -> None:
        stated: dict[str, int | None] = {}
        after = ""
        while claims := await self._store.uploaded_in((st.CHAT, st.DM), after, BATCH):
            for claim in claims:
                keep = await self._keep_ms(claim, periods, stated)
                uploaded = claim.uploaded_ts if claim.uploaded_ts is not None else claim.declared_ts
                if keep is not None and uploaded + keep <= now:
                    await self.delete_file(claim)
                    stats.expired += 1
            after = claims[-1].claim_id
            if len(claims) < BATCH:
                return

    async def _keep_ms(
        self, claim: st.Claim, periods: Periods, stated: dict[str, int | None]
    ) -> int | None:
        if claim.category == st.DM:
            return periods.dm_days * periods.day_ms
        room_id = claim.channel_room_id
        if room_id is None:
            return None
        if room_id not in stated:
            state = await self._api.get_room_state(room_id, [(CREATE, ""), (RETENTION, "")])
            here = (CREATE, "") in state or await self._stored(room_id)
            stated[room_id] = stated_days(state) if here else GONE
        days = stated[room_id]
        if days == GONE:
            return 0
        wanted = days if days is not None else periods.community_default_days
        return max(1, min(wanted, periods.community_max_days)) * periods.day_ms

    async def _system(self, uploaded_before: int, stats: ExpiryStats) -> None:
        while media_ids := await self._store.system_files_before(uploaded_before, BATCH):
            for media_id in media_ids:
                await self._delete_media(media_id)
                await self._store.delete_system_file(media_id)
                stats.system += 1
            if len(media_ids) < BATCH:
                return

    async def _replaced_pictures(self, checked_before: int, stats: ExpiryStats) -> None:
        due = await self._store.checked_before(checked_before, PROFILES, of_profiles=True)
        for claim in due:
            if await self._is_replaced(claim):
                await self.delete_file(claim)
                stats.replaced += 1
            else:
                await self._store.mark_checked(claim.claim_id, self._clock_ms())

    async def _is_replaced(self, claim: st.Claim) -> bool:
        """Whether the profile shows no picture, or another one that stays."""
        localpart = claim.user_id[1:].split(":", 1)[0]
        shown = (await self._api.get_profile_for_user(localpart)).avatar_url
        here = f"mxc://{self._api.server_name}/"
        if shown is None or not shown.startswith(here):
            return True
        # While the other one is not confirmed the app may still have to go back to this one
        # (docs/adr/0038-files-of-messages.md, point 18), also when it has expired already.
        other = await self._store.claim_for_media(shown.removeprefix(here))
        return (
            other is not None and other.state == st.CONFIRMED and other.claim_id != claim.claim_id
        )

    async def _gone_communities(self, stats: ExpiryStats) -> None:
        for space_id in await self._store.spaces():
            if not await self._holds(space_id):
                await self.release_community(space_id, stats)

    async def _holds(self, space_id: str) -> bool:
        """Whether this server still holds the community's space."""
        # What is known about other servers' rooms is kept a while: the state first.
        if (CREATE, "") in await self._api.get_room_state(space_id, [(CREATE, "")]):
            return (await self._kinds.classify(space_id, remote=True)).kind is RoomKind.SPACE
        return await self._stored(space_id)

    async def _stored(self, room_id: str) -> bool:
        """Whether a room without state here is a copy that no user of this server is in any
        more; otherwise it is deleted."""
        try:
            await self._admin.room_members(room_id)
        except AdminApiError as e:
            if e.code == 404:
                return False
            raise
        return True

    async def release_community(self, space_id: str, stats: ExpiryStats | None = None) -> int:
        """Release every claim of a community; returns how many."""
        released = 0
        while claims := await self._store.claims_in(space_id, "", BATCH):
            for claim in claims:
                await self.delete_file(claim)
                released += 1
            if len(claims) < BATCH:
                break
        if stats is not None:
            stats.released += released
        return released
