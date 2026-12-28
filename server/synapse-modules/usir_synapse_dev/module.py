# SPDX-License-Identifier: AGPL-3.0-only
"""Development login: issue a Matrix login token for any account, no questions asked.

``POST /_usir/client/v1/auth/dev/login`` takes an optional JSON body::

    {"v": 1, "localpart": "alice", "displayname": "Alice"}

and answers with the response shape shared by every login endpoint (C3)::

    {"v": 1, "login_token": "...", "user_id": "@alice:hs1.usir.test",
     "device_id": "...", "new_account": true, "takeover_required": false,
     "expires_in_ms": 120000}

The client then logs in with the standard Matrix API:
``POST /_matrix/client/v3/login`` with ``{"type": "m.login.token", "token": ...}``,
with or without ``"device_id"``: a development login may use any device, and never
starts a takeover.

With ``usir_synapse.auth`` loaded, every Matrix login needs a grant of its login check,
so the token comes from auth's ``Logins`` (``registry.LOGIN_ISSUER``). Without it there
is no login check, and the token comes straight from Synapse.

Without ``localpart`` a new account with a random ID in the shape of a regular
U社 account (``u`` + 16 base32 characters) is created on every call.

This lets anyone log in as anyone, so the module refuses to load unless the
server name is under the reserved development domain (see ``is_dev_server_name``).

The module also holds the switch of the DM rules of ``usir_synapse.dm``, for tests that
play a malicious operator (a third account in a DM) or that need rooms of any kind::

    GET /_usir/client/v1/auth/dev/dm_rules  -> {"v": 1, "rooms": false, "two_person": true}
    PUT /_usir/client/v1/auth/dev/dm_rules  {"v": 1, "rooms": true}

``rooms``: ordinary accounts create DM-template rooms only, and this server's users
join DMs and community rooms only. ``two_person``: a DM has two accounts at most. Any
logged-in account may switch them, for the whole server. The configuration gives the
values at start-up, ``dm_rules: {rooms: true, two_person: true}``; without it the room
rules are off (tests of other packages create rooms of any kind) and the two-account
rule is on. A release server has no switch: every rule applies there.

And it deletes a room the way the reconciler deletes the channels of a dissolved
community, minutes after the dissolution: with everyone still in it, telling nobody.
Where other servers are in the room, this one has lost it then, like one that went back
to a backup. Any logged-in account may ask for it::

    POST /_usir/client/v1/auth/dev/delete_room  {"v": 1, "room_id": "!..."}  -> {"v": 1}

``address_limits: false`` in the configuration turns off the limits by client address
(``usir_synapse.common.ratelimit``), for the whole process: all tests on one machine come
from one address, and would spend much of their time waiting for each other. The limits by
account, by server and by destination stay.

The endpoint is added to the shared router of ``usir_synapse.common`` (one leaf
resource per API group), so it works next to ``usir_synapse.UsirModule`` and waits,
like every /_usir request, until that module finished starting.
"""

from __future__ import annotations

import base64
import logging
import re
import secrets
from dataclasses import dataclass
from typing import Any

from synapse.module_api import ModuleApi, errors

from usir_synapse.common import constants, registry
from usir_synapse.common.deletion import delete_room
from usir_synapse.common.error_codes import USIR_DEV_BAD_REQUEST, USIR_DEV_INVALID_LOCALPART
from usir_synapse.common.errors import UsirError
from usir_synapse.common.ratelimit import AddressRateLimiter, Limit, address_key
from usir_synapse.common.router import Access, Call, Group, router_for

logger = logging.getLogger(__name__)

