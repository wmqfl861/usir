# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.community (WP2): communities.

A community is a Matrix space and its channel rooms, all created by the service
account. The space is the only source of truth: owners and admins change members
there with the Matrix rules and write the desired settings as ``org.usir.*`` state
events (C4, contracts/events/community/); the reconciler of the community's server
keeps every channel's members, power levels and settings in line. Never reads
message content.

- ``events``: the C4 community events and their parsing.
- ``rules``: which desired-state events take effect (both layers).
- ``plan``: the target state of every room, computed without I/O.
- ``reconciler``: the passes that reach it; ``store``: the tables it keeps.
- ``callbacks``: layer 1 in ``check_event_allowed``, triggers in ``on_new_event``.
- ``merges``: what was decided stays in effect when an event comes that follows older ones.
- ``applications``: tells an applicant whose application was refused, or whose
  community was dissolved while it waited, with a to-device message.
- ``knocks``: what an applicant answered is erased once the application is over.
- ``joins``: how many members a community takes and how many communities an account is in.
- ``crossings``: an invitation and the invited user's own join do not cross.
- ``introductions``: the server of a newcomer hears what was written while they came in.
- ``departures``: who is out of another server's community leaves its channels as well.
- ``removals``, ``reminders``: the server of a removed member can make sense of the
  removal, and is told again when it does not know of it. The others can make sense of it
  that the last user of this server left.
- ``recovery``, ``catch_up``: what this server lost of its communities by going back to a backup
  comes back from the other servers in them.
- ``held_back``: a message goes out as soon as it is its turn.
- ``new_names``: a new name or picture brings nobody back who left meanwhile.
- ``together``: the users of this server come into a new channel many at a time.
- ``restricted_joins``: the service account stands for whoever joins a channel, and a join
  takes no longer the more members the channel has.
- ``http``: ``POST /_usir/client/v1/communities``.
- ``preview``: the preview for a link or QR code, ``GET /_usir/client/v1/communities/preview``,
  and ``GET /_usir/public/v1/join_info/{space_id}``, which other servers fetch from it.
- ``reachability``: whether this server reached another one recently,
  ``GET /_usir/client/v1/servers/{server_name}/reachability``.

``setup`` returns the ``Community``; ``UsirModule`` calls its ``start``.

