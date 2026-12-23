# SPDX-License-Identifier: AGPL-3.0-only
"""The bytes of the files Synapse keeps, for the operator to look at (``viewMedia``) and
for the reports to keep (``kept``).

Synapse's client API refuses quarantined files and its admin API only says what a file
is, so the bytes come from its media repository: a file uploaded here, or this server's
copy of another server's. ``fetch`` has Synapse get such a copy from the file's server,
as it does when a user here opens the message.

What is in a file was its sender's choice, and an encrypted one is kept as it was sent.
So ``send`` says nothing about it (``application/octet-stream``, an attachment, no
sniffing) and lets no cache keep it. When reading breaks off, the error goes on to
Synapse, which then closes the connection, and nobody takes a part for the whole.

Not part of the module API: pinned together with Synapse (requirements-dev.txt).
"""

from __future__ import annotations

import contextlib
import os
import shutil
from dataclasses import dataclass
from typing import TYPE_CHECKING

from synapse.http.server import finish_request
from synapse.media._base import ConsumerRequestedStopError, FileInfo
from synapse.media.media_storage import FileResponder
from synapse.module_api.errors import Codes, SynapseError

if TYPE_CHECKING:
    from synapse.http.site import SynapseRequest
    from synapse.media._base import Responder
    from synapse.media.media_repository import MediaRepository
    from synapse.module_api import ModuleApi

#: How long the other server may wait for an upload that has not arrived there yet.
FETCH_TIMEOUT_MS = 20_000
#: Synapse limits how much of other servers' files a caller's address may have fetched
#: (``remote_media_download_per_second``). The operators share one allowance instead.
FETCHER = "usir_governance"

#: Ends the name of a copy that is still being written.
PART = ".part"
#: Of a file that was kept for a report: which report.
KEPT_FOR = b"Usir-Kept-For-Report"
HEADERS = {
    b"Content-Type": b"application/octet-stream",
    b"Content-Disposition": b"attachment",
    b"Content-Security-Policy": b"sandbox; default-src 'none'",
    b"X-Content-Type-Options": b"nosniff",
    b"Cross-Origin-Resource-Policy": b"same-origin",
    b"Cache-Control": b"no-store",
}


@dataclass(frozen=True)
class StoredFile:
    #: Holds the file open: to be used as a context manager.
    responder: Responder
    length: int


class Files:
    def __init__(self, api: ModuleApi) -> None:
        self._api = api

    @property
    def _repository(self) -> MediaRepository:
        return self._api._hs.get_media_repository()

    @property
    def base_path(self) -> str:
        """The directory of Synapse's media store (``media_store_path``)."""
        return self._repository.primary_base_path

    async def _find(self, server_name: str, media_id: str) -> tuple[FileInfo, int] | None:
        """Where the media store has the file, and its length; None when this server
        keeps none, or only the address of an upload that never arrived."""
        store = self._repository.store
        if server_name == self._api.server_name:
            own = await store.get_local_media(media_id)
            if own is None or own.media_length is None:
                return None
            return FileInfo(None, media_id, url_cache=bool(own.url_cache)), own.media_length
        copy = await store.get_cached_remote_media(server_name, media_id)
        if copy is None:
            return None
        return FileInfo(server_name, copy.filesystem_id), copy.media_length

    async def length(self, server_name: str, media_id: str) -> int | None:
        """The length of the file as this server keeps it; None when it keeps none."""
        found = await self._find(server_name, media_id)
        return None if found is None else found[1]

    async def open(self, server_name: str, media_id: str) -> StoredFile | None:
        """The file as this server keeps it, quarantined or not; None when it keeps none."""
        found = await self._find(server_name, media_id)
        if found is None:
            return None
        info, length = found
        responder = await self._repository.media_storage.fetch_media(info)
        return None if responder is None else StoredFile(responder, length)

    def open_at(self, path: str) -> StoredFile | None:
        """A file that lies elsewhere on the disk (``kept``); None when there is none."""
        try:
            file = open(path, "rb")  # noqa: SIM115 - the responder closes it
        except FileNotFoundError:
            return None
        return StoredFile(FileResponder(self._api._hs, file), os.fstat(file.fileno()).st_size)

    async def put_at(self, server_name: str, media_id: str, path: str) -> None:
        """Have the file at ``path`` too: as a second name of the same file (a hard link),
        or as a copy where the file system has none. Synapse writes a file once and
        deletes it by its name, so the one at ``path`` stays as it is. OSError or
        SynapseError when it cannot be done; then nothing is at ``path``."""
        found = await self._find(server_name, media_id)
        if found is None:
            raise FileNotFoundError("the file is gone")
        storage = self._repository.media_storage
        async with storage.ensure_media_is_in_local_cache(found[0]) as source:
            await self._api.defer_to_thread(_link_or_copy, source, path)

    async def fetch(self, server_name: str, media_id: str) -> None:
        """Get a copy from the file's server; raises when there is none to be had. What
        that server answers in words stays out of the error."""
        try:
            await self._repository.get_remote_media_info(
                server_name,
                media_id,
                FETCH_TIMEOUT_MS,
                FETCHER,
                use_federation=True,
                allow_authenticated=True,
            )
        except SynapseError as e:
            if e.code == 429:  # the allowance above, never the other server's answer
                raise
            if e.code == 404:
                message, code = "the file's server has no such file", Codes.NOT_FOUND
                raise SynapseError(404, message, code) from None
            if e.errcode == Codes.TOO_LARGE:
                message, code = "the file is larger than this server takes", Codes.TOO_LARGE
            else:
                message, code = "the file's server did not hand out the file", Codes.UNKNOWN
            raise SynapseError(502, message, code) from None


def _link_or_copy(source: str, path: str) -> None:
    os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
    try:
        os.link(source, path)
    except FileNotFoundError:  # deleted meanwhile
        raise
    except OSError:  # another file system, or one without links
        part = path + PART
        try:
            shutil.copyfile(source, part)
            os.replace(part, path)
        except OSError:
            with contextlib.suppress(FileNotFoundError):
                os.unlink(part)
            raise


async def send(request: SynapseRequest, file: StoredFile, kept_for: str | None = None) -> None:
    """Answer the request with the file, to the end; ``kept_for`` is the report it was
    kept for, if it was."""
    if request._disconnected:  # while another server was asked for the file
        return
    request.setResponseCode(200)
    for name, value in HEADERS.items():
        request.setHeader(name, value)
    if kept_for is not None:
        request.setHeader(KEPT_FOR, kept_for.encode("ascii"))
    request.setHeader(b"Content-Length", b"%d" % file.length)
    try:
        await file.responder.write_to_consumer(request)
    except ConsumerRequestedStopError:  # the browser went away
        if request.producer is not None:
            request.unregisterProducer()
    finish_request(request)