DEV_LOGIN_ROUTE = "/auth/dev/login"
DEV_LOGIN_PATH = constants.HTTP_CLIENT_V1 + DEV_LOGIN_ROUTE
DM_RULES_ROUTE = "/auth/dev/dm_rules"
DM_RULES_PATH = constants.HTTP_CLIENT_V1 + DM_RULES_ROUTE
DM_RULE_NAMES = ("rooms", "two_person")
DELETE_ROOM_ROUTE = "/auth/dev/delete_room"
DELETE_ROOM_PATH = constants.HTTP_CLIENT_V1 + DELETE_ROOM_ROUTE
PAYLOAD_VERSION = 1
DEFAULT_TOKEN_LIFETIME_MS = 2 * 60 * 1000
MIN_TOKEN_LIFETIME_MS = 1000
MAX_TOKEN_LIFETIME_MS = 10 * 60 * 1000

# Matrix user ID localpart grammar (lowercase only), capped well below the
# 255-byte limit on the full user ID.
_LOCALPART_RE = re.compile(r"[a-z0-9._=/+\-]{1,64}")
_MAX_DISPLAYNAME_LENGTH = 256
_ROOM_ID_RE = re.compile(r"![!-~]{1,254}")


class NotADevServerError(Exception):
    """Raised at load time when the homeserver is not a development server."""


@dataclass
class DmRules:
    """The switch that ``usir_synapse.dm`` reads on every check (``registry.DM_RULES``)."""

    rooms: bool = False
    two_person: bool = True

    def answer(self) -> dict[str, Any]:
        return {"v": PAYLOAD_VERSION, "rooms": self.rooms, "two_person": self.two_person}


@dataclass(frozen=True)
class DevLoginConfig:
    token_lifetime_ms: int = DEFAULT_TOKEN_LIFETIME_MS
    #: The DM rules at start-up (``DmRules``).
    dm_rooms: bool = False
    dm_two_person: bool = True
    #: False: requests are not counted by their address (``common.ratelimit``).
    address_limits: bool = True


_check = AddressRateLimiter.check


async def _check_no_addresses(
    limiter: AddressRateLimiter, name: str, address: str, limit: Limit
) -> None:
    """In the place of ``AddressRateLimiter.check``, which also counts accounts and servers.
    The limiter itself has no switch, so that nothing on a release server can turn it off."""
    if address_key(address).startswith(b"other:"):
        await _check(limiter, name, address, limit)


@dataclass(frozen=True)
class DevLoginRequest:
    localpart: str | None
    displayname: str | None


def is_dev_server_name(server_name: str) -> bool:
    """True if ``server_name`` (optionally with a port) is under the dev domain."""
    host = server_name.strip().lower()
    if host.startswith("["):  # IPv6 literal: never a development name
        return False
    name, sep, port = host.rpartition(":")
    if sep and port.isdigit():
        host = name
    host = host.rstrip(".")
    dev = constants.DEV_DOMAIN
    return host == dev or host.endswith("." + dev)


def random_localpart() -> str:
    """A localpart shaped like a regular account ID: ``u`` + 80 random bits in base32."""
    return "u" + base64.b32encode(secrets.token_bytes(10)).decode("ascii").lower()


def random_device_id() -> str:
    """A device ID shaped like the ones ``usir_synapse.auth`` hands out."""
    return base64.b32encode(secrets.token_bytes(10)).decode("ascii")


def parse_request(body: dict[str, Any]) -> DevLoginRequest:
    """Validate the request body. Raises ``UsirError`` with a USIR_DEV_ error code."""
    version = body.get("v", PAYLOAD_VERSION)
    if not isinstance(version, int) or isinstance(version, bool) or version < 1:
        raise UsirError(USIR_DEV_BAD_REQUEST, "'v' must be a positive integer")

    localpart = body.get("localpart")
    if localpart is not None and (
        not isinstance(localpart, str) or not _LOCALPART_RE.fullmatch(localpart)
    ):
        raise UsirError(USIR_DEV_INVALID_LOCALPART, "'localpart' must match [a-z0-9._=/+-]{1,64}")

    displayname = body.get("displayname")
    if displayname is not None and (
        not isinstance(displayname, str) or len(displayname) > _MAX_DISPLAYNAME_LENGTH
    ):
        raise UsirError(
            USIR_DEV_BAD_REQUEST,
            f"'displayname' must be a string of at most {_MAX_DISPLAYNAME_LENGTH} characters",
        )

    return DevLoginRequest(localpart=localpart, displayname=displayname)


