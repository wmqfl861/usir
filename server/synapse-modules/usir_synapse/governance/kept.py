# SPDX-License-Identifier: AGPL-3.0-only
"""The files of reported messages, and the pictures of those in a report, kept for as long
as the content of the report (R10-05).

A file does not stay on a server for long: one sent in a private chat is deleted after
some days, and any file as soon as its message is, which its sender can do at any time. So
is a picture once its account or community has another one (``people``). So when this server
takes a report, it keeps the files that the checked messages name and then the pictures, as
far as it holds them at that moment. It asks no other server for one it does not hold:
the reported account's server would see from that that somebody reported the message.

How: as a second name of the same file, in a directory of the module's own under
Synapse's media store (``files.Files.put_at``). So it takes up room only once Synapse has
deleted its own, and nothing serves it but ``viewMedia``: what is deleted is gone for
every user. Synapse's quarantine is no way to do this. It goes by the hash of the
content, so a reported message with the picture of some community in it would take that
picture from everyone. An encrypted file stays encrypted, with its key in the content of
the report, which is sealed with the evidence key; one from an unencrypted channel lies
here as it lay in the media store.

How long: until the content of the report is deleted, ``governance.report_retention_days``
after it was resolved, or the operator deletes the file (``deleteMedia``). A report that
keeps no content, on a server without an evidence key, keeps none of the files that the
messages name.

How much: ``governance.report_files_bytes`` for each account that reports, and for each
server that hands reports over. When a new report needs more, the files of resolved
reports of the same account or server go, first those resolved the longest ago; a file
that still does not fit is not kept. So nobody can fill the disk with reports, and nobody
can push out by reports what others reported.

``usir_governance_report_files`` says which file is whose. A row is there before its file
and goes before it, so a file without a row is left over, and ``tidy`` deletes it.
"""

from __future__ import annotations

import contextlib
import logging
import os
import re
import secrets
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from synapse.module_api.errors import SynapseError
from twisted.internet.defer import DeferredLock

from usir_synapse.governance.files import PART
from usir_synapse.governance.media import MEDIA_ID_RE, MEDIA_SERVER_NAME_RE
from usir_synapse.governance.turns import turn

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

    from usir_synapse.common.tunables import Tunables
    from usir_synapse.governance.files import Files, StoredFile
    from usir_synapse.governance.reports import Report

logger = logging.getLogger(__name__)

REPORT_FILES_BYTES = "governance.report_files_bytes"
#: Under Synapse's media store, beside Synapse's own directories.
DIRECTORY = "usir_reports"
FILE_ID_BYTES = 16
FILE_NAME_RE = re.compile(rf"([0-9a-f]{{{2 * FILE_ID_BYTES}}})({re.escape(PART)})?")

#: A file as a message names it: its server's name and its media ID.
Media = tuple[str, str]
MXC_RE = re.compile(r"mxc://([^/]{1,255})/([^/]+)")


def define_tunables(tunables: Tunables) -> None:
    tunables.define(
        REPORT_FILES_BYTES,
        1024**3,
        doc="为举报留下的文件，每个举报人、每台转来举报的服务器一共能占的字节数，0 表示不留",
        minimum=0,
        maximum=2**53 - 1,
    )


def parse_mxc(uri: object) -> Media | None:
    match = MXC_RE.fullmatch(uri) if isinstance(uri, str) else None
    if match is None:
        return None
    server_name, media_id = match.groups()
    if MEDIA_SERVER_NAME_RE.fullmatch(server_name) and MEDIA_ID_RE.fullmatch(media_id):
        return server_name, media_id
    return None


def _object(value: object) -> Mapping[str, Any]:
    return value if isinstance(value, Mapping) else {}


def files_named(content: Mapping[str, Any]) -> list[Media]:
    """The files a message names, the ones an edit puts in their place too: in every
    place where the backend's page looks for them (web/admin/src/files.ts). Both are
    tested with contracts/testvectors/report/attachments.json."""
    found: dict[Media, None] = {}
    for message in (content, _object(content.get("m.new_content"))):
        info = _object(message.get("info"))
        for source in (
            message.get("file"),
            message.get("url"),
            message.get("avatar_url"),
            info.get("thumbnail_file"),
            info.get("thumbnail_url"),
        ):
            media = parse_mxc(source.get("url") if isinstance(source, Mapping) else source)
            if media is not None:
                found[media] = None
    return list(found)


