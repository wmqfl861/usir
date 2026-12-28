# SPDX-License-Identifier: AGPL-3.0-only
"""Copies of the backups in cloud storage (server/deploy/copy_backup.py).

Against a stand-in that checks every signature (cloud_storage.py). That the signatures are the
ones that the providers want is known from Amazon's own examples.
"""

from __future__ import annotations

import hashlib
import http.client
from collections.abc import Callable, Iterator
from pathlib import Path
from types import ModuleType
from typing import Any

import pytest

from tests.deploy.cloud_storage import CloudStorage, program

DOMAIN = "hs1.example.org"
KEY_ID, KEY = "AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"


@pytest.fixture(scope="module")
def cb() -> ModuleType:
    return program()


@pytest.fixture
def cloud() -> Iterator[CloudStorage]:
    server = CloudStorage(0, "backups", KEY_ID, KEY).start()
    yield server
    server.shutdown()
    server.server_close()


Open = Callable[..., Any]


@pytest.fixture
def storage(cb: ModuleType, cloud: CloudStorage) -> Open:
    """The bucket as copy_backup.py sees it, but without TLS and without waiting."""

    def opened(url: str = "", region: str = "", key_id: str = KEY_ID, key: str = KEY) -> Any:
        def connect(host: str) -> http.client.HTTPConnection:
            return http.client.HTTPConnection(host, timeout=5)

        bucket = cb.Storage(url or cloud.url, region, key_id, key, connect, sleep=slept.append)
        bucket.slept = slept
        return bucket

    slept: list[float] = []
    return opened


def name_of(day: int, domain: str = DOMAIN) -> str:
    return f"usir-backup-{domain}-202612{day:02}T033000Z.tar.age"


@pytest.fixture
def folder(tmp_path: Path) -> Path:
    """Five backups of this server, and what else may lie there."""
    for day in range(1, 6):
        (tmp_path / name_of(day)).write_bytes(bytes([day]) * day)
    (tmp_path / name_of(9, "hs2.example.org")).write_bytes(b"another server's")
    (tmp_path / ".usir-backup-hs1.example.org-AbCdEf.partial").write_bytes(b"not done")
    (tmp_path / "before-upgrade").mkdir()
    return tmp_path


def stored(cloud: CloudStorage) -> list[str]:
    return sorted(cloud.objects)


@pytest.mark.parametrize(
    ("method", "path", "query", "headers", "content", "signature"),
    [
        (
            "GET",
            "/test.txt",
            "",
            {"range": "bytes=0-9"},
            b"",
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41",
        ),
        (
            "PUT",
            "/test%24file.text",
            "",
            {
                "date": "Fri, 24 May 2013 00:00:00 GMT",
                "x-amz-storage-class": "REDUCED_REDUNDANCY",
            },
            b"Welcome to Amazon S3.",
            "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd",
        ),
        (
            "GET",
            "/",
            "lifecycle=",
            {},
            b"",
            "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543",
        ),
        (
            "GET",
            "/",
            "max-keys=2&prefix=J",
            {},
            b"",
            "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7",
        ),
    ],
)
def test_the_signature_is_the_one_of_amazons_examples(
    cb: ModuleType,
    method: str,
    path: str,
    query: str,
    headers: dict[str, str],
    content: bytes,
    signature: str,
) -> None:
    """Amazon S3 API Reference, "Signature Calculations for the Authorization Header"."""
    headers = {
        "host": "examplebucket.s3.amazonaws.com",
        "x-amz-date": "20130524T000000Z",
        "x-amz-content-sha256": hashlib.sha256(content).hexdigest(),
        **headers,
    }
    signed = cb.signed(method, path, query, headers, "us-east-1", KEY_ID, KEY)
    assert signed["authorization"].endswith(f",Signature={signature}")


