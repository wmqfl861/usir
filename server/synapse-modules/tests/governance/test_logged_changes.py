# SPDX-License-Identifier: AGPL-3.0-only
"""Nothing that an operator does is missing in the governance log. While it takes no row,
every operation of the admin API that changes something, or shows what only operators see,
is refused and leaves everything as it was; done again later, it works."""

from __future__ import annotations

import base64
from collections.abc import Callable
from pathlib import Path
from typing import Any
from urllib.parse import quote

import pytest
import yaml
from wp10_media_fakes import Browser, MediaStore
from wp10_report_fakes import (
    ALICE,
    BOB,
    COOKIE,
    HERE,
    LOCAL_CHAT,
    LOCAL_SPACE,
    SPACE,
    World,
    megolm,
    report_body,
    room,
)
from wp10_report_fakes import community as community_target

from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, Group
from usir_synapse.common.testing import FakeUser, resolve
from usir_synapse.governance.communities import FROZEN
from usir_synapse.governance.usage import DAY_MS

CONTRACT = Path(__file__).resolve().parents[4] / "contracts/http/admin-governance.yaml"
KEY = base64.b64encode(bytes(range(32))).decode("ascii")
FILE = "ownfileownfileownfile123"
#: What the database says when it takes no row. The module knows of no such error.
FULL = "this takes no row"
TOLD = {"reason": "spam", "message": "To appeal: ops@example.org"}

Request = tuple[str, str, Any]


class Server(World):
    """A server on which an operator can do everything there is."""

    def __init__(self, files: Path) -> None:
        #: What the other sub-packages were told, and what they did.
        self.told: list[tuple[Any, ...]] = []
        super().__init__(assertion_key=KEY)
        for user_id in (ALICE, BOB):
            self.api.users[user_id] = FakeUser(creation_ts=1)
        self.api.add_media(FILE, user_id=BOB)
        store = MediaStore(files, HERE)
        store.put(HERE, FILE, b"a picture")
        self.api._hs.get_media_repository = lambda: store  # type: ignore[attr-defined]

    def start(self) -> None:
        super().start()
        hooks = self.module.ctx.hooks
        for hook in (hooks.account_suspended, hooks.media_deleted):
            hook.register("test", self._listener(hook.name))
        hooks.freeze_community.register("test", self._freeze)
        hooks.unfreeze_community.register("test", self._unfreeze)

    def _listener(self, name: str) -> Callable[..., Any]:
        async def listen(*args: Any) -> None:
            self.told.append((name, *args))

        return listen

    async def _freeze(self, space_id: str, dissolves_ts: int) -> None:
        self.api.put(space_id, FROZEN, "", {"frozen": True, "dissolves_ts": dissolves_ts})

    async def _unfreeze(self, space_id: str) -> None:
        self.api.put(space_id, FROZEN, "", {"frozen": False})

    def do(self, method: str, path: str, body: Any = None) -> dict[str, Any]:
        status, answer = self.admin(method, path, body)
        assert status == 200, answer
        return answer

    def look(self) -> Browser:
        """``viewMedia``, which writes its answer itself."""
        request = Browser(
            "POST",
            f"{constants.HTTP_ADMIN_V1}/media/{HERE}/{FILE}/view",
            json_body={"v": 1},
            cookies={ADMIN_SESSION_COOKIE: COOKIE},
        )
        resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        return request

    def fill(self, table: str = "usir_governance_actions") -> None:
        """From now on the table takes no row."""
        self.api.db.conn.execute(
            f"CREATE TRIGGER full BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT, '{FULL}'); END"
        )

    def make_room(self) -> None:
        self.api.db.conn.execute("DROP TRIGGER full")

    def everything(self) -> tuple[Any, ...]:
        """All that an operator can change, as it is now."""
        api = self.api
        state = {room_id: sorted(map(repr, api.state[room_id].items())) for room_id in api.state}
        return self.dump(), repr(api.users), repr(api.media), state, api.sent[:], self.told[:]

    def names(self) -> list[str]:
        return [action for _actor, action, _target, _note in self.actions()]


@pytest.fixture
def server(tmp_path: Path) -> Server:
    return Server(tmp_path)


# ---- Every operation, on a server on which it has something to do --------------------------


def block_server(_: Server) -> Request:
    return "PUT", "/blocked_servers/spam.example", {"v": 1, "note": "ads"}


def unblock_server(server: Server) -> Request:
    server.do(*block_server(server))
    return "DELETE", "/blocked_servers/spam.example", None


