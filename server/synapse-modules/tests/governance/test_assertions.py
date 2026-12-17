# SPDX-License-Identifier: AGPL-3.0-only
"""Assertions for the directory's admin API: POST /_usir/admin/v1/directory_assertion.

Only a server with the key has the route; the assertion is signed as
contracts/formats/signing.md says, names no account, lives five minutes and never past
the backend session; the first one of a session goes into the governance log. The
answer says where the backend's browser reaches the directory. The fixture of
server/directory/tests/fixtures/ pins the module's assertions to what the directory
accepts.
"""

from __future__ import annotations

import base64
import json
import logging
import re
from pathlib import Path
from typing import Any

import pytest
import yaml
from synapse.api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, AdminSession, Group
from usir_synapse.common.signing import (
    b64url,
    b64url_decode,
    canonical_json,
    decode_public_key,
    parse_json,
    verify,
)
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance import Governance
from usir_synapse.governance.assertions import (
    CTX,
    LIFETIME_MS,
    AssertionKey,
    DirectoryAssertions,
    main,
    parse_console_url,
    session_id_of,
)

HERE = "usir.test"
DIRECTORY = "https://directory.usir.test"
SEED = bytes(range(100, 132))
KEY = base64.b64encode(SEED).decode()
NOW = 1_765_900_000_000
FIXTURE = Path(__file__).parents[3] / "directory/tests/fixtures/directory_assertion.json"
CONTRACT = Path(__file__).parents[4] / "contracts/http/admin-governance.yaml"
FIELDS = {"v", "ctx", "issuer", "audience", "session_id", "key_id", "issued_ts", "expires_ts"}


class Sessions:
    """Two operators' sessions; ``short`` ends in two minutes."""

    async def verify(self, token: str) -> AdminSession | None:
        sessions = {
            "ak": AdminSession(session_id="0123456789abcdef", actor="ak", expires_ts=2**50),
            "bo": AdminSession(session_id="fedcba9876543210", actor="bo", expires_ts=2**50),
            "short": AdminSession(
                session_id="00112233aabbccdd", actor="ak", expires_ts=NOW + 2 * 60 * 1000
            ),
        }
        return sessions.get(token)


class Official:
    def __init__(
        self,
        governance: dict[str, Any] | None = None,
        *,
        directory: bool = True,
        directory_url: str = DIRECTORY,
    ) -> None:
        self.api = FakeModuleApi(server_name=HERE)
        self.api.clock.now_ms = NOW
        config: dict[str, Any] = {
            "subpackages": ["governance"],
            "governance": {"directory_assertion_key": KEY} if governance is None else governance,
        }
        if directory:
            config["subpackages"].append("directory")
            config["directory"] = {"url": directory_url}
        self.module = UsirModule(  # type: ignore[arg-type]
            UsirModule.parse_config(config), self.api, http=FakeAdminApi(self.api)
        )
        self.module.ctx.router.install_admin_sessions(Sessions(), owner="test")
        assert resolve(self.module.started)

    @property
    def governance(self) -> Governance:
        part = self.module.part("governance")
        assert isinstance(part, Governance)
        return part

    def call(
        self, body: Any = None, *, cookie: str | None = "ak", raw: bytes | None = None
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            "POST",
            constants.HTTP_ADMIN_V1 + "/directory_assertion",
            json_body=body,
            body=raw,
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
        )
        try:
            return resolve(self.module.ctx.router.dispatch(Group.ADMIN, request))  # type: ignore[arg-type]
        except SynapseError as e:
            return e.code, {"errcode": e.errcode}

    def actions(self) -> list[tuple[str, str, str]]:
        rows = resolve(self.governance.log.recent())
        return [(a.actor, a.action, a.target) for a in reversed(rows)]


def opened(token: str) -> dict[str, Any]:
    """The assertion inside a bearer token, checked to be canonical JSON."""
    raw = b64url_decode(token)
    obj = parse_json(raw.decode("utf-8"))
    assert canonical_json(obj) == raw
    return obj


