# SPDX-License-Identifier: AGPL-3.0-only
"""The service account and the client of the local Synapse admin API.

The service account (``@usir-service:<server>`` unless configured otherwise) is a
server admin created by the module. It creates the community rooms, is exempt from
Synapse's rate limits, and is the identity under which the module calls the Synapse
admin API: purge history, look up, delete, quarantine and release media, log devices
out, suspend and deactivate accounts, list rooms and their members, delete rooms, ask
whether another server is reachable. The admin API is only reachable on the local
listener; the ingress proxy never forwards it.

The exemption is Synapse's own per-user override with 0 messages per second, written
through the admin API at every start (``set_up_service_account``). Every Synapse rate
limiter looks that override up first and lets the account through. The module callback
``get_ratelimit_override_for_user`` would not do: in Synapse 1.167 only the three
invite limiters ask it, and an override of 0 per second with a burst of 0 there means
that nothing at all is allowed.

Its access token does not expire and opens the admin API and every community room, and
Synapse keeps tokens as they are in its database, so a copy of the database (a backup)
holds it too. Therefore every start takes a new device with a new token and, once the
admin API answers, logs out every other device of the account: what a copy holds is
worth nothing after the next restart, and nothing piles up. The module itself keeps the
token in memory only and never logs it. When Synapse rejects it (the device was logged
out, or the operator ended every session), a new device replaces it. The devices never
upload encryption keys.

``auth`` (WP1) must let the service account through its registration and login checks:
``ensure`` registers it through the module API, with no address and no auth provider.
"""

from __future__ import annotations

import json
import logging
import re
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import Any, Protocol
from urllib.parse import quote, urlencode

from synapse.module_api import ModuleApi

logger = logging.getLogger(__name__)

DEFAULT_LOCALPART = "usir-service"
ADMIN_PREFIX = "/_synapse/admin"
DEVICE_NAME = "U社 module"
#: Waits between tries while the local listener is not up yet (Synapse starts listening
#: after loading the modules): about two minutes in all, then start-up fails.
SET_UP_RETRY_DELAYS_S = (0.5, 1.0, 2.0, 4.0, 8.0, 15.0, 15.0, 15.0, 15.0, 15.0, 15.0, 15.0)


class ServiceAccountError(Exception):
    pass


@dataclass(frozen=True)
class RoomSummary:
    """A room as ``GET /_synapse/admin/v1/rooms`` lists it."""

    room_id: str
    #: No evidence of who made a room of another server: Synapse writes down what that
    #: server says when someone here tries to join, and only then checks it (#569, #620).
    #: The create event in the room's state says it. "" with nothing but an invite.
    creator: str
    joined_local_members: int


@dataclass(frozen=True)
class RoomPage:
    rooms: tuple[RoomSummary, ...]
    #: ``start`` of the next page; None on the last page.
    next_start: int | None


class ServiceAccount:
    def __init__(self, api: ModuleApi, localpart: str) -> None:
        self._api = api
        self._localpart = localpart
        self.user_id = api.get_qualified_user_id(localpart)
        self._token: str | None = None
        #: The device of the token in use; None before the first one is issued.
        self.device_id: str | None = None

    def is_service(self, user_id: str) -> bool:
        return user_id == self.user_id

    async def ensure(self) -> None:
        """Create the account as a server admin, or check that the existing one is admin."""
        if await self._api.check_user_exists(self.user_id) is None:
            await self._api.register_user(self._localpart, displayname="U社", admin=True)
            logger.info("created the service account %s", self.user_id)
        elif not await self._api.is_user_admin(self.user_id):
            raise ServiceAccountError(
                f"{self.user_id} exists but is not a server admin; choose another "
                "service_localpart or make that account an admin yourself"
            )

    async def access_token(self) -> str:
        return self._token if self._token is not None else await self._new_token()

    async def renew(self, rejected: str) -> str:
        """Called when Synapse rejected ``rejected``: log in again on a new device.

        Calls that were rejected at the same moment may each do so; the last device is
        used, and the next start logs the others out.
        """
        if self._token is not None and self._token != rejected:
            return self._token  # another caller renewed it already
        return await self._new_token()

    async def _new_token(self) -> str:
        device_id, token, _, _ = await self._api.register_device(
            self.user_id, initial_display_name=DEVICE_NAME
        )
        self.device_id, self._token = device_id, token
        logger.info("issued a new access token for the service account")
        return token


