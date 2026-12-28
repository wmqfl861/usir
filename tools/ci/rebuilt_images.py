#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Were the images that a server runs built anew since we pinned them, with other packages?

    rebuilt_images.py                 which ones, and what has changed in them
    rebuilt_images.py --repo OWNER/NAME [--create]
                                      and an issue about it, unless one is open or has said
                                      so already (without --create it is only printed)

Our images are pinned by digest. Under the same tag their authors build the same program
again and again, with the newer packages of Debian or Alpine: so the holes in these are
closed, in the OpenSSL that coturn uses for example. upstreams.py asks about the programs and
advisories.py about the Python packages in the images; this looks at the system packages.

Little of it touches anything that we use. So one issue at a time collects it, and the next
version of the server takes the new digests along. An image that was built anew from the same
packages is not worth an issue. The packages are those of the images for x86_64; the authors
build all of them at the same time.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import tarfile
import time
import urllib.error
import urllib.request
from collections.abc import Callable
from dataclasses import dataclass
from http.client import HTTPResponse
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import upstreams  # noqa: E402

TITLE = "镜像重做过，系统包有更新"

# Pinned as well, but no server runs them.
NOT_RUN = {
    "axllent/mailpit": "only in the development environment",
    "node": "builds the web pages, is not in the result",
    "rust": "builds the directory service, is not in the result",
    "busybox": "carries the built pages, nothing of it runs as a service",
}

ACCEPT = ", ".join(
    (
        "application/vnd.oci.image.index.v1+json",
        "application/vnd.docker.distribution.manifest.list.v2+json",
        "application/vnd.oci.image.manifest.v1+json",
        "application/vnd.docker.distribution.manifest.v2+json",
    )
)
# Where Alpine, Debian and Google's images without a shell say which packages they have.
LIST_RE = re.compile(r"(?:\./)?(?:(?:usr/)?lib/apk/db/installed|var/lib/dpkg/status(?:\.d/[^/]+)?)")


@dataclass(frozen=True)
class Image:
    name: str
    tag: str
    digest: str
    files: tuple[str, ...]

    def __str__(self) -> str:
        return f"{self.name}:{self.tag}"


def images(files: list[tuple[str, str]]) -> list[Image]:
    """The images that the files (path and text) pin and a server runs."""
    found: dict[tuple[str, str, str], list[str]] = {}
    for path, text in files:
        for match in upstreams.PIN_RE.finditer(text):
            name = upstreams.MIRROR_RE.sub("", match[1])
            if name not in NOT_RUN:
                found.setdefault((name, match[2], match[3]), []).append(path)
    return [Image(*key, tuple(dict.fromkeys(paths))) for key, paths in sorted(found.items())]


def packages(lists: str) -> dict[str, str]:
    """The source packages in lists of apk and dpkg, with their versions."""
    found = {}
    for entry in re.split(r"\n[ \t]*\n", lists):
        said = dict(line.split(":", 1) for line in entry.splitlines() if re.match(r"[A-Za-z-]+:", line))
        # apk: "P:libssl3", "V:3.5.4-r0", "o:openssl". What an image adds up for itself (".run-deps")
        # has the time of the build as its version. dpkg: "Package: libssl3t64", "Version: 3.5.4-1",
        # "Source: openssl (3.5.4-1)", the last only where the names or versions differ.
        name = said.get("o") or said.get("P") or said.get("Source") or said.get("Package") or "."
        number = said.get("V") or said.get("Version")
        name = name.split("(")[0].strip()
        if number and not name.startswith("."):
            found[name] = number.strip()
    return found


def changes(before: dict[str, str], now: dict[str, str]) -> list[str]:
    found = []
    for name in sorted(before | now):
        old, new = before.get(name), now.get(name)
        if old != new:
            found.append(f"{name} {old or '（没有）'} → {new or '（没有了）'}")
    return found


