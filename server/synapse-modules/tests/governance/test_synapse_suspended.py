# SPDX-License-Identifier: AGPL-3.0-only
"""Every request with which an app changes something, and what a suspended account gets for
it, on a real Synapse 1.167 with the configuration baseline.

Which requests there are, Synapse says itself, and so does the module. One that is in none
of the tables below fails the test: after an upgrade of Synapse, or for a new route of the
module, somebody has to say here whether a suspension stops it.
"""

from __future__ import annotations

import base64
import json
import re
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock
from urllib.parse import quote

import pytest
import yaml
from synapse.config.homeserver import HomeServerConfig
from synapse.rest import ClientRestResource
from synapse.rest.media.media_repository_resource import MediaRepositoryResource
from test_synapse import Server, admin_cookie, dev_login, free_port, run_synapse, write_config

from tests.auth.smtp_sink import SmtpSink
from usir_synapse import UsirModule
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve

pytestmark = pytest.mark.integration

BASELINE = Path(__file__).resolve().parents[3] / "deploy" / "dev" / "synapse" / "baseline.yaml"
HERE = "hs1.usir.test"
ME, MEMBER, BANNED, GUEST = (f"@{name}:{HERE}" for name in ("me", "member", "banned", "guest"))
SUSPENDED = (403, "M_USER_SUSPENDED")
#: What the paths of Synapse's entries begin with, unless the tables say otherwise.
CLIENT = "/_matrix/client/v3"
DELAYED = "/_matrix/client/unstable/org.matrix.msc4140"
TARGET = {"kind": "dm", "room_id": "!probe", "user_id": MEMBER}

#: Refused with 403 ``M_USER_SUSPENDED``, and the body it is asked with.
REFUSED: dict[str, Any] = {
    "POST /createRoom": {},
    "POST /join/{room_identifier}": {},
    "POST /knock/{room_identifier}": {},
    "POST /rooms/{room_id}/join": {},
    "POST /rooms/{room_id}/invite": {"user_id": GUEST},
    "POST /rooms/{room_id}/kick": {"user_id": MEMBER},
    "POST /rooms/{room_id}/ban": {"user_id": MEMBER},
    "POST /rooms/{room_id}/unban": {"user_id": BANNED},
    "POST /rooms/{room_id}/upgrade": {"new_version": "12"},
    "POST /rooms/{room_id}/send/{event_type}": {"body": "probe"},
    "PUT /rooms/{room_id}/state/{event_type}": {"body": "probe"},
    "PUT /rooms/{room_id}/state/{event_type}/{state_key}": {"body": "probe"},
    "POST /rooms/{room_id}/redact/{event_id}": {},  # somebody else's message
    "PUT /profile/{user_id}/displayname": {"displayname": "probe"},
    "DELETE /profile/{user_id}/displayname": None,
    "PUT /profile/{user_id}/avatar_url": {"avatar_url": "mxc://hs1.usir.test/probe"},
    "DELETE /profile/{user_id}/avatar_url": None,
    "PUT /profile/{user_id}/{field_name}": {"org.usir.probe": "probe"},
    "DELETE /profile/{user_id}/{field_name}": None,
    "POST /_matrix/media/v3/upload": b"probe",
    "PUT /_matrix/media/v3/upload/{server_name}/{media_id}": b"probe",
    "POST /_usir/client/v1/communities": {"v": 1, "name": "probe", "join_mode": "open"},
    "POST /_usir/client/v1/media/declare": {
        "v": 1,
        "mxc_uri": "mxc://hs1.usir.test/probe",
        "kind": "dm",
        "size": 1,
    },
    "POST /_usir/client/v1/reports": {"v": 1, "target": TARGET, "reason": "spam"},
    "POST /_usir/client/v1/reports/recipients": {"v": 1, "target": TARGET},
    "GET /_usir/client/v1/relay/credentials": None,
}

