# SPDX-License-Identifier: AGPL-3.0-only
"""A server with reports to test against: hs1, its rooms and events, made-up accounts.

The encrypted channel ``CHANNEL`` holds the messages of fixtures/megolm.json (made by
vodozemac), sent by ``CAROL`` of hs2; ``SPACE`` is her server's listed community.
``World(server_name=THERE)`` is hs2 with the same rooms and events, its own
communities classed as WP2 would (wp10_handover_fakes.py connects the two).
"""

from __future__ import annotations

import base64
import copy
import functools
import itertools
import json
import pathlib
from collections.abc import Awaitable, Iterable
from dataclasses import dataclass, field
from types import SimpleNamespace
from typing import Any

from synapse.api.errors import SynapseError
from synapse.util.frozenutils import freeze

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.service import DEFAULT_LOCALPART
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.megolm import ALGORITHM, MessageKey

FIXTURES = json.loads(
    (pathlib.Path(__file__).parent / "fixtures" / "megolm.json").read_text(encoding="utf-8")
)
A = FIXTURES["sessions"]["a"]
B = FIXTURES["sessions"]["b"]

HERE, THERE = "hs1.usir.test", "hs2.usir.test"
SERVICE_HERE, SERVICE_THERE = f"@{DEFAULT_LOCALPART}:{HERE}", f"@{DEFAULT_LOCALPART}:{THERE}"
ALICE, BOB, DAVE = f"@alice:{HERE}", f"@bob:{HERE}", f"@dave:{HERE}"
CAROL = f"@carol:{THERE}"
COOKIE = "session-of-ak"
#: 32 bytes of made-up key, base64.
EVIDENCE_KEY = base64.b64encode(bytes(range(32))).decode("ascii")
DIRECTORY_URL = "https://directory.usir.test"


def rid(c: str) -> str:
    return "!" + c * 43


#: hs2's listed community and its rooms.
SPACE = rid("s")
CHANNEL = A["room_id"]  # encrypted chat channel: listed by the space, with marker and parent
OPEN = rid("o")  # unencrypted channel: only its marker names the space
PARENTED = rid("p")  # only its m.space.parent (with via) names the space
CHILD = rid("c")  # only the space's m.space.child lists it
UNLINKED = rid("n")  # an m.space.parent without via: not a room of the space
#: Other rooms.
OTHER_SPACE = rid("x")  # another community of hs2
OTHER_ROOM = rid("y")  # its channel
NOT_A_SPACE = rid("z")  # a room of hs2 that is not a space
UNKNOWN_SPACE = rid("u")  # a community of hs2 this server has none of
LOCAL_SPACE = rid("l")  # hs1's community, not listed
LOCAL_CHAT = rid("m")
LOCAL_ROOM = rid("q")  # a space of hs1 that is no community
DM_BOB = rid("d")  # alice and bob
DM_CAROL = rid("e")  # alice and carol
GROUP = rid("g")  # alice and bob, and then dave as well


@dataclass
class Event:
    sender: str
    type: str
    state_key: str | None
    content: Any = field(default_factory=dict)
    room_id: str = ""
    stream_ordering: int = 0
    outlier: bool = False
    origin_server_ts: int = 1_790_000_000_000

    @property
    def event_id(self) -> str:
        return f"$state{self.stream_ordering}"

    @property
    def membership(self) -> str:
        return str(self.content["membership"])

    @property
    def internal_metadata(self) -> Event:
        return self

    def is_outlier(self) -> bool:
        return self.outlier

    def is_state(self) -> bool:
        return self.state_key is not None


