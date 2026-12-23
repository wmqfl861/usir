# SPDX-License-Identifier: AGPL-3.0-only
"""The pages of the governance backend at ``<public_baseurl>admin/`` (docs/adr/0007).

The files are the build of web/admin (``npm run build``), from the directory named by
the option ``admin_ui_dir`` of ``governance``. Without the option nothing is registered
and Synapse answers 404 for ``/admin/``. The pages are on the same origin as the admin
API, which is what the login link of admin_cli points to, so the session cookie and the
API's checks against other sites work without further configuration.

Only the files found in the directory at start-up are served, read into memory once:
no directory listing, no path outside the directory, no symbolic links, no hidden
files, and only the file types the build makes. ``/admin/`` and every other path that
is not one of the files answer ``index.html``, so the page can route by path, except
below ``assets/``, where a missing file is 404. ``/admin`` redirects to ``/admin/``.
Every answer forbids framing, sniffing, referrers, every source other than this origin
and turning text into markup (``Content-Security-Policy``), and where the server is
reached over HTTPS it also forbids plain HTTP from then on
(``Strict-Transport-Security``); ``index.html`` is never cached, the files of
``assets/`` (their names carry a hash of their content) are cached for a year. The one
exception to "this origin only" is on the official server, whose pages call the
directory's admin API from the browser: ``connect-src`` also allows the directory's
origin (governance option ``directory_console_url``).

Pictures, sound and video, and nothing else, may also come from the page's own memory
(``blob:``): that is how it shows a file from a reported message, which it fetches from
the admin API and decrypts itself.
"""

from __future__ import annotations

import os
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any
from urllib.parse import urlsplit

from twisted.web.resource import Resource

if TYPE_CHECKING:
    from synapse.module_api import ModuleApi

PATH = "/admin"
INDEX = "index.html"
MAX_FILE_BYTES = 5 * 1024 * 1024
MAX_TOTAL_BYTES = 20 * 1024 * 1024
CONTENT_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json",
    ".map": "application/json",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".ico": "image/vnd.microsoft.icon",
    ".woff2": "font/woff2",
    ".txt": "text/plain; charset=utf-8",
}


def content_security_policy(connect: Sequence[str] = ()) -> str:
    """The pages' policy; ``connect`` are origins the pages may call besides their own.

    The last two directives (Trusted Types) make the browser refuse ``innerHTML`` and the
    like: the pages show what others wrote, and only ever as text.
    """
    return (
        "default-src 'none'; script-src 'self'; style-src 'self'; "
        "img-src 'self' data: blob:; media-src blob:; "
        f"font-src 'self'; connect-src {' '.join(("'self'", *connect))}; manifest-src 'self'; "
        "base-uri 'none'; form-action 'none'; frame-ancestors 'none'; "
        "require-trusted-types-for 'script'; trusted-types 'none'"
    )


CSP = content_security_policy()
HEADERS = {
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "no-referrer",
    "Cross-Origin-Opener-Policy": "same-origin",
    "Cross-Origin-Resource-Policy": "same-origin",
    "Permissions-Policy": "camera=(), microphone=(), geolocation=(), payment=()",
}
#: For a year, a browser that has been here does not ask this server over plain HTTP,
#: where anybody on the way could answer. Not for the names below this one.
HTTPS_ONLY = "max-age=31536000"
CACHE_INDEX = "no-store"
CACHE_ASSET = "public, max-age=31536000, immutable"
CACHE_OTHER = "no-cache"


@dataclass(frozen=True)
class ConsoleFile:
    body: bytes
    content_type: str


def load_files(root: str | os.PathLike[str]) -> dict[str, ConsoleFile]:
    """The files under ``root`` by their path relative to it, with ``/``."""
    base = Path(root)
    if not base.is_dir():
        raise ValueError(f"governance.admin_ui_dir {base} is not a directory")
    files: dict[str, ConsoleFile] = {}
    total = 0
    for dirpath, dirnames, filenames in os.walk(base, followlinks=False):
        dirnames[:] = sorted(d for d in dirnames if not d.startswith("."))
        for name in sorted(filenames):
            path = Path(dirpath, name)
            content_type = CONTENT_TYPES.get(path.suffix.lower())
            if name.startswith(".") or path.is_symlink() or content_type is None:
                continue
            size = path.stat().st_size
            total += size
            if size > MAX_FILE_BYTES or total > MAX_TOTAL_BYTES:
                raise ValueError("governance.admin_ui_dir holds files that are too large")
            files[path.relative_to(base).as_posix()] = ConsoleFile(path.read_bytes(), content_type)
    if INDEX not in files:
        raise ValueError(f"governance.admin_ui_dir {base} has no {INDEX}: run npm run build")
    return files


class ConsoleResource(Resource):
    """Synapse's resource for ``/admin``: a leaf, so it answers every path below it."""

    isLeaf = True

    def __init__(
        self, files: dict[str, ConsoleFile], connect: Sequence[str] = (), *, https: bool = False
    ) -> None:
        super().__init__()
        self._files = files
        self.headers = {"Content-Security-Policy": content_security_policy(connect), **HEADERS}
        if https:
            self.headers["Strict-Transport-Security"] = HTTPS_ONLY

    def _relative(self, request: Any) -> str | None:
        """The path below ``/admin/``; None for ``/admin`` itself."""
        path = request.path.decode("utf-8", "replace")
        if path == PATH:
            return None
        return path[len(PATH) + 1 :] if path.startswith(PATH + "/") else ""

    def render_GET(self, request: Any) -> bytes:
        for name, value in self.headers.items():
            request.setHeader(name, value)
        relative = self._relative(request)
        if relative is None:
            request.setResponseCode(308)
            request.setHeader("Location", PATH + "/")
            request.setHeader("Cache-Control", CACHE_OTHER)
            return b""
        name, cache = self._pick(relative)
        if name is None:
            request.setResponseCode(404)
            request.setHeader("Content-Type", "text/plain; charset=utf-8")
            request.setHeader("Cache-Control", CACHE_OTHER)
            return b"not found\n"
        found = self._files[name]
        request.setHeader("Content-Type", found.content_type)
        request.setHeader("Cache-Control", cache)
        return found.body

    def _pick(self, relative: str) -> tuple[str | None, str]:
        """Which file answers a path, and how long it may be cached."""
        if relative in ("", INDEX):
            return INDEX, CACHE_INDEX
        if relative in self._files:
            return relative, CACHE_ASSET if relative.startswith("assets/") else CACHE_OTHER
        if relative.startswith("assets/"):
            return None, CACHE_OTHER  # a missing script or style is not the page
        return INDEX, CACHE_INDEX  # one of the page's own routes


def register_console(api: ModuleApi, root: str, connect: Sequence[str] = ()) -> ConsoleResource:
    https = urlsplit(api.public_baseurl).scheme == "https"
    resource = ConsoleResource(load_files(root), connect, https=https)
    api.register_web_resource(PATH, resource)
    return resource