#: Refused to everyone, and what the answer says: the baseline turns it off, or Synapse has
#: it only where something is set up that a U社 server does not have.
OFF = {
    "POST /account/3pid": "3PID changes are disabled",
    "POST /account/3pid/add": "3PID changes are disabled",
    "POST /account/3pid/delete": "3PID changes are disabled",
    "POST /account/3pid/email/requestToken": "3PID changes are disabled",
    "POST /account/3pid/msisdn/requestToken": "not supported by this homeserver",
    "POST /_matrix/client/unstable/add_threepid/msisdn/submit_token": "not validating phone",
    "POST /account/password/email/requestToken": "have been disabled",
    "POST /account_validity/send_mail": "is disabled",
    "POST /tokenrefresh": "no longer supported",
    "POST /search": "Search is disabled",
    "PUT /directory/room/{room_alias}": "Not allowed to create alias",
    "DELETE /directory/room/{room_alias}": "Unknown room alias",
    "PUT /directory/list/room/{room_id}": "not permitted to publish rooms",
    "PUT /directory/list/appservice/{network_id}/{room_id}": "Only appservices",
    "DELETE /directory/list/appservice/{network_id}/{room_id}": "Only appservices",
    "POST /_matrix/client/v1/appservice/{appservice_id}/ping": "Only application services",
    f"PUT {DELAYED}/rooms/{{room_id}}/delayed_event/{{event_type}}/{{txn_id}}": "is disabled",
    **{
        f"POST {DELAYED}/delayed_events/{{delay_id}}{end}": "Delayed event not found"
        for end in ("", "/cancel", "/restart", "/send")
    },
    "POST /_matrix/client/v1/rtc/livekit/delegate_delayed_leave": "LiveKit SFU of this server",
}

#: Goes on during a suspension, by why it may.
OPEN = {
    "Signing in and out, and what is asked before there is an account": """
        POST /login
        POST /logout
        POST /logout/all
        POST /refresh
        POST /auth/{stagetype}/fallback/web
        POST /register
        POST /register/email/requestToken
        POST /register/msisdn/requestToken
        POST /_usir/client/v1/auth/challenge
        POST /_usir/client/v1/auth/email/start
        POST /_usir/client/v1/auth/email/verify
        POST /_usir/client/v1/auth/phone/start
        POST /_usir/client/v1/auth/phone/verify
        POST /_usir/client/v1/auth/key/challenge
        POST /_usir/client/v1/auth/key/verify
        POST /_usir/client/v1/auth/oidc/nonce
        POST /_usir/client/v1/auth/oidc/apple
        POST /_usir/client/v1/auth/oidc/google
        GET /_usir/client/v1/server_info
    """,
    "What is the account's own: its phone, its keys, its settings, and its end": """
        PUT /devices/{device_id}
        DELETE /devices/{device_id}
        POST /delete_devices
        POST /keys/upload
        POST /keys/device_signing/upload
        POST /keys/signatures/upload
        PUT /room_keys/keys
        DELETE /room_keys/keys
        POST /room_keys/version
        PUT /room_keys/version/{version}
        DELETE /room_keys/version/{version}
        POST /pushers/set
        PUT /pushrules/.*
        DELETE /pushrules/.*
        PUT /user/{user_id}/account_data/{account_data_type}
        PUT /user/{user_id}/rooms/{room_id}/account_data/{account_data_type}
        PUT /user/{user_id}/rooms/{room_id}/tags/{tag}
        DELETE /user/{user_id}/rooms/{room_id}/tags/{tag}
        POST /user/{user_id}/filter
        POST /account/password
        POST /account/3pid/bind
        POST /account/3pid/unbind
        POST /account/deactivate
        POST /_usir/client/v1/auth/reauth/start
        POST /_usir/client/v1/auth/reauth/verify
        POST /_usir/client/v1/auth/deactivate
        POST /_usir/client/v1/auth/key/rotate
        GET /_usir/client/v1/auth/login_guard
        PUT /_usir/client/v1/auth/login_guard
        DELETE /_usir/client/v1/auth/login_guard
        GET /_usir/client/v1/auth/takeover/status
        POST /_usir/client/v1/auth/takeover/progress
        POST /_usir/client/v1/auth/takeover/complete
    """,
    "Reading": """
        POST /_matrix/client/unstable/org.matrix.simplified_msc3575/sync
        POST /keys/query
        POST /publicRooms
        POST /user_directory/search
        GET /_usir/client/v1/communities/preview
        GET /_usir/client/v1/communities/{space_id}/closure
        GET /_usir/client/v1/directory/categories
        POST /_usir/client/v1/directory/search
        GET /_usir/client/v1/directory/communities/{space_id}
        GET /_usir/client/v1/account/standing
        GET /_usir/client/v1/media/list
        GET /_usir/client/v1/media/usage
        GET /_usir/client/v1/account/data
        GET /_usir/client/v1/messages/{room_id}/{event_id}/deletion
        GET /_usir/client/v1/reports
        GET /_usir/client/v1/servers/{server_name}/reachability
    """,
    "Leaving": """
        POST /rooms/{room_id}/leave
        POST /rooms/{room_id}/forget
    """,
    "Taking its own messages and files back; an admin's hold on those of others is refused "
    "(tests/media/test_media.py)": """
        POST /rooms/{room_id}/redact/{event_id}
        POST /_usir/client/v1/media/release
    """,
    "What the messages it sent before still need: a file belongs to one of them": """
        POST /_usir/client/v1/media/confirm
    """,
    "Messages between phones, which it needs to read (governance/suspended.py)": """
        PUT /sendToDevice/{message_type}/{txn_id}
        POST /keys/claim
    """,
    "What others see of it, without a word in it; the baseline turns presence off": """
        POST /rooms/{room_id}/receipt/{receipt_type}/{event_id}
        POST /rooms/{room_id}/read_markers
        PUT /rooms/{room_id}/typing/{user_id}
        PUT /presence/{user_id}/status
    """,
    "An address for a file, and no file gets there": """
        POST /_matrix/media/v1/create
    """,
    "Reports to Synapse itself, which U社 shows to nobody": """
        POST /rooms/{room_id}/report
        POST /rooms/{room_id}/report/{event_id}
        POST /users/{target_user_id}/report
    """,
    "Passes for services that no U社 server has": """
        POST /user/{user_id}/openid/request_token
        POST /_matrix/client/v1/rtc/livekit/get_token
    """,
}


