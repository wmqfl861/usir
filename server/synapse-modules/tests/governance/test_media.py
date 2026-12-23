# SPDX-License-Identifier: AGPL-3.0-only
"""Looking at, quarantining and deleting files through the admin API (AC12, R10-05)."""

from __future__ import annotations

from dataclasses import dataclass, field
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.api.errors import Codes, LimitExceededError, SynapseError
from synapse.media._base import ConsumerRequestedStopError, FileInfo, Responder

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.admin import NOTE_MAX

HERE = "hs1.usir.test"
THERE = "hs2.usir.test"
COOKIE = "session-of-ak"
ALICE = f"@u{'a' * 16}:{HERE}"
OWN = "ownfileownfileownfile123"
COPY = "copyofhs2copyofhs2copy45"


class Reading(Responder):
    """A file of the media store while it is open."""

    def __init__(self, content: bytes, breaks_off: Exception | None = None) -> None:
        self.content = content
        self.breaks_off = breaks_off
        self.closed = False

    async def write_to_consumer(self, consumer: Any) -> None:
        consumer.write(self.content)
        if self.breaks_off is not None:
            raise self.breaks_off

    def __exit__(self, *_: object) -> None:
        self.closed = True


@dataclass
class Repository:
    """Synapse's media repository, as far as ``governance.files`` reads from it."""

    own: dict[str, SimpleNamespace] = field(default_factory=dict)
    copies: dict[tuple[str, str], SimpleNamespace] = field(default_factory=dict)
    on_disk: dict[FileInfo, Reading] = field(default_factory=dict)
    #: What other servers hand out, or the error that asking them ends in.
    elsewhere: dict[tuple[str, str], bytes | SynapseError] = field(default_factory=dict)
    fetched: list[tuple[Any, ...]] = field(default_factory=list)

    def __post_init__(self) -> None:
        self.store = self.media_storage = self

    def keep_own(self, media_id: str, content: bytes) -> Reading:
        self.own[media_id] = SimpleNamespace(media_length=len(content), url_cache=None)
        reading = self.on_disk[FileInfo(None, media_id)] = Reading(content)
        return reading

    def keep_copy(self, server_name: str, media_id: str, content: bytes) -> Reading:
        name = f"on-disk-{len(self.copies)}"
        self.copies[(server_name, media_id)] = SimpleNamespace(
            media_length=len(content), filesystem_id=name
        )
        reading = self.on_disk[FileInfo(server_name, name)] = Reading(content)
        return reading

    async def get_local_media(self, media_id: str) -> SimpleNamespace | None:
        return self.own.get(media_id)

    async def get_cached_remote_media(self, origin: str, media_id: str) -> SimpleNamespace | None:
        return self.copies.get((origin, media_id))

    async def fetch_media(self, info: FileInfo) -> Reading | None:
        return self.on_disk.get(info)

    async def get_remote_media_info(
        self, server_name: str, media_id: str, *args: Any, **kwargs: Any
    ) -> None:
        self.fetched.append((server_name, media_id, *args, kwargs))
        there = self.elsewhere[(server_name, media_id)]
        if isinstance(there, SynapseError):
            raise there
        self.keep_copy(server_name, media_id, there)


class Browser(FakeRequest):
    """A request that keeps an answer the handler writes itself."""

    def __init__(self, *args: Any, **kwargs: Any) -> None:
        super().__init__(*args, **kwargs)
        self.code: int | None = None
        self.headers: dict[bytes, bytes] = {}
        self.body = b""
        self.finished = False
        self.producer: object | None = None
        self._disconnected = False

    def setResponseCode(self, code: int) -> None:
        self.code = code

    def setHeader(self, name: bytes, value: bytes) -> None:
        self.headers[name] = value

    def write(self, data: bytes) -> None:
        self.body += data

    def unregisterProducer(self) -> None:
        self.producer = None

    def finish(self) -> None:
        self.finished = True


class Sessions:
    async def verify(self, token: str) -> AdminSession | None:
        if token == COOKIE:
            return AdminSession(session_id="s1", actor="ak", expires_ts=2**50)
        return None


