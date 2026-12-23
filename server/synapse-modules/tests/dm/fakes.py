# SPDX-License-Identifier: AGPL-3.0-only
"""A homeserver with rooms, as far as the DM rules see one.

``DmServer`` extends common's ``FakeModuleApi`` with room state. ``Server`` drives the
module like Synapse 1.167 does: the spam checker callbacks before an action (all of
them, the first refusal wins; Synapse skips them for admins), ``check_event_allowed``
before an event of this server exists and ``on_new_event`` after every event. Rooms of
other servers stay unknown here until a user of this server joins them, as in Synapse.
"""

from __future__ import annotations

from collections.abc import Iterable, Mapping
from dataclasses import dataclass, field
from types import MappingProxyType, SimpleNamespace
from typing import Any

from usir_synapse import UsirModule
from usir_synapse.common.rooms import RoomClass
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve
from usir_synapse.common.usage import refuse
from usir_synapse.dm import DmRules

HERE = "hs1.usir.test"
THERE = "hs2.usir.test"
SERVICE = f"@usir-service:{HERE}"
MEGOLM = "m.megolm.v1.aes-sha2"
NOT_SPAM = "NOT_SPAM"
MEMBER = "m.room.member"


class FakeUnsigned:
    """Like the ``unsigned`` of Synapse 1.167's events: ``get`` and item access, but no
    ``Mapping``."""

    def __init__(self) -> None:
        self._values: dict[str, Any] = {}

    def get(self, key: str, default: Any = None) -> Any:
        return self._values.get(key, default)

    def __getitem__(self, key: str) -> Any:
        return self._values[key]

    def __setitem__(self, key: str, value: Any) -> None:
        self._values[key] = value

    def __contains__(self, key: object) -> bool:
        return key in self._values


@dataclass
class FakeEvent:
    """An event as modules get it: its content is read-only and no ``dict`` (in Synapse a
    ``JsonObject``), its ``unsigned`` no ``Mapping``."""

    room_id: str
    type: str
    sender: str
    content: Mapping[str, Any]
    state_key: str | None = None
    unsigned: FakeUnsigned = field(default_factory=FakeUnsigned)

    def __post_init__(self) -> None:
        self.content = MappingProxyType(dict(self.content))

    def is_state(self) -> bool:
        return self.state_key is not None