@dataclass
class World:
    server: Server
    tokens: dict[str, str]
    cookie: dict[str, str]
    #: What to put where an entry's path has a name in braces.
    values: dict[str, str]

    def ask(self, user_id: str, entry: str, body: Any = None) -> tuple[int, Any]:
        """The status, and the answer or the code it is refused with."""
        method, path = entry.split(" ")
        path = re.sub(r"\{(\w+)\}", lambda m: quote(self.values.get(m[1], "1"), safe=""), path)
        status, _, answer = self.server.request(
            method,
            path if path.startswith("/_") else CLIENT + path,
            None if isinstance(body, bytes) else body,
            raw=body if isinstance(body, bytes) else None,
            token=self.tokens[user_id],
        )
        return status, answer

    def suspend(self, on: bool) -> None:
        path, body = "/_usir/admin/v1/probe/suspend", {"user_id": ME, "suspend": on}
        assert self.server.request("POST", path, body, headers=self.cookie)[0] == 200


@pytest.fixture(scope="module")
def world(tmp_path_factory: pytest.TempPathFactory) -> Iterator[World]:
    """A suspended account with a room of its own: one member in it, one account banned."""
    directory, port = tmp_path_factory.mktemp("suspended"), free_port()
    with SmtpSink() as smtp:
        config = write_config(directory, port, smtp.port)
        with run_synapse(directory, port, [BASELINE, config]) as server:
            tokens = {user: dev_login(server, user[1:].split(":")[0]) for user in (ME, MEMBER)}
            values = {"user_id": ME, "server_name": HERE, "room_alias": f"#probe:{HERE}"}
            values |= dict.fromkeys(("event_type", "field_name"), "org.usir.probe")
            w = World(server, tokens, admin_cookie(server), values)

            def made(user_id: str, entry: str, body: Any = None) -> Any:
                status, answer = w.ask(user_id, entry, body)
                assert status == 200, (entry, answer)
                return answer

            public = {"preset": "public_chat"}
            values["room_identifier"] = made(MEMBER, "POST /createRoom", public)["room_id"]
            values["room_id"] = made(ME, "POST /createRoom", public)["room_id"]
            made(MEMBER, "POST /rooms/{room_id}/join", {})
            made(ME, "POST /rooms/{room_id}/ban", {"user_id": BANNED})
            for user_id, name in ((MEMBER, "event_id"), (ME, "own_event_id")):
                sent = made(user_id, "POST /rooms/{room_id}/send/{event_type}", {"body": "probe"})
                values[name] = sent["event_id"]
            address = made(ME, "POST /_matrix/media/v1/create", {})["content_uri"]
            values["media_id"] = address.rsplit("/", 1)[1]
            w.suspend(True)
            yield w


def lines_of(pattern: str) -> list[str]:
    """The paths of one of Synapse's patterns, in the form the tables have them."""
    path = pattern.removeprefix("^").removesuffix("$").replace("\\", "")

    def version(match: re.Match[str]) -> str:
        choices = match[2].strip("()").split("|")
        chosen = f"{match[1]}/{'v3' if 'v3' in choices else choices[0]}"
        return "" if chosen == CLIENT else chosen

    path = re.sub(r"^(/_matrix/\w+)/(\([^)]*\)|[^/]+)", version, path)
    named = r"\(\?P<(\w+)>([^()]*)\)"
    path = re.sub(named, lambda m: m[2] if m[2][0].isalpha() else f"{{{m[1]}}}", path)
    path = re.sub(r"\([^()]*\)\?", "", path)  # what may be left out
    words = re.search(r"\w+(?:\|\w+)+", path)
    return [path.replace(words[0], word) for word in words[0].split("|")] if words else [path]


