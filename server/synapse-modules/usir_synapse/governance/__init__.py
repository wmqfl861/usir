# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse.governance (WP10): governance of this server.

Reports, suspending accounts and closing communities, blocked servers, usage limits;
never keeps users' IP addresses. So far:

- ``version``: ``GET /_usir/public/v1/version``, which other servers and the directory
  ask to tell whether this server runs the U社 module.
- ``servers``: which other servers this server deals with: the block list and, unless
  the tunable ``governance.interoperate_with_all_servers`` is on, only servers that
  run the U社 module, asked through their ``/version``.
- ``guard``: the Synapse callbacks that keep the others out (their events soft-failed,
  invites and joins refused), see docs/adr/0004-server-blocking.md.
- ``ingress``: what the ingress proxy asks before it passes a federation request on, so
  that it refuses those of blocked servers.
- ``blocked_communities``: blocking communities created on other servers: this
  server's users cannot join or be invited into their rooms, and directory search
  through this server leaves them out (``ctx.policy``).
- ``sweep`` and ``removals``: after a block, this server's users leave the rooms created
  on blocked servers, their private chats with users there, and the rooms of blocked
  communities; a blocked server's users are removed from this server's communities.
- ``megolm``: checking report evidence with the key the reporter hands over.
- ``reports`` and ``evidence``: reports of a community or of harassment in a private
  chat, their evidence checked against this server's copy and kept sealed with the
  evidence key; the reports of the admin API.
- ``handover``: reports handed over to the community's server, the other account's
  server and the directory against one-time pickup tokens, and the reports other
  servers hand over to this one, checked again against this server's copy.
- ``letters``: at most once a day, or a few hours after the last one for harm to a minor,
  an email to the operator that new reports are waiting (``hooks.write_to_operator``).
- ``condition``: whether something needs the operator, for the back end's overview and for an
  email: what does not get out or does not answer (``ctx.deliveries``, which ``auth``,
  ``relay`` and ``directory`` fill in) and, where install.sh set the server up, its disk,
  backups and certificates; ``pushes``: whether reminders get to the phones; ``reach``:
  whether what is written here arrives at other servers, and having Synapse try them again.
- ``admin`` and ``actions``: the governance admin API of the block list and the
  governance log of who changed what, also through the admin endpoints of ``auth``
  (``hooks.admin_action``).
- ``accounts``: suspending, restoring and deactivating this server's accounts through
  the admin API; a ban is a suspension and, after the appeal period, a deactivation.
- ``suspended``: refuses what Synapse would still let a suspended account do: remove
  others from rooms, lift bans, upload files.
- ``communities``: closing a community created on this server through the admin API: it is
  frozen first, which can be taken back, and dissolved some days later. WP2's reconciler
  carries it out (``hooks.freeze_community``, ``unfreeze_community``, ``close_community``).
- ``messages``: deleting messages that were reported from the channels of a community
  created on this server, through the admin API, where its owner and admins do not.
- ``told``: why, as the operator tells the owner of a suspended account or of a community
  that is being closed, or whose message they deleted, and nobody else.
- ``own_data``: what this server keeps about an account, for whoever it belongs to; the other
  sub-packages add what they have (``hooks.own_data``).
- ``known``: which community an ID stands for, its name, owner and size, for an operator
  who is about to do something about it, and which ones an account owns.
- ``people``: the names and pictures of the accounts that an operator deals with, and for
  a report what those in it and the community looked like when it came in.
- ``media``: looking at and quarantining files, this server's and its copies of other
  servers', and deleting this server's, through the admin API (``hooks.media_deleted``
  tells WP2); ``files`` reads them from Synapse's media repository.
- ``kept``: the files of reported messages and the pictures of those who sent them, kept
  until the content of the report is deleted, whatever becomes of the message and of the
  file itself.
- ``console``: the pages of the governance backend (web/admin) at ``/admin/``, from the
  directory of the option ``admin_ui_dir``.
- ``assertions``: on the official server, the short-lived signed assertions with which
  the governance backend calls the directory's admin API.
- ``usage``: the usage check installed into ``ctx.usage``: suspended accounts refused,
  private chat requests and "叫对方上线" counted, the low tier of new key-identity
  accounts.
