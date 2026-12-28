# SPDX-License-Identifier: AGPL-3.0-only
"""The back end's command line (usir_synapse.auth.admin_cli), against a stub server.

tests/integration/test_synapse.py runs it against a real Synapse.
"""

from __future__ import annotations

import io
import json
import threading
from collections.abc import Callable, Iterator
from dataclasses import dataclass
from email import message_from_bytes
from email.utils import parsedate_to_datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

import pytest

from tests.auth.harness import ADMIN_LINK_KEY
from tests.auth.smtp_sink import SmtpSink
from usir_synapse.auth.admin import LINK_TTL_MS, AdminLinkKey, read_link_token
from usir_synapse.auth.admin_cli import (
    DAY_MS,
    config_line,
    invite_line,
    load_synapse_config,
    main,
    parse_value,
    settings_from,
)

KEY = AdminLinkKey.parse(ADMIN_LINK_KEY)
SERVER = "hs1.usir.test"
NOW = 1_800_000_000_000
ADMIN = "/_usir/admin/v1"
COOKIE = "c00kie-value"


@dataclass
class Seen:
    method: str
    path: str
    headers: dict[str, str]
    body: Any


Answer = tuple[int, dict[str, Any], dict[str, str]]


class Stub:
    """An HTTP server that records each request and answers with ``answer(seen)``."""

    def __init__(self, answer: Callable[[Seen], Answer]) -> None:
        self.seen: list[Seen] = []
        stub = self

        class Handler(BaseHTTPRequestHandler):
            def _handle(self) -> None:
                length = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(length) if length else b""
                seen = Seen(
                    self.command,
                    self.path,
                    {k.lower(): v for k, v in self.headers.items()},
                    json.loads(raw) if raw else None,
                )
                stub.seen.append(seen)
                status, body, headers = answer(seen)
                data = json.dumps(body).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                for name, value in headers.items():
                    self.send_header(name, value)
                self.end_headers()
                self.wfile.write(data)

            do_GET = do_POST = do_PATCH = do_PUT = do_DELETE = _handle

            def log_message(self, *args: Any) -> None:
                pass

        self._server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self._server.server_address[1]}"
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)

    def __enter__(self) -> Stub:
        self._thread.start()
        return self

    def __exit__(self, *exc: object) -> None:
        self._server.shutdown()
        self._server.server_close()

    def calls(self) -> list[tuple[str, str]]:
        return [(seen.method, seen.path) for seen in self.seen]


def backend(routes: dict[tuple[str, str], Answer]) -> Callable[[Seen], Answer]:
    """Session routes that work, plus ``routes``; anything else is 404."""

    def answer(seen: Seen) -> Answer:
        key = (seen.method, seen.path)
        if key in routes:
            return routes[key]
        if key == ("POST", ADMIN + "/session"):
            cookie = f"usir_admin_session={COOKIE}; Path=/_usir/admin/; HttpOnly; Secure"
            return 200, {"v": 1, "expires_ts": NOW + 1}, {"Set-Cookie": cookie}
        if key == ("DELETE", ADMIN + "/session"):
            return 200, {"v": 1}, {}
        return 404, {"errcode": "M_UNRECOGNIZED", "error": "Unrecognized request"}, {}

    return answer


@pytest.fixture
def config(tmp_path: Path) -> Path:
    return write_config(tmp_path / "homeserver.yaml")


def write_config(path: Path, **top: Any) -> Path:
    auth = top.pop("auth", {"admin_link_key": ADMIN_LINK_KEY})
    config = {
        "server_name": SERVER,
        "modules": [{"module": "usir_synapse.UsirModule", "config": {"auth": auth}}],
        **top,
    }
    path.write_text(json.dumps(config))
    return path


def run(*argv: str, stub: Stub | None = None) -> tuple[int, str, str]:
    out, err = io.StringIO(), io.StringIO()
    args = list(argv)
    if stub is not None:
        args[2:2] = ["--url", stub.url]
    status = main(args, out=out, err=err, clock_ms=lambda: NOW)
    return status, out.getvalue(), err.getvalue()


# -- the login link ---------------------------------------------------------------------


