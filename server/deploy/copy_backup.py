# SPDX-License-Identifier: AGPL-3.0-only
"""Copies of the backups away from the machine: in cloud storage (install.sh --backup-copy-url).

    copy_backup.py send    store the newest backups that are not there yet, then remove what is
                           there beyond them
    copy_backup.py check   write a small object, find it and remove it again

The storage is a bucket at any provider that speaks Amazon's S3 protocol, which most do.
bin/backup runs this in Synapse's image, which every server has: with Python and the root
certificates in there, nothing else has to be installed for it, and kept up to date. All that
the container sees of the server is the directory of the backups, which are encrypted, and the
key of the storage. It takes from the environment:

    USIR_COPY_URL      the bucket's address, https://<bucket>.<host> or https://<host>/<bucket>
    USIR_COPY_REGION   the region to sign for; empty: the one in the address
    USIR_COPY_KEY_ID   the ID of the key; SECRET holds the key itself
    USIR_COPY_DOMAIN   the server's name, which the names of its backups have in them
    USIR_COPY_KEEP     how many stay there

What it says is for the operator. Exit status 0 when all of it worked.
"""

from __future__ import annotations

import base64
import contextlib
import datetime
import functools
import hashlib
import hmac
import http.client
import io
import os
import re
import secrets
import signal
import ssl
import sys
import time
import xml.etree.ElementTree as ET
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import BinaryIO
from urllib.parse import quote, urlsplit
from xml.sax.saxutils import escape

BACKUPS = Path("/backups")
SECRET = Path("/run/usir/backup_copy_secret")

MB = 1024 * 1024
#: What is larger goes there in parts, each of which is tried again by itself. The parts of a
#: file have to be of one size at some providers, and nobody takes more than 10,000.
PART = 64 * MB
MOST_PARTS = 9_000
SMALL = 8 * MB
#: What did not work is tried again after 1, 4, 16 and 64 seconds. ``check``, for which
#: somebody waits, tries once more, and does not wait for as long.
TRIES = 5
TIMEOUT_S = 120.0
TRIES_CHECK = 2
TIMEOUT_CHECK_S = 20.0
MOST_ANSWER = 8 * MB
#: Answers that say no today and yes in a minute, besides those of 500 and more.
AGAIN = {"RequestTimeout", "SlowDown", "TooManyRequests"}

#: Where the providers have the region in their addresses. Amazon answers with the right one
#: when it was wrong; Cloudflare takes any name for its only one.
REGIONS = (
    re.compile(
        r"(?:^|\.)(?:tos-)?s3[.-](?:dualstack\.)?(?!dualstack\.|oss-)"
        r"([a-z0-9-]+)\.[a-z0-9-]+\.[a-z]"
    ),
    re.compile(r"(?:^|\.)(?:cos|obs)\.([a-z0-9-]+)\.my(?:qcloud|huaweicloud)\.com$"),
    re.compile(r"(?:^|\.)oss-([a-z0-9-]+?)(?:-internal)?\.aliyuncs\.com$"),
    re.compile(r"(?:^|\.)([a-z0-9-]+)\.(?:digitaloceanspaces|your-objectstorage)\.com$"),
)
REGION = re.compile(r"[A-Za-z0-9-]{1,64}")

#: What the storage's own words for it mean, for the operator.
MEANINGS = {
    "InvalidAccessKeyId": "没有这个密钥 ID（--backup-copy-key-id）",
    "Unauthorized": "密钥不对（--backup-copy-key-id、--backup-copy-secret-file）",
    "SignatureDoesNotMatch": "密钥和它的 ID 对不上（--backup-copy-secret-file），或者区域不对"
    "（--backup-copy-region）",
    "AccessDenied": "密钥不对，或者不够：它至少要能在这个桶里列出和写入",
    "NoSuchBucket": "那里没有这个桶（--backup-copy-url）",
    "PermanentRedirect": "桶在另一个区域，地址不对（--backup-copy-url）",
    "PublicEndpointForbidden": "阿里云不让新的账号从公网用这个地址：换成内网的，"
    "或者绑定在桶上的自己的域名（--backup-copy-url）",
    "UserDisable": "云存储的账号停用了，比如欠费",
    "RequestTimeTooSkewed": "这台机器的时间不准：timedatectl 看得到",
    "AuthorizationHeaderMalformed": "区域不对（--backup-copy-region）",
}
NOT_S3 = "它的回答不是 S3 接口的：看看 --backup-copy-url 是不是桶在 S3 接口上的地址"
NOT_REMOVED = "云存储不让删除，要在那边设成自动删除（只锁定几天的不用管）"


