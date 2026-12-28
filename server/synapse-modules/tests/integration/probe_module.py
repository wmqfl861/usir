# SPDX-License-Identifier: AGPL-3.0-only
"""A Synapse module that only the integration test loads: routes that exercise common.

It adds one route per access kind, a rate-limited public route, a route that calls
the local Synapse admin API as the service account and one that has the service account
invite more people at once than Synapse's rate limits allow anyone else, so that the
test sees the router, the admin session checks, the admin API client and the service
account's exemption working inside a real Synapse. For the configuration baseline
(test_baseline.py), one route builds a community of a space and channels made by the
service account with the caller joined to every room, one has the service account
send more messages at once than the module's message limit allows anyone else, and one
shows what Synapse made of the baseline's settings for large communities.

``CallbackProbe`` rejects the requests named in ``TRIGGERS`` the way the subpackages
will, with ``callback_rejection`` and ``UsirError`` and the codes of
contracts/testvectors/errors/callback.json, plus the two callbacks that cannot carry
a USIR_ code (contracts/errors/README.md).

With ``codes_at_once: true`` it also lifts the one-code-a-minute limit per address and
number, which has its own tests, so that a test can log in twice without the wait.

A Matrix login whose device is to be called ``SLOW_LOGIN`` stops between the login check of
``usir_synapse.auth``, which is loaded before the probe, and Synapse creating the device,
until the test lets it go on.

With ``ask_for_updates_every_ms`` the module looks for a newer version that often, not once
a day, and with ``release_keys`` it goes by these keys, not by the project's. With
``write_letters_every_ms`` it looks that often whether to write to the operator about new
reports, not once an hour, and writes more than once a day. With ``forget_visits_every_ms``
it deletes that often on which days the accounts were here, not once an hour.
"""

from __future__ import annotations

import dataclasses
import json
import secrets
from pathlib import Path
from typing import Any

from synapse.module_api import NOT_SPAM, ModuleApi
from synapse.module_api.errors import Codes

from usir_synapse.auth import service as auth_service
from usir_synapse.auth import updates
from usir_synapse.common import room_state, visits
from usir_synapse.common.errors import UsirError, callback_rejection
from usir_synapse.common.ratelimit import AddressRateLimiter, Limit
from usir_synapse.common.router import Access, Call, Group, router_for
from usir_synapse.common.service import (
    AdminApiError,
    ServiceAccount,
    SynapseAdminClient,
    SynapseHttpSender,
)
from usir_synapse.common.state import MemoryStateStore
from usir_synapse.governance import letters

CALLBACK_VECTORS = (
    Path(__file__).resolve().parents[4] / "contracts" / "testvectors" / "errors" / "callback.json"
)
#: What makes the probe reject a request with each case of the vectors.
TRIGGERS = {
    "create-room": "probe:create-room",  # room name
    "invite": "probe-invitee",  # localpart of the invitee
    "join": "probe-joiner",  # localpart of the user who joins
    "send-message": "org.usir.probe.message",  # event type
    "send-state": "org.usir.community",  # state event type
    "send-state-no-params": "org.usir.community.mute",  # state event type
}
#: user_may_send_state_event rejects this state event type with a USIR_ code that Synapse drops.
STATE_SPAM_TYPE = "org.usir.probe.state"
#: check_media_file_for_spam rejects uploads with exactly this content.
REJECTED_UPLOAD = b"probe: rejected upload"
#: The device display name of a login that waits for ``/probe/slow_logins``.
SLOW_LOGIN = "probe: slow login"
#: More than the bursts of rc_invites (per room, per issuer) and rc_message: 10 each.
SERVICE_INVITES = 12
#: Channels of a community made by ``/probe/community`` unless the request says otherwise.
COMMUNITY_CHANNELS = 30
#: More than the burst of the module's message limit (common.message_burst, 10).
SERVICE_MESSAGES = 20


def load_callback_cases() -> dict[str, dict[str, Any]]:
    data = json.loads(CALLBACK_VECTORS.read_text(encoding="utf-8"))
    return {case["id"]: case for case in data["cases"]}


