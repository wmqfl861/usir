# SPDX-License-Identifier: AGPL-3.0-only
"""The files of reported messages and the pictures of those in the report, kept until its
content is deleted (R10-05)."""

from __future__ import annotations

import errno
import json
import logging
import os
import shutil
from collections.abc import Awaitable, Callable
from pathlib import Path
from typing import Any

import pytest
from synapse.api.errors import SynapseError
from twisted.internet.defer import Deferred
from wp10_handover_fakes import Network, servers
from wp10_media_fakes import Browser, MediaStore, Reading
from wp10_report_fakes import (
    ALICE,
    BOB,
    CAROL,
    COOKIE,
    DM_BOB,
    DM_CAROL,
    HERE,
    OPEN,
    SPACE,
    THERE,
    World,
    community,
    direct,
    dm,
    report_body,
    room,
)

from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, Group
from usir_synapse.common.testing import resolve, started
from usir_synapse.governance import files
from usir_synapse.governance.kept import DIRECTORY, REPORT_FILES_BYTES, files_named
from usir_synapse.governance.reports import PURGE_TASK, REPORT_RETENTION_DAYS, new_report_id

DAY_MS = 24 * 60 * 60 * 1000
SAMPLES = Path(__file__).parents[4] / "contracts/testvectors/report/attachments.json"
KEPT_FOR = "Usir-Kept-For-Report"

PICTURE = b"\x89PNG\r\n\x1a\n" + bytes(range(256))
SMALL = b"\xff\xd8\xff" + bytes(50)


def mxc(server_name: str, media_id: str) -> str:
    return f"mxc://{server_name}/{media_id}"


def picture(server_name: str = THERE, media_id: str = "Picture", **info: Any) -> dict[str, Any]:
    content = {"msgtype": "m.image", "body": "看", "url": mxc(server_name, media_id)}
    return {**content, "info": info} if info else content


class Server:
    """A server with reports and with the files of the messages on its disk."""

    def __init__(self, world: World, directory: Path) -> None:
        self.world = world
        self.media = MediaStore(directory / world.server_name, world.server_name)
        world.api._hs.get_media_repository = lambda: self.media  # type: ignore[attr-defined]
        world.allow_many()

    @property
    def kept(self) -> list[str]:
        """What lies in the module's directory."""
        directory = Path(self.media.primary_base_path) / DIRECTORY
        return sorted(os.listdir(directory)) if directory.exists() else []

    def rows(self) -> list[tuple[str, str, str]]:
        """Which files are kept: report, server name and media ID."""
        return [
            (report_id, server_name, media_id)
            for report_id, server_name, media_id in self.world.api.db.query(
                "SELECT report_id, server_name, media_id FROM usir_governance_report_files"
                " ORDER BY server_name, media_id, report_id"
            )
        ]

    def allow(self, size: int) -> None:
        resolve(self.world.module.ctx.tunables.update({REPORT_FILES_BYTES: size}))

    def message(self, event_id: str, content: dict[str, Any], **where: str) -> None:
        room_id, sender = where.get("room_id", OPEN), where.get("sender", CAROL)
        self.world.api.store(event_id, room_id, sender, "m.room.message", content)

    def report(self, *event_ids: str, user_id: str = ALICE, **body: Any) -> str:
        """A report of hs2's community with messages of its unencrypted channel."""
        return self.submit(
            report_body(community(), room(OPEN, *event_ids), **body), user_id=user_id
        )

    def submit(self, body: dict[str, Any], *, user_id: str = ALICE) -> str:
        status, answer = self.world.report(body, user_id=user_id)
        assert status == 200, answer
        return str(answer["report_id"])

    def resolve(self, report_id: str) -> None:
        path = f"/reports/{report_id}/resolution"
        assert self.world.admin("PUT", path, {"v": 1, "outcome": "no_action"})[0] == 200

    def look(
        self, server_name: str, media_id: str, report_id: str | None = None, **body: Any
    ) -> tuple[bytes, str | None]:
        """``viewMedia``: the file, and the report it was kept for, as the answer says."""
        request = Browser(
            "POST",
            f"{constants.HTTP_ADMIN_V1}/media/{server_name}/{media_id}/view",
            json_body={"v": 1, **({} if report_id is None else {"report_id": report_id}), **body},
            cookies={ADMIN_SESSION_COOKIE: COOKIE},
        )
        dispatched = self.world.module.ctx.router.dispatch(Group.ADMIN, request)  # type: ignore[arg-type]
        assert resolve(dispatched) is None
        assert (request.code, request.finished) == (200, True)
        assert request.headers[b"Content-Length"] == b"%d" % len(request.body)
        kept_for = request.headers.get(KEPT_FOR.encode())
        return request.body, None if kept_for is None else kept_for.decode()

    def refused(self, server_name: str, media_id: str, report_id: str | None = None) -> str:
        """The error that ``viewMedia`` answers."""
        with pytest.raises(SynapseError) as refusal:
            self.look(server_name, media_id, report_id)
        assert refusal.value.code in (400, 404)
        return refusal.value.errcode

    def delete(self, server_name: str, media_id: str) -> tuple[int, str | None]:
        status, answer = self.world.admin("DELETE", f"/media/{server_name}/{media_id}")
        return status, answer.get("errcode")