class StorageError(Exception):
    """What went wrong, for the operator. ``code``: the storage's word for it, if it had one."""

    def __init__(self, text: str, code: str = "", again: bool = False) -> None:
        super().__init__(text)
        self.code = code
        self.again = again


class Piece:
    """``size`` bytes of a file from ``start`` on. They are read twice: for the hashes that go
    along, and to be sent."""

    def __init__(self, file: BinaryIO, start: int, size: int) -> None:
        self._file, self._start, self.size = file, start, size
        self._left = 0

    def rewind(self) -> None:
        self._file.seek(self._start)
        self._left = self.size

    def read(self, most: int = -1) -> bytes:
        data = self._file.read(self._left if most < 0 else min(most, self._left))
        self._left -= len(data)
        return data

    def hashes(self) -> dict[str, str]:
        """As headers. The signature wants the first; a bucket whose objects are locked against
        deletion takes nothing without the second."""
        self.rewind()
        sha256, md5 = hashlib.sha256(), hashlib.md5(usedforsecurity=False)
        while data := self.read(MB):
            sha256.update(data)
            md5.update(data)
        found = {"x-amz-content-sha256": sha256.hexdigest()}
        if self.size:
            found["content-md5"] = base64.b64encode(md5.digest()).decode()
        return found


def encoded(text: str, safe: str = "") -> str:
    return quote(text, safe=f"-._~{safe}")


def signed(
    method: str,
    path: str,
    query: str,
    headers: Mapping[str, str],
    region: str,
    key_id: str,
    key: str,
) -> dict[str, str]:
    """``headers``, whose names are in lower case, with the signature of the request: Amazon's
    Signature Version 4. ``path`` and ``query`` are encoded, and the query is in order."""
    names = sorted(headers)
    listed = ";".join(names)
    request = "\n".join(
        [
            method,
            path,
            query,
            *(f"{name}:{headers[name].strip()}" for name in names),
            "",
            listed,
            headers["x-amz-content-sha256"],
        ]
    )
    stamp = headers["x-amz-date"]
    scope = f"{stamp[:8]}/{region}/s3/aws4_request"
    digest = hashlib.sha256(request.encode()).hexdigest()
    signing = f"AWS4{key}".encode()
    for part in scope.split("/"):
        signing = hmac.digest(signing, part.encode(), "sha256")
    signature = hmac.new(
        signing, f"AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{digest}".encode(), "sha256"
    ).hexdigest()
    return {
        **headers,
        "authorization": f"AWS4-HMAC-SHA256 Credential={key_id}/{scope}"
        f",SignedHeaders={listed},Signature={signature}",
    }


def region_in(host: str) -> str:
    """The region that the address of a bucket names. The answer to a wrong one names it."""
    for pattern in REGIONS:
        if found := pattern.search(host):
            return found[1]
    return "us-east-1"


def read_xml(data: bytes) -> ET.Element:
    """An answer, without the namespace that some providers give its elements."""
    try:
        root = ET.fromstring(data)  # expat itself stops one that grows out of proportion
    except ET.ParseError:
        raise StorageError(NOT_S3) from None
    for element in root.iter():
        element.tag = element.tag.rpartition("}")[2]
    return root


def refusal(status: int, data: bytes) -> StorageError:
    code = ""
    with contextlib.suppress(StorageError):
        code = read_xml(data).findtext("Code") or ""
    said = f"{status} {code}".strip()
    text = f"{MEANINGS[code]}，它回答 {said}" if code in MEANINGS else f"它回答 {said}"
    return StorageError(text, code, again=status >= 500 or status == 429 or code in AGAIN)


def unreachable(error: Exception) -> StorageError:
    if isinstance(error, ssl.SSLCertVerificationError):
        return StorageError("它的证书不对")
    return StorageError(f"连不上，或者传到一半断了（{type(error).__name__}）", again=True)