class HomeServer:
    """What ``governance.seen`` and ``known`` read of Synapse besides the module API."""

    def __init__(self, api: Api) -> None:
        self._api = api

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self)

    def get_storage_controllers(self) -> Any:
        return SimpleNamespace(state=self)

    async def get_users_in_room(self, room_id: str) -> list[str]:
        return [
            state_key
            for (event_type, state_key), event in self._api.state.get(room_id, {}).items()
            if event_type == "m.room.member" and event.membership == "join"
        ]

    async def get_rooms_for_user(self, user_id: str) -> list[str]:
        return [r for r in self._api.state if user_id in await self.get_users_in_room(r)]

    async def get_membership_event_ids_for_user(self, user_id: str, room_id: str) -> set[str]:
        return {
            event.event_id
            for event in self._api.memberships
            if (event.state_key, event.room_id) == (user_id, room_id)
        }

    async def get_events(self, event_ids: Iterable[str]) -> dict[str, Any]:
        wanted = set(event_ids)
        found: dict[str, Any] = {
            e.event_id: e for e in self._api.memberships if e.event_id in wanted
        }
        for event_id in wanted & self._api.events.keys():
            sender = self._api.events[event_id]["sender"]
            outlier = event_id not in self._api.state_after
            metadata = SimpleNamespace(is_outlier=functools.partial(bool, outlier))
            found[event_id] = SimpleNamespace(
                event_id=event_id, sender=sender, internal_metadata=metadata
            )
        return found

    async def get_state_for_event(self, event_id: str, state_filter: Any) -> dict[Any, Event]:
        return (await self.get_state_for_events([event_id], state_filter))[event_id]

    async def get_state_for_events(
        self, event_ids: Iterable[str], state_filter: Any
    ) -> dict[str, dict[Any, Event]]:
        states = {}
        for event_id in event_ids:
            if event_id not in self._api.state_after:
                raise RuntimeError(f"no state for {event_id}")
            states[event_id] = dict(state_filter.filter_state(self._api.state_after[event_id]))
        return states


class Api(FakeModuleApi):
    """The rooms this server has, as their current state, and the events it stores. As in
    Synapse, the state of a room is gone once the last account from here has left it, or
    was put out; what it was at each membership event is not."""

    def __init__(self, server_name: str = HERE) -> None:
        super().__init__(server_name)
        self.state: dict[str, dict[tuple[str, str], Event]] = {}
        self.memberships: list[Event] = []
        #: Event ID of a membership event or a message -> the state of its room after it.
        self.state_after: dict[str, dict[tuple[str, str], Event]] = {}
        #: What was sent into rooms, which this package only does to delete a message.
        self.sent: list[dict[str, Any]] = []
        self._orderings = itertools.count(1)
        self._hs = HomeServer(self)

    def _event(
        self, sender: str, event_type: str, state_key: str, content: dict[str, Any], room_id: str
    ) -> Event:
        return Event(sender, event_type, state_key, freeze(content), room_id, next(self._orderings))

    def put(
        self,
        room_id: str,
        event_type: str,
        state_key: str,
        content: dict[str, Any],
        sender: str = SERVICE_THERE,
    ) -> Event:
        event = self._event(sender, event_type, state_key, content, room_id)
        self.state.setdefault(room_id, {})[(event_type, state_key)] = event
        return event

    def create(self, room_id: str, sender: str, *, space: bool = False) -> None:
        self.put(room_id, "m.room.create", "", {"type": "m.space"} if space else {}, sender)

    def member(
        self,
        room_id: str,
        user_id: str,
        membership: str = "join",
        sender: str | None = None,
        **seen: Any,
    ) -> None:
        """``sender`` is whoever invited or banned them, or put them out. ``seen``: their
        name and picture there."""
        content = {"membership": membership, **seen}
        event = self.put(room_id, "m.room.member", user_id, content, sender or user_id)
        self.memberships.append(event)
        state = self.state[room_id]
        self.state_after[event.event_id] = dict(state)
        if self.is_mine(user_id) and not any(
            key[0] == "m.room.member" and self.is_mine(key[1]) and member.membership == "join"
            for key, member in state.items()
        ):
            del self.state[room_id]

    def invitation(self, room_id: str, user_id: str, *steps: tuple[str, str]) -> None:
        """An invite to a room elsewhere that nobody from here is in, and how it ended, as
        (membership, sender) each: this server learns nothing else of the room."""
        for membership, sender in steps:
            event = self._event(
                sender, "m.room.member", user_id, {"membership": membership}, room_id
            )
            event.outlier = True
            self.memberships.append(event)

    def purge(self, room_id: str) -> None:
        """The room is deleted here, with everything that belongs to it."""
        self.state.pop(room_id, None)
        self.memberships = [e for e in self.memberships if e.room_id != room_id]
        self.events = {k: e for k, e in self.events.items() if e["room_id"] != room_id}

    async def get_room_state(self, room_id: str, event_filter: Any = None) -> dict[Any, Any]:
        state = self.state.get(room_id, {})
        if event_filter is None:
            return dict(state)
        wanted = list(event_filter)
        return {
            key: event
            for key, event in state.items()
            if any(key[0] == t and (k is None or key[1] == k) for t, k in wanted)
        }

    def store(
        self, event_id: str, room_id: str, sender: str, event_type: str, content: Any, **extra: Any
    ) -> None:
        self.events[event_id] = {
            "type": event_type,
            "room_id": room_id,
            "sender": sender,
            "event_id": event_id,
            "origin_server_ts": 1_700_000_000_000 + len(self.events),
            "content": content,
            "unsigned": extra.pop("unsigned", {}),
            **extra,
        }
        self.state_after[event_id] = dict(self.state.get(room_id, {}))

    def redact(self, event_id: str, sender: str) -> None:
        event = self.events[event_id]
        event["content"] = {}
        event["unsigned"] = {"redacted_because": {"type": "m.room.redaction", "sender": sender}}

    async def create_and_send_event_into_room(self, event_dict: dict[str, Any]) -> None:
        self.sent.append(event_dict)
        assert event_dict["type"] == "m.room.redaction"
        event_id = event_dict["content"]["redacts"]
        assert self.events[event_id]["room_id"] == event_dict["room_id"]
        self.redact(event_id, event_dict["sender"])