@pytest.fixture(autouse=True)
def reading(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(files, "FileResponder", Reading)


@pytest.fixture
def server(tmp_path: Path) -> Server:
    return Server(World(), tmp_path)


# ---- Which files a message names -------------------------------------------------------


@pytest.mark.parametrize(
    "case",
    json.loads(SAMPLES.read_text(encoding="utf-8"))["messages"],
    ids=lambda case: case["id"],
)
def test_the_files_that_a_message_names(case: dict[str, Any]) -> None:
    """The same as on the backend's page, which is tested with the same messages."""
    assert files_named(case["content"]) == [
        (file["server_name"], file["media_id"]) for file in case["files"]
    ]


# ---- Keeping them ------------------------------------------------------------------------


def test_the_files_of_a_reported_message_outlive_the_message(server: Server) -> None:
    small = {"thumbnail_url": mxc(THERE, "Small")}
    server.message("$picture", picture(**small))
    server.media.put(THERE, "Picture", PICTURE)
    server.media.put(THERE, "Small", SMALL)
    report_id = server.report("$picture")

    server.media.remove(THERE, "Picture")
    server.media.remove(THERE, "Small")
    assert server.look(THERE, "Picture", report_id) == (PICTURE, report_id)
    assert server.look(THERE, "Small", report_id) == (SMALL, report_id)
    assert server.world.actions() == [
        ("ak", "media.view", mxc(THERE, "Picture"), None),
        ("ak", "media.view", mxc(THERE, "Small"), None),
    ]


def test_the_pictures_of_those_in_the_report_are_kept_too(server: Server) -> None:
    """Each can have another one a minute later, and Synapse then deletes the file."""
    api = server.world.api
    for picture in ("Carol", "Community"):
        server.media.put(THERE, picture, picture.encode())
    api.member(OPEN, CAROL, avatar_url=mxc(THERE, "Carol"))
    api.put(SPACE, "m.room.avatar", "", {"url": mxc(THERE, "Community")})
    server.message("$words", {"msgtype": "m.text", "body": "加我"})
    report_id = server.report("$words")
    api.member(OPEN, CAROL)
    api.put(SPACE, "m.room.avatar", "", {})

    for picture in ("Carol", "Community"):
        server.media.remove(THERE, picture)
        assert server.look(THERE, picture, report_id) == (picture.encode(), report_id)
    status, answer = server.world.admin("GET", f"/reports/{report_id}")
    assert status == 200
    [person] = answer["report"]["people"]
    assert person["before"] == [{"avatar": mxc(THERE, "Carol")}]
    assert answer["report"]["community_before"] == {"avatar": mxc(THERE, "Community")}


def test_the_files_of_the_messages_come_before_the_pictures(server: Server) -> None:
    server.media.put(THERE, "Picture", PICTURE)
    server.media.put(THERE, "Carol", bytes(len(PICTURE)))
    server.world.api.member(OPEN, CAROL, avatar_url=mxc(THERE, "Carol"))
    server.message("$picture", picture())
    server.allow(len(PICTURE))
    server.report("$picture")
    assert names(server) == ["Picture"]


def test_the_file_is_the_same_one_under_another_name(server: Server) -> None:
    """So it takes up room only once Synapse has deleted its own."""
    server.message("$picture", picture())
    path = server.media.put(THERE, "Picture", PICTURE)
    server.report("$picture")
    [name] = server.kept
    kept = Path(server.media.primary_base_path) / DIRECTORY / name
    assert kept.samefile(path)
    assert "Picture" not in name
    assert kept.parent.stat().st_mode & 0o777 == 0o700


def test_where_the_file_system_has_no_links_it_is_a_copy(
    server: Server, monkeypatch: pytest.MonkeyPatch
) -> None:
    def refuses(*_: object) -> None:
        raise OSError(errno.EPERM, "no links here")

    monkeypatch.setattr(os, "link", refuses)
    server.message("$picture", picture())
    path = server.media.put(THERE, "Picture", PICTURE)
    report_id = server.report("$picture")
    [name] = server.kept
    assert not (Path(server.media.primary_base_path) / DIRECTORY / name).samefile(path)
    server.media.remove(THERE, "Picture")
    assert server.look(THERE, "Picture", report_id) == (PICTURE, report_id)


def test_a_copy_that_breaks_off_is_none(
    server: Server, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    def refuses(*_: object) -> None:
        raise OSError(errno.EXDEV, "another file system")

    def breaks_off(_source: str, path: str) -> None:
        Path(path).write_bytes(PICTURE[:10])
        raise OSError(errno.ENOSPC, "No space left on device", path)

    monkeypatch.setattr(os, "link", refuses)
    monkeypatch.setattr(shutil, "copyfile", breaks_off)
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE)
    with caplog.at_level(logging.INFO):
        report_id = server.report("$picture")
    assert (server.kept, server.rows()) == ([], [])
    assert server.look(THERE, "Picture", report_id) == (PICTURE, None)
    assert f"could not keep a file of report {report_id} (No space left on device)" in caplog.text


def test_only_the_files_that_are_here_are_kept_and_no_server_is_asked(server: Server) -> None:
    """``MediaStore`` has nothing that asks another server: calling it would raise."""
    server.message("$picture", picture(thumbnail_url=mxc(THERE, "Small")))
    server.media.put(THERE, "Small", SMALL)
    pending = server.media.put(HERE, "Pending", b"")
    server.media.records[(HERE, "Pending")].media_length = None
    server.message("$pending", picture(HERE, "Pending"))
    report_id = server.report("$picture", "$pending")
    assert pending.exists()
    assert server.rows() == [(report_id, THERE, "Small")]
    assert server.refused(THERE, "Picture", report_id) == "USIR_GOVERNANCE_MEDIA_NOT_HELD"


def test_a_file_that_goes_while_the_report_is_taken(server: Server) -> None:
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE).unlink()  # Synapse is about to forget it
    server.report("$picture")
    assert (server.kept, server.rows()) == ([], [])


