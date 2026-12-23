# SPDX-License-Identifier: AGPL-3.0-only
"""The bytes of the files Synapse keeps, for the operator to look at (``viewMedia``).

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

from dataclasses import dataclass
from typing import TYPE_CHECKING

from synapse.http.server import finish_request
from synapse.media._base import ConsumerRequestedStopError, FileInfo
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

    async def open(self, server_name: str, media_id: str) -> StoredFile | None:
        """The file as this server keeps it, quarantined or not; None when it keeps none,
        or only the address of an upload that never arrived."""
        repository = self._repository
        if server_name == self._api.server_name:
            own = await repository.store.get_local_media(media_id)
            if own is None or own.media_length is None:
                return None
            length = own.media_length
            info = FileInfo(None, media_id, url_cache=bool(own.url_cache))
        else:
            copy = await repository.store.get_cached_remote_media(server_name, media_id)
            if copy is None:
                return None
            length = copy.media_length
            info = FileInfo(server_name, copy.filesystem_id)
        responder = await repository.media_storage.fetch_media(info)
        return None if responder is None else StoredFile(responder, length)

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


async def send(request: SynapseRequest, file: StoredFile) -> None:
    """Answer the request with the file, to the end."""
    if request._disconnected:  # while another server was asked for the file
        return
    request.setResponseCode(200)
    for name, value in HEADERS.items():
        request.setHeader(name, value)
    request.setHeader(b"Content-Length", b"%d" % file.length)
    try:
        await file.responder.write_to_consumer(request)
    except ConsumerRequestedStopError:  # the browser went away
        if request.producer is not None:
            request.unregisterProducer()
    finish_request(request)
