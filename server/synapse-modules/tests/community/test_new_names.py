# SPDX-License-Identifier: AGPL-3.0-only
"""``community.new_names``: whom a new name reaches, and in which rooms. Inside a real
Synapse: test_synapse_community.py."""

from __future__ import annotations

from functools import partial
from inspect import signature
from types import SimpleNamespace
from typing import Any
from unittest.mock import AsyncMock

import pytest
import synapse.module_api  # noqa: F401 - before the handlers, which import each other
from synapse.api.errors import SynapseError
from synapse.handlers.profile import UPDATE_JOIN_STATES_ACTION_NAME, ProfileHandler
from synapse.handlers.room_member import RoomMemberHandler
from synapse.types import JsonDict, TaskStatus, UserID, create_requester
from synapse.util.task_scheduler import TaskScheduler
from twisted.internet import defer

from usir_synapse.common.testing import resolve, started
from usir_synapse.community import new_names

ANN = "@ann:hs1.usir.test"
USER = UserID.from_string(ANN)


class Server:
    """The parts of Synapse that carry the new name of an account into its rooms. The way
    through the rooms is Synapse's own."""

    def __init__(self, *rooms: str) -> None:
        self.rooms = set(rooms)
        #: Where somebody was joined, and what the join said.
        self.joined: list[tuple[str, JsonDict | None]] = []
        #: What happens while a room is joined, before its turn comes.
        self.meanwhile: Any = AsyncMock()
        self.members: Any = SimpleNamespace(
            update_membership=self.join, update_membership_locked=self.join_in_turn
        )
        self.profiles: Any = SimpleNamespace(
            hs=self, store=self, _task_scheduler=SimpleNamespace(update_task=AsyncMock())
        )
        self.profiles._update_join_states_task = partial(
            ProfileHandler._update_join_states_task, self.profiles
        )
        self.actions: dict[str, Any] = {}
        new_names.install(SimpleNamespace(_hs=self))

    def get_datastores(self) -> Any:
        return SimpleNamespace(main=self)

    def get_room_member_handler(self) -> Any:
        return self.members

    def get_profile_handler(self) -> Any:
        return self.profiles

    def get_task_scheduler(self) -> Any:
        return SimpleNamespace(
            register_action=lambda function, name: self.actions.update({name: function})
        )

    async def get_rooms_for_user(self, user_id: str) -> set[str]:
        assert user_id == ANN
        return set(self.rooms)

    async def join(
        self, requester: Any, target: Any, room_id: str, action: str, **more: Any
    ) -> tuple[str, int]:
        await self.meanwhile(room_id)
        return await self.members.update_membership_locked(
            requester, target, room_id, action, content=more.get("content")
        )

    async def join_in_turn(
        self, requester: Any, target: Any, room_id: str, action: str, *, content: JsonDict | None
    ) -> tuple[str, int]:
        assert (requester.user, target, action) == (USER, USER, "join")
        self.joined.append((room_id, content))
        self.rooms.add(room_id)
        return "$join", 1

    def show_the_new_name(self) -> defer.Deferred[Any]:
        """Synapse goes through the rooms of the account."""
        params = {"requester_authenticated_entity": ANN}
        task = SimpleNamespace(id="1", resource_id=ANN, params=params, result=None)
        return started(self.actions[UPDATE_JOIN_STATES_ACTION_NAME](task))


def test_who_left_meanwhile_is_not_joined_again() -> None:
    server = Server("!a", "!b", "!c", "!d")

    async def leave(room_id: str) -> None:
        # From a room that comes later, and from one whose turn is just coming.
        server.rooms -= {"!a": {"!b"}, "!c": {"!c"}}.get(room_id, set())

    server.meanwhile = leave
    assert resolve(server.show_the_new_name()) == (TaskStatus.COMPLETE, None, None)
    assert server.joined == [("!a", {}), ("!d", {})]
    assert server.rooms == {"!a", "!d"}


def test_a_join_that_is_no_new_name_goes_on_as_before() -> None:
    server = Server()
    content = {"displayname": "Ann"}

    def join(**more: Any) -> tuple[str, int]:
        me = create_requester(ANN)
        return resolve(server.members.update_membership(me, USER, "!new", "join", **more))

    assert join(content=content) == join() == ("$join", 1)
    assert server.joined == [("!new", content), ("!new", None)]
    assert server.joined[0][1] is content


def test_what_follows_from_a_new_name_goes_on_as_before() -> None:
    """The reconciler gets to work once somebody shows with a new name in the space, and may
    let them into a channel that they are not in yet."""
    server = Server("!space")
    turn: defer.Deferred[None] = defer.Deferred()

    async def let_in(room_id: str) -> None:
        if room_id == "!space":
            await server.members.update_membership(create_requester(ANN), USER, "!new", "join")
            await turn

    server.meanwhile = let_in
    shown = server.show_the_new_name()
    assert server.joined == [("!new", None)]
    # Nor is anything else that happens while Synapse waits for its turn in a room.
    server.meanwhile = AsyncMock()
    resolve(server.members.update_membership(create_requester(ANN), USER, "!other", "join"))
    turn.callback(None)
    resolve(shown)
    assert server.joined == [("!new", None), ("!other", None), ("!space", {})]


def test_an_error_in_one_room_ends_neither_the_others_nor_the_look() -> None:
    server = Server("!a", "!b", "!c")

    async def fail(room_id: str) -> None:
        if room_id == "!a":
            server.rooms.discard("!b")
            raise SynapseError(500, "the database went away")

    server.meanwhile = fail
    resolve(server.show_the_new_name())
    assert server.joined == [("!c", {})]


def test_this_version_of_synapse_has_what_the_look_needs() -> None:
    change = signature(RoomMemberHandler.update_membership).parameters
    in_turn = signature(RoomMemberHandler.update_membership_locked).parameters
    first = ["self", "requester", "target", "room_id", "action"]
    assert [*change][:5] == [*in_turn][:5] == first
    assert "content" in change and "content" in in_turn
    assert [*signature(TaskScheduler.register_action).parameters] == [
        "self",
        "function",
        "action_name",
    ]
    assert [*signature(ProfileHandler._update_join_states_task).parameters] == ["self", "task"]


@pytest.mark.parametrize("api", [SimpleNamespace(), SimpleNamespace(_hs=None)])
def test_a_double_of_the_module_api_has_no_rooms_to_look_at(api: Any) -> None:
    new_names.install(api)