# ---------------------------------------------------------------------------
# Admin API client


@dataclass(frozen=True)
class HttpResponse:
    code: int
    body: bytes


class HttpSender(Protocol):
    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse: ...


class SynapseHttpSender:
    """``HttpSender`` on top of Synapse's own HTTP client (``ModuleApi.http_client``)."""

    def __init__(self, api: ModuleApi) -> None:
        self._client = api.http_client

    async def send(
        self, method: str, url: str, headers: dict[str, str], body: bytes | None
    ) -> HttpResponse:
        from synapse.module_api import make_deferred_yieldable
        from twisted.web.client import readBody
        from twisted.web.http_headers import Headers

        response = await self._client.request(
            method,
            url,
            data=body,
            headers=Headers({k.encode(): [v.encode()] for k, v in headers.items()}),
        )
        data = await make_deferred_yieldable(readBody(response))
        return HttpResponse(response.code, data)


#: A path segment that is an account, a room or an event: ``@``, ``!``, ``#`` or ``$``.
_ID_SEGMENT_RE = re.compile(r"%(?:40|21|23|24)[^/]*")


class AdminApiError(Exception):
    """The message is made for the logs, so the IDs in the path are left out of it."""

    def __init__(self, code: int, errcode: str | None, path: str) -> None:
        shown = _ID_SEGMENT_RE.sub("<id>", path)
        super().__init__(f"Synapse admin API {shown} answered {code} {errcode or ''}".strip())
        self.code = code
        self.errcode = errcode


@dataclass(frozen=True)
class Destination:
    """What Synapse knows about federation with another server."""

    server_name: str
    #: Synapse is currently backing off after failures to reach it.
    failing: bool
    retry_last_ts: int | None
    retry_interval_ms: int | None


@dataclass(frozen=True)
class MediaInfo:
    """A piece of media as ``GET /_synapse/admin/v1/media/<server>/<id>`` shows it: one
    uploaded to this server, or a copy this server keeps of another server's."""

    server_name: str
    media_id: str
    #: Who uploaded it, for media of this server; None for another server's media.
    user_id: str | None
    media_type: str
    #: None while an upload created ahead of its content (``/media/v1/create``) waits.
    media_length: int | None
    #: Milliseconds.
    created_ts: int
    quarantined: bool


def _seg(value: str) -> str:
    return quote(value, safe="")


#: The room context API's filter for ``event``: no state but the sender's membership,
#: and that is filtered out too (no event has this type).
_NO_CONTEXT = json.dumps(
    {"lazy_load_members": True, "types": ["org.usir.none"]}, separators=(",", ":")
)