def test_the_report_is_taken_whatever_becomes_of_the_files(
    server: Server, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    async def fails(*_: object) -> None:
        raise RuntimeError("database down")

    server.message("$picture", picture())
    monkeypatch.setattr(server.media, "get_cached_remote_media", fails)
    report_id = server.report("$picture")
    assert f"could not keep the files of report {report_id}" in caplog.text
    assert server.world.admin("GET", f"/reports/{report_id}")[0] == 200


def test_only_what_the_check_revealed_counts(server: Server) -> None:
    """Not what a message says that the check did not find, or found to be redacted."""
    server.media.put(THERE, "Picture", PICTURE)
    server.message("$picture", picture())
    event = server.world.api.events["$picture"]
    event["unsigned"] = {"redacted_because": {"type": "m.room.redaction", "sender": CAROL}}
    server.report("$picture", "$nowhere")
    server.submit(report_body(dm(), direct(("reported", 1, mxc(THERE, "Picture")))))
    assert (server.kept, server.rows()) == ([], [])


def test_without_an_evidence_key_nothing_is_kept_of_the_messages(tmp_path: Path) -> None:
    server = Server(World(evidence_key=None), tmp_path)
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE)
    server.report("$picture")
    assert (server.kept, server.rows()) == ([], [])

    # A picture is no secret of anybody's.
    server.media.put(THERE, "Carol", SMALL)
    server.world.api.member(OPEN, CAROL, avatar_url=mxc(THERE, "Carol"))
    report_id = server.report("$picture", user_id=BOB)
    server.world.api.run_looping_call(f"usir_{PURGE_TASK}")
    assert server.rows() == [(report_id, THERE, "Carol")]
    server.resolve(report_id)
    days = int(server.world.module.ctx.tunables.get(REPORT_RETENTION_DAYS))
    server.world.api.advance(days * DAY_MS + 1)
    server.world.api.run_looping_call(f"usir_{PURGE_TASK}")
    assert (server.kept, server.rows()) == ([], [])


