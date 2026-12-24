# SPDX-License-Identifier: AGPL-3.0-only
"""The claim endpoints of ``/_usir/client/v1/media`` (contracts/http/client-community.yaml).

``declare``: before uploading, the app says what the file at an address it reserved on
this server (``POST /_matrix/media/v1/create``) belongs to and how large it is. The
four limits are checked against what the account's claims hold, one declaration of
an account at a time so that nine pictures declared at once cannot slip past a limit
together:

1. the file's size (``media.max_file_bytes``),
2. the community's file space on this server: the claims of this server's accounts in
   the community (``media.community_bytes``),
3. the member's usage in the community (``media.member_bytes``),
4. the account's total (``media.account_bytes``, the one with a low tier for new
   accounts: docs/adr/0005-usage-limits.md).

The address must be one this account reserved here and has not uploaded to yet
(Synapse's admin API tells the uploader and whether content arrived). A community file
needs the account to be joined to the community's space, and names the channel it is
posted in by its key; the channel's kind becomes the category. The account must be
able to post there: joined to the channel and with the power level its messages need
(announcements, group files when only admins may upload them, a muted member), or, for
the community's picture, the level to change it. The picture that a member shows in this
community only (kind ``member``) needs no more than being in it, but not while the
community is frozen.

``confirm`` binds an uploaded file's claim to the event the file was sent with, which
ends the 24 hours in which an unconfirmed claim expires. The event is read through
Synapse's admin API: it must be in the claim's room (its channel, or the space for the
community's picture and a member's), sent by the claim's account and not deleted; unless
it is encrypted, it must also point at the file (``url``, ``file.url`` or a thumbnail). A
community picture must be the space's ``m.room.avatar``, a member's the ``avatar_url`` of
their ``m.room.member`` there, of any that they wrote: Synapse writes a new one whenever
the profile changes. A profile picture has no event: the account's profile must show it.
From then on the file goes when that event is deleted (``deletions``). ``release`` gives a
claim up and deletes its file without that: the account that made it, or an admin or the
owner of its community, unless suspended or while the community is frozen, when everything
in it stays as it is.
``usage`` and ``list`` show what the claims hold; ``operator_list`` is the operator's list
of a community's files on this server (``GET
/_usir/admin/v1/communities/{space_id}/media``, contracts/http/admin-governance.yaml).

What the module cannot check: what an encrypted event holds. A member can confirm a
claim with any encrypted message of theirs in the claim's channel, keeping a file of a
category that does not expire until it is released, within the account's limits; files
of chat channels and DMs expire by upload time whether confirmed or not.
"""

from __future__ import annotations

import re
import secrets
from collections.abc import Awaitable, Callable, Iterable, Mapping
from dataclasses import dataclass
from typing import Any, Protocol

# PreserveLoggingContext is not part of the stable module API (see common/router.py).
from synapse.logging.context import PreserveLoggingContext
from synapse.module_api import make_deferred_yieldable
from synapse.module_api.errors import Codes, SynapseError
from twisted.internet.defer import DeferredLock

from usir_synapse.common.constants import NAMESPACE
from usir_synapse.common.error_codes import (
    USIR_COMMUNITY_NOT_FOUND,
    USIR_MEDIA_ADDRESS_INVALID,
    USIR_MEDIA_CLAIM_EXPIRED,
    USIR_MEDIA_CLAIM_NOT_FOUND,
    USIR_MEDIA_NOT_ALLOWED,
    USIR_MEDIA_QUOTA_EXCEEDED,
    USIR_MEDIA_TOO_LARGE,
)
from usir_synapse.common.errors import UsirError
from usir_synapse.common.rooms import RoomKind, RoomKinds
from usir_synapse.common.router import Call
from usir_synapse.common.usage import Usage
from usir_synapse.media import store as st
from usir_synapse.media.deletions import is_deleted