class Admin:
    def __init__(self) -> None:
        self.api = FakeModuleApi()
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config({"subpackages": ["governance"]}),
            self.api,
            http=FakeAdminApi(self.api),
        )
        self.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        self.deleted: list[tuple[str, str]] = []
        self.module.ctx.hooks.media_deleted.register("test", self._on_deleted)
        assert resolve(self.module.started)
        self.api.add_media(OWN, user_id=ALICE)
        self.api.add_media(COPY, server_name=THERE)

    async def _on_deleted(self, server_name: str, media_id: str) -> None:
        self.deleted.append((server_name, media_id))

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    def call(
        self, method: str, path: str, body: Any = None, *, cookie: str | None = COOKIE
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, e.error_dict(None)

    def repository(self) -> Repository:
        repository = Repository()
        homeserver = SimpleNamespace(get_media_repository=lambda: repository)
        self.api._hs = homeserver  # type: ignore[attr-defined]
        return repository

    def look(self, server: str, media_id: str, body: Any = None) -> Browser:
        """The request after ``viewMedia`` answered it with a file; errors are raised."""
        request = self.asks(server, media_id, body)
        assert resolve(self.module.ctx.router.dispatch(Group.ADMIN, request)) is None  # type: ignore[arg-type]
        return request

    def asks(self, server: str, media_id: str, body: Any = None) -> Browser:
        return Browser(
            "POST",
            f"{constants.HTTP_ADMIN_V1}/media/{server}/{media_id}/view",
            json_body={"v": 1} if body is None else body,
            cookies={ADMIN_SESSION_COOKIE: COOKIE},
        )

    def view(self, server: str, media_id: str, body: Any = None) -> tuple[int, dict[str, Any]]:
        """``viewMedia`` where it answers with an error."""
        return self.call("POST", f"/media/{server}/{media_id}/view", body or {"v": 1})

    def quarantine(
        self, server: str, media_id: str, body: Any = None
    ) -> tuple[int, dict[str, Any]]:
        return self.call("POST", f"/media/{server}/{media_id}/quarantine", body)

    def release(self, server: str, media_id: str) -> tuple[int, dict[str, Any]]:
        return self.call("DELETE", f"/media/{server}/{media_id}/quarantine")

    def delete(self, server: str, media_id: str) -> tuple[int, dict[str, Any]]:
        return self.call("DELETE", f"/media/{server}/{media_id}")

    def quarantined(self, server: str, media_id: str) -> bool:
        return self.api.media[(server, media_id)].quarantined_by is not None

    def actions(self) -> list[tuple[str, str, str, str | None]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target, a.note) for a in reversed(rows)]


@pytest.fixture
def admin() -> Admin:
    return Admin()


PICTURE = b"\x89PNG\r\n\x1a\n" + bytes(range(256))


def test_the_operator_gets_the_bytes_and_nothing_that_says_what_they_are(admin: Admin) -> None:
    file = admin.repository().keep_own(OWN, PICTURE)
    answer = admin.look(HERE, OWN)
    assert (answer.code, answer.body, answer.finished) == (200, PICTURE, True)
    assert answer.headers == {
        b"Content-Type": b"application/octet-stream",
        b"Content-Length": b"264",
        b"Content-Disposition": b"attachment",
        b"Content-Security-Policy": b"sandbox; default-src 'none'",
        b"X-Content-Type-Options": b"nosniff",
        b"Cross-Origin-Resource-Policy": b"same-origin",
        b"Cache-Control": b"no-store",
    }
    assert file.closed
    assert admin.actions() == [("ak", "media.view", f"mxc://{HERE}/{OWN}", None)]


def test_a_quarantined_file_can_still_be_looked_at(admin: Admin) -> None:
    admin.repository().keep_own(OWN, PICTURE)
    admin.quarantine(HERE, OWN)
    assert admin.look(HERE, OWN).body == PICTURE
    assert [a[1] for a in admin.actions()] == ["media.quarantine", "media.view"]