@dataclass(frozen=True)
class KeptFile:
    """One row of ``usir_governance_report_files``."""

    report_id: str
    server_name: str
    media_id: str
    file_id: str
    size: int


class KeptFiles:
    def __init__(self, api: ModuleApi, files: Files, tunables: Tunables) -> None:
        self._api = api
        self._files = files
        self._tunables = tunables
        #: Reports share out the room one at a time (this process is the only one), so
        #: that two at once cannot both take the last of it.
        self._sharing_out = DeferredLock()

    def _path(self, name: str) -> str:
        return os.path.join(self._files.base_path, DIRECTORY, name)

    async def keep(self, report: Report, contents: Iterable[Mapping[str, Any]]) -> None:
        """Keeps the files that the contents of the report's messages name."""
        named = dict.fromkeys(media for content in contents for media in files_named(content))
        if not named:
            return
        held = []
        for server_name, media_id in named:
            size = await self._files.length(server_name, media_id)
            if size is not None:
                file_id = secrets.token_hex(FILE_ID_BYTES)
                held.append(KeptFile(report.report_id, server_name, media_id, file_id, size))
        limit = int(self._tunables.get(REPORT_FILES_BYTES))
        async with turn(self._sharing_out):
            fitting, gone = await self._api.run_db_interaction(
                "usir_governance_report_files_share_out", _share_out_txn, report, held, limit
            )
        await self._unlink(gone)
        failed = [file.file_id for file in fitting if not await self._put(file)]
        if failed:
            await self._api.run_db_interaction(
                "usir_governance_report_files_forget", _forget_txn, failed
            )
        logger.info(
            "report %s names %d files: %d are here, %d kept; %d of resolved reports made room",
            report.report_id,
            len(named),
            len(held),
            len(fitting) - len(failed),
            len(gone),
        )

    async def _put(self, file: KeptFile) -> bool:
        try:
            await self._files.put_at(file.server_name, file.media_id, self._path(file.file_id))
        except (OSError, SynapseError) as e:
            logger.warning("could not keep a file of report %s (%s)", file.report_id, _why(e))
            return False
        return True

    async def open(
        self, server_name: str, media_id: str, report_id: str | None = None
    ) -> tuple[StoredFile, str] | None:
        """The file as it was kept for the report, or without one for the latest report it
        was kept for; and that report. None when it was not kept."""
        for kept_for, file_id in await self._api.run_db_interaction(
            "usir_governance_report_files_find", _find_txn, server_name, media_id, report_id
        ):
            file = self._files.open_at(self._path(file_id))
            if file is not None:
                return file, kept_for
        return None

    async def has(self, server_name: str, media_id: str) -> bool:
        """Whether ``delete`` would find the file."""
        return await self._api.run_db_interaction(
            "usir_governance_report_files_has", _has_txn, server_name, media_id
        )

    async def delete(self, server_name: str, media_id: str) -> int:
        """Deletes the file from every report that keeps it; how many did."""
        file_ids = await self._api.run_db_interaction(
            "usir_governance_report_files_delete", _delete_txn, server_name, media_id
        )
        await self._unlink(file_ids)
        return len(file_ids)

    async def tidy(self) -> None:
        """Deletes the files of reports whose content is gone, and those left over: when
        the server stopped between a row and its file. What lies there is read first, so
        that a file whose report comes in meanwhile is not taken for one of them."""
        names = await self._api.defer_to_thread(_names_in, self._path(""))
        kept = await self._api.run_db_interaction("usir_governance_report_files_tidy", _tidy_txn)
        await self._unlink(name for name, file_id in names if file_id not in kept)

    async def _unlink(self, names: Iterable[str]) -> None:
        paths = [self._path(name) for name in names]
        if paths:
            await self._api.defer_to_thread(_unlink_all, paths)


def _why(error: Exception) -> str:
    """What went wrong, without the file's name, which the message of an OSError has."""
    return (error.strerror if isinstance(error, OSError) else None) or type(error).__name__


def _names_in(directory: str) -> list[tuple[str, str]]:
    """The files of this module there, each with its ID."""
    try:
        names = os.listdir(directory)
    except FileNotFoundError:  # no report had a file yet
        return []
    matches = (FILE_NAME_RE.fullmatch(name) for name in names)
    return [(match[0], match[1]) for match in matches if match is not None]


