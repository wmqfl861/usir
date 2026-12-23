# SPDX-License-Identifier: AGPL-3.0-only
"""What Synapse would let a suspended account do, and the module refuses."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any

import pytest
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeUser, resolve

HERE = "hs1.usir.test"
OWNER = f"@u{'a' * 16}:{HERE}"
MEMBER = f"@u{'b' * 16}:{HERE}"
ELSEWHERE = f"@u{'d' * 16}:hs2.usir.test"
SUSPENDED = (403, "M_USER_SUSPENDED")


@dataclass
class Event:
    """As much of Synapse's event as the module's rules read."""

    type: str
    sender: str
    state_key: str | None = None
    content: dict[str, Any] = field(default_factory=dict)
    room_id: str = "!room:" + HERE

    def is_state(self) -> bool:
        return self.state_key is not None

    def get_state_key(self) -> str | None:
        return self.state_key


def member(sender: str, target: str, membership: str) -> Event:
    return Event("m.room.member", sender, target, {"membership": membership})


@pytest.fixture
def api() -> FakeModuleApi:
    """A server with governance alone, where the owner of a community is suspended."""
    api = FakeModuleApi()
    module = UsirModule(  # type: ignore[arg-type]
        UsirModule.parse_config({"subpackages": ["governance"]}), api, http=FakeAdminApi(api)
    )
    assert resolve(module.started)
    api.users[OWNER] = FakeUser(suspended=True)
    api.users[MEMBER] = FakeUser()
    return api


def answer(api: FakeModuleApi, name: str, *asked: Any) -> Any:
    """What the module's callbacks of this name say together, asked as Synapse asks them:
    True, or the status and the code of the refusal."""
    callbacks = api.module_callbacks[name]
    assert callbacks
    for callback in callbacks:
        try:
            said = resolve(callback(*asked))
        except SynapseError as e:
            return e.code, e.errcode
        assert said in (True, (True, None))
    return True


def event(api: FakeModuleApi, asked: Event) -> Any:
    return answer(api, "check_event_allowed", asked, {})


def upload(api: FakeModuleApi, user_id: str) -> Any:
    return answer(api, "is_user_allowed_to_upload_media_of_size", user_id, 1000)


@pytest.mark.parametrize("membership", ["leave", "ban", "invite"])
def test_a_suspended_account_changes_nobody_elses_membership(
    api: FakeModuleApi, membership: str
) -> None:
    """``leave`` removes a member, lifts a ban, turns an application down or takes an
    invitation back, whichever the other account has."""
    for target in (MEMBER, ELSEWHERE):
        assert event(api, member(OWNER, target, membership)) == SUSPENDED
        assert event(api, member(MEMBER, target, membership)) is True


def test_a_suspended_account_can_still_leave_and_redact(api: FakeModuleApi) -> None:
    assert event(api, member(OWNER, OWNER, "leave")) is True
    assert event(api, Event("m.room.redaction", OWNER)) is True


def test_accounts_of_other_servers_are_for_their_own_server_to_suspend(
    api: FakeModuleApi,
) -> None:
    assert event(api, member(ELSEWHERE, MEMBER, "leave")) is True


def test_a_suspended_account_uploads_nothing(api: FakeModuleApi) -> None:
    assert upload(api, OWNER) == SUSPENDED
    assert upload(api, MEMBER) is True


def test_a_suspension_counts_while_it_lasts(api: FakeModuleApi) -> None:
    api.users[OWNER].suspended = False
    assert event(api, member(OWNER, MEMBER, "leave")) is True
    assert upload(api, OWNER) is True
    api.users[OWNER].suspended = True
    assert event(api, member(OWNER, MEMBER, "leave")) == SUSPENDED
    assert upload(api, OWNER) == SUSPENDED