MEMBER = "m.room.member"
POWER_LEVELS = "m.room.power_levels"
SPACE_CHILD = "m.space.child"
#: What the app sends a file with in a channel, and the community picture's event.
ENCRYPTED = "m.room.encrypted"
AVATAR_TYPE = "m.room.avatar"
#: In the space while the operator is closing the community
#: (contracts/events/community/org.usir.community.frozen.schema.json).
FROZEN = f"{NAMESPACE}.community.frozen"
#: Power level of a community's admins in its space; the owner's is higher.
ADMIN_LEVEL = 50
LIST_PAGE = 100
_MXC_RE = re.compile(r"mxc://([^/]+)/([A-Za-z0-9_-]+)")
_ROOM_ID_RE = re.compile(r"![A-Za-z0-9._~+/=:-]+")
_KEY_RE = re.compile(r"[a-z0-9][a-z0-9_-]{0,31}")
_CLAIM_ID_RE = re.compile(r"[A-Za-z0-9_-]{1,64}")
_EVENT_ID_RE = re.compile(r"\$[A-Za-z0-9._~+/=:-]+")
_KIND_CATEGORY = {
    RoomKind.CHAT: st.CHAT,
    RoomKind.FILES: st.FILES,
    RoomKind.ANNOUNCEMENT: st.ANNOUNCEMENT,
}


class _Api(Protocol):
    server_name: str

    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> Mapping[tuple[str, str], Any]: ...

    async def get_profile_for_user(self, localpart: str) -> Any: ...


class _MediaInfo(Protocol):
    user_id: str | None
    media_type: str
    media_length: int | None
    quarantined: bool


class _Admin(Protocol):
    async def media_info(self, server_name: str, media_id: str) -> _MediaInfo | None: ...

    async def event(self, room_id: str, event_id: str) -> dict[str, Any] | None: ...


@dataclass(frozen=True)
class Limits:
    max_file: int
    community: int
    member: int
    account: int
    claim_ttl_ms: int


def _invalid(message: str) -> SynapseError:
    return SynapseError(400, message, Codes.INVALID_PARAM)


def _string(body: Mapping[str, Any], name: str, pattern: re.Pattern[str]) -> str:
    value = body.get(name)
    if not isinstance(value, str) or len(value) > 255 or not pattern.fullmatch(value):
        raise _invalid(f"{name} is missing or malformed")
    return value


def _space_id(call: Call) -> str | None:
    """The community that a query is about. The name of its server only has to be text: no two
    rooms have the same ID."""
    call.query("server_name")
    space_id = call.query("space_id")
    if space_id is not None and (len(space_id) > 255 or not _ROOM_ID_RE.fullmatch(space_id)):
        raise _invalid("space_id is malformed")
    return space_id


def _level(value: Any, default: int) -> int:
    return value if isinstance(value, int) and not isinstance(value, bool) else default


def can_send(levels: Mapping[str, Any], user_id: str, event_type: str, *, state: bool) -> bool:
    """Whether ``user_id`` may send ``event_type`` under these power levels (the rooms of
    a community always have them; their creator, the service account, never posts)."""
    users = levels.get("users")
    users = users if isinstance(users, dict) else {}
    events = levels.get("events")
    events = events if isinstance(events, dict) else {}
    has = _level(users.get(user_id), _level(levels.get("users_default"), 0))
    default = levels.get("state_default" if state else "events_default")
    needed = _level(events.get(event_type), _level(default, 50 if state else 0))
    return has >= needed


def file_urls(content: Any) -> set[str]:
    """The addresses an unencrypted message points at: its file and its thumbnail, each
    plain (``url``) or encrypted (``file.url``), as the Matrix message types carry them."""
    urls: set[str] = set()

    def add(holder: Any, key: str) -> None:
        if isinstance(holder, Mapping) and isinstance(holder.get(key), str):
            urls.add(holder[key])

    if not isinstance(content, Mapping):
        return urls
    add(content, "url")
    add(content.get("file"), "url")
    info = content.get("info")
    add(info, "thumbnail_url")
    if isinstance(info, Mapping):
        add(info.get("thumbnail_file"), "url")
    return urls


def _version(body: Mapping[str, Any]) -> None:
    v = body.get("v")
    if not isinstance(v, int) or isinstance(v, bool) or v < 1:
        raise _invalid("v must be a positive integer")


