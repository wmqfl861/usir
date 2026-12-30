# SPDX-License-Identifier: AGPL-3.0-only
"""The listing of a community: its card and its space's create event (C6).

``GET /_usir/public/v1/listing/{space_id}`` serves them to the directory, which checks
the create event and pulls the card again every day
(contracts/http/public-governance.yaml), and with them the hash by which it knows this
server's submissions (``asks``). Everything else comes from the space's current
state, which the community's reconciler keeps at the settings in effect (ADR 0002): a
listing that did not take effect is not in the state. Only this server's communities
are served; the room classifiers of ``common.rooms`` say which rooms those are.

The card follows CommunityCard (contracts/http/common.yaml): free text is trimmed and
cut to its limits, the listing fields are passed on as WP2 checked them. A listing
whose fields org.usir.community.listing does not allow, such as a category that is not
in the directory's key format, counts as not listed. The directory applies its own
rules on top (the category must be one of its keys, tags are compared after trimming)
and says why when it refuses a community.
"""

from __future__ import annotations

import re
import unicodedata
from collections.abc import Callable, Iterable, Mapping
from dataclasses import dataclass
from typing import Any, Protocol

from synapse.module_api import ModuleApi

from usir_synapse.common.constants import NAMESPACE
from usir_synapse.common.error_codes import USIR_DIRECTORY_NOT_LISTED
from usir_synapse.common.errors import UsirError
from usir_synapse.common.ratelimit import AddressRateLimiter, Limit
from usir_synapse.common.rooms import RoomKind, RoomKinds
from usir_synapse.common.router import Call
from usir_synapse.directory.asks import Asks

CREATE = "m.room.create"
NAME = "m.room.name"
TOPIC = "m.room.topic"
AVATAR = "m.room.avatar"
SETTINGS = f"{NAMESPACE}.community"
LISTING = f"{NAMESPACE}.community.listing"
DISSOLVED = f"{NAMESPACE}.community.dissolved"
#: The operator is closing the community: for some days nobody can do anything in it.
FROZEN = f"{NAMESPACE}.community.frozen"

#: The state the card is made of; the newest of these gives updated_ts.
CARD_TYPES = (NAME, TOPIC, AVATAR, LISTING, SETTINGS)
STATE_KEYS = tuple((t, "") for t in (*CARD_TYPES, DISSOLVED, FROZEN))

#: Limits of CommunityCard (contracts/http/common.yaml).
MAX_NAME = 64
MAX_DESCRIPTION = 1000
MAX_TAGS = 5
MAX_TAG = 32
MAX_LANG = 35
MAX_MXC = 255
LISTABLE_JOIN_MODES = frozenset({"open", "approval"})
_LANG_RE = re.compile(r"[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*")
#: The directory's category keys (Categories.key of contracts/http/directory.yaml), which
#: org.usir.community.listing requires of a category (#187).
CATEGORY_KEY_RE = re.compile(r"[a-z][a-z0-9_]{0,31}")
_MXC_RE = re.compile(r"mxc://[^/]+/[A-Za-z0-9_-]+")
#: Room version 12 space IDs: "!" and an unpadded base64url SHA-256 hash.
SPACE_ID_RE = re.compile(r"![A-Za-z0-9_-]{43}")

#: The directory pulls each community about once a day; this is for retries and abuse.
LISTING_LIMIT = Limit(per_second=1.0, burst=60)
#: The members of a space are counted once every this often.
MEMBER_COUNT_TTL_MS = 10 * 60 * 1000
MAX_COUNTED_SPACES = 10_000


@dataclass(frozen=True)
class SpaceEvent:
    type: str
    content: Mapping[str, Any]
    origin_server_ts: int


class Spaces(Protocol):
    """The parts of a space the directory needs; ``ModuleSpaces`` on a real Synapse."""

    async def state(
        self, room_id: str, keys: Iterable[tuple[str, str]]
    ) -> dict[tuple[str, str], SpaceEvent]: ...

    async def create_event(self, room_id: str) -> dict[str, Any] | None:
        """The create event in federation format, as stored; None for unknown rooms."""

    async def joined_count(self, room_id: str) -> int:
        """The members of a community of this server, without the service account that
        is in every one of them: what its preview shows, too."""


