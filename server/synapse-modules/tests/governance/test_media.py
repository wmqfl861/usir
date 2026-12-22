# SPDX-License-Identifier: AGPL-3.0-only
"""Quarantining and deleting files through the admin API (AC12)."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.api.errors import SynapseError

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
    for method, path in (
        ("POST", f"/media/{HERE}/{OWN}/quarantine"),
        ("DELETE", f"/media/{HERE}/{OWN}/quarantine"),
        ("DELETE", f"/media/{HERE}/{OWN}"),
    ):
        assert admin.call(method, path, cookie=None)[0] == 401
    assert (HERE, OWN) in admin.api.media
    assert not admin.quarantined(HERE, OWN)