class Registry:
    """Docker Hub and Google's registry, which let anybody read these images."""

    def __init__(self) -> None:
        self.tokens: dict[str, str] = {}

    def _open(self, url: str, method: str = "GET", token: str | None = None) -> HTTPResponse:
        request = urllib.request.Request(url, headers={"Accept": ACCEPT}, method=method)
        if token:
            # Not for the storage to which the registry sends us on.
            request.add_unredirected_header("Authorization", f"Bearer {token}")
        for pause in (5, 30):
            try:
                return urllib.request.urlopen(request, timeout=60)  # noqa: S310 - https only, see below
            except (urllib.error.URLError, TimeoutError):
                time.sleep(pause)
        return urllib.request.urlopen(request, timeout=60)  # noqa: S310

    def ask(self, image: Image, what: str, method: str = "GET") -> HTTPResponse:
        if image.name.startswith("gcr.io/"):
            return self._open(f"https://gcr.io/v2/{image.name.removeprefix('gcr.io/')}/{what}", method)
        path = image.name if "/" in image.name else f"library/{image.name}"
        if path not in self.tokens:
            asked = f"https://auth.docker.io/token?service=registry.docker.io&scope=repository:{path}:pull"
            with self._open(asked) as answer:
                self.tokens[path] = json.load(answer)["token"]
        return self._open(f"https://registry-1.docker.io/v2/{path}/{what}", method, self.tokens[path])

    def digest(self, image: Image) -> str:
        """The digest that the tag has now. Docker Hub does not count this question as a download."""
        with self.ask(image, f"manifests/{image.tag}", "HEAD") as answer:
            return answer.headers["Docker-Content-Digest"]

    def lists(self, image: Image, digest: str) -> str:
        """The lists of the packages in the image with this digest."""
        with self.ask(image, f"manifests/{digest}") as answer:
            manifest = json.load(answer)
        if "manifests" in manifest:
            platforms = {(m["platform"]["os"], m["platform"]["architecture"]): m for m in manifest["manifests"]}
            with self.ask(image, f"manifests/{platforms['linux', 'amd64']['digest']}") as answer:
                manifest = json.load(answer)
        found = {}
        for layer in manifest["layers"]:
            with self.ask(image, f"blobs/{layer['digest']}") as blob, tarfile.open(fileobj=blob, mode="r|*") as files:
                for file in files:
                    if file.isfile() and LIST_RE.fullmatch(file.name):
                        # The list of a later layer takes the place of the one before.
                        found[file.name] = files.extractfile(file).read().decode()
        return "\n\n".join(found.values())


@dataclass(frozen=True)
class Rebuilt:
    image: Image
    digest: str
    changes: list[str]


def issue(rebuilt: list[Rebuilt], run_url: str) -> tuple[str, str]:
    names = "、".join(str(one.image) for one in rebuilt)
    lines = [
        "下面这些镜像的作者用同一个标签重做过，里面的系统包换新了，我们钉的还是原来的那一份。",
        "",
    ]
    for one in rebuilt:
        lines.append(f"- `{one.image}`，钉在" + "、".join(f"`{path}`" for path in one.image.files))
        lines.append(f"  - 新的摘要：`{one.digest}`")
        lines.append("  - 换了的包：" + "，".join(one.changes[:40]) + ("……" if len(one.changes) > 40 else ""))
    lines += [
        "",
        "多半碰不到我们用的东西。看过以后二选一：",
        "",
        "- 换上：标签不变，只换摘要，开发环境和安装脚本一起换，照 `server/deploy/RELEASES.md` 记进那一版。"
        "服务器的下一版顺手带上就行，修的正是我们用得到的漏洞时才单独出一版。换的时候再跑一次 "
        "`python3 tools/ci/rebuilt_images.py`，这以后又重做的也一起换。",
        "- 不换：写明理由，关掉这一条。",
        "",
        "这一条开着的时候不会再开新的；上面写了的摘要，关掉以后也不会再提醒。",
        "",
        f"由 `tools/ci/rebuilt_images.py` 每天检查。运行记录：{run_url}",
    ]
    return f"{TITLE}：{names}", "\n".join(lines)


def main(
    argv: list[str] | None = None, registry: Registry | None = None, get_all: Callable = upstreams.fetch_all
) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--create", action="store_true", help="open the issue (default: print it)")
    parser.add_argument("--repo", help="OWNER/NAME, whose issues count")
    args = parser.parse_args(argv)
    if args.create and not args.repo:
        parser.error("--create needs --repo")

    registry = registry or Registry()
    known = upstreams.issues(args.repo, get_all) if args.repo else []
    said = "\n".join(item["body"] or "" for item in known)
    rebuilt, errors = [], []
    for image in images(upstreams.tracked(upstreams.REPO_ROOT, *upstreams.PINNING)):
        try:
            digest = registry.digest(image)
            if digest == image.digest:
                print(f"{image}: not built anew")
                continue
            if digest in said:
                print(f"{image}: an issue has said so already")
                continue
            before, now = (packages(registry.lists(image, which)) for which in (image.digest, digest))
            if not before or not now:
                raise ValueError("no list of packages in it")
        except (OSError, tarfile.TarError, KeyError, TypeError, ValueError) as error:
            # The others are still asked about.
            errors.append(f"{image}: {type(error).__name__}: {error}")
            continue
        if changed := changes(before, now):
            print(f"{image}: built anew as {digest}\n  " + "\n  ".join(changed))
            rebuilt.append(Rebuilt(image, digest, changed))
        else:
            print(f"{image}: built anew from the same packages")

    if rebuilt and args.repo:
        if any(item["state"] == "open" and item["title"].startswith(TITLE) for item in known):
            print("an issue about it is open")
        else:
            files = {path for one in rebuilt for path in one.image.files}
            title, body = issue(rebuilt, os.environ.get("RUN_URL", "没有"))
            upstreams.opener(args.repo, args.create)(title, body, upstreams.labels(sorted(files)))
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