def of_synapse(directory: Path) -> set[str]:
    """What Synapse registers for clients, with the settings of the server above."""
    settings = yaml.safe_load(BASELINE.read_text())
    settings |= json.loads(write_config(directory, 1, 1).read_text())
    config = HomeServerConfig()
    config.parse_config_dict(settings, str(directory), str(directory))
    entries: set[str] = set()

    class Resource:
        def register_paths(self, method: str, patterns: Any, *_: Any) -> None:
            if method not in ("GET", "HEAD", "OPTIONS"):
                for pattern in patterns:
                    entries.update(f"{method} {line}" for line in lines_of(pattern.pattern))

    homeserver = MagicMock(config=config)
    ClientRestResource.register_servlets(Resource(), homeserver)  # type: ignore[arg-type]
    MediaRepositoryResource.register_servlets(Resource(), homeserver)  # type: ignore[arg-type]
    return {entry for entry in entries if "/_synapse/admin/" not in entry}


def of_the_module() -> set[str]:
    api, key = FakeModuleApi(), base64.b64encode(bytes(32)).decode()
    config = {"directory": {"url": "https://directory.usir.test"}, "auth": {"admin_link_key": key}}
    module = UsirModule(UsirModule.parse_config(config), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(module.started)
    routes = module.ctx.router.routes(Group.CLIENT)
    return {f"{route.method} {Group.CLIENT.value}{route.template}" for route in routes}


def repeatable(entry: str) -> str:
    """The same request with a number of the app's, so that asking twice does it once."""
    return entry.replace("POST ", "PUT ") + "/{txn_id}"


@pytest.fixture(scope="module")
def entries(tmp_path_factory: pytest.TempPathFactory) -> set[str]:
    return of_synapse(tmp_path_factory.mktemp("entries")) | of_the_module()


def test_the_tables_have_every_request(entries: set[str]) -> None:
    again = {repeatable(entry) for entry in entries if entry.startswith("POST ")}
    stays = {line.strip() for lines in OPEN.values() for line in lines.strip().splitlines()}
    assert entries - again == REFUSED.keys() | OFF.keys() | stays


def test_what_is_refused(world: World, entries: set[str]) -> None:
    asked = {
        form: body
        for entry, body in REFUSED.items()
        for form in (entry, repeatable(entry))
        if form in entries
    }
    # Taking somebody out can also be written as their membership.
    asked[f"PUT /rooms/{{room_id}}/state/m.room.member/{quote(MEMBER)}"] = {"membership": "leave"}
    answers = {entry: world.ask(ME, entry, body) for entry, body in asked.items()}
    refused = {
        entry: (status, answer.get("errcode")) for entry, (status, answer) in answers.items()
    }
    assert refused == dict.fromkeys(asked, SUSPENDED)
    _, members = world.ask(MEMBER, "GET /rooms/{room_id}/members")
    assert {e["state_key"]: e["content"]["membership"] for e in members["chunk"]} == {
        ME: "join",
        MEMBER: "join",
        BANNED: "ban",
    }


def test_what_nobody_can_do(world: World) -> None:
    body = {"room_id": world.values["room_id"], "action": "send"}
    for entry, words in OFF.items():
        status, answer = world.ask(MEMBER, entry, body)
        assert status in (400, 403, 404) and words in answer["error"], (entry, answer)


def test_what_goes_on_and_what_works_again_afterwards(world: World) -> None:
    world.tokens[ME] = dev_login(world.server, "me")
    assert world.ask(ME, "GET /rooms/{room_id}/event/{event_id}")[0] == 200
    assert world.ask(ME, "POST /rooms/{room_id}/redact/{own_event_id}", {})[0] == 200
    # It may ask why the operator deleted a message of its own; here nobody did.
    why = "GET /_usir/client/v1/messages/{room_id}/{own_event_id}/deletion"
    assert world.ask(ME, why)[0] == 404
    world.suspend(False)
    assert world.ask(ME, "POST /rooms/{room_id}/unban", {"user_id": BANNED})[0] == 200
    world.suspend(True)
    assert world.ask(ME, "POST /rooms/{room_id}/leave", {})[0] == 200