def test_the_log_names_no_file(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    server.message("$picture", picture(thumbnail_url=mxc(THERE, "Small")))
    server.media.put(THERE, "Picture", PICTURE)
    with caplog.at_level(logging.DEBUG):
        report_id = server.report("$picture")
    assert (
        f"report {report_id} names 2 files: 1 are here, 1 kept; 0 of resolved reports made room"
        in caplog.text
    )
    assert "Picture" not in caplog.text and THERE not in caplog.text


# ---- For how long ------------------------------------------------------------------------


def test_the_files_go_with_the_content_of_the_report(server: Server) -> None:
    world = server.world
    server.message("$picture", picture())
    server.message("$other", picture(media_id="Other"))
    server.media.put(THERE, "Picture", PICTURE)
    server.media.put(THERE, "Other", SMALL)
    resolved, still_open = server.report("$picture"), server.report("$picture", "$other")
    server.resolve(resolved)
    world.api.run_looping_call(f"usir_{PURGE_TASK}")
    assert len(server.kept) == 3

    world.api.advance(int(world.module.ctx.tunables.get(REPORT_RETENTION_DAYS)) * DAY_MS + 1)
    world.api.run_looping_call(f"usir_{PURGE_TASK}")
    assert server.rows() == [(still_open, THERE, "Other"), (still_open, THERE, "Picture")]
    assert len(server.kept) == 2
    server.media.remove(THERE, "Picture")
    assert server.look(THERE, "Picture", still_open) == (PICTURE, still_open)
    # The file is still there for the other report, and the answer says so.
    assert server.look(THERE, "Picture", resolved) == (PICTURE, still_open)


def test_files_left_over_go_and_only_those(server: Server) -> None:
    """When the server stopped between a row and its file, or in the middle of a copy."""
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE)
    server.report("$picture")
    [kept] = server.kept
    directory = Path(server.media.primary_base_path) / DIRECTORY
    (directory / f"{kept}.part").write_bytes(PICTURE[:9])  # of a report being taken now
    for name in ("0" * 32, "1" * 32 + ".part", "notes.txt", "0" * 31, "2" * 32 + ".png"):
        (directory / name).write_bytes(b"x")
    server.world.api.run_looping_call(f"usir_{PURGE_TASK}")
    ours = [kept, f"{kept}.part"]
    assert server.kept == sorted([*ours, "notes.txt", "0" * 31, "2" * 32 + ".png"])


def test_a_report_that_comes_in_while_leftovers_are_looked_for(server: Server) -> None:
    """Its file has a row by the time the rows are read."""
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE)
    api = server.world.api
    in_thread = api.defer_to_thread

    async def meanwhile(f: Callable[..., Any], *args: Any) -> Any:
        found = await in_thread(f, *args)
        api.defer_to_thread = in_thread  # type: ignore[method-assign]
        server.report("$picture")
        return found

    api.defer_to_thread = meanwhile  # type: ignore[method-assign, assignment]
    api.run_looping_call(f"usir_{PURGE_TASK}")
    assert len(server.kept) == len(server.rows()) == 1