Tables start with ``usir_community_``; upgrade scripts go in ``migrations/``.
"""

from __future__ import annotations

import logging
from collections.abc import Mapping
from functools import partial
from typing import TYPE_CHECKING, Any

from usir_synapse.common.devices import recheck_devices
from usir_synapse.common.error_codes import USIR_AUTH_OWNS_COMMUNITIES
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Access, Group
from usir_synapse.common.tunables import TunableError
from usir_synapse.community import (
    crossings,
    held_back,
    new_names,
    reminders,
    removals,
    restricted_joins,
)
from usir_synapse.community import events as ev
from usir_synapse.community.applications import ApplicationNotices
from usir_synapse.community.callbacks import Callbacks
from usir_synapse.community.departures import Departures
from usir_synapse.community.http import CreateCommunity
from usir_synapse.community.introductions import Introductions
from usir_synapse.community.joins import JoinLimits
from usir_synapse.community.knocks import Knocks
from usir_synapse.community.matrix import ModuleRooms
from usir_synapse.community.preview import (
    JoinInfoEndpoint,
    PreviewEndpoint,
    Previews,
    synapse_fetchers,
)
from usir_synapse.community.reachability import ReachabilityEndpoint, synapse_probe
from usir_synapse.community.reconciler import Reconciler, Scope
from usir_synapse.community.recovery import Recovery
from usir_synapse.community.remote import RemoteRooms
from usir_synapse.community.rules import Limits, desired_from_state
from usir_synapse.community.store import Store

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

OWNER = "wp2"
#: The periodic full pass checks every this often whether one is due.
FULL_PASS_TICK_MS = 60_000
#: A look at every community keeps Synapse from its users, and what it reads takes the place of
#: what Synapse has in memory for them. So with those that have no unfinished work it pauses
#: after each, for so many times as long as that one took: after a start, when all phones
#: connect again, at most half of the time goes into it, and later a twentieth. A server with
#: few communities does not notice; one with thousands looks at each less often than
#: ``community.full_pass_interval_s`` says.
START_PAUSE = 1
PERIODIC_PAUSE = 19
#: Never longer than this: a pass that took long mostly waited for something.
MAX_PAUSE_MS = 10_000
#: How long the rooms of channels stay once they are over, for the phones that are
#: syncing. The servers of the members delete theirs at about the same time (``retention``).
ENDED_CHANNEL_MS = 600_000
#: How often rooms to delete are looked for.
ENDED_TICK_MS = 60_000

_KINDS = {"chat": RoomKind.CHAT, "announcement": RoomKind.ANNOUNCEMENT, "files": RoomKind.FILES}


class Community:
    """The community package of one homeserver, wired to the module context."""

    def __init__(self, ctx: ModuleContext) -> None:
        self.ctx = ctx
        t = ctx.tunables
        t.define(
            "community.max_owned",
            10,
            doc=(
                "Communities an account may own (not counting dissolved ones). New accounts of"
                " the key identity get the low tier of it."
            ),
            minimum=0,
            maximum=1000,
        )
        t.define(
            "community.max_joined",
            200,
            doc=(
                "Communities an account may be in, on this server and on others. New accounts"
                " of the key identity get the low tier of it."
            ),
            minimum=1,
            maximum=10_000,
        )
        t.define(
            "community.max_members",
            5000,
            doc="Members of a community of this server; lowering it removes nobody.",
            minimum=1,
            maximum=100_000,
        )
        t.define(
            "community.max_channels",
            30,
            doc="Channels of a community, announcements and group files included.",
            minimum=3,
            maximum=100,
        )
        t.define(
            "community.max_muted",
            200,
            doc=(
                "Members of a community who may be muted at the same time. Every channel lists"
                " them in one event, which every phone gets again at each change; an event of"
                " 64 KiB, the most there can be, has room for about 900."
            ),
            minimum=1,
            maximum=1000,
        )
        t.define(
            "community.retention_default_days",
            90,
            doc="Retention of chat channel messages of a new community, in days.",
            minimum=1,
            maximum=3650,
            # Channels that do not state their retention yet go by it.
            lowering_deletes=True,
        )
        t.define(
            "community.retention_min_days",
            7,
            doc="Shortest retention an owner may set for chat channel messages, in days.",
            minimum=1,
            maximum=3650,
        )
        t.define(
            "community.retention_max_days",
            365,
            doc="Longest retention an owner may set for chat channel messages, in days.",
            minimum=1,
            maximum=3650,
            lowering_deletes=True,
        )
        t.define(
            "community.dissolved_days",
            7,
            doc=(
                "How long the space of a dissolved community stays on this server, in days,"
                " as does this server's copy of another server's. By then everyone is out of"
                " it and the channels with their messages and files are gone, but a phone that"
                " was off meanwhile only learns of the dissolution from a space that is still"
                " here when it syncs again. 0: no longer than the channels."
            ),
            minimum=0,
            maximum=3650,
        )
        t.define(
            "community.check_other_servers",
            True,
            doc=(
                "Whether this server's users' writes into communities of other servers are"
                " checked here as well (layer 1). Off emulates a server without these checks;"
                " the community's own server still ignores invalid writes (layer 2)."
            ),
        )
        t.define(
            "community.full_pass_interval_s",
            1800,
            doc=(
                "How often the reconciler checks every community in full, in seconds. With"
                " thousands of communities a round takes longer than that, and the next one"
                " follows it."
            ),
            minimum=60,
            maximum=86400,
        )
        self.store = Store(ctx.api)
        self.rooms = ModuleRooms(ctx.api)
        self.remote = RemoteRooms(ctx.api, ctx.api.server_name, ctx.clock_ms)
        self.under_way = crossings.JoinsUnderWay(ctx.clock_ms)
        self.applications = ApplicationNotices(
            self.rooms,
            ctx.admin.event,
            service_user_id=ctx.service.user_id,
            server_allowed=ctx.policy.server_allowed,
            joining=self.under_way.wait_ms,
            later=ctx.tasks.later,
        )
        self.knocks = Knocks(self.rooms, self.store, service_user_id=ctx.service.user_id)
        self.departures = Departures(
            self.rooms, self.remote.classify, clock_ms=ctx.clock_ms, later=ctx.tasks.later
        )
        self.joins = JoinLimits(
            self.rooms,
            self.store,
            ctx.usage,
            ctx.admin.event,
            service_user_id=ctx.service.user_id,
            max_members=self.max_members,
            max_joined=lambda: int(t.get("community.max_joined")),
            later=ctx.tasks.later,
            recheck=lambda space_id, user_id: self.reconciler.schedule(
                space_id, Scope(members={user_id})
            ),
            left_elsewhere=self.departures.out,
        )
        self.recovery = Recovery(
            getattr(ctx.api, "_hs", None),
            self.store,
            ctx.service.user_id,
            started=ctx.gate.wait,
            space_of=lambda room_id: self.reconciler.space_of(room_id),
            rooms_with=self.rooms_with,
            server_allowed=ctx.policy.server_allowed,
            clock_ms=ctx.clock_ms,
            later=ctx.tasks.later,
            came_back=lambda space_id, channels: self.reconciler.came_back(space_id, channels),
        )
        self.reconciler = Reconciler(
            self.rooms,
            self.store,
            service_user_id=ctx.service.user_id,
            clock_ms=ctx.clock_ms,
            limits=self.limits,
            later=ctx.tasks.later,
            sleep=ctx.api.sleep,
            on_dissolved=ctx.hooks.community_dissolved,
            on_applicant_removed=self.applications.dissolved,
            on_members=self.joins.sync,
            joining=self.under_way.wait_ms,
            recovery=self.recovery,
            knocks=self.knocks,
        )
        introductions = Introductions(
            self.rooms, self.under_way, service_user_id=ctx.service.user_id, later=ctx.tasks.later
        )
        #: The accounts with a community being created, and the number of the request.
        creating: dict[str, str | None] = {}
        self.callbacks = Callbacks(
            self.reconciler,
            self.store,
            self.applications,
            self.knocks,
            self.joins,
            service_user_id=ctx.service.user_id,
            server_name=ctx.api.server_name,
            is_mine=self.rooms.is_mine,
            limits=self.limits,
            clock_ms=ctx.clock_ms,
            creating=creating,
            classify=self.remote.classify,
            recheck_devices=partial(recheck_devices, ctx.api),
            check_other_servers=lambda: bool(t.get("community.check_other_servers")),
            joined=introductions.joined,
        )
        self.create = CreateCommunity(
            creating=creating,
            rooms=self.rooms,
            store=self.store,
            reconciler=self.reconciler,
            joins=self.joins,
            usage=ctx.usage,
            service_user_id=ctx.service.user_id,
            clock_ms=ctx.clock_ms,
            max_owned=lambda: int(t.get("community.max_owned")),
            limits=self.limits,
            default_retention_days=lambda: self.retention_days()[0],
        )
        self.previews = Previews(self.rooms, self.store, self.max_members)
        self.join_info = JoinInfoEndpoint(self.previews, ctx.limiter)
        self.preview = PreviewEndpoint(
            self.previews, ctx.policy, ctx.limiter, ctx.api.server_name, *synapse_fetchers(ctx.api)
        )
        self.reachability = ReachabilityEndpoint(
            synapse_probe(ctx.api), ctx.policy, ctx.limiter, ctx.api.server_name, ctx.clock_ms
        )
        self._last_full_pass_ms: int | None = None
        #: Channel room ID -> (kind, key) of this server's channels; neither changes.
        self._channels: dict[str, tuple[str, str]] = {}

    def retention_days(self) -> tuple[int, int, int]:
        """(default, shortest, longest) retention of chat channels, in days.

        Tunables are set one at a time: a range set the wrong way round counts as the
        shortest value alone, and a default outside the range moves to its nearest end.
        """
        t = self.ctx.tunables
        shortest = int(t.get("community.retention_min_days"))
        longest = max(shortest, int(t.get("community.retention_max_days")))
        default = min(max(int(t.get("community.retention_default_days")), shortest), longest)
        return default, shortest, longest

    def limits(self) -> Limits:
        _, shortest, longest = self.retention_days()
        return Limits(
            max_channels=int(self.ctx.tunables.get("community.max_channels")),
            max_muted=int(self.ctx.tunables.get("community.max_muted")),
            min_retention_days=shortest,
            max_retention_days=longest,
        )

    def max_members(self) -> int:
        return int(self.ctx.tunables.get("community.max_members"))

    def _day_ms(self) -> int:
        """Length of a day, which only tests shorten."""
        try:
            return int(self.ctx.tunables.get("retention.day_ms"))
        except TunableError:  # the retention package is off
            return ev.DAY_MS

    # -- server_info: its two parts in client-community.yaml, x-usir-server-info ------

    def server_limits(self) -> dict[str, int]:
        t = self.ctx.tunables
        return {
            "owned_communities": int(t.get("community.max_owned")),
            "joined_communities": int(t.get("community.max_joined")),
            "members": self.max_members(),
            "channels": int(t.get("community.max_channels")),
            "muted_members": int(t.get("community.max_muted")),
        }

    def server_retention(self) -> dict[str, int]:
        default, shortest, longest = self.retention_days()
        return {
            "community_days_default": default,
            "community_days_min": shortest,
            "community_days_max": longest,
        }

    def register(self) -> None:
        ctx = self.ctx
        ctx.router.add(
            Group.CLIENT, "POST", "/communities", self.create, access=Access.USER, owner=OWNER
        )
        ctx.router.add(
            Group.CLIENT,
            "GET",
            "/communities/preview",
            self.preview,
            access=Access.USER,
            owner=OWNER,
        )
        ctx.router.add(
            Group.PUBLIC,
            "GET",
            "/join_info/{space_id}",
            self.join_info,
            access=Access.NONE,
            owner=OWNER,
        )
        ctx.router.add(
            Group.CLIENT,
            "GET",
            "/servers/{server_name}/reachability",
            self.reachability,
            access=Access.USER,
            owner=OWNER,
        )
        restricted_joins.install(ctx.api)
        crossings.install(
            ctx.api, self.under_way, lambda room_id: self.reconciler.space_of(room_id) is not None
        )
        held_back.install(ctx.api)
        new_names.install(ctx.api)
        removals.install(ctx.api, self.of_community)
        reminders.install(
            ctx.api,
            self.rooms_with,
            server_allowed=ctx.policy.server_allowed,
            clock_ms=ctx.clock_ms,
            later=ctx.tasks.later,
        )
        ctx.api.register_spam_checker_callbacks(
            check_event_for_spam=self.recovery.check_event_for_spam
        )
        ctx.api.register_third_party_rules_callbacks(
            check_event_allowed=self.callbacks.check_event_allowed,
            on_new_event=self.callbacks.on_new_event,
        )
        ctx.server_info.provide("limits", self.server_limits, owner=OWNER)
        ctx.server_info.provide("retention", self.server_retention, owner=OWNER)
        ctx.hooks.before_deactivate.register(OWNER, self.before_deactivate)
        ctx.hooks.freeze_community.register(OWNER, self.freeze_community)
        ctx.hooks.unfreeze_community.register(OWNER, self.unfreeze_community)
        ctx.hooks.close_community.register(OWNER, self.close_community)
        ctx.hooks.recover_community.register(OWNER, self.recover_community)
        ctx.rooms.register(OWNER, self.classify)
        ctx.rooms.register(OWNER, self.remote.classify, remote=True)

    async def start(self) -> None:
        await self.reconciler.load()
        await self.recovery.load()
        if self.ctx.tasks.runs_periodic_tasks:
            self.ctx.tasks.every("community_full_pass", FULL_PASS_TICK_MS, self.full_pass_tick)
            self.ctx.tasks.every(
                "community_ended_rooms",
                min(ENDED_TICK_MS, self._day_ms()),
                self.delete_ended,
            )
            # Right after start-up, outside it: the gate opens without waiting for it.
            self.ctx.tasks.later("community_start", 0, self.full_passes)

    async def full_passes(self, pause: int = START_PAUSE) -> None:
        """A full pass of every local community, one after another: first those with
        unfinished work (a pass stopped by a restart), the longest waiting first, unless that
        is for other servers to go on with. After each of the others it waits ``pause`` times as
        long as that one took."""
        started = self.ctx.clock_ms()
        self._last_full_pass_ms = started
        pending = [
            space_id
            for space_id in await self.store.pending_spaces()
            if space_id in self.reconciler.spaces and not self.recovery.waits(space_id)
        ]
        rest = sorted(self.reconciler.spaces - set(pending))
        slowest = paused = 0
        for number, space_id in enumerate([*pending, *rest]):
            begin = self.ctx.clock_ms()
            try:
                # Whoever is to be let in somewhere follows in the background: the next
                # community need not wait for the servers of this one's members.
                await self.reconciler.run_full(space_id, arrivals=False)
            except Exception:
                logger.exception("full reconciler pass failed for a community")
            took = max(0, self.ctx.clock_ms() - begin)
            slowest = max(slowest, took)
            if number >= len(pending):
                pause_ms = min(took * pause, MAX_PAUSE_MS)
                paused += pause_ms
                await self.ctx.api.sleep(pause_ms / 1000)
        logger.info(
            "full reconciler pass of %d communities (%d with unfinished work) took %d ms, the"
            " slowest %d ms, with pauses of %d ms in all",
            len(pending) + len(rest),
            len(pending),
            self.ctx.clock_ms() - started - paused,
            slowest,
            paused,
        )

    async def full_pass_tick(self) -> None:
        interval_ms = int(self.ctx.tunables.get("community.full_pass_interval_s")) * 1000
        last = self._last_full_pass_ms
        if last is None or self.ctx.clock_ms() - last >= interval_ms:
            await self.full_passes(PERIODIC_PAUSE)

    async def delete_ended(self) -> None:
        """Delete the rooms that have been over for long enough."""
        day_ms = self._day_ms()
        channels_ms = min(ENDED_CHANNEL_MS, day_ms)
        days = int(self.ctx.tunables.get("community.dissolved_days"))
        await self.reconciler.delete_ended(channels_ms, max(channels_ms, days * day_ms))

    # -- hooks ----------------------------------------------------------------

    async def before_deactivate(self, user_id: str) -> None:
        count = await self.store.owned_count(user_id)
        if count:
            raise UsirError(USIR_AUTH_OWNS_COMMUNITIES, "transfer or dissolve first", count=count)

    async def freeze_community(self, space_id: str, dissolves_ts: int) -> None:
        """WP10 closes a community, which first is frozen for some days: the service account
        says so in the space, and the reconciler takes everybody's rights from there."""
        await self._mark_frozen(space_id, ev.Frozen(dissolves_ts))

    async def unfreeze_community(self, space_id: str) -> None:
        """WP10 takes that back: the reconciler gives everybody the rights they had."""
        await self._mark_frozen(space_id, ev.NOT_FROZEN)

    async def _mark_frozen(self, space_id: str, frozen: ev.Frozen) -> None:
        if space_id not in self.reconciler.spaces:
            return
        # What the space says now. What the last pass accepted can be behind it: a freeze
        # that no pass has seen yet would look like none, and stay.
        keys = [(ev.SETTINGS, ""), (ev.DISSOLVED, ""), (ev.FROZEN, "")]
        desired = desired_from_state(await self.rooms.state(space_id, keys))
        if desired is None or desired.dissolved is not None or desired.frozen == frozen:
            return
        service = self.ctx.service.user_id
        await self.rooms.send_state(service, space_id, ev.FROZEN, "", frozen.content())
        self.reconciler.schedule(space_id, Scope(settings=True))

    async def close_community(self, space_id: str) -> None:
        """WP10 ends a community: the service account writes the dissolution marker. The
        reconciler takes it from there as if the owner had, in a big community for minutes."""
        if space_id not in self.reconciler.spaces:
            return
        content = ev.Dissolved(self.ctx.clock_ms()).content()
        await self.rooms.send_state(self.ctx.service.user_id, space_id, ev.DISSOLVED, "", content)
        self.reconciler.schedule(space_id, Scope(settings=True))

    async def recover_community(self, space_id: str) -> None:
        """WP10 goes by what the space says of the closing: after a restore the others in there
        are asked first, who know if it was taken back since the backup."""
        if await self.recovery.before_pass(space_id) is None:
            raise TimeoutError("the other servers in there are still being asked")

    async def of_community(self, room_id: str) -> bool:
        """Whether a room is a space or a channel, of this server or of another one. The space of
        a dissolved community stays for those who were away."""
        if self.reconciler.space_of(room_id) is not None:
            return True
        if await self.store.space(room_id) is not None:
            return True
        return await self.remote.classify(room_id) is not None

    async def rooms_with(self, room_id: str) -> list[str]:
        """The space of the community that a room is of and, after it, the other rooms in
        which this server's users take people out: all channels of a community of this
        server, which the service account keeps, none of another server's."""
        space_id = self.reconciler.space_of(room_id)
        if space_id is not None:
            channels = self.reconciler.channel_spaces.items()
            return [space_id, *(channel for channel, space in channels if space == space_id)]
        room = await self.remote.classify(room_id)
        return [] if room is None or room.space_id is None else [room.space_id]

    async def classify(self, room_id: str) -> RoomClass | None:
        """Rooms of this server's communities, from the reconciler's records. Copies of
        other servers' community rooms are ``remote``'s, the remote classifier."""
        if room_id in self.reconciler.spaces:
            return RoomClass(RoomKind.SPACE, space_id=room_id)
        space_id = self.reconciler.channel_spaces.get(room_id)
        if space_id is None:
            return None
        channel = self._channels.get(room_id)
        if channel is None:
            for row in await self.store.channels(space_id):
                if row.room_id is not None:
                    self._channels[row.room_id] = (row.kind, row.key)
            channel = self._channels.get(room_id)
        if channel is None:
            return None
        return RoomClass(_KINDS[channel[0]], space_id=space_id, channel_key=channel[1])


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> Community:
    """Define tunables, add the routes, register callbacks and hooks."""
    if config:
        raise ValueError(f"usir_synapse.community takes no options yet: {sorted(config)}")
    community = Community(ctx)
    community.register()
    return community