class SynapseAdminClient:
    def __init__(self, service: ServiceAccount, base_url: str, sender: HttpSender) -> None:
        self._service = service
        self._base_url = base_url.rstrip("/")
        self._sender = sender

    async def _call(self, method: str, path: str, body: dict[str, Any] | None = None) -> Any:
        data = None if body is None else json.dumps(body).encode()
        url = self._base_url + ADMIN_PREFIX + path
        token = await self._service.access_token()
        response = await self._send(method, url, token, data)
        if response.code == 401:
            token = await self._service.renew(token)
            response = await self._send(method, url, token, data)
        try:
            parsed = json.loads(response.body) if response.body else {}
        except ValueError:
            parsed = {}
        if response.code >= 400:
            errcode = parsed.get("errcode") if isinstance(parsed, dict) else None
            raise AdminApiError(response.code, errcode, path.split("?", 1)[0])
        return parsed

    async def _send(self, method: str, url: str, token: str, data: bytes | None) -> HttpResponse:
        headers = {"Authorization": f"Bearer {token}"}
        if data is not None:
            headers["Content-Type"] = "application/json"
        return await self._sender.send(method, url, headers, data)

    async def purge_history(
        self, room_id: str, before_ts: int, *, delete_local_events: bool = True
    ) -> str:
        """Start purging the room's events before ``before_ts``; returns the purge ID."""
        body = {"delete_local_events": delete_local_events, "purge_up_to_ts": before_ts}
        result = await self._call("POST", f"/v1/purge_history/{_seg(room_id)}", body)
        return str(result["purge_id"])

    async def purge_status(self, purge_id: str) -> str:
        """``active``, ``complete`` or ``failed``."""
        result = await self._call("GET", f"/v1/purge_history_status/{_seg(purge_id)}")
        return str(result["status"])

    async def delete_media(self, server_name: str, media_id: str) -> None:
        await self._call("DELETE", f"/v1/media/{_seg(server_name)}/{_seg(media_id)}")

    async def quarantine_media(self, server_name: str, media_id: str) -> None:
        await self._call("POST", f"/v1/media/quarantine/{_seg(server_name)}/{_seg(media_id)}", {})

    async def unquarantine_media(self, server_name: str, media_id: str) -> None:
        path = f"/v1/media/unquarantine/{_seg(server_name)}/{_seg(media_id)}"
        await self._call("POST", path, {})

    async def media_info(self, server_name: str, media_id: str) -> MediaInfo | None:
        """None when this server has no such media: never uploaded here, or another
        server's that was never fetched (or was deleted)."""
        try:
            result = await self._call("GET", f"/v1/media/{_seg(server_name)}/{_seg(media_id)}")
        except AdminApiError as e:
            # Only Synapse's "Unknown media": a 404 for an unknown route is an error.
            if e.code == 404 and e.errcode == "M_NOT_FOUND":
                return None
            raise
        info = result.get("media_info") or {}
        length = info.get("media_length")
        return MediaInfo(
            server_name=server_name,
            media_id=media_id,
            user_id=str(info["user_id"]) if info.get("user_id") else None,
            media_type=str(info.get("media_type") or ""),
            media_length=int(length) if length is not None else None,
            created_ts=int(info.get("created_ts") or 0),
            quarantined=bool(info.get("quarantined_by")),
        )

    async def event(self, room_id: str, event_id: str) -> dict[str, Any] | None:
        """The event as this server holds it, in the client format, or None when this
        server has no such event in ``room_id``.

        Through the room context API (``GET /v1/rooms/<room>/context/<event>``) with no
        events around it and almost no state: the answer is what a member sees, so a
        redacted event comes with its content pruned and ``unsigned.redacted_because``.
        Synapse answers 404 ``M_NOT_FOUND`` for an event it does not know (and for an
        out-of-band membership of the service account), and 404 ``M_UNKNOWN`` (its "no
        row found") for an event of another room. An out-of-band membership of another
        account, such as an invite from another server, has no state on this server and
        Synapse answers 500: that stays an ``AdminApiError``.
        """
        query = urlencode({"limit": 0, "filter": _NO_CONTEXT})
        path = f"/v1/rooms/{_seg(room_id)}/context/{_seg(event_id)}?{query}"
        try:
            result = await self._call("GET", path)
        except AdminApiError as e:
            if e.code == 404 and e.errcode in ("M_NOT_FOUND", "M_UNKNOWN"):
                return None
            raise
        event = result.get("event") if isinstance(result, dict) else None
        if not isinstance(event, dict) or event.get("room_id") != room_id:
            return None
        return event

    async def list_devices(self, user_id: str) -> list[str]:
        result = await self._call("GET", f"/v2/users/{_seg(user_id)}/devices")
        return [str(d["device_id"]) for d in result.get("devices", [])]

    async def logout_devices(self, user_id: str, device_ids: list[str] | None = None) -> None:
        """Delete the given devices, or every device of the account, logging them out."""
        if device_ids is None:
            device_ids = await self.list_devices(user_id)
        if device_ids:
            body = {"devices": device_ids}
            await self._call("POST", f"/v2/users/{_seg(user_id)}/delete_devices", body)

    async def set_suspended(self, user_id: str, suspended: bool) -> None:
        await self._call("PUT", f"/v1/suspend/{_seg(user_id)}", {"suspend": suspended})

    async def deactivate(self, user_id: str, *, erase: bool = False) -> None:
        await self._call("POST", f"/v1/deactivate/{_seg(user_id)}", {"erase": erase})

    async def list_rooms(self, start: int = 0, limit: int = 100) -> RoomPage:
        """One page of every room this server knows, local or remote, ordered by name
        and then room ID (Synapse's default). The pages are offsets: a room created or
        deleted meanwhile shifts the later pages by one, so a sweep over all of them
        must be safe to run again."""
        if start < 0 or not 1 <= limit <= 1000:
            raise ValueError("start must be at least 0 and limit within 1..1000")
        result = await self._call("GET", f"/v1/rooms?from={start}&limit={limit}")
        rooms = tuple(
            RoomSummary(
                room_id=str(room["room_id"]),
                creator=str(room.get("creator") or ""),
                joined_local_members=int(room.get("joined_local_members") or 0),
            )
            for room in result.get("rooms", [])
        )
        next_batch = result.get("next_batch")
        return RoomPage(rooms, int(next_batch) if next_batch is not None else None)

    async def room_members(self, room_id: str) -> list[str]:
        """The joined members of the room, of this server and others."""
        result = await self._call("GET", f"/v1/rooms/{_seg(room_id)}/members")
        return [str(member) for member in result.get("members", [])]

    async def delete_room(self, room_id: str, *, block: bool = False, purge: bool = True) -> str:
        """Start deleting the room (members are kicked first); returns the delete ID."""
        body = {"block": block, "purge": purge}
        result = await self._call("DELETE", f"/v2/rooms/{_seg(room_id)}", body)
        return str(result["delete_id"])

    async def delete_status(self, delete_id: str) -> str:
        """``scheduled``, ``active``, ``complete`` or ``failed``."""
        result = await self._call("GET", f"/v2/rooms/delete_status/{_seg(delete_id)}")
        return str(result["status"])

    async def exempt_from_rate_limits(self, user_id: str) -> None:
        """Synapse's per-user override with 0 messages per second: no rate limit at all."""
        body = {"messages_per_second": 0, "burst_count": 0}
        result = await self._call("POST", f"/v1/users/{_seg(user_id)}/override_ratelimit", body)
        if not isinstance(result, dict) or result.get("messages_per_second") != 0:
            raise ServiceAccountError("Synapse did not store the rate limit override")

    async def destination(self, server_name: str) -> Destination | None:
        """Federation state of another server; None when this server never talked to it."""
        try:
            result = await self._call("GET", f"/v1/federation/destinations/{_seg(server_name)}")
        except AdminApiError as e:
            if e.code == 404:
                return None
            raise
        return Destination(
            server_name=server_name,
            failing=bool(result.get("failure_ts")),
            retry_last_ts=result.get("retry_last_ts") or None,
            retry_interval_ms=result.get("retry_interval") or None,
        )

    async def retry_destination(self, server_name: str) -> bool:
        """Has Synapse try at once to reach another server that it waits longer for after each
        time that it did not. False where it does not wait for it, or not any more."""
        path = f"/v1/federation/destinations/{_seg(server_name)}/reset_connection"
        try:
            await self._call("POST", path, {})
        except AdminApiError as e:
            if e.code in (400, 404):
                return False
            raise
        return True


