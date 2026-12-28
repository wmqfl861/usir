# SPDX-License-Identifier: AGPL-3.0-only
"""rebuilt_images.py: which of our images were built anew, and what is new in them."""

from __future__ import annotations

import io
import json
import tarfile

import pytest

import rebuilt_images
import upstreams
from rebuilt_images import NOT_RUN, TITLE, Image, changes, images, packages

ALPINE = """C:Q1hash
P:libssl3
V:{ssl}
o:openssl
F:usr/lib
R:libssl.so.3

P:libcrypto3
V:{ssl}
o:openssl

P:busybox
V:1.38.0-r13

P:.run-deps
V:20251221.235533
"""
DEBIAN = """Package: libssl3t64
Status: install ok installed
Source: openssl (3.5.4-1)
Version: 3.5.4-1~deb13u2
Description: Secure Sockets Layer toolkit
 Source: of the library

Package: tzdata
Version: 2025c-0+deb13u1
"""


def digest(of: str) -> str:
    return "sha256:" + of * 64


class Hub(rebuilt_images.Registry):
    """Knows the digest that the tag of an image has now, and the list of packages of each
    digest. An image that it does not know cannot be read."""

    def __init__(self, tags: dict[str, str], lists: dict[str, str]) -> None:
        super().__init__()
        self.tags, self.has, self.read = tags, lists, []

    def digest(self, image: Image) -> str:
        if image.name not in self.tags:
            raise OSError("no answer")
        return self.tags[image.name]

    def lists(self, image: Image, digest: str) -> str:
        self.read.append(digest)
        return self.has[digest]


@pytest.fixture
def look(monkeypatch, capsys):
    """Runs the check about two images that a server runs. Gives the exit status, what was
    printed, and the issues that were opened."""
    compose = f"""
services:
  relay:
    image: coturn/coturn:4.19.2@{digest("a")}
  store:
    image: valkey/valkey:9.2.2-alpine@{digest("b")}
"""

    def look(hub: Hub, known: list[dict] = ()) -> tuple[int, str, list]:
        opened = []
        monkeypatch.setattr(upstreams, "tracked", lambda *_: [("server/deploy/compose.yaml", compose)])
        monkeypatch.setattr(upstreams, "opener", lambda repo, create: lambda *issue: opened.append((create, *issue)))
        status = rebuilt_images.main(["--repo", "o/r", "--create"], hub, lambda _: list(known))
        printed = capsys.readouterr()
        return status, printed.out + printed.err, opened

    return look


def test_every_image_is_looked_at_or_no_server_runs_it() -> None:
    files = upstreams.tracked(upstreams.REPO_ROOT, *upstreams.PINNING)
    run = {image.name for image in images(files)}
    pinned = {upstreams.MIRROR_RE.sub("", found[1]) for _, text in files for found in upstreams.PIN_RE.finditer(text)}
    assert pinned == run | set(NOT_RUN)
    assert {"coturn/coturn", "gcr.io/distroless/cc-debian13", "matrixdotorg/synapse", "postgres"} <= run


def test_packages_are_named_by_their_source() -> None:
    assert packages(ALPINE.format(ssl="3.5.4-r0")) == {"openssl": "3.5.4-r0", "busybox": "1.38.0-r13"}
    assert packages(DEBIAN) == {"openssl": "3.5.4-1~deb13u2", "tzdata": "2025c-0+deb13u1"}


def test_what_has_changed_is_said() -> None:
    before = {"busybox": "1", "openssl": "3.5.4-r0", "zlib": "1.3"}
    now = {"busybox": "1", "musl": "1.2", "openssl": "3.5.5-r0"}
    assert changes(before, now) == ["musl （没有） → 1.2", "openssl 3.5.4-r0 → 3.5.5-r0", "zlib 1.3 → （没有了）"]


