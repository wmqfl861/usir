# SPDX-License-Identifier: AGPL-3.0-only
"""``POST /_usir/client/v1/communities``: create a community (contracts/http/client-community.yaml).

Only the service account creates community rooms, so creating a community is an HTTP
call and not ``createRoom``. The service account creates the space with the settings,
an empty admin list and the three default channels in its first state; the owner is
let in and the first reconciler pass creates the channel rooms before the answer.

An app that gets no answer cannot tell whether there is a community now. It sends the request
again with the same ``request_id``, and gets the answer of the first time if there is. The
number is written down together with the community, while Synapse creates the space
(``Callbacks``): this server can stop at any moment.
"""

from __future__ import annotations

import logging
import re
from collections.abc import Callable
from typing import Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import USIR_COMMUNITY_LIMIT_EXCEEDED
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import Call
from usir_synapse.common.usage import Usage
from usir_synapse.community import events as ev
from usir_synapse.community import plan
from usir_synapse.community.joins import JoinLimits
from usir_synapse.community.matrix import Rooms
from usir_synapse.community.reconciler import Reconciler
from usir_synapse.community.rules import Desired, Limits
from usir_synapse.community.store import CREATING, Store

logger = logging.getLogger(__name__)

#: The channels every community starts with: the announcements and group files stay.
DEFAULT_CHANNELS = (
    ev.ChannelSpec(key="general", name="综合聊天", kind="chat", order=0),
    ev.ChannelSpec(key="announcements", name="群公告", kind="announcement", order=1),
    ev.ChannelSpec(key="files", name="群文件", kind="files", order=2),
)
_AVATAR = re.compile(r"mxc://[^/]+/[A-Za-z0-9_-]+")
_REQUEST_ID = re.compile(r"[!-~]{1,64}")
#: A second creation by the same account while one is under way waits this long.
BUSY_RETRY_MS = 2_000


def _invalid(message: str) -> SynapseError:
    return SynapseError(400, message, Codes.INVALID_PARAM)


def _is_text(value: Any, longest: int) -> bool:
    """A string that a room can have as its name. JSON's ``\\u`` escapes can also write what
    nothing after here takes: U+0000 and half of a surrogate pair."""
    if not isinstance(value, str) or len(value) > longest:
        return False
    return not any(c == "\0" or "\ud800" <= c <= "\udfff" for c in value)


def parse_request(body: dict[str, Any], *, default_retention_days: int) -> dict[str, Any]:
    """The request body, checked; raises 400 errors without echoing values."""
    v = body.get("v")
    if not isinstance(v, int) or isinstance(v, bool) or v < 1:
        raise _invalid("v must be a positive integer")
    name = body.get("name")
    if not name or not _is_text(name, 64):
        raise _invalid("name must be 1 to 64 characters")
    description = body.get("description")
    if description is not None and not _is_text(description, 1000):
        raise _invalid("description must be at most 1000 characters")
    avatar = body.get("avatar")
    if avatar is not None and not (_is_text(avatar, 255) and _AVATAR.fullmatch(avatar)):
        raise _invalid("avatar must be an mxc:// URI")
    join_mode = body.get("join_mode")
    if join_mode not in ev.JOIN_MODES:
        raise _invalid("join_mode must be open, approval or invite")
    retention = body.get("retention_days", default_retention_days)
    if not isinstance(retention, int) or isinstance(retention, bool) or retention < 1:
        raise _invalid("retention_days must be a positive integer")
    request_id = body.get("request_id")
    if request_id is not None and (
        not isinstance(request_id, str) or not _REQUEST_ID.fullmatch(request_id)
    ):
        raise _invalid("request_id must be 1 to 64 visible ASCII characters")
    return {
        "name": name,
        "description": description,
        "avatar": avatar,
        "join_mode": join_mode,
        "retention_days": retention,
        "request_id": request_id,
    }


