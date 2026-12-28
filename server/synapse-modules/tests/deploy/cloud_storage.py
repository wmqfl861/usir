# SPDX-License-Identifier: AGPL-3.0-only
"""A stand-in for cloud storage: one bucket behind the part of the S3 protocol that
server/deploy/copy_backup.py speaks. Like the real ones it believes a request only when its
signature fits what has arrived, and says no with an XML that names the reason.

For the tests, and by itself for tests/e2e/wp1/two_servers.sh, where a proxy in front of it
has the certificate, and the objects are the files of a directory:

    python cloud_storage.py PORT BUCKET KEY_ID KEY DIRECTORY
"""

from __future__ import annotations

import base64
import hashlib
import importlib.util
import itertools
import re
import sys
import threading
from collections.abc import Iterator, Mapping, MutableMapping
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import ModuleType
from typing import Any, cast
from urllib.parse import parse_qsl, unquote
from xml.sax.saxutils import escape

COPY_BACKUP = Path(__file__).resolve().parents[3] / "deploy" / "copy_backup.py"
PART = re.compile("<PartNumber>([0-9]+)</PartNumber><ETag>([^<]*)</ETag>")


def program(path: Path = COPY_BACKUP) -> ModuleType:
    spec = importlib.util.spec_from_file_location("usir_copy_backup", path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Refusal(Exception):
    def __init__(self, status: int, code: str, more: str = "") -> None:
        super().__init__(code)
        self.status, self.code, self.more = status, code, more


class Files(MutableMapping[str, bytes]):
    def __init__(self, directory: Path) -> None:
        self.directory = directory

    def __getitem__(self, name: str) -> bytes:
        try:
            return (self.directory / name).read_bytes()
        except FileNotFoundError:
            raise KeyError(name) from None

    def __setitem__(self, name: str, data: bytes) -> None:
        (self.directory / name).write_bytes(data)

    def __delitem__(self, name: str) -> None:
        (self.directory / name).unlink()

    def __iter__(self) -> Iterator[str]:
        return (file.name for file in self.directory.iterdir())

    def __len__(self) -> int:
        return sum(1 for _ in self)


class CloudStorage(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port: int, bucket: str, key_id: str, key: str) -> None:
        super().__init__(("", port), Bucket)
        self.bucket, self.key_id, self.key = bucket, key_id, key
        self.region = "us-east-1"
        self.signed = program().signed
        self.objects: MutableMapping[str, bytes] = {}
        #: The parts of what is not complete yet, by the number of the upload.
        self.uploads: dict[str, tuple[str, dict[int, bytes]]] = {}
        self.numbers = itertools.count(1)
        #: Every request that was believed: the method, the object and the query.
        self.asked: list[tuple[str, str, dict[str, str]]] = []
        #: What it answers whoever wants to delete, if that is not possible there.
        self.locked: tuple[int, str] | None = None
        self.page = 1000
        #: What the next requests are answered instead; None: nothing, and the line is cut.
        self.instead: list[tuple[int, bytes] | None] = []

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.server_port}/{self.bucket}"

    def start(self) -> CloudStorage:
        threading.Thread(target=self.serve_forever, daemon=True).start()
        return self


