# SPDX-License-Identifier: AGPL-3.0-only
"""Fakes for the directory tests: spaces, the directory service, and a server to run.

``start`` builds a module with ``governance`` and wires a ``Directory`` to fake spaces
and a fake directory, the way ``setup`` wires the real ones.
"""

from __future__ import annotations

import base64
import hashlib
import json
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from typing import Any

from tests import contracts
from usir_synapse import UsirModule
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Group
from usir_synapse.common.service import HttpResponse
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.directory import Directory, DirectorySettings
from usir_synapse.directory.listing import (
    DISSOLVED,
    FROZEN,
    LISTING,
    NAME,
    SETTINGS,
    TOPIC,
    SpaceEvent,
)

SERVER = "hs1.usir.test"
DIRECTORY_URL = "https://directory.usir.test"


def space_id(seed: int) -> str:
    """A room version 12 space ID: "!" and 43 base64url characters."""
    digest = hashlib.sha256(f"space {seed}".encode()).digest()
    return "!" + base64.urlsafe_b64encode(digest).decode().rstrip("=")


@dataclass
class FakeSpace:
    state: dict[tuple[str, str], SpaceEvent] = field(default_factory=dict)
    members: int = 1
    create_event: dict[str, Any] | None = None


class FakeSpaces:
    """``listing.Spaces`` over spaces held in memory; counts the member counts."""

    def __init__(self) -> None:
        self.spaces: dict[str, FakeSpace] = {}
        self.member_counts = 0

    def add(self, room_id: str) -> FakeSpace:
        space = self.spaces[room_id] = FakeSpace(
            create_event={
                "type": "m.room.create",
                "sender": f"@usir-service:{SERVER}",
                "state_key": "",
                "content": {"room_version": "12", "type": "m.space"},
                "origin_server_ts": 1,
                "hashes": {"sha256": "fake"},
                "signatures": {SERVER: {"ed25519:a": "fake"}},
            }
        )
        return space

    async def state(
        self, room_id: str, keys: Iterable[tuple[str, str]]
    ) -> dict[tuple[str, str], SpaceEvent]:
        space = self.spaces.get(room_id)
        if space is None:
            return {}
        return {key: space.state[key] for key in keys if key in space.state}

    async def create_event(self, room_id: str) -> dict[str, Any] | None:
        space = self.spaces.get(room_id)
        return None if space is None else space.create_event

    async def joined_count(self, room_id: str) -> int:
        self.member_counts += 1
        space = self.spaces.get(room_id)
        return 0 if space is None else space.members


@dataclass
class FakeEvent:
    """The part of Synapse's ``EventBase`` that ``on_new_event`` reads."""

    type: str
    room_id: str
    content: dict[str, Any]
    state_key: str | None = ""
    origin_server_ts: int = 0

    def get_state_key(self) -> str | None:
        return self.state_key


@dataclass
class DirectoryRequest:
    method: str
    path: str
    headers: dict[str, str]
    body: Any


Answer = tuple[int, Any] | Exception


def said(result: str) -> Answer:
    """A submission whose pull came to ``result``."""
    return 202, {"v": 1, "result": result}


class FakeDirectory:
    """An ``HttpSender`` playing the directory: records requests, answers per path.

    ``answers[path]`` is a list of answers used one after another (the last one stays),
    each ``(status, json body)``, an exception to raise, or a function of the request that
    gives one of them; ``on_submit`` runs while a submission is being answered. Unless a
    test says otherwise, the directory gets through to the server and takes what it finds:
    ``listed`` tells it, as a pull would.
    """

    def __init__(self, listed: Callable[[str], bool]) -> None:
        self.requests: list[DirectoryRequest] = []
        self.answers: dict[str, list[Answer | Callable[[DirectoryRequest], Answer]]] = {
            "/v1/submit": [lambda r: said("taken" if listed(r.body["space_id"]) else "not_listed")],
            "/v1/categories": [(200, categories(1))],
            "/v1/search": [(200, {"v": 1, "items": []})],
        }
        self.on_submit: Callable[[], None] | None = None

    def answer(self, path: str, *answers: Answer | Callable[[DirectoryRequest], Answer]) -> None:
        self.answers[path] = list(answers)

    def paths(self) -> list[str]:
        return [r.path for r in self.requests]

    def submitted(self) -> list[str]:
        return [r.body["space_id"] for r in self.requests if r.path == "/v1/submit"]

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        if not url.startswith(DIRECTORY_URL + "/"):
            raise AssertionError(f"request outside the directory: {url}")
        path = url[len(DIRECTORY_URL) :]
        parsed = None if body is None else json.loads(body)
        self.requests.append(DirectoryRequest(method, path, dict(headers), parsed))
        if path == "/v1/submit" and self.on_submit is not None:
            self.on_submit()
        queue = self.answers.get(path, [(404, {"errcode": "M_UNRECOGNIZED"})])
        answer = queue.pop(0) if len(queue) > 1 else queue[0]
        if callable(answer):
            answer = answer(self.requests[-1])
        if isinstance(answer, Exception):
            raise answer
        status, payload = answer
        raw = payload if isinstance(payload, bytes) else json.dumps(payload).encode()
        return HttpResponse(status, raw)