@pytest.mark.parametrize(
    ("host", "region"),
    [
        ("backups.s3.eu-central-1.amazonaws.com", "eu-central-1"),
        ("backups.s3.dualstack.eu-west-1.amazonaws.com", "eu-west-1"),
        ("backups.s3.amazonaws.com", "us-east-1"),
        ("s3.us-west-004.backblazeb2.com", "us-west-004"),
        ("0123456789abcdef.r2.cloudflarestorage.com", "us-east-1"),
        ("backups.s3.oss-cn-hangzhou.aliyuncs.com", "cn-hangzhou"),
        ("backups.oss-ap-southeast-1.aliyuncs.com", "ap-southeast-1"),
        ("backups-1250000000.cos.ap-guangzhou.myqcloud.com", "ap-guangzhou"),
        ("backups.fsn1.your-objectstorage.com", "fsn1"),
        ("backups.tos-s3-cn-beijing.volces.com", "cn-beijing"),
        ("s3.example.org", "us-east-1"),
    ],
)
def test_the_region_is_in_the_address(cb: ModuleType, host: str, region: str) -> None:
    assert cb.region_in(host) == region


def test_the_newest_are_stored_and_older_ones_go(
    cb: ModuleType,
    cloud: CloudStorage,
    storage: Open,
    folder: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    others = [name_of(1, "hs2.example.org"), "usir-check-hs1.example.org-1", "holiday.jpg"]
    cloud.objects = dict.fromkeys([name_of(1), name_of(2), *others], b"")
    cloud.page = 2  # the list comes in pieces
    cb.send(storage(), folder, DOMAIN, 3)
    assert stored(cloud) == sorted([*others, *map(name_of, (3, 4, 5))])
    assert cloud.objects[name_of(4)] == (folder / name_of(4)).read_bytes()
    # The newest first, should there not be enough time for all of them.
    assert [name for method, name, _ in cloud.asked if method == "PUT"] == [
        *map(name_of, (5, 4, 3))
    ]
    assert capsys.readouterr().out.splitlines() == [
        *(f"存好了 {name_of(day)}" for day in (5, 4, 3)),
        *(f"删掉那里较早的备份 {name_of(day)}" for day in (1, 2)),
    ]

    cloud.asked.clear()
    cb.send(storage(), folder, DOMAIN, 3)
    assert {method for method, _, _ in cloud.asked} == {"GET"}, "nothing is sent twice"
    cloud.objects[name_of(4)] = b"cut"
    cb.send(storage(), folder, DOMAIN, 3)
    assert cloud.objects[name_of(4)] == (folder / name_of(4)).read_bytes()


def test_a_machine_without_backups_leaves_the_last_ones_there(
    cb: ModuleType, cloud: CloudStorage, storage: Open, tmp_path: Path
) -> None:
    cloud.objects = {name_of(day): b"" for day in (1, 2, 3)}
    cb.send(storage(), tmp_path, DOMAIN, 3)
    assert stored(cloud) == [name_of(day) for day in (1, 2, 3)]


@pytest.fixture
def small_parts(cb: ModuleType, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(cb, "SMALL", 100)
    monkeypatch.setattr(cb, "PART", 300)


@pytest.mark.usefixtures("small_parts")
def test_a_large_one_goes_in_parts(
    cb: ModuleType, cloud: CloudStorage, storage: Open, tmp_path: Path
) -> None:
    content = bytes(range(256)) * 4
    (tmp_path / name_of(1)).write_bytes(content)
    cb.send(storage(), tmp_path, DOMAIN, 7)
    assert cloud.objects == {name_of(1): content}
    assert not cloud.uploads
    parts = [query["partNumber"] for _, _, query in cloud.asked if "partNumber" in query]
    assert parts == ["1", "2", "3", "4"]


@pytest.mark.usefixtures("small_parts")
def test_what_fails_for_a_moment_is_tried_again(
    cb: ModuleType, cloud: CloudStorage, storage: Open, tmp_path: Path
) -> None:
    content = bytes(range(256)) * 4
    (tmp_path / name_of(1)).write_bytes(content)
    bucket = storage()
    cloud.instead = [(503, b"<Error><Code>SlowDown</Code></Error>"), None, (500, b"")]
    cb.send(bucket, tmp_path, DOMAIN, 7)
    assert cloud.objects == {name_of(1): content}
    assert bucket.slept == [1, 4, 16]


@pytest.mark.usefixtures("small_parts")
def test_what_keeps_failing_is_given_up(
    cb: ModuleType, cloud: CloudStorage, storage: Open, tmp_path: Path
) -> None:
    """The parts that are there already would be paid for, and nobody sees them."""
    (tmp_path / name_of(1)).write_bytes(bytes(1000))
    bucket = storage()
    file = (tmp_path / name_of(1)).open("rb")
    ask, asked = bucket._ask, []

    def ask_until_the_second_part(*args: Any) -> Any:
        asked.append(args[2])
        return (500, {}, b"") if "partNumber=2" in args[2] else ask(*args)

    bucket._ask = ask_until_the_second_part
    with file, pytest.raises(cb.StorageError, match=r"^它回答 500$"):
        bucket.put(name_of(1), file, 1000)
    assert sum("partNumber=2" in query for query in asked) == cb.TRIES
    assert not cloud.uploads and not cloud.objects


@pytest.mark.usefixtures("small_parts")
def test_what_a_run_was_stopped_in_is_given_up_by_the_next(
    cb: ModuleType, cloud: CloudStorage, storage: Open, folder: Path
) -> None:
    other = name_of(1, "hs2.example.org")
    cloud.uploads = {"left/1": (name_of(1), {1: b"part"}), "left/2": (other, {1: b"part"})}
    cb.send(storage(), folder, DOMAIN, 3)
    assert list(cloud.uploads) == ["left/2"], "another server's are not ours to touch"


@pytest.mark.parametrize(
    "locked",
    [
        (403, "AccessDenied"),  # to a key that may not
        (409, "ObjectLockedByBucketPolicy"),  # to everybody, for some days
    ],
)
def test_a_storage_that_does_not_let_delete(
    cb: ModuleType,
    cloud: CloudStorage,
    storage: Open,
    folder: Path,
    capsys: pytest.CaptureFixture[str],
    locked: tuple[int, str],
) -> None:
    """Whoever takes over the server cannot delete the copies either. So it is no error."""
    cloud.locked = locked
    cloud.objects = {name_of(1): b"\1", name_of(2): b"\2\2"}
    cb.send(storage(), folder, DOMAIN, 3)
    assert stored(cloud) == [name_of(day) for day in (1, 2, 3, 4, 5)]
    assert capsys.readouterr().out.splitlines()[-1] == (
        "那里较早的 2 个没有删掉：云存储不让删除，要在那边设成自动删除（只锁定几天的不用管）"
    )
    for _ in range(2):  # which leaves something there, under a name of its own
        cb.check(storage(), DOMAIN)
        assert capsys.readouterr().out == (
            "有 5 个，最新的是 2026-12-05 03:30（UTC）做的。以后较早的删不掉："
            "云存储不让删除，要在那边设成自动删除（只锁定几天的不用管）\n"
        )


def test_older_ones_that_stay_once_are_no_failure(
    cb: ModuleType,
    cloud: CloudStorage,
    storage: Open,
    folder: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The new one is there by then. They go the next time."""
    cloud.objects = {name_of(day): bytes([day]) * day for day in (1, 2, 3, 4, 5)}
    bucket = storage()
    ask = bucket._ask
    bucket._ask = lambda method, *args: (503, {}, b"") if method == "DELETE" else ask(method, *args)
    cb.send(bucket, folder, DOMAIN, 3)
    assert capsys.readouterr().out == "那里较早的 2 个没有删掉：它回答 503\n"
    assert len(bucket.slept) == cb.TRIES - 1, "not again for each of them"


def test_a_check_writes_finds_and_removes(
    cb: ModuleType, cloud: CloudStorage, storage: Open, capsys: pytest.CaptureFixture[str]
) -> None:
    cb.check(storage(), DOMAIN)
    assert capsys.readouterr().out == "还没有，下一次备份时存过去\n"
    cloud.objects = {name_of(day): b"" for day in (2, 1)}
    cb.check(storage(), DOMAIN)
    assert capsys.readouterr().out == "有 2 个，最新的是 2026-12-02 03:30（UTC）做的\n"
    assert stored(cloud) == [name_of(1), name_of(2)]


@pytest.mark.parametrize(
    ("given", "option", "answer"),
    [
        ({"key_id": "another"}, "--backup-copy-key-id", "403 InvalidAccessKeyId"),
        ({"key": "another"}, "--backup-copy-secret-file", "403 SignatureDoesNotMatch"),
        ({"url": "http://127.0.0.1:{port}/other"}, "--backup-copy-url", "404 NoSuchBucket"),
    ],
)
def test_a_refusal_says_what_to_put_right(
    cb: ModuleType,
    cloud: CloudStorage,
    storage: Open,
    given: dict[str, str],
    option: str,
    answer: str,
) -> None:
    given = {name: value.format(port=cloud.server_port) for name, value in given.items()}
    bucket = storage(**given)
    with pytest.raises(cb.StorageError) as refused:
        cb.check(bucket, DOMAIN)
    assert option in str(refused.value) and str(refused.value).endswith(f"，它回答 {answer}")
    assert not bucket.slept, "asking again does not help"


def test_the_storage_names_its_region(cb: ModuleType, cloud: CloudStorage, storage: Open) -> None:
    cloud.region = "eu-central-1"
    cb.check(storage(), DOMAIN)
    cb.check(storage(region="us-west-2"), DOMAIN)
    assert not cloud.objects


def test_a_storage_that_names_another_region_each_time(cb: ModuleType, storage: Open) -> None:
    bucket = storage()
    asked = []

    def ask(*_: object) -> tuple[int, dict[str, str], bytes]:
        asked.append(bucket.region)
        more = f"<Region>region-{len(asked)}</Region>"
        return 400, {}, f"<Error><Code>AuthorizationHeaderMalformed</Code>{more}</Error>".encode()

    bucket._ask = ask
    with pytest.raises(cb.StorageError, match="--backup-copy-region"):
        cb.check(bucket, DOMAIN)
    assert len(asked) == cb.TRIES


@pytest.mark.parametrize(
    "answer",
    [
        b"<html><body>Welcome<br></body></html>",
        b"<html><body>Welcome</body></html>",
        b"",
        # Without the name of a bucket in the address it is asked for all of them.
        b"<ListAllMyBucketsResult><Buckets/></ListAllMyBucketsResult>",
    ],
)
def test_an_address_that_is_no_bucket(
    cb: ModuleType, cloud: CloudStorage, storage: Open, folder: Path, answer: bytes
) -> None:
    for do in (lambda: cb.send(storage(), folder, DOMAIN, 3), lambda: cb.check(storage(), DOMAIN)):
        cloud.instead = [(200, answer)]
        with pytest.raises(cb.StorageError, match="它的回答不是 S3 接口的"):
            do()
    assert cloud.asked == [], "nothing is written there"


def test_a_storage_that_is_gone(cb: ModuleType, storage: Open, folder: Path) -> None:
    bucket = storage(url="http://127.0.0.1:9/backups")
    with pytest.raises(
        cb.StorageError, match=r"^连不上，或者传到一半断了（ConnectionRefusedError）$"
    ):
        cb.send(bucket, folder, DOMAIN, 3)
    assert bucket.slept == [1, 4, 16, 64]


def test_the_program(
    cb: ModuleType,
    cloud: CloudStorage,
    folder: Path,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    (tmp_path / "secret").write_text(KEY + "\n")
    monkeypatch.setattr(cb, "SECRET", tmp_path / "secret")
    monkeypatch.setattr(cb, "BACKUPS", folder)
    monkeypatch.setattr(cb, "connect", lambda timeout, host: http.client.HTTPConnection(host))
    given = {"URL": cloud.url, "KEY_ID": KEY_ID, "DOMAIN": DOMAIN, "KEEP": "2"}
    for name, value in given.items():
        monkeypatch.setenv(f"USIR_COPY_{name}", value)
    assert cb.main(["copy_backup.py", "send"]) == 0
    assert stored(cloud) == [name_of(4), name_of(5)]
    assert cb.main(["copy_backup.py", "check"]) == 0
    assert capsys.readouterr().out.endswith("有 2 个，最新的是 2026-12-05 03:30（UTC）做的\n")
    monkeypatch.setenv("USIR_COPY_KEY_ID", "another")
    assert cb.main(["copy_backup.py", "check"]) == 1
    assert capsys.readouterr().err.startswith("没有这个密钥 ID")
