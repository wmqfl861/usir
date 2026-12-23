# SPDX-License-Identifier: AGPL-3.0-only
"""The pages of the governance backend at /admin/: which files, which headers."""

from __future__ import annotations

from pathlib import Path

import pytest

from usir_synapse import UsirModule
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.console import (
    CACHE_ASSET,
    CACHE_INDEX,
    CSP,
    HTTPS_ONLY,
    MAX_FILE_BYTES,
    ConsoleResource,
    content_security_policy,
    load_files,
)

INDEX_HTML = b"<!doctype html><title>U</title>"
SCRIPT = b"console.log(1)"


class Request:
    def __init__(self, path: str) -> None:
        self.path = path.encode()
        self.code = 200
        self.headers: dict[str, str] = {}

    def setHeader(self, name: str, value: str) -> None:
        self.headers[name] = value

    def setResponseCode(self, code: int) -> None:
        self.code = code


@pytest.fixture
def build(tmp_path: Path) -> Path:
    root = tmp_path / "dist"
    (root / "assets").mkdir(parents=True)
    (root / "index.html").write_bytes(INDEX_HTML)
    (root / "assets" / "index-abc123.js").write_bytes(SCRIPT)
    (root / "assets" / "index-def456.css").write_bytes(b"body{}")
    (root / "favicon.svg").write_bytes(b"<svg/>")
    (root / ".env").write_bytes(b"SECRET=1")
    (root / ".git").mkdir()
    (root / ".git" / "config.txt").write_bytes(b"x")
    (root / "notes.py").write_bytes(b"print(1)")
    secret = tmp_path / "secret.txt"
    secret.write_bytes(b"outside")
    (root / "link.txt").symlink_to(secret)
    return root


def get(resource: ConsoleResource, path: str) -> tuple[Request, bytes]:
    request = Request(path)
    return request, resource.render_GET(request)


def test_only_the_files_of_the_build_are_loaded(build: Path) -> None:
    files = load_files(build)
    assert sorted(files) == [
        "assets/index-abc123.js",
        "assets/index-def456.css",
        "favicon.svg",
        "index.html",
    ]
    assert files["assets/index-abc123.js"].content_type == "text/javascript; charset=utf-8"


def test_a_directory_without_index_html_is_refused(build: Path) -> None:
    (build / "index.html").unlink()
    with pytest.raises(ValueError, match="npm run build"):
        load_files(build)


def test_a_missing_directory_is_refused(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="not a directory"):
        load_files(tmp_path / "nowhere")


def test_files_that_are_too_large_are_refused(build: Path) -> None:
    (build / "assets" / "big.js").write_bytes(b"x" * (MAX_FILE_BYTES + 1))
    with pytest.raises(ValueError, match="too large"):
        load_files(build)


def test_the_page_answers_with_strict_headers_and_is_never_cached(build: Path) -> None:
    resource = ConsoleResource(load_files(build))
    request, body = get(resource, "/admin/")
    assert (request.code, body) == (200, INDEX_HTML)
    headers = request.headers
    assert headers["Content-Type"] == "text/html; charset=utf-8"
    assert headers["Content-Security-Policy"] == CSP
    assert "frame-ancestors 'none'" in CSP and "script-src 'self'" in CSP
    assert "unsafe-inline" not in CSP and "unsafe-eval" not in CSP
    assert headers["Cache-Control"] == CACHE_INDEX
    assert headers["Referrer-Policy"] == "no-referrer"
    assert headers["X-Content-Type-Options"] == "nosniff"
    assert headers["X-Frame-Options"] == "DENY"


@pytest.mark.parametrize(
    "path",
    ["/admin/index.html", "/admin/accounts", "/admin/accounts/@uaaaa:hs1.usir.test", "/admin/.env"],
)
def test_the_pages_own_routes_answer_the_page(build: Path, path: str) -> None:
    request, body = get(ConsoleResource(load_files(build)), path)
    assert (request.code, body) == (200, INDEX_HTML)
    assert request.headers["Cache-Control"] == CACHE_INDEX


def test_hashed_assets_are_cached_for_a_year(build: Path) -> None:
    request, body = get(ConsoleResource(load_files(build)), "/admin/assets/index-abc123.js")
    assert (request.code, body) == (200, SCRIPT)
    assert request.headers["Cache-Control"] == CACHE_ASSET
    assert request.headers["Content-Security-Policy"] == CSP