class Bucket(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    @property
    def storage(self) -> CloudStorage:
        return cast(CloudStorage, self.server)

    def log_message(self, format: str, *args: Any) -> None:
        pass

    def _serve(self) -> None:
        storage = self.storage
        body = self.rfile.read(int(self.headers.get("content-length") or 0))
        if storage.instead:
            instead = storage.instead.pop(0)
            if instead is None:
                self.close_connection = True
            else:
                self._answer(*instead)
            return
        path, _, text = self.path.partition("?")
        query = dict(parse_qsl(text, keep_blank_values=True))
        try:
            self._believe(path, text, body)
            bucket, _, name = unquote(path).lstrip("/").partition("/")
            if bucket != storage.bucket:
                raise Refusal(404, "NoSuchBucket")
            storage.asked.append((self.command, name, query))
            self._answer(200, *self._do(name, query, body))
        except Refusal as e:
            answer = f"<Error><Code>{e.code}</Code><Message>no</Message>{e.more}</Error>"
            self._answer(e.status, answer.encode())

    do_GET = do_PUT = do_POST = do_DELETE = _serve

    def _answer(
        self, status: int, data: bytes = b"", headers: Mapping[str, str] | None = None
    ) -> None:
        self.send_response(status)
        for name, value in (headers or {}).items():
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _believe(self, path: str, query: str, body: bytes) -> None:
        storage = self.storage
        credential, listed, _ = (
            part.partition("=")[2]
            for part in self.headers["authorization"].partition(" ")[2].split(",")
        )
        key_id, day, region = credential.split("/")[:3]
        if key_id != storage.key_id:
            raise Refusal(403, "InvalidAccessKeyId")
        if region != storage.region:
            more = f"<Region>{storage.region}</Region>"
            raise Refusal(400, "AuthorizationHeaderMalformed", more)
        if not {"host", "x-amz-date", "x-amz-content-sha256"} <= set(listed.split(";")):
            raise Refusal(403, "AccessDenied")
        headers = {name: self.headers[name] for name in listed.split(";")}
        wanted = storage.signed(self.command, path, query, headers, region, key_id, storage.key)
        if wanted["authorization"] != self.headers["authorization"] or not headers[
            "x-amz-date"
        ].startswith(day):
            raise Refusal(403, "SignatureDoesNotMatch")
        if headers["x-amz-content-sha256"] != hashlib.sha256(body).hexdigest():
            raise Refusal(400, "XAmzContentSHA256Mismatch")
        md5 = base64.b64encode(hashlib.md5(body, usedforsecurity=False).digest()).decode()
        if body and headers.get("content-md5") != md5:
            raise Refusal(400, "InvalidRequest")  # as from a bucket whose objects are locked

    def _do(self, name: str, query: dict[str, str], body: bytes) -> tuple[bytes, dict[str, str]]:
        storage, method = self.storage, self.command
        if method == "GET" and not name:
            return (self._uploads(query) if "uploads" in query else self._list(query)), {}
        if method == "PUT" and "uploadId" not in query:
            if storage.locked and name in storage.objects:
                raise Refusal(*storage.locked)
            storage.objects[name] = body
            return b"", {}
        if method == "DELETE" and "uploadId" not in query:
            if storage.locked:
                raise Refusal(*storage.locked)
            storage.objects.pop(name, None)
            return b"", {}
        if method == "POST" and "uploads" in query:
            number = f"upload/{next(storage.numbers)}+="
            storage.uploads[number] = (name, {})
            return f"<Result><UploadId>{number}</UploadId></Result>".encode(), {}
        if storage.uploads.get(query.get("uploadId", ""), ("",))[0] != name:
            raise Refusal(404, "NoSuchUpload")
        _, parts = storage.uploads[query["uploadId"]]
        if method == "PUT":
            parts[int(query["partNumber"])] = body
            return b"", {"ETag": self._tag(body)}
        if method == "POST":
            wanted = [(int(number), tag) for number, tag in PART.findall(body.decode())]
            if wanted != [(number, self._tag(parts[number])) for number in sorted(parts)]:
                raise Refusal(400, "InvalidPart")
            storage.objects[name] = b"".join(parts[number] for number, _ in wanted)
        del storage.uploads[query["uploadId"]]
        return b"<Result/>", {}

    @staticmethod
    def _tag(data: bytes) -> str:
        return f'"{hashlib.md5(data, usedforsecurity=False).hexdigest()}"'

    def _uploads(self, query: dict[str, str]) -> bytes:
        found = "".join(
            f"<Upload><Key>{escape(name)}</Key><UploadId>{number}</UploadId></Upload>"
            for number, (name, _) in self.storage.uploads.items()
            if name.startswith(query["prefix"])
        )
        return f"<Result>{found}</Result>".encode()

    def _list(self, query: dict[str, str]) -> bytes:
        """In pages, and with the namespace that Amazon gives its answers."""
        objects = self.storage.objects
        names = sorted(name for name in objects if name.startswith(query["prefix"]))
        start = int(query.get("continuation-token") or 0)
        end = start + self.storage.page
        found = "".join(
            f"<Contents><Key>{escape(name)}</Key><Size>{len(objects[name])}</Size></Contents>"
            for name in names[start:end]
        )
        more = str(end < len(names)).lower()
        token = f"<NextContinuationToken>{end}</NextContinuationToken>" if end < len(names) else ""
        return (
            '<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">'
            f"<IsTruncated>{more}</IsTruncated>{token}{found}</ListBucketResult>"
        ).encode()


if __name__ == "__main__":
    server = CloudStorage(int(sys.argv[1]), *sys.argv[2:5])
    server.objects = Files(Path(sys.argv[5]))
    server.serve_forever()