def block_community(_: Server) -> Request:
    return "PUT", f"/blocked_communities/{quote(SPACE)}", {"v": 1, "note": "ads"}


def unblock_community(server: Server) -> Request:
    server.do(*block_community(server))
    return "DELETE", f"/blocked_communities/{quote(SPACE)}", None


def publish(_: Server) -> Request:
    return "POST", "/announcements", {"v": 1, "body": "Down on Sunday"}


def published(server: Server) -> str:
    made = server.do(*publish(server))["announcement"]
    return f"/announcements/{quote(made['id'])}"


def update(server: Server) -> Request:
    return "PUT", published(server), {"v": 1, "body": "Down on Monday"}


def withdraw(server: Server) -> Request:
    return "DELETE", published(server), None


def set_contact(_: Server) -> Request:
    return "PUT", "/contact", {"v": 1, "email": "ops@example.org"}


def reported(server: Server) -> str:
    status, answer = server.report(report_body(community_target(), megolm("$a3")))
    assert status == 200, answer
    [row] = server.api.db.query("SELECT report_id FROM usir_governance_reports")
    return f"/reports/{row[0]}"


def show_evidence(server: Server) -> Request:
    return "POST", reported(server) + "/decrypt", None


def resolve_report(server: Server) -> Request:
    return "PUT", reported(server) + "/resolution", {"v": 1, "outcome": "no_action"}


def reopen_report(server: Server) -> Request:
    _, path, _ = done = resolve_report(server)
    server.do(*done)
    return "DELETE", path, None


def delete_message(server: Server) -> Request:
    target, evidence = community_target(LOCAL_SPACE, HERE), room(LOCAL_CHAT, "$local")
    status, answer = server.report(report_body(target, evidence))
    assert status == 200, answer
    body = {"v": 1, "event_ids": ["$local"], "note": "ads", "told": TOLD}
    return "POST", f"/reports/{answer['report_id']}/deletions", body


def suspend(_: Server) -> Request:
    return "PUT", f"/accounts/{quote(BOB)}/suspension", {"v": 1, "note": "ads", "told": TOLD}


def restore(server: Server) -> Request:
    _, path, _ = done = suspend(server)
    server.do(*done)
    return "DELETE", path, None


def deactivate(server: Server) -> Request:
    server.do(*suspend(server))
    server.api.advance(30 * DAY_MS)
    return "POST", f"/accounts/{quote(BOB)}/deactivation", {"v": 1, "confirm_user_id": BOB}


CLOSURE = f"/communities/{quote(LOCAL_SPACE)}/closure"


def close(_: Server) -> Request:
    return "POST", CLOSURE, {"v": 1, "note": "ads", "told": TOLD}


def write_about_closing(server: Server) -> Request:
    server.do("POST", CLOSURE, {"v": 1})
    return "PUT", CLOSURE, {"v": 1, "note": "ads", "told": TOLD}


def reopen_community(server: Server) -> Request:
    server.do(*close(server))
    return "DELETE", CLOSURE, None


MEDIA = f"/media/{HERE}/{FILE}"


def quarantine(_: Server) -> Request:
    return "POST", MEDIA + "/quarantine", {"v": 1, "note": "ads"}


def release(server: Server) -> Request:
    server.do(*quarantine(server))
    return "DELETE", MEDIA + "/quarantine", None


def delete_file(_: Server) -> Request:
    return "DELETE", MEDIA, None


def open_directory(_: Server) -> Request:
    return "POST", "/directory_assertion", {"v": 1}


#: operationId -> the request, and what the log gets of it.
OPERATIONS: dict[str, tuple[Callable[[Server], Request], list[str]]] = {
    "blockServer": (block_server, ["server.block"]),
    "unblockServer": (unblock_server, ["server.unblock"]),
    "blockCommunity": (block_community, ["community.block"]),
    "unblockCommunity": (unblock_community, ["community.unblock"]),
    "publishAnnouncement": (publish, ["announcement.publish"]),
    "updateAnnouncement": (update, ["announcement.update"]),
    "deleteAnnouncement": (withdraw, ["announcement.delete"]),
    "setContact": (set_contact, ["contact.set"]),
    "decryptReportEvidence": (show_evidence, ["report.view_evidence"]),
    "resolveReport": (resolve_report, ["report.resolve"]),
    "reopenReport": (reopen_report, ["report.reopen"]),
    "deleteReportedMessages": (delete_message, ["report.delete_messages", "report.tell_sender"]),
    "suspendAccount": (suspend, ["account.suspend", "account.tell"]),
    "unsuspendAccount": (restore, ["account.unsuspend"]),
    "deactivateAccountByOperator": (deactivate, ["account.deactivate"]),
    "closeCommunity": (close, ["community.close", "community.tell"]),
    "updateCommunityClosure": (write_about_closing, ["community.note", "community.tell"]),
    "reopenCommunity": (reopen_community, ["community.reopen"]),
    "quarantineMedia": (quarantine, ["media.quarantine"]),
    "unquarantineMedia": (release, ["media.unquarantine"]),
    "deleteMedia": (delete_file, ["media.delete"]),
    "createDirectoryAssertion": (open_directory, ["directory.session"]),
}