def test_the_official_server_signs_assertions_for_the_directory() -> None:
    official = Official()
    status, body = official.call({"v": 1})
    assert status == 200
    assert set(body) == {"v", "assertion", "expires_ts", "directory_url"}
    assert body["directory_url"] == DIRECTORY
    assert len(body["assertion"]) <= 2048
    assertion = opened(body["assertion"])
    assert set(assertion) == FIELDS | {"sig"}
    key = AssertionKey(SEED)
    assert assertion == {
        "v": 1,
        "ctx": CTX,
        "issuer": HERE,
        "audience": "directory.usir.test",
        "session_id": session_id_of("0123456789abcdef"),
        "key_id": key.key_id,
        "issued_ts": NOW,
        "expires_ts": NOW + LIFETIME_MS,
        "sig": assertion["sig"],
    }
    assert body["expires_ts"] == NOW + LIFETIME_MS
    verify(assertion, CTX, decode_public_key(key.public_key))
    # No body is the same.
    status, again = official.call(raw=b"")
    assert status == 200
    assert again == body


def test_session_ids_name_backend_sessions_not_people() -> None:
    official = Official()
    ak = opened(official.call()[1]["assertion"])["session_id"]
    official.api.clock.advance(60_000)
    ak_later = opened(official.call()[1]["assertion"])["session_id"]
    bo = opened(official.call(cookie="bo")[1]["assertion"])["session_id"]
    assert ak == ak_later != bo
    for session_id in (ak, bo):
        assert len(session_id) == 22
        assert len(b64url_decode(session_id)) == 16
    token = official.call()[1]["assertion"]
    raw = b64url_decode(token).decode("utf-8")
    assert "ak" not in json.loads(raw).values()
    assert "0123456789abcdef" not in raw
    # The first assertion of each session goes into the governance log, once.
    assert official.actions() == [
        ("ak", "directory.session", ak),
        ("bo", "directory.session", bo),
    ]


def test_assertions_never_outlive_the_backend_session() -> None:
    official = Official()
    status, body = official.call(cookie="short")
    assert status == 200
    assert body["expires_ts"] == NOW + 2 * 60 * 1000
    assert opened(body["assertion"])["expires_ts"] == NOW + 2 * 60 * 1000


def test_only_backend_sessions_get_assertions() -> None:
    official = Official()
    for cookie, errcode in (
        (None, "USIR_ADMIN_SESSION_REQUIRED"),
        ("x", "USIR_ADMIN_SESSION_INVALID"),
    ):
        assert official.call(cookie=cookie) == (401, {"errcode": errcode})
    assert official.call({"v": 2})[0] == 400
    assert official.call({"x": 1})[0] == 400
    assert official.actions() == []


def test_servers_without_the_key_have_no_such_route() -> None:
    for official in (Official({}), Official({}, directory=False)):
        assert official.call() == (404, {"errcode": "M_UNRECOGNIZED"})
        assert official.governance.assertions is None


def test_the_key_comes_from_the_configuration(tmp_path: Path) -> None:
    path = tmp_path / "directory_assertion_key"
    path.write_text(b64url(SEED) + "\n", encoding="ascii")
    official = Official({"directory_assertion_key_path": str(path)})
    assertions = official.governance.assertions
    assert assertions is not None
    assert assertions.key.public_key == AssertionKey(SEED).public_key
    bad = tmp_path / "short"
    bad.write_text(base64.b64encode(bytes(31)).decode(), encoding="ascii")
    for governance, message in (
        (
            {"directory_assertion_key": KEY, "directory_assertion_key_path": str(path)},
            "not both",
        ),
        ({"directory_assertion_key_path": str(tmp_path / "missing")}, "cannot be read"),
        ({"directory_assertion_key_path": str(bad)}, "32 bytes"),
        ({"directory_assertion_key": "not base64!"}, "base64"),
        ({"directory_assertion_key": 7}, "base64"),
        ({"directory_assertion_key_path": 7}, "path"),
        ({"directory_assertion_keys": KEY}, "no options"),
    ):
        with pytest.raises(ValueError, match=message):
            Official(governance)
    with pytest.raises(ValueError, match="directory section"):
        Official(directory=False)


def test_the_key_id_comes_from_the_public_key() -> None:
    one, other = AssertionKey(SEED), AssertionKey(bytes(32))
    assert one.key_id != other.key_id
    assert one.key_id == AssertionKey.parse(b64url(SEED)).key_id
    assert len(one.key_id) == 16
    assert one.directory_line() == f'"{one.key_id}" = "{one.public_key}"'