class DevLoginModule:
    """Synapse module registering the development login endpoint."""

    def __init__(self, config: DevLoginConfig, api: ModuleApi) -> None:
        if not is_dev_server_name(api.server_name):
            raise NotADevServerError(
                f"usir_synapse_dev must only run on development servers "
                f"(*.{constants.DEV_DOMAIN}); refusing to load on {api.server_name!r}"
            )
        self._api = api
        self._config = config
        if not config.address_limits:
            AddressRateLimiter.check = _check_no_addresses  # type: ignore[method-assign]
        self.dm_rules = DmRules(rooms=config.dm_rooms, two_person=config.dm_two_person)
        registry.provide(api, registry.DM_RULES, self.dm_rules)
        router = router_for(api)
        router.add(
            Group.CLIENT, "POST", DEV_LOGIN_ROUTE, self._login, access=Access.NONE, owner="dev"
        )
        router.add(
            Group.CLIENT, "GET", DM_RULES_ROUTE, self._get_dm_rules, access=Access.USER, owner="dev"
        )
        router.add(
            Group.CLIENT, "PUT", DM_RULES_ROUTE, self._put_dm_rules, access=Access.USER, owner="dev"
        )
        router.add(
            Group.CLIENT,
            "POST",
            DELETE_ROOM_ROUTE,
            self._delete_room,
            access=Access.USER,
            owner="dev",
        )
        logger.warning(
            "usir_synapse_dev loaded: %s lets anyone log in as any account",
            DEV_LOGIN_PATH,
        )

    async def _login(self, call: Call) -> tuple[int, dict[str, Any]]:
        request = parse_request(call.json(allow_empty=True))
        return 200, await handle_dev_login(self._api, self._config, request)

    async def _get_dm_rules(self, call: Call) -> tuple[int, dict[str, Any]]:
        return 200, self.dm_rules.answer()

    async def _put_dm_rules(self, call: Call) -> tuple[int, dict[str, Any]]:
        values = parse_dm_rules(call.json())
        for name, value in values.items():
            setattr(self.dm_rules, name, value)
        logger.warning(
            "DM rules switched: rooms %s, two_person %s",
            self.dm_rules.rooms,
            self.dm_rules.two_person,
        )
        return 200, self.dm_rules.answer()

    async def _delete_room(self, call: Call) -> tuple[int, dict[str, Any]]:
        room_id = parse_delete_room(call.json())
        await delete_room(self._api, room_id)
        # Synapse leaves this behind, and cannot join the room anew while it is there.
        store = self._api._hs.get_datastores().main
        await store.db_pool.simple_delete(
            "room_retention", keyvalues={"room_id": room_id}, desc="usir_dev_delete_room"
        )
        logger.warning("deleted the room %s on request", room_id)
        return 200, {"v": PAYLOAD_VERSION}

    @staticmethod
    def parse_config(config: dict[str, Any] | None) -> DevLoginConfig:
        config = config or {}
        unknown = set(config) - {"token_lifetime_ms", "dm_rules", "address_limits"}
        if unknown:
            raise ValueError(f"unknown usir_synapse_dev options: {sorted(unknown)}")
        rules = config.get("dm_rules", {})
        if not isinstance(rules, dict) or not set(rules) <= set(DM_RULE_NAMES):
            raise ValueError(f"dm_rules takes {list(DM_RULE_NAMES)}, each true or false")
        if not all(isinstance(value, bool) for value in rules.values()):
            raise ValueError(f"dm_rules takes {list(DM_RULE_NAMES)}, each true or false")
        address_limits = config.get("address_limits", True)
        if not isinstance(address_limits, bool):
            raise ValueError("address_limits is true or false")
        defaults = DmRules()
        lifetime = config.get("token_lifetime_ms", DEFAULT_TOKEN_LIFETIME_MS)
        if (
            not isinstance(lifetime, int)
            or isinstance(lifetime, bool)
            or not MIN_TOKEN_LIFETIME_MS <= lifetime <= MAX_TOKEN_LIFETIME_MS
        ):
            raise ValueError(
                f"token_lifetime_ms must be an integer between "
                f"{MIN_TOKEN_LIFETIME_MS} and {MAX_TOKEN_LIFETIME_MS}"
            )
        return DevLoginConfig(
            token_lifetime_ms=lifetime,
            dm_rooms=rules.get("rooms", defaults.rooms),
            dm_two_person=rules.get("two_person", defaults.two_person),
            address_limits=address_limits,
        )