async def set_up_service_account(
    admin: SynapseAdminClient,
    service: ServiceAccount,
    sleep: Callable[[float], Awaitable[None]],
    delays: tuple[float, ...] = SET_UP_RETRY_DELAYS_S,
) -> None:
    """Exempt the service account from Synapse's rate limits and log out the devices it
    had before this start; part of start-up.

    Tries again while the admin API cannot be reached or answers 5xx, then gives up
    with ``ServiceAccountError``: start-up fails, which says loudly that
    ``admin_api_base_url`` is not the local listener. Any other refusal fails at once.
    """
    for delay in (*delays, None):
        try:
            await admin.exempt_from_rate_limits(service.user_id)
            devices = await admin.list_devices(service.user_id)
            before = [device_id for device_id in devices if device_id != service.device_id]
            await admin.logout_devices(service.user_id, before)
            return
        except AdminApiError as e:
            if e.code < 500:
                raise
            reason: str = str(e)
        except ServiceAccountError:
            raise
        except Exception as e:  # nobody listening yet, or the connection failed
            reason = type(e).__name__
        if delay is None:
            raise ServiceAccountError(
                f"could not set up {service.user_id} through the admin API ({reason}):"
                " is admin_api_base_url the local listener?"
            )
        logger.info("the Synapse admin API is not ready (%s); trying again in %ss", reason, delay)
        await sleep(delay)