def test_the_lists_come_out_of_the_layers(monkeypatch) -> None:
    def layer(files: dict[str, str]) -> bytes:
        made = io.BytesIO()
        with tarfile.open(fileobj=made, mode="w:gz") as tar:
            for name, text in files.items():
                info = tarfile.TarInfo(name)
                info.size = len(text.encode())
                tar.addfile(info, io.BytesIO(text.encode()))
        return made.getvalue()

    arm, x86 = ({"os": "linux", "architecture": name} for name in ("arm64", "amd64"))
    index = {"manifests": [{"digest": "of-arm", "platform": arm}, {"digest": "of-x86", "platform": x86}]}
    has = {
        "manifests/index": json.dumps(index).encode(),
        "manifests/of-x86": json.dumps({"layers": [{"digest": name} for name in ("base", "more", "own")]}).encode(),
        "blobs/base": layer({"lib/apk/db/installed": "P:musl\nV:1\n", "etc/passwd": "P:nothing\nV:1\n"}),
        "blobs/more": layer({"lib/apk/db/installed": "P:musl\nV:1\n\nP:zlib\nV:2\n"}),
        "blobs/own": layer(
            {f"./var/lib/dpkg/status.d/{name}": f"Package: {name}\nVersion: 3\n" for name in ("libc6", "openssl")}
        ),
    }
    registry = rebuilt_images.Registry()
    monkeypatch.setattr(registry, "ask", lambda image, what, method="GET": io.BytesIO(has[what]))
    found = packages(registry.lists(Image("caddy", "2.11.9", "index", ()), "index"))
    assert found == {"musl": "1", "zlib": "2", "libc6": "3", "openssl": "3"}


def test_an_issue_says_what_is_new(look) -> None:
    old, new = ALPINE.format(ssl="3.5.4-r0"), ALPINE.format(ssl="3.5.5-r0")
    hub = Hub(
        {"coturn/coturn": digest("c"), "valkey/valkey": digest("d")},
        {digest("a"): old, digest("c"): new, digest("b"): old, digest("d"): old},
    )
    status, printed, [(create, title, body, names)] = look(hub)
    assert (status, create, title) == (0, True, f"{TITLE}：coturn/coturn:4.19.2")
    assert "valkey/valkey:9.2.2-alpine: built anew from the same packages" in printed
    assert f"新的摘要：`{digest('c')}`" in body
    assert "换了的包：openssl 3.5.4-r0 → 3.5.5-r0\n" in body
    assert "valkey" not in body
    assert names == ["security-update", "wp0", "wp1"]

    # Whoever reads it knows, whatever they have decided. The images are not fetched again.
    for state in ("open", "closed"):
        hub.read.clear()
        assert look(hub, [{"state": state, "title": title, "body": body}])[2] == []
        assert digest("c") not in hub.read
    # One at a time: an open one about an earlier build is enough.
    earlier = {"title": title, "body": digest("e")}
    assert look(hub, [{"state": "open", **earlier}])[2] == []
    assert len(look(hub, [{"state": "closed", **earlier}])[2]) == 1


def test_the_newest_build_is_nothing_to_tell(look) -> None:
    status, _, opened = look(Hub({"coturn/coturn": digest("a"), "valkey/valkey": digest("b")}, {}))
    assert (status, opened) == (0, [])


def test_an_image_that_cannot_be_read_fails_the_check_and_not_the_others(look) -> None:
    lists = {digest("b"): ALPINE.format(ssl="1"), digest("d"): ALPINE.format(ssl="2")}
    status, printed, opened = look(Hub({"valkey/valkey": digest("d")}, lists))
    assert (status, len(opened)) == (1, 1)
    assert "error: coturn/coturn:4.19.2: OSError: no answer" in printed
    # Nor does an image pass whose packages nobody can find.
    lists[digest("d")] = ""
    status, printed, opened = look(Hub({"coturn/coturn": digest("a"), "valkey/valkey": digest("d")}, lists))
    assert (status, opened) == (1, [])
    assert "no list of packages in it" in printed