def parse_dm_rules(body: dict[str, Any]) -> dict[str, bool]:
    """The rules a ``PUT /auth/dev/dm_rules`` body switches. Raises ``UsirError``."""
    version = body.get("v", PAYLOAD_VERSION)
    if not isinstance(version, int) or isinstance(version, bool) or version < 1:
        raise UsirError(USIR_DEV_BAD_REQUEST, "'v' must be a positive integer")
    values = {name: value for name, value in body.items() if name != "v"}
    unknown = sorted(set(values) - set(DM_RULE_NAMES))
    if unknown:
        raise UsirError(USIR_DEV_BAD_REQUEST, f"unknown DM rules: {unknown}")
    if not all(isinstance(value, bool) for value in values.values()):
        raise UsirError(USIR_DEV_BAD_REQUEST, "each DM rule is true or false")
    return values


def parse_delete_room(body: dict[str, Any]) -> str:
    """The room a ``POST /auth/dev/delete_room`` body names. Raises ``UsirError``."""
    version = body.get("v", PAYLOAD_VERSION)
    if not isinstance(version, int) or isinstance(version, bool) or version < 1:
        raise UsirError(USIR_DEV_BAD_REQUEST, "'v' must be a positive integer")
    room_id = body.get("room_id")
    if not isinstance(room_id, str) or not _ROOM_ID_RE.fullmatch(room_id):
        raise UsirError(USIR_DEV_BAD_REQUEST, "'room_id' must be a room ID")
    return room_id


async def handle_dev_login(
    api: ModuleApi, config: DevLoginConfig, req: DevLoginRequest
) -> dict[str, Any]:
    """Create the account if needed and issue a one-time login token for it."""
    localpart = req.localpart or random_localpart()
    user_id = api.get_qualified_user_id(localpart)

    new_account = False
    if await api.check_user_exists(user_id) is None:
        try:
            user_id = await api.register_user(localpart, displayname=req.displayname)
            new_account = True
        except errors.SynapseError as err:
            # Lost a race with a concurrent request for the same localpart.
            if err.errcode != errors.Codes.USER_IN_USE:
                raise

    issuer = registry.lookup(api, registry.LOGIN_ISSUER)
    if issuer is not None:
        result = await issuer.issue(
            user_id, kind="dev", new_account=new_account, lifetime_ms=config.token_lifetime_ms
        )
        token, device_id = result.login_token, result.device_id
    else:
        token = await api.create_login_token(user_id, duration_in_ms=config.token_lifetime_ms)
        device_id = random_device_id()
    # Never log the token: it is a credential.
    logger.info("dev login issued for %s (new_account=%s)", user_id, new_account)
    return {
        "v": PAYLOAD_VERSION,
        "login_token": token,
        "user_id": user_id,
        "device_id": device_id,
        "new_account": new_account,
        "takeover_required": False,
        "expires_in_ms": config.token_lifetime_ms,
    }