def test_this_servers_copy_is_shown_without_asking_the_other_server(admin: Admin) -> None:
    """Also with ``fetch``: that is only for a file this server keeps no copy of."""
    repository = admin.repository()
    repository.keep_copy(THERE, COPY, PICTURE)
    for body in ({"v": 1}, {"v": 1, "fetch": False}, {"v": 1, "fetch": True}):
        assert admin.look(THERE, COPY, body).body == PICTURE
    assert repository.fetched == []
    assert admin.actions() == [("ak", "media.view", f"mxc://{THERE}/{COPY}", None)] * 3


def test_another_server_is_asked_only_when_the_operator_says_so(admin: Admin) -> None:
    repository = admin.repository()
    repository.elsewhere[(THERE, COPY)] = PICTURE
    for body in ({"v": 1}, {"v": 1, "fetch": False}):
        code, answer = admin.view(THERE, COPY, body)
        assert (code, answer["errcode"]) == (404, "USIR_GOVERNANCE_MEDIA_NOT_HELD")
    assert repository.fetched == []
    assert admin.actions() == []

    assert admin.look(THERE, COPY, {"v": 1, "fetch": True}).body == PICTURE
    assert admin.look(THERE, COPY).body == PICTURE
    # As for a user's download: the federation endpoint, authenticated media allowed.
    options = {"use_federation": True, "allow_authenticated": True}
    assert repository.fetched == [(THERE, COPY, 20_000, "usir_governance", options)]
    assert [a[1:3] for a in admin.actions()] == [("media.view", f"mxc://{THERE}/{COPY}")] * 2


@pytest.mark.parametrize(
    ("error", "code", "errcode"),
    [
        # What the other server says is its own: only the status of a 404 is passed on.
        (SynapseError(404, "come in", "USIR_ADMIN_SESSION_INVALID"), 404, "M_NOT_FOUND"),
        (SynapseError(502, "Failed to fetch remote media"), 502, "M_UNKNOWN"),
        (SynapseError(403, "Federation denied", Codes.FORBIDDEN), 502, "M_UNKNOWN"),
        (SynapseError(502, "Requested file is too large", Codes.TOO_LARGE), 502, "M_TOO_LARGE"),
        (LimitExceededError("remote media"), 429, "M_LIMIT_EXCEEDED"),
    ],
)
def test_a_file_that_the_other_server_does_not_hand_out(
    admin: Admin, error: SynapseError, code: int, errcode: str
) -> None:
    admin.repository().elsewhere[(THERE, COPY)] = error
    status, answer = admin.view(THERE, COPY, {"v": 1, "fetch": True})
    assert (status, answer["errcode"]) == (code, errcode)
    assert "come in" not in answer["error"]
    assert admin.actions() == []


def test_a_file_of_this_server_that_is_gone(admin: Admin) -> None:
    repository = admin.repository()
    repository.own["pendingpendingpending678"] = SimpleNamespace(media_length=None, url_cache=None)
    repository.keep_own("lostlostlostlostlost1234", PICTURE)
    repository.on_disk.clear()
    for media_id in ("neveruploadedhere9", "pendingpendingpending678", "lostlostlostlostlost1234"):
        for body in ({"v": 1}, {"v": 1, "fetch": True}):
            code, answer = admin.view(HERE, media_id, body)
            assert (code, answer["errcode"]) == (404, "M_NOT_FOUND")
    assert repository.fetched == []
    assert admin.actions() == []


def test_a_browser_that_goes_away(admin: Admin) -> None:
    file = admin.repository().keep_own(OWN, PICTURE)
    file.breaks_off = ConsumerRequestedStopError("the consumer asked us to stop")
    request = admin.asks(HERE, OWN)
    request.producer = file
    assert resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request)) is None  # type: ignore[arg-type]
    assert (request.producer, request.finished, file.closed) == (None, True, True)

    request = admin.asks(HERE, OWN)
    request._disconnected = True
    assert resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request)) is None  # type: ignore[arg-type]
    assert (request.code, request.body) == (None, b"")