def test_link_prints_a_link_for_the_admin_ui(config: Path) -> None:
    status, out, err = run("-c", str(config), "link", "--name", "ak")
    assert status == 0
    prefix = "https://hs1.usir.test/admin/#link="
    assert out.startswith(prefix) and out.endswith("\n")
    found = read_link_token(KEY, SERVER, out[len(prefix) :].strip(), NOW)
    assert (found.actor, found.expires_ts) == ("ak", NOW + LINK_TTL_MS)
    assert "只能用一次" in err


def test_link_lifetimes_and_names(tmp_path: Path) -> None:
    config = write_config(tmp_path / "h.yaml", public_baseurl="https://chat.example.org")
    status, out, _ = run("-c", str(config), "link", "--name", "ops.2", "--minutes", "60")
    assert status == 0 and out.startswith("https://chat.example.org/admin/#link=")
    token = out.strip().split("#link=", 1)[1]
    assert read_link_token(KEY, SERVER, token, NOW).expires_ts == NOW + 3_600_000
    for bad in (["--name", "Ak"], ["--name", "ak", "--minutes", "0"], ["--minutes", "5"]):
        with pytest.raises(SystemExit) as raised:
            run("-c", str(config), "link", *bad)
        assert raised.value.code == 2


# -- reading Synapse's config ---------------------------------------------------------------


def test_config_files_merge_like_synapse(tmp_path: Path) -> None:
    key_file = tmp_path / "admin_link.key"
    key_file.write_text(ADMIN_LINK_KEY + "\n")
    directory = tmp_path / "conf.d"
    directory.mkdir()
    write_config(directory / "10-base.yaml", auth={"admin_link_key_path": str(key_file)})
    (directory / "20-url.yaml").write_text("public_baseurl: https://chat.example.org/\n")
    (directory / "30-notes.txt").write_text("server_name: ignored.example\n")
    (directory / "40-empty.yaml").write_text("")
    later = tmp_path / "later.yaml"
    later.write_text("server_name: hs2.usir.test\n")
    settings = settings_from(load_synapse_config([str(directory)]))
    assert (settings.server_name, settings.public_baseurl) == (SERVER, "https://chat.example.org/")
    assert settings.api_base_url == "http://127.0.0.1:8008"  # the module's default
    assert settings.link_key.mac(SERVER, b"x") == KEY.mac(SERVER, b"x")
    merged = load_synapse_config([str(directory), str(later)])
    assert merged["server_name"] == "hs2.usir.test"
    assert settings_from(merged, "http://127.0.0.1:9000/").api_base_url == "http://127.0.0.1:9000"


def test_the_module_config_gives_the_listener(tmp_path: Path) -> None:
    path = tmp_path / "h.yaml"
    path.write_text(
        json.dumps(
            {
                "server_name": SERVER,
                "modules": [
                    {"module": "usir_synapse_dev.DevLoginModule", "config": {}},
                    {
                        "module": "usir_synapse.module.UsirModule",
                        "config": {
                            "admin_api_base_url": "http://synapse:8008/",
                            "auth": {"admin_link_key": ADMIN_LINK_KEY},
                        },
                    },
                ],
            }
        )
    )
    settings = settings_from(load_synapse_config([str(path)]))
    assert settings.api_base_url == "http://synapse:8008"
    assert settings.public_baseurl == "https://hs1.usir.test/"


@pytest.mark.parametrize(
    ("content", "message"),
    [
        ({"modules": []}, "server_name"),
        ({"server_name": SERVER}, "UsirModule"),
        ({"server_name": SERVER, "modules": [{"module": "other.Module"}]}, "UsirModule"),
        (
            {"server_name": SERVER, "modules": [{"module": "usir_synapse.UsirModule"}]},
            "auth.admin_link_key_path",
        ),
        (
            {
                "server_name": SERVER,
                "modules": [
                    {
                        "module": "usir_synapse.UsirModule",
                        "config": {
                            "auth": {"admin_link_key": ADMIN_LINK_KEY, "admin_link_key_path": "x"}
                        },
                    }
                ],
            },
            "not both",
        ),
        (
            {
                "server_name": SERVER,
                "modules": [
                    {
                        "module": "usir_synapse.UsirModule",
                        "config": {"auth": {"admin_link_key": "x"}},
                    }
                ],
            },
            "admin_link_key",
        ),
    ],
)
def test_config_errors(tmp_path: Path, content: dict[str, Any], message: str) -> None:
    path = tmp_path / "h.yaml"
    path.write_text(json.dumps(content))
    status, out, err = run("-c", str(path), "link", "--name", "ak")
    assert (status, out) == (2, "")
    assert message in err