def dm_body(invitee: str, **extra: Any) -> dict[str, Any]:
    """The /createRoom body of a DM, as the core library sends it."""
    body: dict[str, Any] = {
        "invite": [invitee],
        "is_direct": True,
        "initial_state": [
            {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": MEGOLM}},
            {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
        ],
    }
    body.update(extra)
    return body


class FakeDeviceLists:
    """What Synapse remembers of the devices of other servers' users."""

    def __init__(self) -> None:
        #: The accounts whose list Synapse takes for current.
        self.current: set[str] = set()

    async def get_users_whose_devices_are_cached(self, user_ids: Iterable[str]) -> set[str]:
        return self.current & set(user_ids)

    async def mark_remote_users_device_caches_as_stale(self, user_ids: Iterable[str]) -> None:
        self.current -= set(user_ids)


class DmServer(FakeModuleApi):
    def __init__(self, server_name: str = HERE) -> None:
        super().__init__(server_name)
        self.device_lists = FakeDeviceLists()
        self._hs = SimpleNamespace(get_datastores=lambda: SimpleNamespace(main=self.device_lists))
        #: Room ID -> state, for the rooms this server is in.
        self.rooms: dict[str, dict[tuple[str, str], FakeEvent]] = {}
        #: Rooms of other servers, before a user of this server joined them.
        self.elsewhere: dict[str, dict[tuple[str, str], FakeEvent]] = {}
        self.admins: set[str] = set()

    async def is_user_admin(self, user_id: str) -> bool:
        return user_id in self.admins or await super().is_user_admin(user_id)

    async def get_room_state(
        self, room_id: str, event_filter: Iterable[tuple[str, str | None]] | None = None
    ) -> dict[tuple[str, str], FakeEvent]:
        state = self.rooms.get(room_id, {})
        if event_filter is None:
            return dict(state)
        wanted = list(event_filter)
        return {
            key: event
            for key, event in state.items()
            if any(key[0] == t and (k is None or key[1] == k) for t, k in wanted)
        }

    async def update_room_membership(
        self, sender: str, target: str, room_id: str, new_membership: str, content: Any = None
    ) -> FakeEvent:
        event = FakeEvent(room_id, MEMBER, sender, {"membership": new_membership}, target)
        self.rooms[room_id][(MEMBER, target)] = event
        return event


class Server:
    """One homeserver with the module: ``dm`` and whatever else ``subpackages`` lists."""

    def __init__(
        self,
        *,
        subpackages: tuple[str, ...] = ("dm",),
        communities: Mapping[str, RoomClass] | None = None,
    ) -> None:
        self.api = DmServer()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": list(subpackages)}),
            self.api,
            http=FakeAdminApi(self.api),  # type: ignore[arg-type]
        )
        assert resolve(self.module.started) is True
        self.communities = dict(communities or {})
        if "community" not in subpackages:
            self.module.ctx.rooms.register("wp2", self._community)
        self._serial = 0

    async def _community(self, room_id: str) -> RoomClass | None:
        return self.communities.get(room_id)

    @property
    def dm(self) -> DmRules:
        part = self.module.part("dm")
        assert isinstance(part, DmRules)
        return part

    def user(self, name: str, server: str = HERE) -> str:
        return f"@{name}:{server}"

    # -- Synapse's side -----------------------------------------------------------

    def ask(self, name: str, *args: Any) -> Any:
        """Every callback of this name, in order; the first refusal is the answer."""
        for callback in self.api.module_callbacks.get(name, []):
            answer = resolve(callback(*args))
            if answer != NOT_SPAM:
                return answer
        return NOT_SPAM

    def allowed(self, event: FakeEvent) -> bool:
        state = self.api.rooms.get(event.room_id, {})
        for callback in self.api.module_callbacks.get("check_event_allowed", []):
            allowed, _ = resolve(callback(event, dict(state)))
            if not allowed:
                return False
        return True

    def persist(self, event: FakeEvent) -> FakeEvent:
        room = self.api.rooms.setdefault(event.room_id, {})
        if event.state_key is not None:
            room[(event.type, event.state_key)] = event
        return self._tell(event, dict(room))

    def _tell(self, event: FakeEvent, state: dict[tuple[str, str], FakeEvent]) -> FakeEvent:
        for callback in self.api.module_callbacks.get("on_new_event", []):
            resolve(callback(event, state))
        return event

    def new_room_id(self, server: str = HERE) -> str:
        self._serial += 1
        return f"!room{self._serial}:{server}"

    def state_event(
        self, room_id: str, event_type: str, sender: str, content: dict[str, Any], key: str = ""
    ) -> FakeEvent:
        return FakeEvent(room_id, event_type, sender, content, key)

    # -- what users do --------------------------------------------------------------

    def create(self, creator: str, body: dict[str, Any]) -> tuple[Any, str | None]:
        """``POST /createRoom``: the refusal (NOT_SPAM when created) and the room."""
        if creator not in self.api.admins:
            refusal = self.ask("user_may_create_room", creator, body)
            if refusal != NOT_SPAM:
                return refusal, None
        room_id = self.new_room_id()
        creation = dict(body.get("creation_content", {}))
        self.persist(self.state_event(room_id, "m.room.create", creator, creation))
        self.persist(self.state_event(room_id, MEMBER, creator, {"membership": "join"}, creator))
        preset = body.get("preset", "private_chat")
        rule = "public" if preset == "public_chat" else "invite"
        given = {(e["type"], e.get("state_key", "")) for e in body.get("initial_state", [])}
        if ("m.room.join_rules", "") not in given:
            self.persist(
                self.state_event(room_id, "m.room.join_rules", creator, {"join_rule": rule})
            )
        for entry in body.get("initial_state", []):
            event = self.state_event(
                room_id, entry["type"], creator, entry["content"], entry.get("state_key", "")
            )
            assert self.allowed(event)
            self.persist(event)
        for invitee in body.get("invite", []):
            refusal = self.invite(creator, invitee, room_id)
            if refusal != NOT_SPAM:
                return refusal, room_id
        return NOT_SPAM, room_id

    def invite(self, inviter: str, invitee: str, room_id: str) -> Any:
        if inviter not in self.api.admins:
            refusal = self.ask("user_may_invite", inviter, invitee, room_id)
            if refusal != NOT_SPAM:
                return refusal
        self.persist(self.state_event(room_id, MEMBER, inviter, {"membership": "invite"}, invitee))
        return NOT_SPAM

    def join(self, user_id: str, room_id: str, *, invited: bool = True) -> Any:
        """A join of a user of this server; a room of another server becomes known
        here with the join, as Synapse gets its state then."""
        if user_id not in self.api.admins:
            refusal = self.ask("user_may_join_room", user_id, room_id, invited)
            if refusal != NOT_SPAM:
                return refusal
        if room_id in self.api.elsewhere:
            self.api.rooms[room_id] = self.api.elsewhere.pop(room_id)
        self.persist(self.state_event(room_id, MEMBER, user_id, {"membership": "join"}, user_id))
        return NOT_SPAM

    def leave(self, user_id: str, room_id: str) -> None:
        self.persist(self.state_event(room_id, MEMBER, user_id, {"membership": "leave"}, user_id))

    def send(
        self,
        sender: str,
        room_id: str,
        event_type: str,
        content: dict[str, Any],
        state_key: str | None = None,
    ) -> bool:
        """An event of a user of this server: whether ``check_event_allowed`` let it in.
        Errors it raises reach the caller, as Synapse's answer."""
        event = FakeEvent(room_id, event_type, sender, content, state_key)
        if not self.allowed(event):
            return False
        self.persist(event)
        return True

    def remote(self, event: FakeEvent) -> None:
        """An event of another server, in a room this server is in."""
        self.persist(event)

    def federated_invite(self, event: FakeEvent) -> Any:
        """An invite from another server; Synapse stores it without the room's state."""
        answer = self.ask("federated_user_may_invite", event)
        if answer == NOT_SPAM:
            self._tell(event, {})
        return answer

    # -- rooms of other servers ---------------------------------------------------

    def remote_room(
        self,
        creator: str,
        *,
        dm: bool = True,
        members: Iterable[str] = (),
        creation: dict[str, Any] | None = None,
        extra: Iterable[tuple[str, str, dict[str, Any]]] = (),
    ) -> str:
        """A room another server holds; this server knows nothing of it yet."""
        room_id = self.new_room_id(creator.split(":", 1)[1])
        state: dict[tuple[str, str], FakeEvent] = {}

        def put(event_type: str, key: str, content: dict[str, Any], sender: str) -> None:
            state[(event_type, key)] = FakeEvent(room_id, event_type, sender, content, key)

        put("m.room.create", "", creation or {}, creator)
        put(MEMBER, creator, {"membership": "join"}, creator)
        put("m.room.join_rules", "", {"join_rule": "invite"}, creator)
        if dm:
            put("m.room.encryption", "", {"algorithm": MEGOLM}, creator)
            put("org.usir.dm", "", {"v": 1}, creator)
        for member in members:
            put(MEMBER, member, {"membership": "invite"}, creator)
        for event_type, key, content in extra:
            put(event_type, key, content, creator)
        self.api.elsewhere[room_id] = state
        return room_id

    def stripped(self, room_id: str) -> list[dict[str, Any]]:
        """The stripped state another server sends with an invite (prejoin types)."""
        types = {"m.room.create", "m.room.join_rules", "m.room.encryption", "m.room.name"}
        types |= {"org.usir.dm", "org.usir.community", "org.usir.channel"}
        return [
            {"type": t, "state_key": k, "content": dict(e.content), "sender": e.sender}
            for (t, k), e in self.api.elsewhere[room_id].items()
            if t in types and k == ""
        ]

    def invite_from_elsewhere(self, room_id: str, inviter: str, invitee: str) -> FakeEvent:
        event = FakeEvent(room_id, MEMBER, inviter, {"membership": "invite"}, invitee)
        event.unsigned["invite_room_state"] = self.stripped(room_id)
        return event

    # -- time and the usage check --------------------------------------------------

    def advance(self, ms: int) -> None:
        self.api.advance(ms)

    def membership(self, user_id: str, room_id: str) -> str | None:
        event = self.api.rooms.get(room_id, {}).get((MEMBER, user_id))
        return event.content["membership"] if event is not None else None


class CountingChecker:
    """A usage checker that records the checks and refuses those it is told to."""

    def __init__(self) -> None:
        self.checks: list[tuple[str, str, dict[str, Any]]] = []
        self.refusing: dict[str, int | None] = {}

    async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
        if action in self.refusing:
            refuse(action, retry_in_ms=self.refusing[action])
        self.checks.append((user_id, action, dict(params)))

    async def scale(self, user_id: str, limit: int) -> int:
        return limit