class CallbackProbe:
    def __init__(self, api: ModuleApi) -> None:
        self._cases = load_callback_cases()
        assert set(self._cases) == set(TRIGGERS), "every case of the vectors needs a trigger"
        api.register_spam_checker_callbacks(
            user_may_create_room=self.user_may_create_room,
            user_may_invite=self.user_may_invite,
            user_may_join_room=self.user_may_join_room,
            check_event_for_spam=self.check_event_for_spam,
            user_may_send_state_event=self.user_may_send_state_event,
            check_media_file_for_spam=self.check_media_file_for_spam,
        )
        api.register_third_party_rules_callbacks(check_event_allowed=self.check_event_allowed)

    def _rejection(self, case_id: str) -> tuple[Codes, dict[str, Any]]:
        expect = self._cases[case_id]["expect"]
        return callback_rejection(expect["errcode"], **expect["params"])

    def _error(self, case_id: str) -> UsirError:
        raised = self._cases[case_id]["module"]["raises"]
        return UsirError(raised["errcode"], raised["error"], **raised["additional_fields"])

    async def user_may_create_room(self, user_id: str, room_config: dict[str, Any]) -> Any:
        if room_config.get("name") == TRIGGERS["create-room"]:
            return self._rejection("create-room")
        return NOT_SPAM

    async def user_may_invite(self, inviter: str, invitee: str, room_id: str) -> Any:
        if invitee.startswith(f"@{TRIGGERS['invite']}:"):
            return self._rejection("invite")
        return NOT_SPAM

    async def user_may_join_room(self, user_id: str, room_id: str, is_invited: bool) -> Any:
        if user_id.startswith(f"@{TRIGGERS['join']}:"):
            return self._rejection("join")
        return NOT_SPAM

    async def check_event_for_spam(self, event: Any) -> Any:
        if event.type == TRIGGERS["send-message"]:
            return self._rejection("send-message")
        return NOT_SPAM

    async def check_event_allowed(self, event: Any, state_events: Any) -> tuple[bool, None]:
        for case_id in ("send-state", "send-state-no-params"):
            if event.type == TRIGGERS[case_id] and event.get_state_key() == "":
                raise self._error(case_id)
        return True, None

    # Counts as one of the U社 modules: with a callback of another package, Synapse reads
    # every room's whole state itself (``common/room_state.py``), and these tests would not
    # run what a server runs.
    check_event_allowed.__module__ = "usir_synapse.tests"

    async def user_may_send_state_event(
        self, user_id: str, room_id: str, event_type: str, state_key: str, content: Any
    ) -> Any:
        if event_type == STATE_SPAM_TYPE:
            return callback_rejection("USIR_COMMUNITY_INVALID_STATE", event_type=event_type)
        return NOT_SPAM

    async def check_media_file_for_spam(self, file: Any, file_info: Any) -> Any:
        chunks: list[bytes] = []
        await file.write_chunks_to(chunks.append)
        if b"".join(chunks) == REJECTED_UPLOAD:
            return Codes.FORBIDDEN, {"errcode": "USIR_MEDIA_TOO_LARGE", "max_bytes": 1}
        return NOT_SPAM