def test_unreadable_configs(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    broken = tmp_path / "broken.yaml"
    broken.write_text("server_name: [unclosed\n")
    assert run("-c", str(broken), "link", "--name", "ak")[0] == 2
    assert run("-c", str(tmp_path / "missing.yaml"), "link", "--name", "ak")[0] == 2
    monkeypatch.delenv("SYNAPSE_CONFIG_PATH", raising=False)
    status, _, err = run("link", "--name", "ak")
    assert status == 2 and "-c" in err
    monkeypatch.setenv("SYNAPSE_CONFIG_PATH", str(write_config(tmp_path / "env.yaml")))
    assert run("link", "--name", "ak")[0] == 0


# -- commands that talk to the server --------------------------------------------------------


CONFIG = {
    "v": 1,
    "values": {
        "auth.invite_code_required": {"value": False, "default": False, "type": "boolean"},
        "auth.pow_difficulty_key": {
            "value": 8,
            "default": 8,
            "type": "integer",
            "min": 0,
            "max": 24,
        },
    },
}


def test_a_command_logs_in_makes_its_call_and_logs_out(config: Path) -> None:
    with Stub(backend({("GET", ADMIN + "/config"): (200, CONFIG, {})})) as stub:
        status, out, err = run("-c", str(config), "config", "get", stub=stub)
    assert (status, err) == (0, "")
    assert stub.calls() == [
        ("POST", ADMIN + "/session"),
        ("GET", ADMIN + "/config"),
        ("DELETE", ADMIN + "/session"),
    ]
    login, get, logout = stub.seen
    assert login.headers["content-type"] == "application/json" and "cookie" not in login.headers
    assert read_link_token(KEY, SERVER, login.body["link_token"], NOW).actor == "cli"
    for seen in (get, logout):
        assert seen.headers["cookie"] == f"usir_admin_session={COOKIE}"
        assert "content-type" not in seen.headers and "origin" not in seen.headers
    assert out.splitlines() == [
        "auth.invite_code_required = false  （默认 false）",
        "auth.pow_difficulty_key = 8  （默认 8，0 到 24）",
    ]


@pytest.mark.parametrize(("ended", "line"), [(2, "已经结束 2 个后台登录"), (0, "没有人登录着后台")])
def test_ending_every_login_to_the_back_end(config: Path, ended: int, line: str) -> None:
    routes = {("DELETE", ADMIN + "/sessions"): (200, {"v": 1, "ended": ended}, {})}
    with Stub(backend(routes)) as stub:
        status, out, err = run("-c", str(config), "logout-operators", "--name", "ak", stub=stub)
    assert (status, err) == (0, "")
    assert stub.calls() == [
        ("POST", ADMIN + "/session"),
        ("DELETE", ADMIN + "/sessions"),
        ("DELETE", ADMIN + "/session"),
    ]
    assert read_link_token(KEY, SERVER, stub.seen[0].body["link_token"], NOW).actor == "ak"
    first, second = out.splitlines()
    assert first == line
    assert "以前签发的登录链接也都作废了" in second and "usir-admin link --name" in second
    with Stub(backend(routes)) as stub:
        _, out, _ = run("-c", str(config), "logout-operators", "--json", stub=stub)
    assert json.loads(out) == {"v": 1, "ended": ended}


def test_names_and_json_output(config: Path) -> None:
    with Stub(backend({("GET", ADMIN + "/config"): (200, CONFIG, {})})) as stub:
        status, out, _ = run(
            "-c",
            str(config),
            "config",
            "get",
            "auth.pow_difficulty_key",
            "--json",
            "--name",
            "ak",
            stub=stub,
        )
    assert status == 0
    assert json.loads(out) == {
        "auth.pow_difficulty_key": CONFIG["values"]["auth.pow_difficulty_key"]
    }
    assert read_link_token(KEY, SERVER, stub.seen[0].body["link_token"], NOW).actor == "ak"
    with Stub(backend({("GET", ADMIN + "/config"): (200, CONFIG, {})})) as stub:
        status, _, err = run("-c", str(config), "config", "get", "auth.nothing", stub=stub)
    assert status == 2 and "auth.nothing" in err
    assert stub.calls()[-1] == ("DELETE", ADMIN + "/session")


def test_refusals_are_reported_and_the_session_still_ends(config: Path) -> None:
    refusal = {"errcode": "M_INVALID_PARAM", "error": "auth.registration_key must be a bool"}
    routes = {("PATCH", ADMIN + "/config"): (400, refusal, {})}
    with Stub(backend(routes)) as stub:
        status, out, err = run(
            "-c", str(config), "config", "set", "auth.registration_key=maybe", stub=stub
        )
    assert (status, out) == (1, "")
    assert "400 M_INVALID_PARAM auth.registration_key must be a bool" in err
    assert stub.seen[1].body == {"v": 1, "values": {"auth.registration_key": "maybe"}}
    assert stub.calls()[-1] == ("DELETE", ADMIN + "/session")


def test_without_a_session_nothing_else_is_called(config: Path) -> None:
    refusal = {"errcode": "USIR_ADMIN_SESSION_INVALID", "error": "the link expired"}
    with Stub(backend({("POST", ADMIN + "/session"): (401, refusal, {})})) as stub:
        status, _, err = run("-c", str(config), "invite", "list", stub=stub)
    assert status == 1 and "USIR_ADMIN_SESSION_INVALID" in err
    assert stub.calls() == [("POST", ADMIN + "/session")]
    with Stub(backend({("POST", ADMIN + "/session"): (200, {"v": 1}, {})})) as stub:
        status, _, err = run("-c", str(config), "invite", "list", stub=stub)
    assert status == 1 and "会话" in err  # no cookie in the answer


def test_redirects_and_proxy_settings_are_ignored(
    config: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    for name in ("HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy", "ALL_PROXY"):
        monkeypatch.setenv(name, "http://127.0.0.1:9")
    for name in ("NO_PROXY", "no_proxy"):
        monkeypatch.delenv(name, raising=False)
    with Stub(backend({})) as elsewhere:
        moved = (302, {}, {"Location": elsewhere.url + ADMIN + "/session"})
        with Stub(backend({("POST", ADMIN + "/session"): moved})) as stub:
            status, _, err = run("-c", str(config), "invite", "list", stub=stub)
        assert status == 1 and "302" in err
        assert elsewhere.seen == []
        routes = {("GET", ADMIN + "/invite_codes"): (200, {"v": 1, "items": []}, {})}
        with Stub(backend(routes)) as stub:
            assert run("-c", str(config), "invite", "list", stub=stub)[0] == 0  # no proxy


def test_unreachable_server(config: Path) -> None:
    status, _, err = run("-c", str(config), "--url", "http://127.0.0.1:9", "invite", "list")
    assert status == 1 and "连不上 http://127.0.0.1:9" in err


# -- invite codes and tunables ------------------------------------------------------------


def invite(code: str, **fields: Any) -> dict[str, Any]:
    return {"v": 1, "code": code, "uses": 0, "created_ts": NOW, "revoked": False, **fields}


def test_invite_list_reads_every_page(config: Path) -> None:
    first = {"v": 1, "items": [invite("AAAA-AAAA-AAAA")], "next_cursor": "AAAAAAAAAAAA"}
    second = {"v": 1, "items": [invite("BBBB-BBBB-BBBB", uses=1, max_uses=1)]}
    routes = {
        ("GET", ADMIN + "/invite_codes"): (200, first, {}),
        ("GET", ADMIN + "/invite_codes?cursor=AAAAAAAAAAAA"): (200, second, {}),
    }
    with Stub(backend(routes)) as stub:
        status, out, _ = run("-c", str(config), "invite", "list", stub=stub)
    assert status == 0
    assert out.splitlines() == [
        "AAAA-AAAA-AAAA  已用 0/不限  不过期  可用",
        "BBBB-BBBB-BBBB  已用 1/1  不过期  已用完",
    ]


def test_invite_create_and_revoke(config: Path) -> None:
    created = invite("K7QM-2XRA-9WEH", max_uses=2, expires_ts=NOW + DAY_MS)
    routes = {
        ("POST", ADMIN + "/invite_codes"): (200, created, {}),
        ("DELETE", ADMIN + "/invite_codes/K7QM-2XRA-9WEH"): (200, {"v": 1}, {}),
        ("DELETE", ADMIN + "/invite_codes/k7qm%202xra"): (200, {"v": 1}, {}),
    }
    with Stub(backend(routes)) as stub:
        status, out, _ = run(
            "-c",
            str(config),
            "invite",
            "create",
            "--count",
            "3",
            "--max-uses",
            "2",
            "--days",
            "1",
            stub=stub,
        )
        assert status == 0 and out.splitlines() == ["K7QM-2XRA-9WEH"] * 3
        bodies = [seen.body for seen in stub.seen if seen.method == "POST"][1:]
        assert bodies == [{"v": 1, "max_uses": 2, "expires_ts": NOW + DAY_MS}] * 3
        status, out, _ = run(
            "-c", str(config), "invite", "revoke", "K7QM-2XRA-9WEH", "k7qm 2xra", stub=stub
        )
        assert status == 0 and out.splitlines() == [
            "K7QM-2XRA-9WEH 已撤销",
            "k7qm 2xra 已撤销",
        ]
    with pytest.raises(SystemExit):
        run("-c", str(config), "invite", "create", "--max-uses", "0")


def test_config_set_reads_values_as_json(config: Path) -> None:
    def answer(seen: Seen) -> Answer:
        if seen.method == "PATCH":
            values = {
                key: {"value": value, "default": value, "type": "string"}
                for key, value in seen.body["values"].items()
            }
            return 200, {"v": 1, "values": values}, {}
        return backend({})(seen)

    with Stub(answer) as stub:
        status, out, _ = run(
            "-c",
            str(config),
            "config",
            "set",
            "a.b=true",
            "c.d = 8",
            "e.f=strict",
            'g.h="8"',
            "i.j=0.5",
            stub=stub,
        )
    assert status == 0
    assert stub.seen[1].body == {
        "v": 1,
        "values": {"a.b": True, "c.d": 8, "e.f": "strict", "g.h": "8", "i.j": 0.5},
    }
    assert out.splitlines()[0] == "a.b = true  （默认 true）"
    status, _, err = run("-c", str(config), "config", "set", "novalue")
    assert status == 2 and "键=值" in err


def test_login_guard_remove(config: Path) -> None:
    path = ADMIN + "/accounts/%40someone%3Ahs1.usir.test/login_guard"
    with Stub(backend({("DELETE", path): (200, {"v": 1}, {})})) as stub:
        account = "@someone:hs1.usir.test"
        command = ("-c", str(config), "login-guard", "remove", account)
        status, out, err = run(*command, "--name", "ak", "--note", "当面核实", stub=stub)
        assert (status, err) == (0, "")
        assert out.startswith(f"{account} 的登录保护口令已经关掉")
        assert run(*command, stub=stub)[0] == 0
    asked = [seen for seen in stub.seen if seen.path == path]
    assert [seen.body for seen in asked] == [{"v": 1, "note": "当面核实"}, {"v": 1}]
    assert all(seen.headers["content-type"] == "application/json" for seen in asked)
    assert read_link_token(KEY, SERVER, stub.seen[0].body["link_token"], NOW).actor == "ak"


@pytest.mark.parametrize("given", ["+8613800138000", "alice@example.org", "@someone"])
def test_login_guard_remove_takes_an_account_id_only(config: Path, given: str) -> None:
    """A number or an address would stay in the shell's history."""
    with Stub(backend({})) as stub:
        status, out, err = run("-c", str(config), "login-guard", "remove", given, stub=stub)
    assert (status, out) == (2, "") and "@someone:example.org" in err
    assert stub.seen == []


def test_call_reaches_any_admin_endpoint(config: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    routes = {
        ("GET", ADMIN + "/reports?state=open"): (200, {"v": 1, "items": []}, {}),
        ("POST", ADMIN + "/blocked_servers"): (200, {"v": 1, "ok": True}, {}),
    }
    with Stub(backend(routes)) as stub:
        status, out, _ = run("-c", str(config), "call", "get", "/reports?state=open", stub=stub)
        assert status == 0 and json.loads(out) == {"v": 1, "items": []}
        monkeypatch.setattr("sys.stdin", io.StringIO('{"v": 1, "server": "bad.example"}'))
        status, out, _ = run("-c", str(config), "call", "POST", "/blocked_servers", "-", stub=stub)
        assert status == 0 and json.loads(out)["ok"] is True
        assert stub.seen[-2].body == {"v": 1, "server": "bad.example"}
        assert stub.seen[-2].headers["content-type"] == "application/json"
    assert run("-c", str(config), "call", "GET", "reports")[0] == 2
    assert run("-c", str(config), "call", "POST", "/x", "{nope")[0] == 2


# -- an email to try whether emails arrive ------------------------------------------------

OPERATOR = "operator@example.org"
SENDER = "U社 <codes@example.org>"


@pytest.fixture
def sink() -> Iterator[SmtpSink]:
    with SmtpSink() as running:
        yield running


def with_mail(path: Path, port: int, operator: str | None = OPERATOR, **email: Any) -> Path:
    auth: dict[str, Any] = {
        "admin_link_key": ADMIN_LINK_KEY,
        "email": {
            "smtp_host": "127.0.0.1",
            "smtp_port": port,
            "smtp_security": "none",
            "from": SENDER,
            **email,
        },
    }
    if operator is not None:
        auth["operator_email"] = operator
    return write_config(path / "homeserver.yaml", auth=auth)


LOGIN = {"smtp_user": "codes@example.org", "smtp_password": "pass word"}


def test_an_email_to_the_operator(tmp_path: Path, sink: SmtpSink) -> None:
    config = with_mail(tmp_path, sink.port, **LOGIN)
    with Stub(backend({})) as stub:
        status, out, err = run("-c", str(config), "test-email", stub=stub)
    assert (status, err) == (0, "")
    # The address stands where whoever typed it wrong can see it.
    assert out.splitlines() == [
        f"给 {OPERATOR} 寄了一封，邮件服务器收下了。",
        "几分钟里没有收到的，先看垃圾邮件；也没有，多半是地址写错了。"
        "换一个：sudo usir-admin upgrade --operator-email <邮箱>",
    ]
    # It goes out as every email of the server does, and without a session on it.
    (envelope,) = sink.received
    assert (envelope.helo, envelope.mail_from) == (SERVER, "codes@example.org")
    assert envelope.rcpt_to == [OPERATOR]
    assert sink.logins == [("codes@example.org", "pass word")]
    message = message_from_bytes(envelope.data)
    assert message["Auto-Submitted"] == "auto-generated"
    assert parsedate_to_datetime(message["Date"]).timestamp() == NOW / 1000
    assert SERVER in message.get_payload(decode=True).decode(message.get_content_charset())
    assert stub.seen == []


def test_an_email_to_somebody_else(tmp_path: Path, sink: SmtpSink) -> None:
    for operator in (OPERATOR, None):
        config = with_mail(tmp_path, sink.port, operator)
        status, out, _ = run("-c", str(config), "test-email", "someone@example.net")
        assert status == 0
        assert "给 someone@example.net 寄了一封" in out
        assert "--operator-email" not in out
    assert [envelope.rcpt_to for envelope in sink.received] == [["someone@example.net"]] * 2


@pytest.mark.parametrize(
    ("command", "answer", "says"),
    [
        ("EHLO", "", "连不上邮件服务器 127.0.0.1:{port}（SMTPServerDisconnected）"),
        ("AUTH", "535 5.7.8 no", "邮件服务器 127.0.0.1:{port} 不让这台服务器登录（SMTP 535）"),
        ("MAIL", "553 no", f"邮件服务器 127.0.0.1:{{port}} 不让它用 {SENDER} 的名义发（SMTP 553）"),
        (".", "554 5.7.1 spam", "邮件服务器 127.0.0.1:{port} 没有收下（SMTP 554）"),
    ],
)
def test_an_email_that_does_not_go_out_says_at_which_step(
    tmp_path: Path, sink: SmtpSink, command: str, answer: str, says: str
) -> None:
    sink.answers[command] = answer
    config = with_mail(tmp_path, sink.port, **LOGIN)
    assert run("-c", str(config), "test-email") == (
        1,
        "",
        f"usir-admin：给 {OPERATOR} 的信没有寄成：{says.format(port=sink.port)}。"
        "验证码的邮件也一样发不出去，README.md 的“验证码发不出去”写着怎么办\n",
    )


def test_an_address_that_the_mail_server_refuses_is_probably_wrong(
    tmp_path: Path, sink: SmtpSink
) -> None:
    sink.refuse_rcpt = True
    config = with_mail(tmp_path, sink.port, **LOGIN)
    status, out, err = run("-c", str(config), "test-email")
    assert (status, out) == (1, "")
    assert "不收这个地址，多半是写错了" in err
    # Codes to other addresses may well go out.
    assert "验证码" not in err


@pytest.mark.parametrize("command", ["MAIL", "RCPT"])
def test_a_mail_server_that_wants_a_login_first(
    tmp_path: Path, sink: SmtpSink, command: str
) -> None:
    """Whoever leaves out --smtp-user hears of it, wherever the mail server says no."""
    sink.answers[command] = "530 5.7.0 authentication required"
    hint = "给 --smtp-user 和 --smtp-password-file"
    assert hint in run("-c", str(with_mail(tmp_path, sink.port)), "test-email")[2]
    assert hint not in run("-c", str(with_mail(tmp_path, sink.port, **LOGIN)), "test-email")[2]


def test_an_email_needs_a_mail_server_and_an_address(tmp_path: Path, sink: SmtpSink) -> None:
    status, out, err = run("-c", str(write_config(tmp_path / "homeserver.yaml")), "test-email")
    assert (status, out) == (2, "") and "--smtp-host" in err
    config = str(with_mail(tmp_path, sink.port, None))
    status, out, err = run("-c", config, "test-email")
    assert (status, out) == (2, "") and "usir-admin test-email <邮箱>" in err
    config = str(with_mail(tmp_path, sink.port, "operator"))
    assert run("-c", config, "test-email")[0] == 2
    for address in ("operator", f"Operator <{OPERATOR}>", ""):
        with pytest.raises(SystemExit) as stopped:
            run("-c", config, "test-email", address)
        assert stopped.value.code == 2
    assert sink.received == []


# -- formatting ---------------------------------------------------------------------------


def test_invite_lines() -> None:
    assert invite_line(invite("A", revoked=True), NOW).endswith("已撤销")
    assert invite_line(invite("A", expires_ts=NOW), NOW).endswith("已过期")
    assert invite_line(invite("A", uses=3, max_uses=3), NOW).endswith("已用完")
    line = invite_line(invite("A", uses=1, max_uses=3, expires_ts=NOW + DAY_MS), NOW)
    assert line.startswith("A  已用 1/3  到期 ") and line.endswith("可用")


def test_config_lines() -> None:
    entry = {"value": "slow", "default": "fast", "type": "string", "choices": ["slow", "fast"]}
    assert config_line("demo.mode", entry) == (
        'demo.mode = "slow"  （默认 "fast"，可选 "slow"、"fast"）'
    )


def test_values() -> None:
    assert [parse_value(v) for v in ("true", "8", "0.5", '"8"', "strict", "")] == [
        True,
        8,
        0.5,
        "8",
        "strict",
        "",
    ]


@pytest.fixture(autouse=True)
def _no_real_config(monkeypatch: pytest.MonkeyPatch) -> Iterator[None]:
    monkeypatch.delenv("SYNAPSE_CONFIG_PATH", raising=False)
    yield