class ModuleSpaces:
    def __init__(self, api: ModuleApi) -> None:
        self._api = api

    async def state(
        self, room_id: str, keys: Iterable[tuple[str, str]]
    ) -> dict[tuple[str, str], SpaceEvent]:
        events = await self._api.get_room_state(room_id, list(keys))
        return {
            key: SpaceEvent(event.type, event.content, int(event.origin_server_ts))
            for key, event in events.items()
        }

    async def create_event(self, room_id: str) -> dict[str, Any] | None:
        events = await self._api.get_room_state(room_id, [(CREATE, "")])
        event = events.get((CREATE, ""))
        return None if event is None else dict(event.get_pdu_json())

    async def joined_count(self, room_id: str) -> int:
        store = self._api._hs.get_datastores().main
        return int(await store.get_number_joined_users_in_room(room_id)) - 1


def _text(value: Any, limit: int) -> str | None:
    """Trimmed text cut to ``limit`` characters, None when empty or not text."""
    if not isinstance(value, str):
        return None
    text = unicodedata.normalize("NFC", value).strip()
    if not text:
        return None
    return text[:limit].rstrip()


def _content(state: Mapping[tuple[str, str], SpaceEvent], event_type: str) -> Mapping[str, Any]:
    event = state.get((event_type, ""))
    return event.content if event is not None else {}


def is_listed(state: Mapping[tuple[str, str], SpaceEvent]) -> bool:
    """Whether the state says the community is listed and may be: what the directory sees.

    A listing whose fields do not match org.usir.community.listing counts as not
    listed, as WP2 treats it. A community that is being closed is out of the directory
    from the start, and back in it if the operator takes the closing back.
    """
    if (DISSOLVED, "") in state or _content(state, FROZEN).get("frozen") is True:
        return False
    listing = _content(state, LISTING)
    if listing.get("listed") is not True or _listing_fields(listing) is None:
        return False
    return _content(state, SETTINGS).get("join_mode") in LISTABLE_JOIN_MODES


def _listing_fields(listing: Mapping[str, Any]) -> tuple[str, list[str], str] | None:
    """Category, tags and lang as org.usir.community.listing allows them, else None."""
    category = listing.get("category")
    tags = listing.get("tags")
    lang = listing.get("lang")
    if not isinstance(category, str) or not CATEGORY_KEY_RE.fullmatch(category):
        return None
    if (
        not isinstance(tags, list)
        or not 1 <= len(tags) <= MAX_TAGS
        or not all(isinstance(t, str) and 1 <= len(t) <= MAX_TAG for t in tags)
        or len(set(tags)) != len(tags)
    ):
        return None
    if not isinstance(lang, str) or len(lang) > MAX_LANG or not _LANG_RE.fullmatch(lang):
        return None
    return category, list(tags), lang


def build_card(
    server_name: str,
    space_id: str,
    state: Mapping[tuple[str, str], SpaceEvent],
    member_count: int,
) -> dict[str, Any] | None:
    """The CommunityCard of a listed community, or None when there is nothing to list.

    A space without a name gets an empty one, which the directory refuses with
    ``card_invalid``.
    """
    fields = _listing_fields(_content(state, LISTING))
    if not is_listed(state) or fields is None:
        return None
    category, tags, lang = fields
    updated_ts = max(
        (state[(t, "")].origin_server_ts for t in CARD_TYPES if (t, "") in state), default=0
    )
    card: dict[str, Any] = {
        "server_name": server_name,
        "space_id": space_id,
        "name": _text(_content(state, NAME).get("name"), MAX_NAME) or "",
        "category": category,
        "tags": tags,
        "lang": lang,
        "join_mode": _content(state, SETTINGS)["join_mode"],
        "member_count": max(0, int(member_count)),
        "updated_ts": updated_ts,
    }
    description = _text(_content(state, TOPIC).get("topic"), MAX_DESCRIPTION)
    if description is not None:
        card["description"] = description
    avatar = _content(state, AVATAR).get("url")
    if isinstance(avatar, str) and len(avatar) <= MAX_MXC and _MXC_RE.fullmatch(avatar):
        card["avatar"] = avatar
    return card