def test_a_file_that_breaks_off_is_an_error_not_a_short_file(admin: Admin) -> None:
    """Synapse closes the connection on an error after the answer has begun."""
    file = admin.repository().keep_own(OWN, PICTURE)
    file.breaks_off = OSError("the disk")
    request = admin.asks(HERE, OWN)
    with pytest.raises(OSError, match="the disk"):
        resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
    assert not request.finished
    assert file.closed


def test_nothing_is_shown_that_is_not_in_the_log(
    admin: Admin, monkeypatch: pytest.MonkeyPatch
) -> None:
    async def fails(*_: object) -> None:
        raise RuntimeError("database down")

    file = admin.repository().keep_own(OWN, PICTURE)
    monkeypatch.setattr(admin.governance.log, "record", fails)
    request = admin.asks(HERE, OWN)
    with pytest.raises(RuntimeError):
        resolve(admin.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
    assert (request.code, request.body, file.closed) == (None, b"", True)


@pytest.mark.parametrize(
    ("body", "errcode"),
    [
        ({"fetch": True}, "M_MISSING_PARAM"),
        ({"v": 2}, "M_INVALID_PARAM"),
        ({"v": 1, "fetch": "yes"}, "M_INVALID_PARAM"),
        ({"v": 1, "fetch": None}, "M_INVALID_PARAM"),
    ],
)
def test_a_look_with_a_bad_body(admin: Admin, body: dict[str, Any], errcode: str) -> None:
    admin.repository().keep_own(OWN, PICTURE)
    code, answer = admin.view(HERE, OWN, body)
    assert (code, answer["errcode"]) == (400, errcode)
    assert admin.actions() == []


def test_quarantining_a_file_of_this_server(admin: Admin) -> None:
    assert admin.quarantine(HERE, OWN, {"v": 1, "note": "举报 r1"}) == (200, {"v": 1})
    assert admin.quarantined(HERE, OWN)
    assert admin.actions() == [("ak", "media.quarantine", f"mxc://{HERE}/{OWN}", "举报 r1")]


def test_quarantining_this_servers_copy_of_another_servers_file(admin: Admin) -> None:
    assert admin.quarantine(THERE, COPY) == (200, {"v": 1})
    assert admin.quarantined(THERE, COPY)
    assert admin.actions() == [("ak", "media.quarantine", f"mxc://{THERE}/{COPY}", None)]


def test_a_file_posted_under_a_server_name_in_capitals_can_be_quarantined(admin: Admin) -> None:
    """Anyone can post such a link, and Synapse keeps the file under that very name."""
    admin.api.add_media(COPY, server_name=THERE.upper())
    assert admin.quarantine(THERE.upper(), COPY) == (200, {"v": 1})
    assert admin.quarantined(THERE.upper(), COPY)
    assert not admin.quarantined(THERE, COPY)
    assert admin.actions() == [("ak", "media.quarantine", f"mxc://{THERE.upper()}/{COPY}", None)]


def test_quarantining_a_quarantined_file_changes_nothing(admin: Admin) -> None:
    admin.quarantine(HERE, OWN)
    assert admin.quarantine(HERE, OWN, {"v": 1, "note": "again"}) == (200, {"v": 1})
    assert admin.quarantined(HERE, OWN)
    assert [a[1] for a in admin.actions()] == ["media.quarantine"]


def test_an_upload_still_waiting_for_its_content_can_be_quarantined(admin: Admin) -> None:
    admin.api.add_media("pendingpendingpending678", user_id=ALICE, media_length=None)
    assert admin.quarantine(HERE, "pendingpendingpending678")[0] == 200
    assert admin.quarantined(HERE, "pendingpendingpending678")


def test_a_file_this_server_does_not_hold_is_404(admin: Admin) -> None:
    for server, media_id in ((HERE, "neveruploadedhere9"), (THERE, "neverfetchedhere9")):
        code, body = admin.quarantine(server, media_id)
        assert (code, body["errcode"]) == (404, "M_NOT_FOUND")
        assert admin.release(server, media_id)[0] == 404
    assert admin.actions() == []


def test_lifting_the_quarantine(admin: Admin) -> None:
    admin.quarantine(HERE, OWN)
    assert admin.release(HERE, OWN) == (200, {"v": 1})
    assert not admin.quarantined(HERE, OWN)
    assert [a[1] for a in admin.actions()] == ["media.quarantine", "media.unquarantine"]


def test_lifting_the_quarantine_of_a_file_that_has_none_changes_nothing(admin: Admin) -> None:
    assert admin.release(HERE, OWN) == (200, {"v": 1})
    assert admin.actions() == []


def test_deleting_a_file_of_this_server(admin: Admin) -> None:
    assert admin.delete(HERE, OWN) == (200, {"v": 1})
    assert (HERE, OWN) not in admin.api.media
    assert admin.deleted == [(HERE, OWN)]
    assert admin.actions() == [("ak", "media.delete", f"mxc://{HERE}/{OWN}", None)]
    code, body = admin.delete(HERE, OWN)
    assert (code, body["errcode"]) == (404, "M_NOT_FOUND")
    assert admin.deleted == [(HERE, OWN)]


def test_another_servers_files_cannot_be_deleted_only_quarantined(admin: Admin) -> None:
    code, body = admin.delete(THERE, COPY)
    assert (code, body["errcode"]) == (409, "USIR_GOVERNANCE_NOT_LOCAL")
    assert (THERE, COPY) in admin.api.media
    assert admin.deleted == []
    assert admin.actions() == []


def test_the_file_is_deleted_even_if_a_listener_fails(admin: Admin) -> None:
    async def fails(server_name: str, media_id: str) -> None:
        raise RuntimeError("media package down")

    admin.module.ctx.hooks.media_deleted.register("failing", fails)
    assert admin.delete(HERE, OWN) == (200, {"v": 1})
    assert (HERE, OWN) not in admin.api.media
    assert admin.deleted == [(HERE, OWN)]


@pytest.mark.parametrize(
    ("server", "media_id", "param"),
    [
        ("bad_name", OWN, "server_name"),
        (f"{HERE}:99999999", OWN, "server_name"),
        (HERE, "has.a.dot", "media_id"),
        (HERE, "x" * 256, "media_id"),
    ],
)
def test_malformed_targets_are_refused(
    admin: Admin, server: str, media_id: str, param: str
) -> None:
    for code, body in (
        admin.view(server, media_id),
        admin.quarantine(server, media_id),
        admin.release(server, media_id),
        admin.delete(server, media_id),
    ):
        assert (code, body["errcode"]) == (400, "M_INVALID_PARAM")
        assert param in body["error"]


def test_bad_bodies_are_refused(admin: Admin) -> None:
    assert admin.quarantine(HERE, OWN, {"v": 2})[1]["errcode"] == "M_INVALID_PARAM"
    assert admin.quarantine(HERE, OWN, {"note": "no version"})[1]["errcode"] == "M_MISSING_PARAM"
    assert admin.quarantine(HERE, OWN, {"v": 1, "note": "n" * (NOTE_MAX + 1)})[1]["errcode"] == (
        "M_INVALID_PARAM"
    )
    assert not admin.quarantined(HERE, OWN)


def test_every_call_needs_the_admin_session(admin: Admin) -> None:
    admin.repository().keep_own(OWN, PICTURE)
    for method, path in (
        ("POST", f"/media/{HERE}/{OWN}/view"),
        ("POST", f"/media/{HERE}/{OWN}/quarantine"),
        ("DELETE", f"/media/{HERE}/{OWN}/quarantine"),
        ("DELETE", f"/media/{HERE}/{OWN}"),
    ):
        assert admin.call(method, path, cookie=None)[0] == 401
    assert admin.actions() == []
    assert (HERE, OWN) in admin.api.media
    assert not admin.quarantined(HERE, OWN)