def _unlink_all(paths: Sequence[str]) -> None:
    for path in paths:
        with contextlib.suppress(FileNotFoundError):
            os.unlink(path)


#: The files of the same source: of the reporter's reports, or for a report that another
#: server handed over, which names no reporter, of that server's.
_OF_REPORTER = "r.reporter = ?"
_OF_SERVER = "r.reporter IS NULL AND r.from_server = ?"
_FILES_AND_REPORTS = (
    " FROM usir_governance_report_files AS f"
    " JOIN usir_governance_reports AS r ON r.report_id = f.report_id"
)


def _share_out_txn(
    txn: Any, report: Report, held: Sequence[KeptFile], limit: int
) -> tuple[list[KeptFile], list[str]]:
    """The files there is room for, with their rows written, and the IDs of the files of
    resolved reports whose rows went for them."""
    if report.reporter is not None:
        of_source, source = _OF_REPORTER, report.reporter
    else:
        of_source, source = _OF_SERVER, report.from_server
    of_source = f"{_FILES_AND_REPORTS} WHERE {of_source}"
    txn.execute(f"SELECT COALESCE(SUM(f.size), 0){of_source}", (source,))
    room = limit - int(txn.fetchone()[0])
    resolved: list[tuple[str, int]] = []
    if sum(file.size for file in held) > room:
        txn.execute(
            f"SELECT f.file_id, f.size{of_source} AND r.resolved_ts IS NOT NULL"
            " ORDER BY r.resolved_ts DESC, f.file_id",
            (source,),
        )
        resolved = [(str(file_id), int(size)) for file_id, size in txn.fetchall()]
    could_go = sum(size for _, size in resolved)
    fitting: list[KeptFile] = []
    gone: list[str] = []
    for file in held:
        if file.size > room + could_go:
            continue
        while file.size > room:
            file_id, size = resolved.pop()  # resolved the longest ago
            gone.append(file_id)
            room += size
            could_go -= size
        room -= file.size
        fitting.append(file)
    _forget_txn(txn, gone)
    if fitting:
        txn.executemany(
            "INSERT INTO usir_governance_report_files"
            " (report_id, server_name, media_id, file_id, size) VALUES (?, ?, ?, ?, ?)",
            [(f.report_id, f.server_name, f.media_id, f.file_id, f.size) for f in fitting],
        )
    return fitting, gone


def _forget_txn(txn: Any, file_ids: Sequence[str]) -> None:
    if file_ids:
        txn.executemany(
            "DELETE FROM usir_governance_report_files WHERE file_id = ?",
            [(file_id,) for file_id in file_ids],
        )


def _find_txn(
    txn: Any, server_name: str, media_id: str, report_id: str | None
) -> list[tuple[str, str]]:
    sql = (
        f"SELECT f.report_id, f.file_id{_FILES_AND_REPORTS}"
        " WHERE f.server_name = ? AND f.media_id = ?"
    )
    args = [server_name, media_id]
    if report_id is not None:
        sql += " AND f.report_id = ?"
        args.append(report_id)
    txn.execute(sql + " ORDER BY r.received_ts DESC, f.report_id", args)
    return [(str(kept_for), str(file_id)) for kept_for, file_id in txn.fetchall()]


_OF_MEDIA = " FROM usir_governance_report_files WHERE server_name = ? AND media_id = ?"


def _has_txn(txn: Any, server_name: str, media_id: str) -> bool:
    txn.execute(f"SELECT COUNT(*){_OF_MEDIA}", (server_name, media_id))
    return bool(txn.fetchone()[0])


def _delete_txn(txn: Any, server_name: str, media_id: str) -> list[str]:
    txn.execute(f"SELECT file_id{_OF_MEDIA}", (server_name, media_id))
    file_ids = [str(file_id) for (file_id,) in txn.fetchall()]
    txn.execute(f"DELETE{_OF_MEDIA}", (server_name, media_id))
    return file_ids


def _tidy_txn(txn: Any) -> set[str]:
    """Forgets the files of reports whose content was deleted; the IDs of those that stay."""
    txn.execute(
        "DELETE FROM usir_governance_report_files WHERE report_id NOT IN"
        " (SELECT report_id FROM usir_governance_reports WHERE NOT forgotten)"
    )
    txn.execute("SELECT file_id FROM usir_governance_report_files")
    return {str(file_id) for (file_id,) in txn.fetchall()}
