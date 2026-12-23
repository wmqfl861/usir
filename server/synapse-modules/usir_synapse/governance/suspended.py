# SPDX-License-Identifier: AGPL-3.0-only
"""What a suspended account cannot do either, though Synapse would let it.

A suspended account can sign in, read, leave rooms and redact its own messages
(admin-governance.yaml, ``suspendAccount``). Synapse 1.167 refuses nearly everything else
by itself, with two gaps:

- it lets every membership of ``leave`` through, without looking at whose it is. That is
  how one leaves a room, but also how someone else is removed, a ban is lifted or an
  application is turned down, so a suspended owner or admin could go on doing that;
- it does not ask about uploads: of a file declared before the suspension, or of a small
  one without a declaration (``media``).

Both are refused here with the code of all the rest, 403 ``M_USER_SUSPENDED``. Every request
with which an app changes something, and what a suspended account gets for it, is in
``tests/governance/test_synapse_suspended.py``.

Messages between devices still go through. The app needs them to read: keys and receipts
travel that way. They are also all that two phones need to find each other, so an app that
ignores the suspension can go on in the private chats it already has, past the server. The
other side can block the account, and deactivating it ends that too.
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from synapse.api.errors import Codes, SynapseError

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.room_state import RoomState

MEMBER = "m.room.member"


async def refuse_suspended(api: ModuleApi, user_id: str) -> Any:
    """Raises 403 ``M_USER_SUSPENDED`` for a suspended account of this server. Returns
    Synapse's user info, None if this server has no such account. Synapse keeps it in
    memory and drops it when the suspension changes, so this may be asked often."""
    info = await api.get_userinfo_by_id(user_id)
    if info is not None and info.suspended:
        raise SynapseError(403, "this account is suspended", Codes.USER_ACCOUNT_SUSPENDED)
    return info


class SuspendedAccounts:
    def __init__(self, api: ModuleApi) -> None:
        self._api = api

    def register(self) -> None:
        self._api.register_third_party_rules_callbacks(check_event_allowed=self.check_event_allowed)
        self._api.register_media_repository_callbacks(
            is_user_allowed_to_upload_media_of_size=self.is_user_allowed_to_upload_media_of_size
        )

    async def check_event_allowed(self, event: Any, state_events: RoomState) -> tuple[bool, None]:
        """Synapse asks before it makes an event of one of this server's accounts."""
        if event.type == MEMBER and event.is_state() and event.get_state_key() != event.sender:
            await refuse_suspended(self._api, event.sender)
        return True, None

    async def is_user_allowed_to_upload_media_of_size(self, user_id: str, size: int) -> bool:
        await refuse_suspended(self._api, user_id)
        return True