@pytest.mark.parametrize(
    "path", ["/admin/assets/missing.js", "/admin/assets/../.env", "/admin/assets/.git/config.txt"]
)
def test_missing_assets_are_not_found(build: Path, path: str) -> None:
    request, body = get(ConsoleResource(load_files(build)), path)
    assert request.code == 404 and body == b"not found\n"
    assert request.headers["Content-Type"] == "text/plain; charset=utf-8"


def test_without_the_slash_the_page_redirects(build: Path) -> None:
    request, body = get(ConsoleResource(load_files(build)), "/admin")
    assert (request.code, body) == (308, b"")
    assert request.headers["Location"] == "/admin/"


def module(
    config: dict[str, object], directory: str | None = None, public_baseurl: str | None = None
) -> tuple[FakeModuleApi, UsirModule]:
    api = FakeModuleApi(public_baseurl=public_baseurl)
    full: dict[str, object] = {"subpackages": ["governance"], "governance": config}
    if directory is not None:
        full = {
            "subpackages": ["governance", "directory"],
            "governance": config,
            "directory": {"url": directory},
        }
    mod = UsirModule(  # type: ignore[arg-type]
        UsirModule.parse_config(full),
        api,
        http=FakeAdminApi(api),
    )
    assert resolve(mod.started)
    return api, mod


def directives(policy: str) -> dict[str, str]:
    return dict(d.strip().split(" ", 1) for d in policy.split(";"))


def test_other_origins_are_only_ever_added_to_connect_src() -> None:
    plain, wider = directives(CSP), directives(content_security_policy(["https://d.example"]))
    assert plain["connect-src"] == "'self'"
    assert wider["connect-src"] == "'self' https://d.example"
    assert {k: v for k, v in wider.items() if k != "connect-src"} == {
        k: v for k, v in plain.items() if k != "connect-src"
    }


def test_a_reported_file_can_be_shown_from_memory_and_never_run() -> None:
    """The page makes a blob: address of it. A script, frame or object from there would act
    with the operator's session."""
    policy = directives(CSP)
    assert {name for name, sources in policy.items() if "blob:" in sources.split()} == {
        "img-src",
        "media-src",
    }
    assert policy["default-src"] == "'none'"
    assert not {"frame-src", "child-src", "object-src", "worker-src"} & set(policy)


def test_no_script_of_the_page_can_turn_text_into_markup() -> None:
    policy = directives(CSP)
    assert policy["require-trusted-types-for"] == "'script'"
    assert policy["trusted-types"] == "'none'"


@pytest.mark.parametrize(
    ("public_baseurl", "header"),
    [("https://hs1.usir.test/", HTTPS_ONLY), ("http://127.0.0.1:8008/", None)],
)
def test_plain_http_is_over_where_the_server_has_https(
    build: Path, public_baseurl: str, header: str | None
) -> None:
    api, _ = module({"admin_ui_dir": str(build)}, public_baseurl=public_baseurl)
    for path in ("/admin/", "/admin", "/admin/assets/index-abc123.js", "/admin/assets/no.js"):
        request, _ = get(api.resources["/admin"], path)
        assert request.headers.get("Strict-Transport-Security") == header


def test_the_official_servers_pages_may_call_the_directory(build: Path) -> None:
    """Only with the assertion key: the pages call the directory's admin API."""
    key = "ZGlyZWN0b3J5IGFzc2VydGlvbiBrZXkgZm9yIHRlc3Q="  # 32 bytes
    for config, directory, connect in (
        ({}, "http://directory:8090", "'self'"),
        (
            {"directory_assertion_key": key},
            "https://dir.example.org/",
            "'self' https://dir.example.org",
        ),
        (
            {"directory_assertion_key": key, "directory_console_url": "http://127.0.0.1:8092/"},
            "http://directory:8090",
            "'self' http://127.0.0.1:8092",
        ),
    ):
        api, _ = module({"admin_ui_dir": str(build), **config}, directory)
        request, _ = get(api.resources["/admin"], "/admin/")
        assert directives(request.headers["Content-Security-Policy"])["connect-src"] == connect
        request, _ = get(api.resources["/admin"], "/admin/assets/index-abc123.js")
        assert directives(request.headers["Content-Security-Policy"])["connect-src"] == connect


def test_the_module_serves_the_pages_from_admin_ui_dir(build: Path) -> None:
    api, mod = module({"admin_ui_dir": str(build)})
    part = mod.part("governance")
    assert isinstance(part, Governance)
    assert api.resources["/admin"] is part.console


def test_without_admin_ui_dir_there_are_no_pages() -> None:
    api, _ = module({})
    assert "/admin" not in api.resources


def test_unknown_options_are_refused() -> None:
    with pytest.raises(ValueError, match="has no options"):
        module({"admin_ui": "/somewhere"})