class Storage:
    """A bucket, as far as copies of the backups need it."""

    def __init__(
        self,
        url: str,
        region: str,
        key_id: str,
        key: str,
        connect: Callable[[str], http.client.HTTPConnection],
        tries: int = TRIES,
        sleep: Callable[[float], None] = time.sleep,
    ) -> None:
        address = urlsplit(url)
        self.host = address.netloc.lower()
        self._bucket = encoded(address.path.rstrip("/"), "/")
        self.region = region or region_in(address.hostname or "")
        self._key_id, self._key = key_id, key
        self._connect, self._tries, self._sleep = connect, tries, sleep

    def _call(
        self,
        method: str,
        name: str = "",
        query: Mapping[str, str] | None = None,
        body: Piece | None = None,
    ) -> tuple[Mapping[str, str], bytes]:
        """The headers and the content of the answer to one request, tried again when that may
        help. ``name``: the object that it is about; without one it is about the bucket."""
        path = f"{self._bucket}/{encoded(name)}" if name or not self._bucket else self._bucket
        text = "&".join(f"{encoded(k)}={encoded(v)}" for k, v in sorted((query or {}).items()))
        body = body or Piece(io.BytesIO(), 0, 0)
        hashes = body.hashes()
        tries = 0
        while True:
            tries += 1
            try:
                status, headers, data = self._ask(method, path, text, body, hashes)
            except (OSError, http.client.HTTPException) as e:
                problem = unreachable(e)
            else:
                if status in (200, 204):
                    return headers, data
                problem = refusal(status, data)
                if (
                    problem.code == "AuthorizationHeaderMalformed"
                    and tries < self._tries
                    and self._learn_region(data)
                ):
                    continue
            if not problem.again or tries == self._tries:
                raise problem
            self._sleep(4.0 ** (tries - 1))

    def _ask(
        self, method: str, path: str, query: str, body: Piece, hashes: Mapping[str, str]
    ) -> tuple[int, Mapping[str, str], bytes]:
        now = datetime.datetime.now(datetime.UTC).strftime("%Y%m%dT%H%M%SZ")
        headers = {"host": self.host, "x-amz-date": now, **hashes}
        headers = signed(method, path, query, headers, self.region, self._key_id, self._key)
        if method in ("PUT", "POST"):
            headers["content-length"] = str(body.size)
        body.rewind()
        connection = self._connect(self.host)
        try:
            # It may say no before it has read everything, and close: its answer is there.
            with contextlib.suppress(BrokenPipeError, ConnectionResetError):
                target = f"{path}?{query}" if query else path
                connection.request(method, target, body if body.size else None, headers)
            answer = connection.getresponse()
            return answer.status, answer.headers, answer.read(MOST_ANSWER)
        finally:
            connection.close()

    def _learn_region(self, data: bytes) -> bool:
        """Whether the storage has named another region than the one that this signs for."""
        region = read_xml(data).findtext("Region") or ""
        if region == self.region or REGION.fullmatch(region) is None:
            return False
        self.region = region
        return True

    def sizes(self, prefix: str) -> dict[str, int]:
        """How large each of the objects is whose name begins with ``prefix``."""
        found: dict[str, int] = {}
        query = {"list-type": "2", "prefix": prefix}
        while True:
            answer = read_xml(self._call("GET", query=query)[1])
            if answer.tag != "ListBucketResult":  # that of all buckets, say
                raise StorageError(f"{NOT_S3}，桶的名字要在里面")
            for item in answer.iter("Contents"):
                found[item.findtext("Key") or ""] = int(item.findtext("Size") or 0)
            query["continuation-token"] = answer.findtext("NextContinuationToken") or ""
            if answer.findtext("IsTruncated") != "true" or not query["continuation-token"]:
                return found

    def put(self, name: str, file: BinaryIO, size: int) -> None:
        if size <= SMALL:
            self._call("PUT", name, body=Piece(file, 0, size))
            return
        step = max(PART, -(-size // MOST_PARTS))
        begun = read_xml(self._call("POST", name, {"uploads": ""})[1])
        upload = {"uploadId": begun.findtext("UploadId") or ""}
        try:
            parts = ""
            for number, start in enumerate(range(0, size, step), 1):
                piece = Piece(file, start, min(step, size - start))
                headers, _ = self._call("PUT", name, {"partNumber": str(number), **upload}, piece)
                tag = escape(headers.get("etag") or "")
                parts += f"<Part><PartNumber>{number}</PartNumber><ETag>{tag}</ETag></Part>"
            whole = f"<CompleteMultipartUpload>{parts}</CompleteMultipartUpload>".encode()
            _, data = self._call("POST", name, upload, Piece(io.BytesIO(whole), 0, len(whole)))
            if read_xml(data).tag == "Error":  # which it may say after it has begun with a 200
                raise refusal(200, data)
        except StorageError:
            self._give_up(name, upload)
            raise

    def _give_up(self, name: str, upload: Mapping[str, str]) -> None:
        with contextlib.suppress(StorageError):
            self._call("DELETE", name, upload)

    def clear(self, prefix: str) -> None:
        """Give up what an earlier run was stopped in the middle of: the parts are not to be
        seen, but they are paid for. Not every provider lists them."""
        try:
            answer = read_xml(self._call("GET", query={"uploads": "", "prefix": prefix})[1])
        except StorageError:
            return
        for upload in answer.iter("Upload"):
            name, number = upload.findtext("Key") or "", upload.findtext("UploadId") or ""
            if name.startswith(prefix) and number:
                self._give_up(name, {"uploadId": number})

    def remove(self, name: str) -> str:
        """Why it is still there, if it is. That is no failure: a storage that lets nobody
        delete from here is good against whoever gets hold of this server."""
        try:
            self._call("DELETE", name)
        except StorageError as e:
            return str(e) if e.again else NOT_REMOVED
        return ""


def connect(timeout: float, host: str) -> http.client.HTTPConnection:
    context = ssl.create_default_context()
    return http.client.HTTPSConnection(host, timeout=timeout, context=context, blocksize=MB)


def backups_of(domain: str, names: Sequence[str]) -> list[str]:
    """The backups of this server among ``names``, oldest first (backups_in of backup.sh)."""
    name = re.compile(rf"usir-backup-{re.escape(domain)}-[0-9]{{8}}T[0-9]{{6}}Z\.tar\.age")
    return sorted(filter(name.fullmatch, names))


def day_of(name: str) -> str:
    """When a backup was made, by its name."""
    made = re.search(r"-(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)\d\dZ", name)
    return "{}-{}-{} {}:{}（UTC）".format(*made.groups()) if made else name


def say(text: str) -> None:
    print(text, flush=True)


def send(storage: Storage, folder: Path, domain: str, keep: int) -> None:
    """The newest first, in case there is not enough time for all of them."""
    prefix = f"usir-backup-{domain}-"
    here = backups_of(domain, os.listdir(folder))[-keep:]
    there = storage.sizes(prefix)
    storage.clear(prefix)
    for name in reversed(here):
        try:
            file = (folder / name).open("rb")
        except FileNotFoundError:  # pushed out by a new one meanwhile, which goes there next
            continue
        with file:
            size = os.fstat(file.fileno()).st_size
            if there.get(name) == size:
                continue
            storage.put(name, file, size)
        if storage.sizes(name).get(name) != size:
            raise StorageError(f"{name} 传过去了，在那里却看不到，或者大小不对")
        there[name] = size
        say(f"存好了 {name}")
    older = backups_of(domain, list(there))[:-keep]
    for gone, name in enumerate(older):
        if why := storage.remove(name):
            # Nor do the others go then: what is locked for some days is locked by its age.
            say(f"那里较早的 {len(older) - gone} 个没有删掉：{why}")
            break
        say(f"删掉那里较早的备份 {name}")


def check(storage: Storage, domain: str) -> None:
    """Says in one line how it went, for bin/selfcheck."""
    # First, which also tells whether that is a bucket at all.
    there = backups_of(domain, list(storage.sizes(f"usir-backup-{domain}-")))
    name = f"usir-check-{domain}-{secrets.token_hex(4)}"  # a locked bucket takes none twice
    text = b"written by bin/backup --copy-check\n"
    storage.put(name, io.BytesIO(text), len(text))
    if storage.sizes(name).get(name) != len(text):
        raise StorageError("写进去了，在那里却看不到")
    why = storage.remove(name)
    said = "还没有，下一次备份时存过去"
    if there:
        said = f"有 {len(there)} 个，最新的是 {day_of(there[-1])}做的"
    say(f"{said}。以后较早的删不掉：{why}" if why else said)


def stop(*_: object) -> None:
    sys.exit("停下了")


def main(argv: Sequence[str]) -> int:
    domain = os.environ["USIR_COPY_DOMAIN"]
    storage = functools.partial(
        Storage,
        os.environ["USIR_COPY_URL"],
        os.environ.get("USIR_COPY_REGION", ""),
        os.environ["USIR_COPY_KEY_ID"],
        SECRET.read_text(encoding="utf-8").strip(),
    )
    try:
        if argv[1:] == ["send"]:
            keep = int(os.environ["USIR_COPY_KEEP"])
            send(storage(functools.partial(connect, TIMEOUT_S)), BACKUPS, domain, keep)
        else:
            check(storage(functools.partial(connect, TIMEOUT_CHECK_S), TRIES_CHECK), domain)
    except StorageError as e:
        print(e, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    # The first process of a container gets no signal that it does not wait for.
    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    sys.exit(main(sys.argv))