def space_config(request: dict[str, Any], owner: str) -> tuple[dict[str, Any], ev.Settings]:
    """``createRoom`` of the space, whose creator is the service account, and its settings."""
    settings = ev.Settings(
        owner=owner,
        join_mode=request["join_mode"],
        retention_days=request["retention_days"],
        history_visible=True,
        file_uploaders="members",
    )
    desired = Desired(settings=settings, encrypted=settings.encrypted)
    join_rule = plan.SPACE_JOIN_RULES[settings.join_mode]
    initial: list[dict[str, Any]] = [
        {"type": plan.PL, "state_key": "", "content": plan.space_power_levels(desired)},
        {"type": plan.JOIN_RULES, "state_key": "", "content": {"join_rule": join_rule}},
        {"type": plan.HISTORY, "state_key": "", "content": {"history_visibility": "shared"}},
        {"type": plan.GUEST_ACCESS, "state_key": "", "content": {"guest_access": "forbidden"}},
        {"type": plan.NAME, "state_key": "", "content": {"name": request["name"]}},
        {"type": ev.SETTINGS, "state_key": "", "content": settings.content()},
        {"type": ev.ROLES, "state_key": "", "content": ev.NO_ADMINS.content()},
        {
            "type": ev.CHANNELS,
            "state_key": "",
            "content": ev.Channels(DEFAULT_CHANNELS).content(),
        },
    ]
    if request["description"]:
        initial.append(
            {"type": "m.room.topic", "state_key": "", "content": {"topic": request["description"]}}
        )
    if request["avatar"]:
        avatar = {"url": request["avatar"]}
        initial.append({"type": "m.room.avatar", "state_key": "", "content": avatar})
    config = {
        "room_version": "12",
        "preset": "private_chat",
        "visibility": "private",
        "creation_content": {
            "type": "m.space",
            ev.ORIGIN_FIELD: ev.origin(encrypted=settings.encrypted),
        },
        "initial_state": initial,
    }
    return config, settings


class CreateCommunity:
    def __init__(
        self,
        *,
        creating: dict[str, str | None],
        rooms: Rooms,
        store: Store,
        reconciler: Reconciler,
        joins: JoinLimits,
        usage: Usage,
        service_user_id: str,
        clock_ms: Callable[[], int],
        max_owned: Callable[[], int],
        limits: Callable[[], Limits],
        default_retention_days: Callable[[], int],
    ) -> None:
        #: Owners with a creation under way, for one at a time and so that the limit holds,
        #: and the number of the request.
        self._creating = creating
        self._rooms = rooms
        self._store = store
        self._reconciler = reconciler
        self._joins = joins
        self._usage = usage
        self._service = service_user_id
        self._clock_ms = clock_ms
        self._max_owned = max_owned
        self._limits = limits
        self._default_retention_days = default_retention_days

    async def __call__(self, call: Call) -> tuple[int, dict[str, Any]]:
        owner = call.user_id
        assert owner is not None  # noqa: S101 - Access.USER
        request = parse_request(call.json(), default_retention_days=self._default_retention_days())
        if owner in self._creating:
            raise SynapseError(
                429,
                "a community of this account is being created",
                Codes.LIMIT_EXCEEDED,
                additional_fields={"retry_after_ms": BUSY_RETRY_MS},
                headers={"Retry-After": str(BUSY_RETRY_MS // 1000)},
            )
        request_id = self._creating[owner] = request["request_id"]
        try:
            if request_id is not None:
                row = await self._store.created_with(owner, request_id)
                if row is not None:
                    if row.state != CREATING or await self._finished(row.space_id):
                        return self._answer(row.space_id)  # whatever the limits say by now
                    await self._reconciler.give_up(row.space_id)
            await self._check_limits(owner, request["retention_days"])
            config, settings = space_config(request, owner)
            space_id = await self._rooms.create_room(self._service, config)
            now = self._clock_ms()
            await self._store.add_space(space_id, owner, settings.encrypted, now, request_id)
        finally:
            del self._creating[owner]
        self._reconciler.spaces.add(space_id)
        try:
            await self._reconciler.run_full(space_id)
        except Exception:
            # The space exists and the reconciler finishes the rest on its own.
            logger.exception("first reconciler pass of a new community failed")
        return self._answer(space_id)

    async def _finished(self, space_id: str) -> bool:
        """Whether Synapse stored all of a new space, and not just its first events."""
        return bool(await self._rooms.state(space_id, [(ev.SETTINGS, "")]))

    async def _check_limits(self, owner: str, retention_days: int) -> None:
        limits = self._limits()
        if not limits.min_retention_days <= retention_days <= limits.max_retention_days:
            raise UsirError(
                USIR_COMMUNITY_LIMIT_EXCEEDED,
                "retention_days outside the server's range",
                limit="retention_days",
                max=limits.max_retention_days,
            )
        await self._usage.check(owner, "community.create")
        max_owned = await self._usage.scale(owner, self._max_owned())
        if await self._store.owned_count(owner) >= max_owned:
            raise UsirError(
                USIR_COMMUNITY_LIMIT_EXCEEDED,
                "too many communities",
                limit="owned_communities",
                max=max_owned,
            )
        await self._joins.check_create(owner)

    def _answer(self, space_id: str) -> tuple[int, dict[str, Any]]:
        return 200, {"v": 1, "space_id": space_id, "server_name": self._rooms.server_name}