def test_no_operation_is_left_out() -> None:
    """``viewMedia`` has a test of its own below; ``retryWaitingServers`` sends what waits, a
    little sooner than this server would by itself."""
    paths = yaml.safe_load(CONTRACT.read_text("utf-8"))["paths"]
    changing = {
        operation["operationId"]
        for path in paths.values()
        for method, operation in path.items()
        if method in ("post", "put", "delete", "patch")
    }
    assert changing == OPERATIONS.keys() | {"viewMedia", "retryWaitingServers"}


@pytest.mark.parametrize("operation", OPERATIONS)
def test_what_cannot_be_logged_is_not_done(server: Server, operation: str) -> None:
    prepare, logged = OPERATIONS[operation]
    request = prepare(server)
    before, actions = server.everything(), len(server.actions())

    server.fill()
    with pytest.raises(Exception, match=FULL):
        server.admin(*request)
    assert server.everything() == before

    server.make_room()
    server.do(*request)
    assert server.everything() != before
    assert server.names()[actions:] == logged


def test_a_file_is_not_shown_without_a_row_in_the_log(server: Server) -> None:
    server.fill()
    with pytest.raises(Exception, match=FULL):
        server.look()
    server.make_room()
    assert server.names() == []
    assert server.look().body == b"a picture"
    assert server.names() == ["media.view"]


# ---- What fails after that is done again ---------------------------------------------------


@pytest.mark.parametrize(
    ("operation", "of_synapse"),
    [
        ("suspendAccount", "PUT /v1/suspend/.*"),
        ("unsuspendAccount", "PUT /v1/suspend/.*"),
        ("deactivateAccountByOperator", "POST /v1/deactivate/.*"),
        ("quarantineMedia", "POST /v1/media/quarantine/.*"),
        ("unquarantineMedia", "POST /v1/media/unquarantine/.*"),
        ("deleteMedia", "DELETE /v1/media/.*"),
    ],
)
def test_what_synapse_refuses_is_logged_all_the_same(
    server: Server, operation: str, of_synapse: str
) -> None:
    """A row too many does no harm."""
    prepare, logged = OPERATIONS[operation]
    request = prepare(server)
    actions = len(server.actions())
    method, path = of_synapse.split()
    server.http.respond(method, path, 500, {"errcode": "M_UNKNOWN", "error": "no"})
    with pytest.raises(Exception, match=r"500|admin API"):
        server.admin(*request)
    assert server.names()[actions:] == logged[:1]
    server.http.responses.clear()
    server.do(*request)
    assert server.names()[actions:] == logged[:1] + logged


def test_a_suspension_that_broke_off_is_completed(server: Server) -> None:
    """Synapse has suspended the account, and then the database takes no row for a while."""
    request = suspend(server)
    server.fill("usir_governance_accounts")
    with pytest.raises(Exception, match=FULL):
        server.admin(*request)
    assert server.api.users[BOB].suspended and server.told == []
    server.make_room()
    account = server.do(*request)["account"]
    assert (account["note"], account["told"]) == ("ads", TOLD)
    assert server.told == [("account_suspended", BOB)]
    assert server.names() == ["account.suspend", "account.note", "account.tell"]


def test_a_deactivation_that_broke_off_is_completed(server: Server) -> None:
    request = deactivate(server)
    actions = len(server.actions())
    server.fill("usir_governance_accounts")
    with pytest.raises(Exception, match=FULL):
        server.admin(*request)
    assert server.api.users[BOB].deactivated
    server.make_room()
    assert server.do(*request)["account"]["state"] == "deactivated"
    assert server.names()[actions:] == ["account.deactivate"]