- ``announcements``: the operator's announcements, edited through the admin API and
  published in ``server_info.announcements`` (WP1's server_info), from memory.
- ``contact``: how to reach the operator, edited and published the same way
  (``server_info.contact``), and at ``/.well-known/matrix/support``.
- ``GovernancePolicy``: installed into ``ctx.policy``: whether this server deals with
  another server (``servers``), from memory or finding out first, and whether a
  community is blocked, from memory.

``setup`` returns the ``Governance``. Options: ``admin_ui_dir``; ``evidence_key`` or
``evidence_key_path`` (base64, at least 32 bytes), the key that seals the content of
report evidence, without which reports keep only the check results of their evidence;
``directory_assertion_key`` or ``directory_assertion_key_path`` (base64, an Ed25519
seed of 32 bytes), only on the official server, which needs the ``directory`` section;
with it ``directory_console_url``, the directory's address as the backend's browser
reaches it, by default the ``url`` of the ``directory`` section; ``watch_host``, on a
server that install.sh set up, the names that the ingress proxy on this machine has
certificates for: with it, the module watches the machine (``condition``); there also
``backup_copies``, whether ``bin/backup`` stores each backup in the cloud too.

Tables start with ``usir_governance_``; upgrade scripts go in ``migrations/`` (see
``usir_synapse.common.migrations``). Talks to other sub-packages only through ``common``.
"""

from __future__ import annotations

import functools
import logging
from collections.abc import Awaitable, Callable, Mapping, Sequence
from typing import TYPE_CHECKING, Any
from urllib.parse import urlsplit

from synapse.api.errors import HttpResponseException

from usir_synapse.common.http import TimedHttpSender
from usir_synapse.common.router import Access, Group
from usir_synapse.common.server_info import module_version
from usir_synapse.governance import federation as fed
from usir_synapse.governance.accounts import Accounts, AccountsAdmin, Sanctions
from usir_synapse.governance.accounts import define_tunables as define_account_tunables
from usir_synapse.governance.actions import ActionLog, ActionsAdmin
from usir_synapse.governance.admin import BlockedServersAdmin
from usir_synapse.governance.announcements import Announcements, AnnouncementsAdmin
from usir_synapse.governance.assertions import (
    AssertionKey,
    DirectoryAssertions,
    parse_console_url,
)
from usir_synapse.governance.blocked_communities import (
    BlockedCommunities,
    BlockedCommunitiesAdmin,
    CommunityGuard,
)
from usir_synapse.governance.callers import Callers
from usir_synapse.governance.causes import leave
from usir_synapse.governance.communities import TASK as CLOSURES_TASK
from usir_synapse.governance.communities import TASK_INTERVAL_MS as CLOSURES_INTERVAL_MS
from usir_synapse.governance.communities import CommunitiesAdmin
from usir_synapse.governance.communities import define_tunables as define_community_tunables
from usir_synapse.governance.condition import Condition, eyes
from usir_synapse.governance.condition import define_tunables as define_condition_tunables
from usir_synapse.governance.console import ConsoleResource, register_console
from usir_synapse.governance.contact import (
    Contact,
    ContactAdmin,
    SupportResource,
    register_support,
)
from usir_synapse.governance.evidence import EvidenceKey
from usir_synapse.governance.files import Files
from usir_synapse.governance.guard import ServerGuard, creator_of
from usir_synapse.governance.handover import ANNOUNCE_MAX_BYTES as REPORT_ANNOUNCE_MAX_BYTES
from usir_synapse.governance.handover import ANNOUNCE_ROUTE as REPORT_ANNOUNCE_ROUTE
from usir_synapse.governance.handover import ANNOUNCE_TIMEOUT_MS as REPORT_ANNOUNCE_TIMEOUT_MS
from usir_synapse.governance.handover import PICKUP_ROUTE as REPORT_PICKUP_ROUTE
from usir_synapse.governance.handover import TASK as HANDOVER_TASK
from usir_synapse.governance.handover import TASK_INTERVAL_MS as HANDOVER_INTERVAL_MS
from usir_synapse.governance.handover import (
    DirectoryAnnouncer,
    Handovers,
    HandoverStore,
    Inbound,
    SynapseFederation,
)
from usir_synapse.governance.ingress import PATH as FEDERATION_CHECK_PATH
from usir_synapse.governance.ingress import FederationCheck
from usir_synapse.governance.kept import KeptFiles
from usir_synapse.governance.kept import define_tunables as define_kept_tunables
from usir_synapse.governance.known import KnownCommunities, StoredJoined
from usir_synapse.governance.letters import WAITING_MAX_BYTES as LETTERS_WAITING_MAX_BYTES
from usir_synapse.governance.letters import WAITING_TIMEOUT_MS as LETTERS_WAITING_TIMEOUT_MS
from usir_synapse.governance.letters import DirectoryQueues, Letters
from usir_synapse.governance.letters import define_tunables as define_letter_tunables
from usir_synapse.governance.media import MediaAdmin
from usir_synapse.governance.messages import MessagesAdmin
from usir_synapse.governance.own_data import OwnData
from usir_synapse.governance.people import People
from usir_synapse.governance.pushes import Pushes, asks
from usir_synapse.governance.reach import Reach
from usir_synapse.governance.removals import Removals
from usir_synapse.governance.reports import PURGE_INTERVAL_MS as REPORT_PURGE_INTERVAL_MS
from usir_synapse.governance.reports import PURGE_TASK as REPORT_PURGE_TASK
from usir_synapse.governance.reports import Reports, ReportsApi, ReportStore, Targets
from usir_synapse.governance.reports import define_tunables as define_report_tunables
from usir_synapse.governance.seen import SeenRooms
from usir_synapse.governance.servers import (
    INTEROPERATE_WITH_ALL,
    VERSION_PATH,
    BlockedServers,
    InteropProbe,
    ProbeQueue,
    ServerPolicy,
    VersionFetcher,
)
from usir_synapse.governance.suspended import SuspendedAccounts
from usir_synapse.governance.sweep import TASK as SWEEP_TASK
from usir_synapse.governance.sweep import TICK_MS as SWEEP_TICK_MS
from usir_synapse.governance.sweep import Sweep
from usir_synapse.governance.usage import UsageLimits
from usir_synapse.governance.usage import define_tunables as define_usage_tunables
from usir_synapse.governance.version import ROUTE as VERSION_ROUTE
from usir_synapse.governance.version import VersionEndpoint

if TYPE_CHECKING:
    from usir_synapse.common.context import ModuleContext

logger = logging.getLogger(__name__)

OWNER = "wp10"
BLOCKLIST_REFRESH_MS = 60_000
BLOCKED_COMMUNITIES_TASK = "governance_blocked_communities"
ANNOUNCEMENTS_TASK = "governance_announcements"
PROBE_TIMEOUT_MS = 10_000
WAKE_PATH = "/_matrix/federation/v1/version"
WAKE_TASK = "governance_wake"


def federation_version_fetcher(api: Any) -> VersionFetcher:
    """Asks a server's /version the way Synapse reaches other servers: its discovery
    (.well-known, SRV), its certificate checks and its ``ip_range_blacklist``, so a
    server name cannot point the probe at internal addresses. The federation client is
    not part of the module API; pinned together with Synapse (requirements-dev.txt).

    A server without the module answers the path with an error, Synapse with 404 and a
    web page: that is an answer (None, so not the module). Only 429, 5xx and no
    response at all count as unreachable; Synapse raises ``RequestSendFailed`` for those.
    """

    async def fetch(server_name: str) -> Any:
        try:
            return await fed.get(
                api,
                server_name,
                VERSION_PATH,
                timeout_ms=PROBE_TIMEOUT_MS,
                max_bytes=fed.SMALL_ANSWER_BYTES,
            )
        except HttpResponseException as e:
            if 400 <= e.code < 500 and e.code != 429:
                return None
            raise

    return fetch


def federation_waker(api: Any) -> Callable[[str], Awaitable[None]]:
    """Shows a server that was just unblocked that this one takes its requests again.

    While it was blocked, the ingress proxy refused all it sent. Its Synapse then waits
    longer and longer before it tries again, up to a week, and until it does its users
    cannot join anything here either. Any signed request from here ends that at once
    (Synapse's ``Authenticator``); this is the smallest one. The federation client is
    not part of the module API, see ``federation_version_fetcher``.
    """

    async def wake(server_name: str) -> None:
        await fed.get(
            api,
            server_name,
            WAKE_PATH,
            timeout_ms=PROBE_TIMEOUT_MS,
            max_bytes=fed.SMALL_ANSWER_BYTES,
        )

    return wake


class GovernancePolicy:
    """``ctx.policy`` (common/policy.py) as governance answers it."""

    def __init__(self, servers: ServerPolicy, communities: BlockedCommunities) -> None:
        self._servers = servers
        self._communities = communities

    def server_allowed(self, server_name: str) -> bool:
        return self._servers.allowed(server_name)

    async def server_allowed_now(self, server_name: str) -> bool:
        return await self._servers.allowed_now(server_name)

    def community_blocked(self, space_id: str) -> bool:
        return self._communities.is_blocked(space_id)


def directory_url(ctx: ModuleContext) -> str | None:
    """The URL of the directory this server lists its communities in, from the
    ``directory`` section of the module config: reports of listed communities go there."""
    if "directory" not in ctx.config.subpackages:
        return None
    url = ctx.config.sections.get("directory", {}).get("url")
    return url if isinstance(url, str) and url else None


def directory_host(ctx: ModuleContext) -> str | None:
    """The host name of ``directory_url``: the directory's ``server_name`` in reports."""
    url = directory_url(ctx)
    try:
        host = urlsplit(url).hostname if url is not None else None
    except ValueError:
        host = None
    return host or None


class Governance:
    def __init__(
        self,
        ctx: ModuleContext,
        *,
        fetch_version: VersionFetcher | None = None,
        admin_ui_dir: str | None = None,
        evidence_key: EvidenceKey | None = None,
        assertion_key: AssertionKey | None = None,
        directory_console_url: str | None = None,
        watch_host: Sequence[str] = (),
        backup_copies: bool = False,
    ) -> None:
        self.ctx = ctx
        self.admin_ui_dir = admin_ui_dir
        self.console: ConsoleResource | None = None
        self.version = VersionEndpoint(ctx.router, ctx.limiter, module_version)
        ctx.tunables.define(
            INTEROPERATE_WITH_ALL,
            False,
            doc=(
                "是否和所有 Matrix 服务器互通；关着时只和运行 U社 模块的服务器互通"
                "（兼容性的选择，不是安全边界）"
            ),
        )
        define_usage_tunables(ctx.tunables)
        define_account_tunables(ctx.tunables)
        define_community_tunables(ctx.tunables)
        define_report_tunables(ctx.tunables)
        define_letter_tunables(ctx.tunables)
        define_condition_tunables(ctx.tunables)
        define_kept_tunables(ctx.tunables)
        self.usage = UsageLimits(ctx.api, ctx.tunables, ctx.state, ctx.clock_ms)
        self.blocked = BlockedServers(ctx.api)
        self._wake_server = federation_waker(ctx.api)
        self._wake_queue: set[str] = set()
        self.probe = InteropProbe(
            fetch_version or federation_version_fetcher(ctx.api), ctx.clock_ms
        )
        self.probes = ProbeQueue(self.probe, ctx.tasks)
        self.servers = ServerPolicy(
            ctx.api.server_name,
            self.blocked,
            self.probe,
            lambda: bool(ctx.tunables.get(INTEROPERATE_WITH_ALL)),
            self.probes.add,
        )
        self.guard = ServerGuard(ctx.api, self.servers, ctx.tasks)
        self.blocked_communities = BlockedCommunities(ctx.api, ctx.api, ctx.rooms)
        self.community_guard = CommunityGuard(ctx.api, self.blocked_communities, ctx.tasks)
        self.policy = GovernancePolicy(self.servers, self.blocked_communities)
        self.log = ActionLog(ctx.api, ctx.clock_ms)
        ctx.hooks.admin_action.register(OWNER, self.log.record_from)
        seen = SeenRooms(ctx.api)
        people = People(ctx.api, seen)
        self.accounts = Accounts(
            ctx.api,
            ctx.admin,
            ctx.hooks,
            ctx.tunables,
            self.usage.tier_of,
            Sanctions(ctx.api),
            self.log,
            ctx.clock_ms,
            ctx.service.user_id,
            people.profile,
        )
        self.suspended = SuspendedAccounts(ctx.api)
        self.communities_admin = CommunitiesAdmin(
            ctx.api, ctx.rooms, ctx.hooks, ctx.tunables, self.log, ctx.clock_ms
        )
        self.known_communities = KnownCommunities(
            ctx.api,
            ctx.rooms,
            ctx.service.user_id,
            self.blocked_communities.is_blocked,
            StoredJoined(ctx.api),
        )
        files = Files(ctx.api)
        self.kept = KeptFiles(ctx.api, files, ctx.tunables)
        self.media_admin = MediaAdmin(
            ctx.admin, files, self.kept, ctx.hooks, self.log, ctx.api.server_name
        )
        self.announcements = Announcements(ctx.api)
        self.announcements_admin = AnnouncementsAdmin(self.announcements, self.log, ctx.clock_ms)
        self.contact = Contact(ctx.api)
        self.contact_admin = ContactAdmin(self.contact, self.log, ctx.api.server_name)
        self.actions_admin = ActionsAdmin(self.log)
        self.sweep = Sweep(
            ctx.admin,
            functools.partial(creator_of, ctx.api),
            self._leave,
            ctx.api.is_mine,
            self.servers.is_blocked,
            self.blocked.has_entries,
            ctx.service.user_id,
            ctx.clock_ms,
            communities=self.blocked_communities,
            removals=Removals(ctx.api, ctx.rooms, ctx.service.user_id, self.servers.is_blocked),
        )
        self.blocked_admin = BlockedServersAdmin(
            ctx.api.server_name,
            self.blocked,
            self.log,
            ctx.clock_ms,
            on_blocked=self._start_sweep,
            on_unblocked=self._start_wake,
        )
        self.blocked_communities_admin = BlockedCommunitiesAdmin(
            ctx.api,
            ctx.rooms,
            self.blocked_communities,
            self.log,
            ctx.clock_ms,
            on_blocked=self._start_sweep,
        )
        targets = Targets(seen, ctx.rooms, ctx.api.server_name, ctx.service.user_id)
        self.reports = Reports(
            ctx.api.server_name,
            ReportStore(ctx.api),
            targets,
            ctx.admin,
            evidence_key,
            limiter=ctx.limiter,
            usage=ctx.usage,
            policy=ctx.policy,
            tunables=ctx.tunables,
            clock_ms=ctx.clock_ms,
            directory_host=directory_host(ctx),
            allowed_now=self.servers.allowed_now,
            files=self.kept,
            looks=people.then,
        )
        self.accounts_admin = AccountsAdmin(self.accounts, self.reports.store.decided_for)
        directory = directory_url(ctx)
        federation = SynapseFederation(ctx.api)
        self.handovers = Handovers(
            ctx.api.server_name,
            HandoverStore(ctx.api),
            self.reports,
            federation,
            DirectoryAnnouncer(
                TimedHttpSender(
                    ctx.api,
                    timeout_ms=REPORT_ANNOUNCE_TIMEOUT_MS,
                    max_bytes=REPORT_ANNOUNCE_MAX_BYTES,
                ),
                directory,
            )
            if directory is not None and directory_host(ctx) is not None
            else None,
            allowed=self.servers.allowed,
            limiter=ctx.limiter,
            tasks=ctx.tasks,
            clock_ms=ctx.clock_ms,
        )
        self.reports.handovers = self.handovers
        self.inbound = Inbound(
            ctx.api.server_name,
            self.reports,
            federation,
            self.servers,
            targets,
            seen,
            ctx.admin,
            is_mine=ctx.api.is_mine,
            limiter=ctx.limiter,
            callers=Callers(ctx.state, ctx.clock_ms),
            tasks=ctx.tasks,
            clock_ms=ctx.clock_ms,
        )
        self.messages_admin = MessagesAdmin(
            ctx.api,
            ctx.admin,
            ctx.rooms,
            self.reports,
            self.log,
            ctx.clock_ms,
            ctx.service.user_id,
        )
        self.reports_api = ReportsApi(
            self.reports,
            self.log,
            ctx.clock_ms,
            self.handovers.handed_over,
            self.messages_admin.of_report,
            people.of,
        )
        self.own_data = OwnData(
            ctx.api,
            ctx.rooms,
            seen,
            ctx.hooks.own_data,
            self.accounts.standing,
            self.reports.store,
            self.messages_admin.deleted,
            ctx.limiter,
            ctx.clock_ms,
        )
        self.assertions: DirectoryAssertions | None = None
        if assertion_key is None and directory_console_url is not None:
            raise ValueError(
                "governance.directory_console_url needs directory_assertion_key_path:"
                " only the official server's backend calls the directory"
            )
        if assertion_key is not None:
            audience = directory_host(ctx)
            if audience is None:
                raise ValueError(
                    "governance.directory_assertion_key needs the directory section:"
                    " the host of its url is the audience of the assertions"
                )
            console_url = directory_console_url
            if console_url is None:
                console_url = directory_url(ctx) or ""
                try:
                    parse_console_url(console_url)
                except ValueError:
                    raise ValueError(
                        "governance.directory_console_url is needed: the url of the"
                        " directory section is no address for the backend's browser"
                    ) from None
            self.assertions = DirectoryAssertions(
                assertion_key,
                ctx.api.server_name,
                audience,
                self.log,
                ctx.clock_ms,
                console_url=console_url,
            )
        self.letters = Letters(
            ctx.api.server_name,
            ctx.hooks.write_to_operator,
            ctx.tunables,
            ctx.api,
            self.reports.store.open_reports,
            DirectoryQueues(
                TimedHttpSender(
                    ctx.api,
                    timeout_ms=LETTERS_WAITING_TIMEOUT_MS,
                    max_bytes=LETTERS_WAITING_MAX_BYTES,
                ),
                directory,
                self.assertions,
            )
            if directory is not None and self.assertions is not None
            else None,
            ctx.clock_ms,
        )
        synapse = hasattr(ctx.api, "_hs")  # and its tables with it
        self.condition = Condition(
            ctx.api.server_name,
            ctx.hooks.write_to_operator,
            ctx.tunables,
            ctx.api,
            eyes(ctx.api, files, watch_host) if watch_host else None,
            ctx.deliveries,
            ctx.clock_ms,
            backup_copies,
            Pushes(ctx.api, ctx.clock_ms, asks(ctx.api)) if synapse else None,
            Reach(ctx.api, ctx.clock_ms, self.servers.is_blocked, ctx.admin.retry_destination)
            if synapse
            else None,
            directory=directory_host(ctx),
            here=watch_host,
        )

    def _start_sweep(self, _entry: str) -> None:
        self.ctx.tasks.later(SWEEP_TASK, 0, self._run_sweep)

    def _start_wake(self, entry: str) -> None:
        # The names behind a wildcard are not known here, nor the port of a server that
        # has one in its name. Those come back when they next try, or as soon as this
        # server sends them something.
        if not entry.startswith("*.") and not self.servers.is_blocked(entry):
            self._wake_queue.add(entry)
            self.ctx.tasks.later(WAKE_TASK, 0, self._run_wake)

    async def _run_wake(self) -> None:
        while self._wake_queue:
            try:
                await self._wake_server(self._wake_queue.pop())
            except Exception as e:  # it may be gone, or not take this server's requests
                logger.info("an unblocked server gave no answer (%s)", type(e).__name__)

    async def _leave(self, user_id: str, room_id: str, errcode: str) -> None:
        await leave(self.ctx.api, user_id, room_id, errcode)

    async def _run_sweep(self) -> None:
        await self.sweep.run()

    def register(self) -> None:
        self.ctx.router.add(
            Group.PUBLIC, "GET", VERSION_ROUTE, self.version, access=Access.NONE, owner=OWNER
        )
        self.guard.register()
        self.community_guard.register()
        self.suspended.register()
        self.ctx.api.register_web_resource(
            FEDERATION_CHECK_PATH, FederationCheck(self.ctx.gate, self.servers.is_blocked)
        )
        self.blocked_admin.register(self.ctx.router)
        self.blocked_communities_admin.register(self.ctx.router)
        self.accounts_admin.register(self.ctx.router)
        self.communities_admin.register(self.ctx.router)
        self.known_communities.register(self.ctx.router)
        self.media_admin.register(self.ctx.router)
        self.announcements_admin.register(self.ctx.router)
        self.contact_admin.register(self.ctx.router)
        self.actions_admin.register(self.ctx.router)
        self.condition.register(self.ctx.router)
        self.ctx.server_info.provide("announcements", self.announcements.published, owner=OWNER)
        self.ctx.server_info.provide("contact", self.contact.published, owner=OWNER)
        register_support(self.ctx.api, SupportResource(self.ctx.gate, self.contact.support))
        self.reports_api.register(self.ctx.router)
        self.messages_admin.register(self.ctx.router)
        self.own_data.register(self.ctx.router)
        for route, handler in (
            (REPORT_ANNOUNCE_ROUTE, self.inbound.receive),
            (REPORT_PICKUP_ROUTE, self.handovers.pickup),
        ):
            self.ctx.router.add(
                Group.PUBLIC, "POST", route, handler, access=Access.NONE, owner=OWNER
            )
        if self.admin_ui_dir is not None:
            connect = () if self.assertions is None else (self.assertions.console_origin,)
            self.console = register_console(self.ctx.api, self.admin_ui_dir, connect)
        if self.assertions is not None:
            self.assertions.register(self.ctx.router)
        self.ctx.usage.install(self.usage, owner=OWNER)
        self.ctx.policy.install(self.policy, owner=OWNER)

    async def start(self) -> None:
        await self.blocked.load()
        await self.blocked_communities.load()
        await self.announcements.load()
        await self.contact.load()
        if self.reports.key is None:
            logger.warning(
                "governance has no evidence_key_path: reports keep the check results of"
                " their evidence, not its content"
            )
        if self.assertions is not None:
            logger.info(
                "directory assertions are signed with key %s; the directory's [admin.keys]"
                " needs %s",
                self.assertions.key.key_id,
                self.assertions.key.directory_line(),
            )
        if self.ctx.tasks.runs_periodic_tasks:
            self.ctx.tasks.every("governance_blocklist", BLOCKLIST_REFRESH_MS, self.blocked.load)
            self.ctx.tasks.every(
                BLOCKED_COMMUNITIES_TASK, BLOCKLIST_REFRESH_MS, self.blocked_communities.load
            )
            self.ctx.tasks.every(ANNOUNCEMENTS_TASK, BLOCKLIST_REFRESH_MS, self.announcements.load)
            self.ctx.tasks.every(SWEEP_TASK, SWEEP_TICK_MS, self.sweep.run_if_due)
            self.ctx.tasks.every(
                REPORT_PURGE_TASK, REPORT_PURGE_INTERVAL_MS, self._purge_report_content
            )
            self.ctx.tasks.every(HANDOVER_TASK, HANDOVER_INTERVAL_MS, self.handovers.run)
            self.ctx.tasks.every(CLOSURES_TASK, CLOSURES_INTERVAL_MS, self.communities_admin.run)
            self.letters.start(self.ctx.tasks)
            self.condition.start(self.ctx.tasks)
            # Announcements a restart interrupted go on now, with new tokens.
            self.handovers.kick()

    async def _purge_report_content(self) -> None:
        await self.reports.purge()


OPTIONS = frozenset(
    {
        "admin_ui_dir",
        "evidence_key",
        "evidence_key_path",
        "directory_assertion_key",
        "directory_assertion_key_path",
        "directory_console_url",
        "watch_host",
        "backup_copies",
    }
)


def setup(ctx: ModuleContext, config: Mapping[str, Any]) -> Governance:
    """Add the routes, and the backend's pages when ``admin_ui_dir`` names their build."""
    unknown = sorted(set(config) - OPTIONS)
    if unknown:
        raise ValueError(
            f"usir_synapse.governance has no options {unknown}; it takes:"
            " admin_ui_dir, evidence_key_path (or evidence_key),"
            " directory_assertion_key_path (or directory_assertion_key),"
            " directory_console_url, watch_host, backup_copies"
        )
    admin_ui_dir = config.get("admin_ui_dir")
    if admin_ui_dir is not None and not isinstance(admin_ui_dir, str):
        raise ValueError("governance.admin_ui_dir must be the path of a directory")
    watch_host = config.get("watch_host", [])
    if not isinstance(watch_host, list) or not all(n and isinstance(n, str) for n in watch_host):
        raise ValueError("governance.watch_host must be a list of host names")
    backup_copies = config.get("backup_copies", False)
    if not isinstance(backup_copies, bool):
        raise ValueError("governance.backup_copies must be true or false")
    evidence_key = EvidenceKey.from_config(config)
    assertion_key = AssertionKey.from_config(config)
    governance = Governance(
        ctx,
        admin_ui_dir=admin_ui_dir,
        evidence_key=evidence_key,
        assertion_key=assertion_key,
        directory_console_url=config.get("directory_console_url"),
        watch_host=watch_host,
        backup_copies=backup_copies,
    )
    governance.register()
    return governance