def categories(version: int) -> dict[str, Any]:
    return {
        "v": 1,
        "version": version,
        "categories": [
            {"key": "games", "names": {"zh-Hans": "游戏", "en": "Games"}},
            {"key": "books", "names": {"zh-Hans": "读书", "en": "Books", "ja": "読書"}},
        ],
    }


def card(seed: int, name: str = "桌游俱乐部") -> dict[str, Any]:
    return {
        "server_name": SERVER,
        "space_id": space_id(seed),
        "name": name,
        "category": "games",
        "tags": ["桌游"],
        "lang": "zh-Hans",
        "join_mode": "open",
        "member_count": 3,
        "updated_ts": 1,
    }


class Server:
    """A homeserver with governance and the directory part, on fakes."""

    def __init__(self, *, url: str | None = DIRECTORY_URL) -> None:
        self.api = FakeModuleApi(SERVER)
        config = UsirModule.parse_config({"subpackages": ["governance"]})
        self.module = UsirModule(config, self.api, http=FakeAdminApi(self.api))  # type: ignore[arg-type]
        assert resolve(self.module.started)
        self.ctx = self.module.ctx
        self.spaces = FakeSpaces()
        self.directory_service = FakeDirectory(self.serves)
        self.local: set[str] = set()
        self.ctx.rooms.register("community-fake", self._classify)
        self.directory = Directory(
            self.ctx,
            DirectorySettings(url),
            sender=self.directory_service,
            spaces=self.spaces,
        )
        self.directory.register()
        resolve(self.directory.start())

    def serves(self, space_id: str) -> bool:
        """Whether the directory finds a listing when it asks this server for one."""
        return resolve(self.directory.listings.listing(space_id)) is not None

    async def _classify(self, room_id: str) -> RoomClass | None:
        if room_id in self.local:
            return RoomClass(RoomKind.SPACE, space_id=room_id)
        return None

    # -- spaces ---------------------------------------------------------------

    def community(self, seed: int, *, listed: bool = True, join_mode: str = "open") -> str:
        """A local community with a name, a topic and (by default) a listing."""
        room_id = space_id(seed)
        self.local.add(room_id)
        self.spaces.add(room_id)
        self.set_state(room_id, NAME, {"name": f"桌游俱乐部 {seed}"}, notify=False)
        self.set_state(room_id, TOPIC, {"topic": "周末一起玩桌游"}, notify=False)
        self.set_state(room_id, SETTINGS, {"v": 1, "join_mode": join_mode}, notify=False)
        self.set_state(room_id, LISTING, listing(listed), notify=False)
        return room_id

    def set_state(
        self, room_id: str, event_type: str, content: dict[str, Any], *, notify: bool = True
    ) -> None:
        """Change the space's state; ``notify`` tells the module, as Synapse would."""
        space = self.spaces.spaces[room_id]
        space.state[(event_type, "")] = SpaceEvent(event_type, content, self.api.clock.now_ms)
        if notify:
            self.new_event(FakeEvent(event_type, room_id, content))

    def new_event(self, event: FakeEvent) -> None:
        """Synapse calls ``on_new_event``; the tasks it starts run right after."""
        for callback in self.api.module_callbacks.get("on_new_event", []):
            resolve(callback(event, {}))
        self.api.advance(0)

    def list(self, room_id: str, listed: bool = True) -> None:
        self.set_state(room_id, LISTING, listing(listed))

    def dissolve(self, room_id: str) -> None:
        self.set_state(room_id, DISSOLVED, {"v": 1, "dissolved_ts": self.api.clock.now_ms})

    def freeze(self, room_id: str, frozen: bool = True) -> None:
        """The operator starts to close a community, or takes that back."""
        ends = {"dissolves_ts": self.api.clock.now_ms + 7 * 86_400_000} if frozen else {}
        self.set_state(room_id, FROZEN, {"v": 1, "frozen": frozen, **ends})

    # -- requests -------------------------------------------------------------

    def get(self, group: Group, path: str, **kwargs: Any) -> tuple[int, dict[str, Any]]:
        return self.request(group, "GET", path, **kwargs)

    def request(
        self, group: Group, method: str, path: str, **kwargs: Any
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(method, group.value + path, **kwargs)
        try:
            return contracts.dispatch(self.ctx.router, group, request)
        except Exception as e:
            code = getattr(e, "code", None)
            if not isinstance(code, int):
                raise
            body = e.error_dict(None)  # type: ignore[attr-defined]
            return code, body

    def submission(self, room_id: str) -> Any:
        return resolve(self.directory.submitter.store.get(room_id))  # type: ignore[union-attr]

    def tick(self) -> None:
        """The periodic flush, as its timer would run it."""
        self.api.run_looping_call("usir_directory_submit_tick")


def listing(listed: bool) -> dict[str, Any]:
    if not listed:
        return {"v": 1, "listed": False}
    return {
        "v": 1,
        "listed": True,
        "category": "games",
        "tags": ["桌游", "周末"],
        "lang": "zh-Hans",
    }