@dataclass(frozen=True)
class Community:
    """What a local community's state says to those who ask about its listing."""

    owner: str | None
    listed: bool
    name: str | None


class Listings:
    """Reads a local community's listing; shared by the endpoint, the submitter and the
    answers."""

    def __init__(
        self,
        server_name: str,
        spaces: Spaces,
        rooms: RoomKinds,
        clock_ms: Callable[[], int],
    ) -> None:
        self.server_name = server_name
        self.spaces = spaces
        self._rooms = rooms
        self._clock_ms = clock_ms
        #: space ID -> (joined members, when counted)
        self._counts: dict[str, tuple[int, int]] = {}

    async def is_local_space(self, space_id: str) -> bool:
        if not SPACE_ID_RE.fullmatch(space_id):
            return False
        kind = await self._rooms.classify(space_id)
        return kind.kind is RoomKind.SPACE and kind.space_id == space_id

    async def listed(self, space_id: str) -> bool:
        """Whether a local community is listed now (no card is built)."""
        if not await self.is_local_space(space_id):
            return False
        return is_listed(await self.spaces.state(space_id, STATE_KEYS))

    async def community(self, space_id: str) -> Community | None:
        """None for a room that is no local community, or not any more."""
        if not await self.is_local_space(space_id):
            return None
        state = await self.spaces.state(space_id, STATE_KEYS)
        owner = _content(state, SETTINGS).get("owner")
        return Community(
            owner if isinstance(owner, str) else None,
            is_listed(state),
            _text(_content(state, NAME).get("name"), MAX_NAME),
        )

    async def listing(self, space_id: str) -> dict[str, Any] | None:
        """``{v, card, create_event}`` for a listed local community, else None."""
        if not await self.is_local_space(space_id):
            return None
        state = await self.spaces.state(space_id, STATE_KEYS)
        if not is_listed(state):
            return None
        card = build_card(self.server_name, space_id, state, await self._member_count(space_id))
        if card is None:
            return None
        create_event = await self.spaces.create_event(space_id)
        if create_event is None:
            return None
        return {"v": 1, "card": card, "create_event": create_event}

    async def _member_count(self, space_id: str) -> int:
        now = self._clock_ms()
        cached = self._counts.get(space_id)
        if cached is not None and now - cached[1] < MEMBER_COUNT_TTL_MS:
            return cached[0]
        count = await self.spaces.joined_count(space_id)
        if space_id not in self._counts and len(self._counts) >= MAX_COUNTED_SPACES:
            self._counts = {
                k: v for k, v in self._counts.items() if now - v[1] < MEMBER_COUNT_TTL_MS
            }
            if len(self._counts) >= MAX_COUNTED_SPACES:
                del self._counts[next(iter(self._counts))]
        self._counts[space_id] = (count, now)
        return count


class ListingEndpoint:
    """``GET /_usir/public/v1/listing/{space_id}``."""

    def __init__(self, listings: Listings, limiter: AddressRateLimiter, asks: Asks) -> None:
        self._listings = listings
        self._limiter = limiter
        self._asks = asks

    async def __call__(self, call: Call) -> tuple[int, dict[str, Any]]:
        await self._limiter.check("directory.listing", call.client_address, LISTING_LIMIT)
        space_id = call.params["space_id"]
        answer = await self._listings.listing(space_id)
        if answer is None:
            raise UsirError(USIR_DIRECTORY_NOT_LISTED, "not listed")
        return 200, {**answer, "ask_sha256": await self._asks.hash_of(space_id)}