class ProbeModule:
    def __init__(self, config: dict[str, Any], api: ModuleApi) -> None:
        self._api = api
        if config.get("codes_at_once"):
            auth_service.SEND_SPACING = Limit(per_second=1000, burst=1000)
        self._callbacks = CallbackProbe(api)
        clock = api.get_current_time_msec
        self._limiter = AddressRateLimiter(MemoryStateStore(), clock)
        service = ServiceAccount(api, config["service_localpart"])
        self._service = service
        self._admin = SynapseAdminClient(
            service, config["admin_api_base_url"], SynapseHttpSender(api)
        )
        self._slow_logins = 0
        api.register_spam_checker_callbacks(check_login_for_spam=self._hold_login)
        # Admin sessions are the real ones of usir_synapse.auth, loaded before the probe.
        router = router_for(api)
        router.add(
            Group.CLIENT,
            "POST",
            "/probe/slow_logins",
            self._held_logins,
            access=Access.NONE,
            owner="probe",
        )
        router.add(
            Group.CLIENT, "GET", "/probe/whoami", self._whoami, access=Access.USER, owner="probe"
        )
        router.add(
            Group.ADMIN, "POST", "/probe/echo", self._echo, access=Access.ADMIN, owner="probe"
        )
        router.add(
            Group.PUBLIC, "GET", "/probe/limited", self._limited, access=Access.NONE, owner="probe"
        )
        router.add(
            Group.ADMIN, "POST", "/probe/suspend", self._suspend, access=Access.ADMIN, owner="probe"
        )
        router.add(
            Group.ADMIN,
            "POST",
            "/probe/user_state",
            self._user_state,
            access=Access.ADMIN,
            owner="probe",
        )
        router.add(
            Group.ADMIN, "POST", "/probe/media", self._media, access=Access.ADMIN, owner="probe"
        )
        router.add(
            Group.ADMIN, "POST", "/probe/event", self._event, access=Access.ADMIN, owner="probe"
        )
        router.add(
            Group.CLIENT,
            "GET",
            "/probe/admin_api",
            self._admin_api,
            access=Access.USER,
            owner="probe",
        )
        router.add(
            Group.CLIENT,
            "POST",
            "/probe/service_invites",
            self._service_invites,
            access=Access.USER,
            owner="probe",
        )
        router.add(
            Group.CLIENT,
            "POST",
            "/probe/community",
            self._community,
            access=Access.USER,
            owner="probe",
        )
        router.add(
            Group.CLIENT,
            "POST",
            "/probe/service_messages",
            self._service_messages,
            access=Access.USER,
            owner="probe",
        )
        router.add(
            Group.CLIENT, "GET", "/probe/config", self._config, access=Access.USER, owner="probe"
        )

    @staticmethod
    def parse_config(config: dict[str, Any]) -> dict[str, Any]:
        if "ask_for_updates_every_ms" in config:  # Synapse calls this before it makes any module
            updates.TICK_MS = config["ask_for_updates_every_ms"]
            updates.CHECK_EVERY_MS = updates.RETRY_MS = 0
        if "release_keys" in config:
            updates.trusted_release_keys = lambda: tuple(config["release_keys"])
        if "write_letters_every_ms" in config:
            letters.TICK_MS = config["write_letters_every_ms"]
            letters.EVERY_MS = letters.URGENT_EVERY_MS = 0
        if "forget_visits_every_ms" in config:
            visits.EVERY_MS = config["forget_visits_every_ms"]
        return config

    async def _hold_login(
        self,
        user_id: str,
        device_id: str | None,
        initial_display_name: str | None,
        request_info: Any,
        auth_provider_id: str | None = None,
    ) -> Any:
        if initial_display_name == SLOW_LOGIN:
            self._slow_logins += 1
            while self._slow_logins:
                await self._api.sleep(0.05)
        return NOT_SPAM

    async def _held_logins(self, call: Call) -> tuple[int, dict[str, Any]]:
        """How many logins wait; ``go_on`` lets them go on."""
        held = self._slow_logins
        if call.json()["go_on"]:
            self._slow_logins = 0
        return 200, {"held": held}

    async def _whoami(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, {"user_id": call.user_id, "device_id": call.device_id}

    async def _echo(self, call: Call) -> tuple[int, dict[str, Any]]:
        assert call.admin is not None
        return 200, {"actor": call.admin.actor, "body": call.json()}

    async def _suspend(self, call: Call) -> tuple[int, dict[str, Any]]:
        body = call.json()
        await self._admin.set_suspended(body["user_id"], bool(body["suspend"]))
        return 200, {}

    async def _user_state(self, call: Call) -> tuple[int, dict[str, Any]]:
        info = await self._api.get_userinfo_by_id(call.json()["user_id"])
        assert info is not None
        return 200, {"deactivated": info.is_deactivated, "suspended": info.suspended}

    async def _media(self, call: Call) -> tuple[int, dict[str, Any]]:
        """An admin client call on a piece of media, then what ``media_info`` shows."""
        body = call.json()
        server_name, media_id, action = body["server_name"], body["media_id"], body["action"]
        if action == "quarantine":
            await self._admin.quarantine_media(server_name, media_id)
        elif action == "unquarantine":
            await self._admin.unquarantine_media(server_name, media_id)
        elif action == "delete":
            await self._admin.delete_media(server_name, media_id)
        info = await self._admin.media_info(server_name, media_id)
        return 200, {"info": None if info is None else dataclasses.asdict(info)}

    async def _event(self, call: Call) -> tuple[int, dict[str, Any]]:
        """What the admin client's ``event`` reads for a room and an event ID."""
        body = call.json()
        return 200, {"event": await self._admin.event(body["room_id"], body["event_id"])}

    async def _limited(self, call: Call) -> tuple[int, dict[str, Any]]:
        await self._limiter.check("probe.limited", call.client_address, Limit(0.01, 2))
        return 200, {}

    async def _admin_api(self, call: Call) -> tuple[int, dict[str, Any]]:
        assert call.user_id is not None
        devices = await self._admin.list_devices(call.user_id)
        destination = await self._admin.destination("hs2.usir.test")
        try:
            await self._admin.purge_status("no-such-purge")
            missing = None
        except AdminApiError as e:
            missing = e.code
        return 200, {"devices": devices, "destination": destination, "missing": missing}

    async def _service_invites(self, call: Call) -> tuple[int, dict[str, Any]]:
        service = self._service.user_id
        room_id, _ = await self._api.create_room(
            user_id=service, config={"preset": "private_chat"}, ratelimit=False
        )
        for _ in range(SERVICE_INVITES):
            invitee = await self._api.register_user(f"probe-guest-{secrets.token_hex(4)}")
            await self._api.update_room_membership(
                sender=service, target=invitee, room_id=room_id, new_membership="invite"
            )
        return 200, {"invited": SERVICE_INVITES}

    async def _community(self, call: Call) -> tuple[int, dict[str, Any]]:
        """A space and its channels, made by the service account, the caller joined to
        each room: where a reviewer of a community stands before approving anyone."""
        assert call.user_id is not None
        channels = int(call.json().get("channels", COMMUNITY_CHANNELS))
        service = self._service.user_id
        rooms = []
        for i in range(channels + 1):
            config: dict[str, Any] = {"preset": "private_chat", "name": f"probe room {i}"}
            if i == 0:
                config["creation_content"] = {"type": "m.space"}
            room_id, _ = await self._api.create_room(
                user_id=service, config=config, ratelimit=False
            )
            await self._api.update_room_membership(
                sender=service, target=call.user_id, room_id=room_id, new_membership="invite"
            )
            await self._api.update_room_membership(
                sender=call.user_id, target=call.user_id, room_id=room_id, new_membership="join"
            )
            rooms.append(room_id)
        return 200, {"rooms": rooms}

    async def _service_messages(self, call: Call) -> tuple[int, dict[str, Any]]:
        room_id = str(call.json()["room_id"])
        for i in range(SERVICE_MESSAGES):
            await self._api.create_and_send_event_into_room(
                {
                    "type": "m.room.message",
                    "room_id": room_id,
                    "sender": self._service.user_id,
                    "content": {"msgtype": "m.notice", "body": f"probe notice {i}"},
                }
            )
        return 200, {"sent": SERVICE_MESSAGES}

    async def _config(self, call: Call) -> tuple[int, dict[str, Any]]:
        """Synapse's own reading of the baseline. Only this probe looks at Synapse's
        configuration; the modules never do."""
        hs = self._api._hs
        config = hs.config
        federation = config.ratelimiting.rc_federation
        rules = hs.get_module_api_callbacks().third_party_event_rules
        return 200, {
            "event_cache_size": config.caches.event_cache_size,
            "events_cached_at_most": hs.get_datastores().main._get_event_cache._lru_cache.max_size,
            "state_read_on_demand": room_state._ours(
                [*rules._check_event_allowed_callbacks, *rules._on_new_event_callbacks]
            ),
            "rc_federation": {
                "concurrent": federation.concurrent,
                "reject_limit": federation.reject_limit,
                "sleep_limit": federation.sleep_limit,
            },
            "update_user_directory": config.worker.should_update_user_directory,
            "user_ips_max_age": config.server.user_ips_max_age,
        }