# ---- How much ----------------------------------------------------------------------------


@pytest.fixture
def three(server: Server) -> Server:
    """Three messages with a file of 100 bytes each."""
    for name in ("A", "B", "C"):
        server.message(f"${name}", picture(media_id=name))
        server.media.put(THERE, name, name.encode() * 100)
    return server


def names(server: Server) -> list[str]:
    return [media_id for _, _, media_id in server.rows()]


def test_what_does_not_fit_is_not_kept(three: Server) -> None:
    three.allow(250)
    first = three.report("$A", "$B", "$C")
    assert names(three) == ["A", "B"]
    second = three.report("$C")
    assert names(three) == ["A", "B"]
    assert len(three.kept) == 2
    # Nothing of an open report goes for a new one.
    assert {report_id for report_id, _, _ in three.rows()} == {first}
    assert three.look(THERE, "C", second) == (b"C" * 100, None)


def test_a_small_file_is_kept_when_a_large_one_before_it_does_not_fit(server: Server) -> None:
    server.allow(len(SMALL))
    server.message("$picture", picture(thumbnail_url=mxc(THERE, "Small")))
    server.media.put(THERE, "Picture", PICTURE)
    server.media.put(THERE, "Small", SMALL)
    server.report("$picture")
    assert names(server) == ["Small"]


def test_files_of_resolved_reports_make_room_the_oldest_first(three: Server) -> None:
    three.allow(200)
    a, b = three.report("$A"), three.report("$B")
    three.resolve(b)
    three.world.api.advance(1000)
    three.resolve(a)
    c = three.report("$C")
    assert three.rows() == [(a, THERE, "A"), (c, THERE, "C")]
    assert len(three.kept) == 2
    three.resolve(c)
    again = three.report("$A", "$B")
    assert three.rows() == [(again, THERE, "A"), (again, THERE, "B")]
    assert len(three.kept) == 2


def test_nothing_goes_for_a_file_that_would_not_fit_even_so(three: Server) -> None:
    three.message("$large", picture(media_id="Large"))
    three.media.put(THERE, "Large", b"L" * 150)
    three.allow(200)
    resolved, still_open = three.report("$A"), three.report("$B")
    three.resolve(resolved)
    three.report("$large")
    assert three.rows() == [(resolved, THERE, "A"), (still_open, THERE, "B")]


def test_each_reporter_has_room_of_their_own(three: Server) -> None:
    """Bob's reports are not pushed out by Alice's, resolved or not."""
    three.allow(100)
    of_bob = three.report("$A", user_id=BOB)
    three.resolve(of_bob)
    of_alice = three.report("$B")
    three.report("$C")
    assert three.rows() == [(of_bob, THERE, "A"), (of_alice, THERE, "B")]


def test_with_no_room_at_all_nothing_is_kept(three: Server) -> None:
    before = three.report("$A")
    three.resolve(before)
    three.allow(0)
    three.report("$B")
    assert three.rows() == [(before, THERE, "A")]


def test_two_reports_at_once_cannot_both_take_the_last_room(
    three: Server, monkeypatch: pytest.MonkeyPatch
) -> None:
    three.allow(100)
    kept = three.world.governance.kept
    reports = []
    for event_id in ("$A", "$B"):
        report_id = three.report("$A", user_id=BOB)
        reports.append((event_id, resolve(three.world.governance.reports.store.get(report_id))))
    three.world.api.db.query("DELETE FROM usir_governance_report_files")
    run, database, begun = three.world.api.run_db_interaction, Deferred[None](), []

    async def slow(desc: str, func: Callable[..., Awaitable[Any]], *args: Any) -> Any:
        if desc.endswith("_share_out"):
            begun.append(desc)
            await database
        return await run(desc, func, *args)

    monkeypatch.setattr(three.world.api, "run_db_interaction", slow)
    pending = [
        started(kept.keep(report, [picture(media_id=event_id[1:])])) for event_id, report in reports
    ]
    assert len(begun) == 1
    database.callback(None)
    for done in pending:
        assert resolve(done) is None
    assert names(three) == ["A"]