def marker(space_id: str, key: str = "general", kind: str = "chat") -> dict[str, Any]:
    return {"v": 1, "space_id": space_id, "key": key, "kind": kind}


#: What an edit has besides its ciphertext, for the servers to read.
EDITS_A3 = {"m.relates_to": {"rel_type": "m.replace", "event_id": "$a3"}}


def encrypted(session: dict[str, Any], index: int) -> dict[str, Any]:
    message = next(m for m in session["messages"] if m["index"] == index)
    return {
        "algorithm": ALGORITHM,
        "ciphertext": message["ciphertext"],
        "session_id": session["session_id"],
        "device_id": "CAROLPHONE",
        "sender_key": "c2VuZGVyIGtleSBvZiBjYXJvbA",
    }


def build(api: Api) -> None:
    api.create(SPACE, SERVICE_THERE, space=True)
    api.put(SPACE, "m.room.name", "", {"name": "桌游俱乐部"})
    api.put(SPACE, "org.usir.community", "", {"v": 1, "join_mode": "open"})
    api.put(
        SPACE,
        "org.usir.community.listing",
        "",
        {"v": 1, "listed": True, "category": "games", "tags": ["桌游"], "lang": "zh-Hans"},
    )
    api.put(SPACE, "m.space.child", CHANNEL, {"via": [THERE], "order": "0"})
    api.put(SPACE, "m.space.child", CHILD, {"via": [THERE]})
    api.create(CHANNEL, SERVICE_THERE)
    api.put(CHANNEL, "org.usir.channel", "", marker(SPACE))
    api.put(CHANNEL, "m.space.parent", SPACE, {"via": [THERE], "canonical": True})
    api.put(CHANNEL, "m.room.encryption", "", {"algorithm": ALGORITHM})
    api.create(OPEN, SERVICE_THERE)
    api.put(OPEN, "org.usir.channel", "", marker(SPACE, "open"))
    api.create(PARENTED, SERVICE_THERE)
    api.put(PARENTED, "m.space.parent", SPACE, {"via": [THERE]})
    api.create(CHILD, SERVICE_THERE)
    api.create(UNLINKED, SERVICE_THERE)
    api.put(UNLINKED, "m.space.parent", SPACE, {})
    api.create(OTHER_SPACE, SERVICE_THERE, space=True)
    api.create(OTHER_ROOM, SERVICE_THERE)
    api.put(OTHER_ROOM, "org.usir.channel", "", marker(OTHER_SPACE))
    api.create(NOT_A_SPACE, CAROL)
    api.create(LOCAL_SPACE, SERVICE_HERE, space=True)
    api.put(LOCAL_SPACE, "org.usir.community", "", {"v": 1, "join_mode": "invite"})
    api.create(LOCAL_CHAT, SERVICE_HERE)
    api.put(LOCAL_CHAT, "org.usir.channel", "", marker(LOCAL_SPACE), SERVICE_HERE)
    api.create(LOCAL_ROOM, SERVICE_HERE, space=True)
    api.create(DM_BOB, ALICE)
    api.member(DM_BOB, ALICE)
    api.member(DM_BOB, BOB)
    api.create(DM_CAROL, CAROL)
    api.member(DM_CAROL, CAROL)
    api.member(DM_CAROL, ALICE, "leave")
    api.create(GROUP, ALICE)
    for user_id in (ALICE, BOB, DAVE):
        api.member(GROUP, user_id)

    for session, prefix in ((A, "$a"), (B, "$b")):
        for message in session["messages"]:
            index = message["index"]
            api.store(
                f"{prefix}{index}", CHANNEL, CAROL, "m.room.encrypted", encrypted(session, index)
            )
    api.store("$own", CHANNEL, ALICE, "m.room.encrypted", encrypted(A, 4))
    api.store("$edit", CHANNEL, CAROL, "m.room.encrypted", {**encrypted(A, 5), **EDITS_A3})
    api.store(
        "$redacted",
        CHANNEL,
        CAROL,
        "m.room.encrypted",
        {},
        unsigned={"redacted_because": {"type": "m.room.redaction", "sender": CAROL}},
    )
    api.store("$spam", OPEN, CAROL, "m.room.message", {"msgtype": "m.text", "body": "加我领红包"})
    api.store(
        "$spam_name",
        OPEN,
        CAROL,
        "m.room.member",
        {"membership": "join", "displayname": "领红包找我"},
        state_key=CAROL,
    )
    api.store("$open_encrypted", OPEN, CAROL, "m.room.encrypted", encrypted(A, 5))
    api.store("$other", OTHER_ROOM, CAROL, "m.room.message", {"msgtype": "m.text", "body": "x"})
    api.store("$parented", PARENTED, CAROL, "m.room.message", {"msgtype": "m.text", "body": "p"})
    api.store("$child", CHILD, CAROL, "m.room.message", {"msgtype": "m.text", "body": "c"})
    api.store("$unlinked", UNLINKED, CAROL, "m.room.message", {"msgtype": "m.text", "body": "u"})
    api.store("$local", LOCAL_CHAT, DAVE, "m.room.message", {"msgtype": "m.text", "body": "l"})
    api.store("$bob", DM_BOB, BOB, "m.room.message", {"msgtype": "m.text", "body": "滚"})
    api.store("$carol", DM_CAROL, CAROL, "m.room.message", {"msgtype": "m.text", "body": "等着"})


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