class _UserLocks:
    """One declaration of an account at a time (Twisted locks, in this process)."""

    def __init__(self) -> None:
        self._locks: dict[str, DeferredLock] = {}

    async def run[T](self, user_id: str, f: Callable[[], Awaitable[T]]) -> T:
        lock = self._locks.setdefault(user_id, DeferredLock())
        await make_deferred_yieldable(lock.acquire())
        try:
            return await f()
        finally:
            # Whoever waits next goes on right here, in the log context of its own request,
            # and leaves none behind.
            with PreserveLoggingContext():
                lock.release()
            if not lock.locked and not lock.waiting:
                self._locks.pop(user_id, None)


class Claims:
    def __init__(
        self,
        api: _Api,
        admin: _Admin,
        store: st.Store,
        kinds: RoomKinds,
        usage: Usage,
        *,
        limits: Callable[[], Limits],
        clock_ms: Callable[[], int],
        delete_file: Callable[[st.Claim], Awaitable[None]],
    ) -> None:
        self._api = api
        self._admin = admin
        self._store = store
        self._kinds = kinds
        self._usage = usage
        self._limits = limits
        self._clock_ms = clock_ms
        self._delete_file = delete_file
        self._locks = _UserLocks()

    # -- declare ------------------------------------------------------------------

    async def declare(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id = call.user_id
        assert user_id is not None  # noqa: S101 - Access.USER
        body = call.json()
        _version(body)
        match = _MXC_RE.fullmatch(_string(body, "mxc_uri", _MXC_RE))
        assert match is not None  # noqa: S101
        if match.group(1) != self._api.server_name:
            raise UsirError(USIR_MEDIA_ADDRESS_INVALID, "the address is not on this server")
        size = body.get("size")
        if not isinstance(size, int) or isinstance(size, bool) or size < 1:
            raise _invalid("size must be a positive integer")
        media_type = body.get("media_type")
        if media_type is not None and (not isinstance(media_type, str) or len(media_type) > 255):
            raise _invalid("media_type must be a string of at most 255 characters")
        kind = body.get("kind")
        if kind not in ("community", "member", "dm", "profile"):
            raise _invalid("kind must be community, member, dm or profile")
        space_id = channel_key = channel_room_id = None
        if "channel_key" in body:
            if kind != "community":
                raise _invalid("channel_key goes with kind community only")
            channel_key = _string(body, "channel_key", _KEY_RE)
        if kind in ("community", "member"):
            community = body.get("community")
            if not isinstance(community, dict):
                raise _invalid(f"community is required with kind {kind}")
            space_id = _string(community, "space_id", _ROOM_ID_RE)
            if (await self._kinds.classify(space_id, remote=True)).kind is not RoomKind.SPACE:
                raise UsirError(USIR_MEDIA_NOT_ALLOWED, "not a community")
            if kind == "member":
                category = await self._member_category(user_id, space_id)
            else:
                category, channel_room_id = await self._community_category(
                    user_id, space_id, channel_key
                )
        elif "community" in body:
            raise _invalid("community goes with kind community and member only")
        else:
            category = st.DM if kind == "dm" else st.PROFILE
        limits = self._limits()
        if size > limits.max_file:
            raise UsirError(USIR_MEDIA_TOO_LARGE, "file too large", max_bytes=limits.max_file)
        await self._usage.check(user_id, "media.upload", bytes=size)
        now = self._clock_ms()
        wanted = st.Claim(
            claim_id="mc_" + secrets.token_urlsafe(12),
            user_id=user_id,
            media_id=match.group(2),
            category=category,
            space_id=space_id,
            channel_key=channel_key,
            channel_room_id=channel_room_id,
            size=size,
            state=st.DECLARED,
            declared_ts=now,
            uploaded_ts=None,
            confirmed_ts=None,
            event_id=None,
        )

        async def checked() -> st.Claim:
            existing = await self._store.claim_for_media(wanted.media_id)
            if existing is not None:
                return existing
            await self._check_reservation(user_id, wanted.media_id)
            await self._check_quota(user_id, space_id, size, limits)
            return await self._store.add_claim(wanted)

        claim = await self._locks.run(user_id, checked)
        if claim.claim_id != wanted.claim_id and not claim.same_content(wanted):
            raise UsirError(USIR_MEDIA_ADDRESS_INVALID, "the address was declared differently")
        return 200, {
            "v": 1,
            "claim_id": claim.claim_id,
            "expires_ts": claim.declared_ts + limits.claim_ttl_ms,
        }

    async def _check_reservation(self, user_id: str, media_id: str) -> None:
        """The address is this account's reservation on this server, still without a file."""
        info = await self._admin.media_info(self._api.server_name, media_id)
        if info is None or info.user_id != user_id or info.media_length is not None:
            raise UsirError(
                USIR_MEDIA_ADDRESS_INVALID, "not a reservation of this account without a file"
            )

    async def _member_category(self, user_id: str, space_id: str) -> str:
        """Everybody in the community may have a picture there, somebody who is muted too."""
        await self._check_poster(space_id, user_id, None, state=False)
        if await self._is_frozen(space_id):
            raise UsirError(USIR_MEDIA_NOT_ALLOWED, "the community is being closed")
        return st.MEMBER_AVATAR

    async def _community_category(
        self, user_id: str, space_id: str, channel_key: str | None
    ) -> tuple[str, str | None]:
        if channel_key is None:
            await self._check_poster(space_id, user_id, AVATAR_TYPE, state=True)
            return st.AVATAR, None
        await self._check_poster(space_id, user_id, None, state=False)
        children = await self._api.get_room_state(space_id, [(SPACE_CHILD, None)])
        for (_, room_id), child in children.items():
            if not child.content.get("via"):
                continue  # a removed child
            room = await self._kinds.classify(room_id, remote=True)
            if room.space_id == space_id and room.channel_key == channel_key:
                category = _KIND_CATEGORY.get(room.kind)
                if category is not None:
                    await self._check_poster(room_id, user_id, ENCRYPTED, state=False)
                    return category, room_id
        raise UsirError(USIR_MEDIA_NOT_ALLOWED, "no such channel in the community")

    async def _check_poster(
        self, room_id: str, user_id: str, event_type: str | None, *, state: bool
    ) -> None:
        """Joined to the room and, with ``event_type``, allowed to send it there."""
        wanted = [(MEMBER, user_id), (POWER_LEVELS, "")]
        found = await self._api.get_room_state(room_id, wanted)
        member = found.get((MEMBER, user_id))
        if member is None or member.content.get("membership") != "join":
            raise UsirError(USIR_MEDIA_NOT_ALLOWED, "not a member there")
        if event_type is None:
            return
        levels = found.get((POWER_LEVELS, ""))
        content = levels.content if levels is not None else {}
        if not can_send(content, user_id, event_type, state=state):
            raise UsirError(USIR_MEDIA_NOT_ALLOWED, "cannot post files there")

    async def _check_quota(
        self, user_id: str, space_id: str | None, size: int, limits: Limits
    ) -> None:
        used = await self._store.usage(user_id, space_id)
        account = await self._usage.scale(user_id, limits.account)
        checks = [("account", account, used.account)]
        if space_id is not None:
            checks += [
                ("community", limits.community, used.community),
                ("member", limits.member, used.member),
            ]
        for scope, limit, held in checks:
            if held + size > limit:
                raise UsirError(
                    USIR_MEDIA_QUOTA_EXCEEDED,
                    "quota exceeded",
                    scope=scope,
                    limit_bytes=limit,
                    used_bytes=held,
                )

    # -- confirm and release ---------------------------------------------------------

    async def _own_claim(self, call: Call) -> tuple[str, st.Claim]:
        user_id = call.user_id
        assert user_id is not None  # noqa: S101 - Access.USER
        body = call.json()
        _version(body)
        claim = await self._store.claim(_string(body, "claim_id", _CLAIM_ID_RE))
        if claim is None:
            raise UsirError(USIR_MEDIA_CLAIM_NOT_FOUND, "no such claim")
        return user_id, claim

    async def confirm(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id, claim = await self._own_claim(call)
        body = call.json()
        room_id = event_id = None
        if claim.category != st.PROFILE or "room_id" in body or "event_id" in body:
            room_id = _string(body, "room_id", _ROOM_ID_RE)
            event_id = _string(body, "event_id", _EVENT_ID_RE)
        if claim.user_id != user_id:
            raise UsirError(USIR_MEDIA_CLAIM_NOT_FOUND, "no such claim")
        if claim.state == st.CONFIRMED:
            return 200, {"v": 1}
        if claim.declared_ts + self._limits().claim_ttl_ms <= self._clock_ms():
            raise UsirError(USIR_MEDIA_CLAIM_EXPIRED, "the claim expired")
        if claim.state != st.UPLOADED:
            raise UsirError(USIR_MEDIA_CLAIM_NOT_FOUND, "no file arrived for the claim yet")
        mxc = f"mxc://{self._api.server_name}/{claim.media_id}"
        if claim.category == st.PROFILE:
            await self._check_profile(user_id, mxc)
            event_id = None
        else:
            assert room_id is not None and event_id is not None  # noqa: S101 - parsed above
            await self._check_event(claim, user_id, room_id, event_id, mxc)
        await self._store.confirm(claim, event_id, self._clock_ms())
        return 200, {"v": 1}

    async def _check_event(
        self, claim: st.Claim, user_id: str, room_id: str, event_id: str, mxc: str
    ) -> None:
        """The event the file was sent with: in the claim's room, by its account, not
        deleted and, unless encrypted, pointing at the file."""
        if claim.event_room is not None and room_id != claim.event_room:
            raise _invalid("the event is not in the claim's room")
        event = await self._admin.event(room_id, event_id)
        if event is None:
            raise _invalid("no such event in that room")
        if event.get("sender") != user_id:
            raise _invalid("the event was sent by another account")
        if is_deleted(event):
            raise _invalid("the event was deleted")
        content = event.get("content")
        content = content if isinstance(content, Mapping) else {}
        if claim.category == st.AVATAR:
            if (
                event.get("type") != AVATAR_TYPE
                or event.get("state_key") != ""
                or content.get("url") != mxc
            ):
                raise _invalid("the event does not make the file the community's picture")
        elif claim.category == st.MEMBER_AVATAR:
            if (
                event.get("type") != MEMBER
                or content.get("membership") != "join"  # which is always its sender's own
                or content.get("avatar_url") != mxc
            ):
                raise _invalid("the event does not make the file the member's picture there")
        elif event.get("type") != ENCRYPTED and mxc not in file_urls(content):
            raise _invalid("the event does not carry the file")

    async def _check_profile(self, user_id: str, mxc: str) -> None:
        localpart = user_id[1:].split(":", 1)[0]
        profile = await self._api.get_profile_for_user(localpart)
        if getattr(profile, "avatar_url", None) != mxc:
            raise _invalid("the account's profile does not show the file")

    async def release(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id, claim = await self._own_claim(call)
        if claim.user_id != user_id:
            if claim.space_id is None or not await self._is_admin(user_id, claim.space_id):
                raise UsirError(USIR_MEDIA_CLAIM_NOT_FOUND, "no such claim")
            await self._usage.check(user_id, "media.release")
            if await self._is_frozen(claim.space_id):
                raise SynapseError(403, "the community is being closed", Codes.FORBIDDEN)
        await self._delete_file(claim)
        return 200, {"v": 1}

    async def _is_frozen(self, space_id: str) -> bool:
        state = await self._api.get_room_state(space_id, [(FROZEN, "")])
        event = state.get((FROZEN, ""))
        return event is not None and event.content.get("frozen") is True

    async def _is_admin(self, user_id: str, space_id: str) -> bool:
        """An admin or the owner of the community: their power level in its space."""
        state = await self._api.get_room_state(space_id, [(POWER_LEVELS, ""), (MEMBER, user_id)])
        member = state.get((MEMBER, user_id))
        levels = state.get((POWER_LEVELS, ""))
        if member is None or member.content.get("membership") != "join" or levels is None:
            return False
        level = levels.content.get("users", {}).get(user_id, 0)
        return isinstance(level, int) and level >= ADMIN_LEVEL

    # -- usage and list -----------------------------------------------------------------

    async def usage(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id = call.user_id
        assert user_id is not None  # noqa: S101 - Access.USER
        space_id = _space_id(call)
        limits = self._limits()
        used = await self._store.usage(user_id, space_id)
        answer: dict[str, Any] = {
            "v": 1,
            "account": {
                "used_bytes": used.account,
                "limit_bytes": await self._usage.scale(user_id, limits.account),
            },
        }
        if space_id is not None:
            answer["community"] = {"used_bytes": used.community, "limit_bytes": limits.community}
        return 200, answer

    async def list(self, call: Call) -> tuple[int, dict[str, Any]]:
        user_id = call.user_id
        assert user_id is not None  # noqa: S101 - Access.USER
        space_id = _space_id(call)
        if space_id is None:
            raise _invalid("space_id is missing")
        if not await self._is_admin(user_id, space_id):
            raise SynapseError(403, "only the owner and admins list the files", Codes.FORBIDDEN)
        cursor = call.query("cursor") or ""
        if cursor and not _CLAIM_ID_RE.fullmatch(cursor):
            raise _invalid("cursor is malformed")
        claims = await self._store.claims_in(space_id, cursor, LIST_PAGE + 1)
        page = claims[:LIST_PAGE]
        files = []
        for claim in page:
            entry: dict[str, Any] = {
                "claim_id": claim.claim_id,
                "mxc_uri": f"mxc://{self._api.server_name}/{claim.media_id}",
                "kind": "member" if claim.category == st.MEMBER_AVATAR else "community",
                "size": claim.size,
                "user_id": claim.user_id,
                "ts": claim.declared_ts,
            }
            if claim.event_id is not None:
                entry["event_id"] = claim.event_id
            if claim.channel_key is not None:
                entry["channel_key"] = claim.channel_key
            files.append(entry)
        members = [
            {"user_id": member, "used_bytes": used}
            for member, used in await self._store.members_usage(space_id)
        ]
        answer: dict[str, Any] = {"v": 1, "files": files, "members": members}
        if len(claims) > LIST_PAGE:
            answer["next_cursor"] = page[-1].claim_id
        return 200, answer

    async def operator_list(self, call: Call) -> tuple[int, dict[str, Any]]:
        """The files this server holds for a community, a copy of another server's
        included; 404 when it neither knows the community nor holds files of it."""
        space_id = call.params["space_id"]
        if not _ROOM_ID_RE.fullmatch(space_id) or len(space_id) > 255:
            raise _invalid("space_id is malformed")
        cursor = call.query("cursor") or ""
        if cursor and not _CLAIM_ID_RE.fullmatch(cursor):
            raise _invalid("cursor is malformed")
        claims = await self._store.claims_in(space_id, cursor, LIST_PAGE + 1)
        if not claims and not cursor:
            known = await self._kinds.classify(space_id, remote=True)
            if known.kind is not RoomKind.SPACE:
                raise UsirError(USIR_COMMUNITY_NOT_FOUND, "no such community here")
        page = claims[:LIST_PAGE]
        items = []
        for claim in page:
            info = await self._admin.media_info(self._api.server_name, claim.media_id)
            item: dict[str, Any] = {
                "claim_id": claim.claim_id,
                "mxc_uri": f"mxc://{self._api.server_name}/{claim.media_id}",
                "size": claim.size,
                "user_id": claim.user_id,
                "ts": claim.declared_ts,
                "quarantined": info is not None and info.quarantined,
            }
            if info is not None and info.media_type:
                item["media_type"] = info.media_type[:255]
            optional = {
                "room_id": claim.channel_room_id,
                "event_id": claim.event_id,
                "channel_key": claim.channel_key,
            }
            item.update({k: v for k, v in optional.items() if v is not None})
            items.append(item)
        answer: dict[str, Any] = {"v": 1, "items": items}
        if len(claims) > LIST_PAGE:
            answer["next_cursor"] = page[-1].claim_id
        return 200, answer