# ---- Looking at them -----------------------------------------------------------------------


def test_the_file_kept_for_the_report_comes_first(server: Server) -> None:
    """Another server can hand out something else under the same address later."""
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE)
    report_id = server.report("$picture")
    server.media.remove(THERE, "Picture")
    server.media.put(THERE, "Picture", SMALL)
    assert server.look(THERE, "Picture", report_id) == (PICTURE, report_id)
    assert server.look(THERE, "Picture") == (SMALL, None)
    assert server.look(THERE, "Picture", new_report_id()) == (SMALL, None)
    server.world.admin("POST", f"/media/{THERE}/Picture/quarantine")
    assert server.look(THERE, "Picture", report_id) == (PICTURE, report_id)


def test_the_latest_one_kept_comes_when_the_file_is_gone(server: Server) -> None:
    server.message("$picture", picture())
    server.message("$again", picture())
    server.media.put(THERE, "Picture", PICTURE)
    first = server.report("$picture")
    server.media.remove(THERE, "Picture")
    unkept = server.report("$again")
    server.world.api.advance(1000)
    server.media.put(THERE, "Picture", SMALL)
    last = server.report("$again", user_id=BOB)
    server.media.remove(THERE, "Picture")
    assert {report_id for report_id, _, _ in server.rows()} == {first, last}
    # Also with fetch: the other server is asked only for what is not here at all.
    assert server.look(THERE, "Picture", fetch=True) == (SMALL, last)
    assert server.look(THERE, "Picture", unkept) == (SMALL, last)
    assert server.look(THERE, "Picture", first) == (PICTURE, first)


def test_a_kept_file_that_is_missing_on_the_disk(server: Server) -> None:
    """After a restore without the files, say: the answer is as if it was never kept."""
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE)
    report_id = server.report("$picture")
    shutil.rmtree(Path(server.media.primary_base_path) / DIRECTORY)
    assert server.look(THERE, "Picture", report_id) == (PICTURE, None)
    server.media.remove(THERE, "Picture")
    assert server.refused(THERE, "Picture", report_id) == "USIR_GOVERNANCE_MEDIA_NOT_HELD"
    server.world.api.run_looping_call(f"usir_{PURGE_TASK}")


@pytest.mark.parametrize("report_id", [None, 7, "", "r_short", "r_" + "!" * 22])
def test_a_look_that_names_no_report(server: Server, report_id: Any) -> None:
    server.media.put(HERE, "Picture", PICTURE)
    path = f"/media/{HERE}/Picture/view"
    status, answer = server.world.admin("POST", path, {"v": 1, "report_id": report_id})
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    assert "report_id" in answer["error"]
    assert server.world.actions() == []


# ---- Deleting a file -----------------------------------------------------------------------


@pytest.fixture
def own(server: Server) -> Server:
    """Bob sent Alice a picture; both are on this server."""
    server.message("$own", picture(HERE), room_id=DM_BOB, sender=BOB)
    server.media.put(HERE, "Picture", PICTURE)
    server.world.api.add_media("Picture", user_id=BOB)
    return server


def report_bob(server: Server, **extra: Any) -> str:
    return server.submit(report_body(dm(DM_BOB, BOB), room(DM_BOB, "$own"), **extra))


def test_deleting_a_file_takes_the_kept_ones_along(own: Server) -> None:
    reports = [report_bob(own), report_bob(own, comment="again")]
    assert len(own.kept) == 2
    assert own.delete(HERE, "Picture") == (200, None)
    own.media.remove(HERE, "Picture")
    assert (own.kept, own.rows()) == ([], [])
    for report_id in reports:
        assert own.refused(HERE, "Picture", report_id) == "M_NOT_FOUND"
    assert own.delete(HERE, "Picture") == (404, "M_NOT_FOUND")
    assert own.world.actions() == [("ak", "media.delete", mxc(HERE, "Picture"), None)]