def test_the_command_prints_the_line_for_the_directory(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "key"
    path.write_text(KEY, encoding="ascii")
    assert main([str(path)]) == 0
    assert capsys.readouterr().out == AssertionKey(SEED).directory_line() + "\n"
    assert main([]) == 2
    assert main([str(tmp_path / "missing")]) == 1
    assert "cannot be read" in capsys.readouterr().err


def test_the_start_up_log_names_the_key_but_not_the_seed(
    caplog: pytest.LogCaptureFixture,
) -> None:
    with caplog.at_level(logging.INFO, logger="usir_synapse.governance"):
        Official()
    key = AssertionKey(SEED)
    assert key.directory_line() in caplog.text
    assert KEY not in caplog.text and b64url(SEED) not in caplog.text


def test_the_directory_accepts_what_the_module_signs() -> None:
    """The fixture the directory's tests check (src/admin.rs) is what this module signs."""
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    key = AssertionKey(b64url_decode(fixture["seed"]))
    assert (key.key_id, key.public_key) == (fixture["key_id"], fixture["public_key"])
    assert session_id_of(fixture["admin_session_id"]) == fixture["session_id"]
    signer = DirectoryAssertions(
        key,
        fixture["issuer"],
        fixture["audience"],
        log=None,  # type: ignore[arg-type]
        clock_ms=lambda: fixture["now"],
        console_url=f"https://{fixture['audience']}",
    )
    token, expires_ts = signer.assertion(
        fixture["session_id"], fixture["now"], fixture["session_expires_ts"]
    )
    assert (token, expires_ts) == (fixture["token"], fixture["expires_ts"])


def test_the_backend_learns_where_its_browser_reaches_the_directory() -> None:
    """By default the directory section's url; the option for when the module reaches the
    directory at an address the browser does not, as in the dev environment."""
    for option, url, origin in (
        (None, DIRECTORY, DIRECTORY),
        ("http://127.0.0.1:8092/", "http://127.0.0.1:8092", "http://127.0.0.1:8092"),
        (
            "https://Dir.Example.ORG:8443/usir/",
            "https://dir.example.org:8443/usir",
            "https://dir.example.org:8443",
        ),
        (
            "https://dir.example.org:443",
            "https://dir.example.org:443",
            "https://dir.example.org:443",
        ),
    ):
        governance = {"directory_assertion_key": KEY}
        if option is not None:
            governance["directory_console_url"] = option
        official = Official(governance)
        assert official.call()[1]["directory_url"] == url
        assert re.fullmatch(contract_pattern(), url)
        assertions = official.governance.assertions
        assert assertions is not None
        assert assertions.console_origin == origin


def contract_pattern() -> str:
    """The pattern of directory_url in admin-governance.yaml."""
    spec = yaml.safe_load(CONTRACT.read_text(encoding="utf-8"))
    answer = spec["paths"]["/_usir/admin/v1/directory_assertion"]["post"]["responses"]["200"]
    schema = answer["content"]["application/json"]["schema"]
    return str(schema["properties"]["directory_url"]["pattern"])


@pytest.mark.parametrize(
    "value",
    [
        "",
        7,
        "directory.usir.test",
        "ftp://directory.usir.test",
        "https://ak@directory.usir.test",
        "https://ak:pw@directory.usir.test",
        "https://directory.usir.test/?x=1",
        "https://directory.usir.test/#x",
        "https://directory.usir.test?",
        "https://[fd00::1]:8092",
        "https://directory.usir.test:99999",
        "https://directory.usir.test:port",
        "https:///admin",
        "https://dir ectory.usir.test",
        "https://directory.usir.test/a b",
        "https://directory.usir.test/%2e%2e",
        "https://directory.usir.test/a;b",
        "https://-directory.usir.test",
        "https://directory.usir.test.",
    ],
)
def test_the_browser_address_of_the_directory_is_checked(value: object) -> None:
    with pytest.raises(ValueError, match="must be an http or https URL"):
        parse_console_url(value)
    with pytest.raises(ValueError, match="must be an http or https URL"):
        Official({"directory_assertion_key": KEY, "directory_console_url": value})


def test_the_browser_address_needs_the_key_and_a_usable_default() -> None:
    with pytest.raises(ValueError, match="needs directory_assertion_key_path"):
        Official({"directory_console_url": "http://127.0.0.1:8092"})
    # The module reaches this directory at an address that no CSP source can name.
    inner = "http://[fd00::1]:8090"
    with pytest.raises(ValueError, match="directory_console_url is needed"):
        Official(directory_url=inner)
    governance = {"directory_assertion_key": KEY, "directory_console_url": DIRECTORY}
    assert Official(governance, directory_url=inner).call()[1]["directory_url"] == DIRECTORY