#: WP2's classes of each server's own communities.
CLASSES: dict[str, dict[str, RoomClass]] = {
    HERE: {
        LOCAL_SPACE: RoomClass(RoomKind.SPACE, space_id=LOCAL_SPACE),
        LOCAL_CHAT: RoomClass(RoomKind.CHAT, space_id=LOCAL_SPACE, channel_key="general"),
    },
    THERE: {
        SPACE: RoomClass(RoomKind.SPACE, space_id=SPACE),
        CHANNEL: RoomClass(RoomKind.CHAT, space_id=SPACE, channel_key="general"),
        OPEN: RoomClass(RoomKind.CHAT, space_id=SPACE, channel_key="open"),
        OTHER_SPACE: RoomClass(RoomKind.SPACE, space_id=OTHER_SPACE),
        OTHER_ROOM: RoomClass(RoomKind.CHAT, space_id=OTHER_SPACE, channel_key="general"),
    },
}


class World:
    def __init__(
        self,
        *,
        evidence_key: str | None = EVIDENCE_KEY,
        directory_url: str | None = DIRECTORY_URL,
        assertion_key: str | None = None,
        server_name: str = HERE,
    ) -> None:
        self.server_name = server_name
        self.api = Api(server_name)
        build(self.api)
        self.http = FakeAdminApi(self.api)
        governance: dict[str, Any] = {}
        if evidence_key is not None:
            governance["evidence_key"] = evidence_key
        if assertion_key is not None:
            governance["directory_assertion_key"] = assertion_key
        self.config: dict[str, Any] = {"subpackages": ["governance"], "governance": governance}
        if directory_url is not None:
            self.config["subpackages"].append("directory")
            self.config["directory"] = {"url": directory_url}
        self.classes = dict(CLASSES[server_name])
        self.start()
        self.tokens = {
            user_id: self.api.login(user_id)
            for user_id in (ALICE, BOB, DAVE, CAROL)
            if self.api.is_mine(user_id)
        }

    def start(self) -> None:
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config(self.config), self.api, http=self.http
        )
        ctx = self.module.ctx
        ctx.router.install_admin_sessions(Sessions(), owner="test")
        ctx.rooms.register("test", self._classify)
        ctx.rooms.register("test", self._classify_copy, remote=True)
        assert resolve(self.module.started)

    def restart(self) -> None:
        """A second later Synapse runs again: what it stores is there, and nothing else."""
        api = copy.copy(self.api)
        api.resources, api.module_callbacks, api.auth_checkers = {}, {}, {}
        api.looping_calls, api.delayed_calls = [], []
        api.clock.advance(1000)
        self.api, self.http = api, FakeAdminApi(api)
        self.start()

    async def _classify(self, room_id: str) -> RoomClass | None:
        # As WP2 answers: only the rooms of this server's communities.
        return self.classes.get(room_id)

    async def _classify_copy(self, room_id: str) -> RoomClass | None:
        # And for rooms of other servers: a channel has a marker by whoever made the room.
        state = self.api.state.get(room_id, {})
        create = state.get(("m.room.create", ""))
        named = state.get(("org.usir.channel", ""))
        if create is None or named is None or create.sender != named.sender:
            return None
        content = named.content
        return RoomClass(RoomKind.CHAT, space_id=content["space_id"], channel_key=content["key"])

    def dissolve(self, space_id: str) -> None:
        """A community of this server is over: WP2 classes its space no longer, which
        stays for some days with the marker in it."""
        service = self.module.ctx.service.user_id
        self.api.put(space_id, "org.usir.community.dissolved", "", {"v": 1}, service)
        del self.classes[space_id]

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    def report(self, body: Any, *, user_id: str = ALICE) -> tuple[int, dict[str, Any]]:
        return self._dispatch(Group.CLIENT, self._report_request(body, user_id))

    def reporting(self, body: Any) -> Awaitable[Any]:
        """``report``, for one that has to wait."""
        request = self._report_request(body, ALICE)
        return self.module.ctx.router.dispatch(Group.CLIENT, request)  # type: ignore[arg-type]

    def _report_request(self, body: Any, user_id: str) -> FakeRequest:
        return FakeRequest(
            "POST",
            constants.HTTP_CLIENT_V1 + "/reports",
            json_body=body,
            headers={"Content-Type": "application/json"},
            access_token=self.tokens[user_id],
        )

    def preview(self, body: Any, *, user_id: str = ALICE) -> tuple[int, dict[str, Any]]:
        """``previewReportRecipients``."""
        request = FakeRequest(
            "POST",
            constants.HTTP_CLIENT_V1 + "/reports/recipients",
            json_body=body,
            headers={"Content-Type": "application/json"},
            access_token=self.tokens[user_id],
        )
        return self._dispatch(Group.CLIENT, request)

    def admin(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        cookie: str | None = COOKIE,
        query: dict[str, str] | None = None,
    ) -> tuple[int, dict[str, Any]]:
        json_type = body is not None or method in ("POST", "PUT")  # as the console sends
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            headers={"Content-Type": "application/json"} if json_type else None,
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
            query=query,
        )
        return self._dispatch(Group.ADMIN, request)

    def _dispatch(self, group: Group, request: FakeRequest) -> tuple[int, dict[str, Any]]:
        try:
            return resolve(self.module.ctx.router.dispatch(group, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, e.error_dict(None)

    def allow_many(self) -> None:
        """More reports a day than the tests make."""
        resolve(self.module.ctx.tunables.update({"governance.reports_per_day": 1000}))

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]

    def dump(self) -> str:
        """Every row of every table, as text: for what must never be stored."""
        rows = []
        for table in sorted(self.api.db.tables()):
            rows.extend(repr(row) for row in self.api.db.query(f"SELECT * FROM {table}"))  # noqa: S608
        return "\n".join(rows)


def community(space_id: str = SPACE, server_name: str = THERE) -> dict[str, Any]:
    return {"kind": "community", "community": {"server_name": server_name, "space_id": space_id}}


def dm(room_id: str = DM_CAROL, user_id: str = CAROL) -> dict[str, Any]:
    return {"kind": "dm", "room_id": room_id, "user_id": user_id}


def key_of(session: dict[str, Any], index: int) -> str:
    """``message_key`` of the message at ``index``, as the reporter's app hands it over."""
    return str(next(m for m in session["messages"] if m["index"] == index)["message_key"])


#: The key of every encrypted event ``build`` stores.
MESSAGE_KEYS = {
    **{f"$a{m['index']}": m["message_key"] for m in A["messages"]},
    **{f"$b{m['index']}": m["message_key"] for m in B["messages"]},
    "$own": key_of(A, 4),
    "$edit": key_of(A, 5),
    "$open_encrypted": key_of(A, 5),
}
#: For events this server does not have, or has without their content.
SOME_KEY = MessageKey(bytes(range(32))).to_b64url()


def megolm(
    *event_ids: str, room_id: str = CHANNEL, keys: dict[str, Any] | None = None
) -> dict[str, Any]:
    """Each event with the key of its own message, or the one ``keys`` gives it."""
    known = MESSAGE_KEYS | (keys or {})
    return {
        "type": "megolm",
        "room_id": room_id,
        "events": [
            {"event_id": event_id, "message_key": known.get(event_id, SOME_KEY)}
            for event_id in event_ids
        ],
    }


def room(room_id: str, *event_ids: str) -> dict[str, Any]:
    return {"type": "room", "room_id": room_id, "event_ids": list(event_ids)}


def direct(*messages: tuple[str, int, str]) -> dict[str, Any]:
    return {
        "type": "direct",
        "messages": [{"from": who, "ts": ts, "body": body} for who, ts, body in messages],
    }


def report_body(target: dict[str, Any], *evidence: dict[str, Any], **extra: Any) -> dict[str, Any]:
    body: dict[str, Any] = {"v": 1, "target": target, "reason": "harassment"}
    if evidence:
        body["evidence"] = list(evidence)
    body.update(extra)
    return body
