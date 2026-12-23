# SPDX-License-Identifier: AGPL-3.0-only
"""Community previews for a link or QR code: ``previewCommunity``
(contracts/http/client-community.yaml) and ``getJoinInfo``
(contracts/http/public-community.yaml).

- ``GET /_usir/public/v1/join_info/{space_id}`` answers for a community of this server,
  for other servers on behalf of their users: name, avatar, member count and the most
  members it takes, join mode, and the join question while the community takes
  applications (R06-10). Invite-only communities answer too, without a question
  (R06-17), and one that the operator is closing says when that takes effect: until then
  nobody can join. Not authenticated and rate limited per client address; space IDs cannot be
  guessed, so only someone with the link asks. The join mode and the question are what
  the reconciler accepted, not the space's current state, which can briefly hold a
  write it is about to undo.
- ``GET /_usir/client/v1/communities/preview?server_name=&space_id=`` is what the app
  calls, rate limited per account. A community of this server is answered here. For one
  on another server, this server first asks ``ctx.policy`` whether it deals with that
  server and that community at all, then fetches that server's join_info through
  Synapse's federation client: Synapse's server discovery, certificate checks and
  ``ip_range_blocklist``, so a server name cannot point the request at internal
  addresses. A server without the U社 module answers that path with an error such as
  404 ``M_UNRECOGNIZED``; the preview then comes from the standard Matrix room summary,
  for a space only. The policy lets such servers through only where the operator chose
  to deal with them (``governance.interoperate_with_all_servers``); it is asked again
  first, because it lets a server through that this one has never met.

What another server answers is checked against the contract's ``Preview`` and cut to
its limits; anything else counts as that server being unreachable. Nothing is logged
with the community or the server it is about.
"""

from __future__ import annotations

import re
from collections.abc import Awaitable, Callable, Mapping
from typing import Any
from urllib.parse import quote

