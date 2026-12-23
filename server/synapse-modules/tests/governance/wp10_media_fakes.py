# SPDX-License-Identifier: AGPL-3.0-only
"""Synapse's media repository with its files on the disk, and a request that keeps the
file it is answered with."""

from __future__ import annotations

import itertools
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from pathlib import Path
from types import SimpleNamespace
from typing import Any, BinaryIO

from synapse.api.errors import NotFoundError
from synapse.media._base import FileInfo, Responder

from usir_synapse.common.testing import FakeRequest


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


class Reading(Responder):
    """An open file. Synapse's own (``FileResponder``) reads it on a thread."""

    def __init__(self, _hs: Any, file: BinaryIO) -> None:
        self.file = file

    async def write_to_consumer(self, consumer: Any) -> None:
        consumer.write(self.file.read())

    def __exit__(self, *_: object) -> None:
        self.file.close()


class MediaStore:
    """What ``governance.files`` uses of Synapse's media repository: the files uploaded
    to ``server_name``, and its copies of other servers' files."""

    def __init__(self, directory: Path, server_name: str) -> None:
        self.primary_base_path = str(directory)
        self.server_name = server_name
        self.store = self.media_storage = self
        self.records: dict[tuple[str, str], SimpleNamespace] = {}
        self._names = itertools.count()

    def put(self, server_name: str, media_id: str, content: bytes) -> Path:
        name = media_id if server_name == self.server_name else f"copy{next(self._names)}"
        self.records[(server_name, media_id)] = SimpleNamespace(
            media_length=len(content), filesystem_id=name, url_cache=None
        )
        path = self.path(server_name, media_id)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        return path

    def path(self, server_name: str, media_id: str) -> Path:
        origin = None if server_name == self.server_name else server_name
        return self._path(FileInfo(origin, self.records[(server_name, media_id)].filesystem_id))

    def remove(self, server_name: str, media_id: str) -> None:
        """As Synapse deletes a file: the one on the disk, then what it knows of it."""
        self.path(server_name, media_id).unlink()
        del self.records[(server_name, media_id)]

    def _path(self, info: FileInfo) -> Path:
        kind = "local_content" if info.server_name is None else f"remote_content/{info.server_name}"
        return Path(self.primary_base_path) / kind / info.file_id

    async def get_local_media(self, media_id: str) -> SimpleNamespace | None:
        return self.records.get((self.server_name, media_id))

    async def get_cached_remote_media(
        self, server_name: str, media_id: str
    ) -> SimpleNamespace | None:
        return self.records.get((server_name, media_id))

    async def fetch_media(self, info: FileInfo) -> Reading | None:
        path = self._path(info)
        return Reading(None, path.open("rb")) if path.exists() else None

    @asynccontextmanager
    async def ensure_media_is_in_local_cache(self, info: FileInfo) -> AsyncIterator[str]:
        path = self._path(info)
        if not path.exists():
            raise NotFoundError()
        yield str(path)