def test_a_file_that_only_a_report_still_has_can_be_deleted(own: Server) -> None:
    deleted: list[tuple[str, str]] = []

    async def on_deleted(server_name: str, media_id: str) -> None:
        deleted.append((server_name, media_id))

    own.world.module.ctx.hooks.media_deleted.register("test", on_deleted)
    report_id = report_bob(own)
    own.media.remove(HERE, "Picture")
    del own.world.api.media[(HERE, "Picture")]
    assert own.look(HERE, "Picture", report_id) == (PICTURE, report_id)
    assert own.delete(HERE, "Picture") == (200, None)
    assert (own.kept, own.rows()) == ([], [])
    # Told again: it may not have heard when Synapse's was deleted.
    assert deleted == [(HERE, "Picture")]


def test_what_is_kept_of_another_servers_file_stays(server: Server) -> None:
    server.message("$picture", picture())
    server.media.put(THERE, "Picture", PICTURE)
    report_id = server.report("$picture")
    assert server.delete(THERE, "Picture") == (409, "USIR_GOVERNANCE_NOT_LOCAL")
    assert server.look(THERE, "Picture", report_id) == (PICTURE, report_id)


# ---- Reports that other servers hand over --------------------------------------------------


@pytest.fixture
def pair(tmp_path: Path) -> tuple[Server, Server, Network]:
    hs1, hs2, network, _ = servers()
    return Server(hs1, tmp_path), Server(hs2, tmp_path), network


def inbound(server: Server) -> list[str]:
    status, answer = server.world.admin("GET", "/reports", query={"origin": "inbound"})
    assert status == 200
    return [item["report_id"] for item in answer["items"]]


def test_the_reported_accounts_server_keeps_the_files_too(
    pair: tuple[Server, Server, Network],
) -> None:
    """Carol can delete her message as soon as she guesses that she was reported."""
    hs1, hs2, network = pair
    for server in (hs1, hs2):
        server.message("$dm", picture(), room_id=DM_CAROL)
    hs2.media.put(THERE, "Picture", PICTURE)
    reported = hs1.submit(report_body(dm(DM_CAROL, CAROL), room(DM_CAROL, "$dm")))
    network.settle()
    [report_id] = inbound(hs2)
    hs2.media.remove(THERE, "Picture")
    assert hs2.look(THERE, "Picture", report_id) == (PICTURE, report_id)
    assert hs1.refused(THERE, "Picture", reported) == "USIR_GOVERNANCE_MEDIA_NOT_HELD"


def test_the_reported_accounts_server_keeps_who_it_was_too(
    pair: tuple[Server, Server, Network],
) -> None:
    hs1, hs2, network = pair
    hs2.media.put(THERE, "Carol", SMALL)
    shop = {"displayname": "客服小王", "avatar_url": mxc(THERE, "Carol")}
    hs2.world.api.member(DM_CAROL, CAROL, **shop)
    hs1.submit(report_body(dm(DM_CAROL, CAROL)))
    network.settle()
    [report_id] = inbound(hs2)
    hs2.world.api.member(DM_CAROL, CAROL)
    hs2.media.remove(THERE, "Carol")
    status, answer = hs2.world.admin("GET", f"/reports/{report_id}")
    assert status == 200
    before = {"name": "客服小王", "avatar": mxc(THERE, "Carol")}
    assert answer["report"]["people"] == [{"user_id": CAROL, "before": [before]}]
    assert hs2.look(THERE, "Carol", report_id) == (SMALL, report_id)


def test_the_reports_of_one_server_share_their_room(
    pair: tuple[Server, Server, Network],
) -> None:
    """Whoever reported there: the hand-over does not name them. The reports of this
    server's own users have theirs."""
    hs1, hs2, network = pair
    for name in ("A", "B"):
        for server in (hs1, hs2):
            server.message(f"${name}", picture(media_id=name))
        hs2.media.put(THERE, name, name.encode() * 100)
    hs2.allow(100)
    for name, user_id in (("A", ALICE), ("B", BOB)):
        hs1.report(f"${name}", user_id=user_id)
        network.settle()
    assert len(inbound(hs2)) == 2
    assert names(hs2) == ["A"]