from synapse.api.errors import HttpResponseException
from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import (
    USIR_COMMUNITY_DISSOLVED,
    USIR_COMMUNITY_NOT_FOUND,
    USIR_COMMUNITY_REMOTE_UNREACHABLE,
    USIR_GOVERNANCE_COMMUNITY_BLOCKED,
    USIR_GOVERNANCE_SERVER_BLOCKED,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.policy import Policy
from usir_synapse.common.ratelimit import AddressRateLimiter, Limit
from usir_synapse.common.router import Call
from usir_synapse.community import events as ev
from usir_synapse.community import plan
from usir_synapse.community.answers import SmallObject
from usir_synapse.community.matrix import Rooms, StateEvent
from usir_synapse.community.store import ACTIVE, DISSOLVED, DISSOLVING, Store

JOIN_INFO_PATH = "/_usir/public/v1/join_info/"
#: Per client address: another server asks on behalf of all its users.
JOIN_INFO_LIMIT = Limit(per_second=5.0, burst=100)
#: Per account.
PREVIEW_LIMIT = Limit(per_second=1.0, burst=30)
FETCH_TIMEOUT_MS = 10_000
AVATAR = "m.room.avatar"
SPACE_TYPE = "m.space"
MAX_NAME = 64
MAX_QUESTION = 500
_MXC_RE = re.compile(r"mxc://[^/]+/[A-Za-z0-9_-]+")
#: The join rule of a Matrix room summary, for a server without the module. Any other
#: rule (invite, restricted, private) lets no one in who has only the link.
_SUMMARY_JOIN_MODES = {"public": "open", "knock": "approval", "knock_restricted": "approval"}


class RemoteRefused(Exception):
    """The other server answered with an error other than 429 or 5xx."""

    def __init__(self, code: int, errcode: str | None) -> None:
        super().__init__(f"{code} {errcode}")
        self.code = code
        self.errcode = errcode


class RemoteUnreachable(Exception):
    """No answer from the other server, or 429 or 5xx."""


#: (server_name, space_id) -> the other server's join_info answer, as JSON.
JoinInfoFetcher = Callable[[str, str], Awaitable[Any]]
#: (user_id, room_id, server_name) -> the Matrix room summary of a room over there.
RoomSummary = Callable[[str, str, str], Awaitable[Mapping[str, Any]]]


def _mxc(value: Any) -> str | None:
    return (
        value if isinstance(value, str) and len(value) <= 255 and _MXC_RE.fullmatch(value) else None
    )


def _count(value: Any) -> int | None:
    if isinstance(value, bool) or not isinstance(value, int) or value < 0:
        return None
    return value


def _preview(
    name: str,
    member_count: int,
    max_members: int | None,
    join_mode: str,
    avatar: Any,
    question: Any,
    dissolves_ts: int | None = None,
) -> dict[str, Any]:
    preview: dict[str, Any] = {
        "v": 1,
        "name": name[:MAX_NAME],
        "member_count": member_count,
        "join_mode": join_mode,
    }
    if max_members is not None:
        preview["max_members"] = max_members
    if (url := _mxc(avatar)) is not None:
        preview["avatar"] = url
    if join_mode == "approval" and isinstance(question, str) and question:
        preview["join_question"] = question[:MAX_QUESTION]
    if dissolves_ts is not None:
        preview["dissolves_ts"] = dissolves_ts
    return preview


def clean_preview(answer: Any) -> dict[str, Any] | None:
    """Another server's ``Preview``, cut to the contract's limits; None if it is none.

    A join question only goes with a community that takes applications."""
    if not isinstance(answer, Mapping):
        return None
    version, name = answer.get("v"), answer.get("name")
    count, mode = _count(answer.get("member_count")), answer.get("join_mode")
    if isinstance(version, bool) or not isinstance(version, int) or version < 1:
        return None
    if not isinstance(name, str) or count is None or mode not in ev.JOIN_MODES:
        return None
    most = _count(answer.get("max_members"))
    ends = _count(answer.get("dissolves_ts"))
    if ends is not None and ends > ev.MAX_SAFE_INTEGER:
        ends = None
    return _preview(
        name, count, most, mode, answer.get("avatar"), answer.get("join_question"), ends
    )


def summary_preview(summary: Mapping[str, Any]) -> dict[str, Any] | None:
    """A preview from the Matrix room summary of a room on a server without the module;
    None unless the room is a space, as every community is."""
    if summary.get("room_type") != SPACE_TYPE:
        return None
    name = summary.get("name")
    mode = _SUMMARY_JOIN_MODES.get(str(summary.get("join_rule")), "invite")
    return _preview(
        name if isinstance(name, str) else "",
        _count(summary.get("num_joined_members")) or 0,
        None,
        mode,
        summary.get("avatar_url"),
        None,
    )


def _content(state: Mapping[tuple[str, str], StateEvent], event_type: str) -> Mapping[str, Any]:
    event = state.get((event_type, ""))
    return event.content if event is not None else {}


class Previews:
    """Previews of this server's communities."""

    def __init__(self, rooms: Rooms, store: Store, max_members: Callable[[], int]) -> None:
        self._rooms = rooms
        self._store = store
        self._max_members = max_members

    async def local(self, space_id: str) -> dict[str, Any]:
        row = await self._store.space(space_id) if ev.is_room_id(space_id) else None
        if row is None or row.state not in (ACTIVE, DISSOLVING, DISSOLVED):
            raise UsirError(USIR_COMMUNITY_NOT_FOUND, "no such community on this server")
        # What is in effect: the reconciler's accepted state, not the space's current
        # state, which may briefly hold a write it is about to undo.
        accepted = await self._store.accepted(space_id) if row.state == ACTIVE else {}
        if row.state != ACTIVE or (ev.DISSOLVED, "") in accepted:
            raise UsirError(USIR_COMMUNITY_DISSOLVED, "the community was dissolved")
        settings = accepted.get((ev.SETTINGS, ""))
        if settings is None:  # not yet set up
            raise UsirError(USIR_COMMUNITY_NOT_FOUND, "no such community on this server")
        mode = ev.parse_settings(settings.content).join_mode
        question_row = accepted.get((ev.JOIN_QUESTION, ""))
        question = ev.parse_join_question(question_row.content).question if question_row else None
        frozen_row = accepted.get((ev.FROZEN, ""))
        frozen = ev.parse_frozen(frozen_row.content) if frozen_row else ev.NOT_FROZEN
        state = await self._rooms.state(space_id, [(plan.NAME, ""), (AVATAR, "")])
        name = _content(state, plan.NAME).get("name")
        return _preview(
            name if isinstance(name, str) else "",
            await self._rooms.member_count(space_id),
            self._max_members(),
            mode,
            _content(state, AVATAR).get("url"),
            question,
            frozen.dissolves_ts,
        )


class JoinInfoEndpoint:
    """``GET /_usir/public/v1/join_info/{space_id}``."""

    def __init__(self, previews: Previews, limiter: AddressRateLimiter) -> None:
        self._previews = previews
        self._limiter = limiter

    async def __call__(self, call: Call) -> tuple[int, dict[str, Any]]:
        await self._limiter.check("community.join_info", call.client_address, JOIN_INFO_LIMIT)
        return 200, await self._previews.local(call.params["space_id"])


class PreviewEndpoint:
    """``GET /_usir/client/v1/communities/preview``."""

    def __init__(
        self,
        previews: Previews,
        policy: Policy,
        limiter: AddressRateLimiter,
        server_name: str,
        fetch_join_info: JoinInfoFetcher,
        room_summary: RoomSummary,
    ) -> None:
        self._previews = previews
        self._policy = policy
        self._limiter = limiter
        self._server_name = server_name
        self.fetch_join_info = fetch_join_info
        self.room_summary = room_summary

    async def __call__(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id = call.user_id
        if user_id is None:  # the router checked the token: Access.USER
            raise SynapseError(401, "not logged in", Codes.MISSING_TOKEN)
        server_name, space_id = call.query("server_name"), call.query("space_id")
        if not ev.is_server_name(server_name):
            raise SynapseError(400, "server_name must be a Matrix server name", Codes.INVALID_PARAM)
        if not ev.is_room_id(space_id):
            raise SynapseError(400, "space_id must be a room ID", Codes.INVALID_PARAM)
        await self._limiter.check("community.preview", user_id, PREVIEW_LIMIT)
        if server_name == self._server_name:
            return 200, await self._previews.local(space_id)
        if not self._policy.server_allowed(server_name):
            raise UsirError(USIR_GOVERNANCE_SERVER_BLOCKED, "this server does not deal with it")
        if self._policy.community_blocked(space_id):
            raise UsirError(USIR_GOVERNANCE_COMMUNITY_BLOCKED, "this server blocked it")
        return 200, await self._remote(user_id, server_name, space_id)

    async def _remote(self, user_id: str, server_name: str, space_id: str) -> dict[str, Any]:
        try:
            answer = await self.fetch_join_info(server_name, space_id)
        except RemoteRefused as e:
            if e.errcode == USIR_COMMUNITY_NOT_FOUND:
                raise UsirError(USIR_COMMUNITY_NOT_FOUND, "no such community there") from None
            if e.errcode == USIR_COMMUNITY_DISSOLVED:
                raise UsirError(USIR_COMMUNITY_DISSOLVED, "the community was dissolved") from None
            # No module there. The policy knows, unless this server meets that one for the
            # first time: then it finds out now, or the card would show a community whose
            # members from here leave it again right after joining.
            if not await self._policy.server_allowed_now(server_name):
                raise UsirError(
                    USIR_GOVERNANCE_SERVER_BLOCKED, "this server does not deal with it"
                ) from None
            return await self._summary(user_id, server_name, space_id)
        except RemoteUnreachable:
            raise UsirError(USIR_COMMUNITY_REMOTE_UNREACHABLE, "no answer from there") from None
        preview = clean_preview(answer)
        if preview is None:
            raise UsirError(USIR_COMMUNITY_REMOTE_UNREACHABLE, "no preview in the answer")
        return preview

    async def _summary(self, user_id: str, server_name: str, space_id: str) -> dict[str, Any]:
        try:
            summary = await self.room_summary(user_id, space_id, server_name)
        except RemoteRefused:
            raise UsirError(USIR_COMMUNITY_NOT_FOUND, "no such room there") from None
        except RemoteUnreachable:
            raise UsirError(USIR_COMMUNITY_REMOTE_UNREACHABLE, "no answer from there") from None
        preview = summary_preview(summary)
        if preview is None:
            raise UsirError(USIR_COMMUNITY_NOT_FOUND, "not a community there")
        return preview


def synapse_fetchers(api: Any) -> tuple[JoinInfoFetcher, RoomSummary]:
    """Another server's join_info through Synapse's federation client, and the Matrix
    room summary through Synapse's own handler. Neither is part of the module API: both
    are pinned together with Synapse (requirements-dev.txt), like governance's probe of
    other servers' /version.

    Synapse raises ``HttpResponseException`` for an error answer and
    ``RequestSendFailed`` for 429, 5xx and no answer at all (after its retries)."""

    async def join_info(server_name: str, space_id: str) -> Any:
        client = api._hs.get_federation_http_client()
        path = JOIN_INFO_PATH + quote(space_id, safe="")
        try:
            return await client.get_json(
                server_name,
                path,
                timeout=FETCH_TIMEOUT_MS,
                ignore_backoff=True,
                parser=SmallObject(),
            )
        except HttpResponseException as e:
            if 400 <= e.code < 500 and e.code != 429:
                raise RemoteRefused(e.code, e.to_synapse_error().errcode) from None
            raise RemoteUnreachable(type(e).__name__) from None
        except Exception as e:  # the network: any failure is no answer
            raise RemoteUnreachable(type(e).__name__) from None

    async def room_summary(user_id: str, room_id: str, server_name: str) -> Mapping[str, Any]:
        handler = api._hs.get_room_summary_handler()
        try:
            summary: Mapping[str, Any] = await handler.get_room_summary(
                user_id, room_id, [server_name]
            )
        except SynapseError as e:
            if e.code == 404:  # unknown there, or not visible to this user
                raise RemoteRefused(404, e.errcode) from None
            raise RemoteUnreachable(type(e).__name__) from None
        except Exception as e:  # the network: any failure is no answer
            raise RemoteUnreachable(type(e).__name__) from None
        return summary

    return join_info, room_summary
