# SPDX-License-Identifier: AGPL-3.0-only
"""Closing a community through the admin API (AC12): only this server's communities."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.errors import SynapseError
from synapse.util.frozenutils import freeze

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import Governance

HERE = "hs1.usir.test"
COOKIE = "session-of-ak"
SPACE = "!" + "s" * 43
CHANNEL = "!" + "c" * 43
DM = "!" + "d" * 43
FOREIGN_SPACE = "!" + "f" * 43
FOREIGN_ROOM = "!" + "g" * 43
UNKNOWN = "!" + "u" * 43
SERVICE_HERE = f"@usir:{HERE}"
SERVICE_THERE = "@usir:hs2.usir.test"


@dataclass
class Event:
    sender: str
    content: Any = field(default_factory=dict)


class Api(FakeModuleApi):
    """Rooms this server has: their create events."""

    def __init__(self) -> None:
        super().__init__()
        self.creates: dict[str, Event] = {
            SPACE: Event(SERVICE_HERE, {"type": "m.space"}),
            CHANNEL: Event(SERVICE_HERE),
            DM: Event(f"@u{'a' * 16}:{HERE}"),
            # Synapse freezes event content: an immutable mapping, not a dict.
            FOREIGN_SPACE: Event(SERVICE_THERE, freeze({"type": "m.space"})),
            FOREIGN_ROOM: Event(SERVICE_THERE),
        }

    async def get_room_state(self, room_id: str, event_filter: Any = None) -> dict[Any, Any]:
        create = self.creates.get(room_id)
        return {} if create is None else {("m.room.create", ""): create}


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class Admin:
    def __init__(self) -> None:
        self.api = Api()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        ctx = self.module.ctx
        ctx.router.install_admin_sessions(Sessions(), owner="test")
        ctx.rooms.register("test", self._classify)
        ctx.hooks.close_community.register("test", self._close)
        self.closed: list[str] = []
        self.close_error: Exception | None = None
        assert resolve(self.module.started)

    async def _classify(self, room_id: str) -> RoomClass | None:
        # As WP2 answers: only the rooms of this server's communities.
        if room_id == SPACE:
            return RoomClass(RoomKind.SPACE, space_id=SPACE)
        if room_id == CHANNEL:
            return RoomClass(RoomKind.CHAT, space_id=SPACE, channel_key="general")
        return None

    async def _close(self, space_id: str) -> None:
        if self.close_error is not None:
            raise self.close_error
        self.closed.append(space_id)

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    def close(
        self, space_id: str, note: str | None = None, *, cookie: str | None = COOKIE
    ) -> tuple[int, dict[str, Any]]:
        body = {"v": 1} if note is None else {"v": 1, "note": note}
        request = FakeRequest(
            "POST",
            f"{constants.HTTP_ADMIN_V1}/communities/{quote(space_id, safe='')}/closure",
            json_body=body,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, e.error_dict(None)

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]


@pytest.fixture
def admin() -> Admin:
    return Admin()


def test_closing_a_community_of_this_server_fires_the_hook(admin: Admin) -> None:
    st, res = admin.close(SPACE, "illegal content")
    assert (st, res) == (200, {"v": 1})
    assert admin.closed == [SPACE]
    assert admin.actions() == [("ak", "community.close", SPACE, "illegal content")]


def test_a_community_of_another_server_can_only_be_blocked(admin: Admin) -> None:
    st, res = admin.close(FOREIGN_SPACE)
    assert (st, res["errcode"]) == (409, "USIR_GOVERNANCE_NOT_LOCAL")
    assert admin.closed == [] and admin.actions() == []


@pytest.mark.parametrize("room_id", [CHANNEL, DM, FOREIGN_ROOM, UNKNOWN])
def test_rooms_that_are_not_a_community_are_not_found(admin: Admin, room_id: str) -> None:
    st, res = admin.close(room_id)
    assert (st, res["errcode"]) == (404, "USIR_COMMUNITY_NOT_FOUND")
    assert admin.closed == [] and admin.actions() == []


def test_a_failed_closure_is_reported_and_not_logged(admin: Admin) -> None:
    admin.close_error = SynapseError(502, "the reconciler could not finish")
    st, _ = admin.close(SPACE)
    assert st == 502
    assert admin.actions() == []


@pytest.mark.parametrize("space_id", ["no-bang", "!", "!" + "a" * 255, "!bad id"])
def test_malformed_space_ids_are_refused(admin: Admin, space_id: str) -> None:
    st, res = admin.close(space_id)
    assert (st, res["errcode"]) == (400, "M_INVALID_PARAM")
    assert admin.closed == []


def test_closing_needs_the_admin_session(admin: Admin) -> None:
    st, res = admin.close(SPACE, cookie=None)
    assert (st, res["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    assert admin.closed == []
