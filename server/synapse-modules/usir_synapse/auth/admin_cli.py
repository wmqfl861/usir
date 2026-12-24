# SPDX-License-Identifier: AGPL-3.0-only
"""The back end on the command line: login links, the end of every login, invite codes,
tunables, login passphrases, any admin call, and an email that shows whether emails arrive.

Run it on the server, where Synapse runs, with Synapse's own config (``-c`` as often as
Synapse gets it, or ``SYNAPSE_CONFIG_PATH``)::

    usir-admin -c /data/homeserver.yaml link --name ak
    usir-admin -c /data/homeserver.yaml logout-operators
    usir-admin -c /data/homeserver.yaml invite create --max-uses 5 --days 7
    usir-admin -c /data/homeserver.yaml invite list
    usir-admin -c /data/homeserver.yaml invite revoke K7QM-2XRA-9WEH
    usir-admin -c /data/homeserver.yaml config get auth.invite_code_required
    usir-admin -c /data/homeserver.yaml config set auth.invite_code_required=true
    usir-admin -c /data/homeserver.yaml login-guard remove @someone:example.org
    usir-admin -c /data/homeserver.yaml call GET /reports
    usir-admin -c /data/homeserver.yaml test-email

(``usir-admin`` is ``python -m usir_synapse.auth.admin_cli``.)

``link`` prints a login link for the admin UI. It is made offline from the admin link
key: no server is asked. ``test-email`` asks only the mail server, as this server does
when it sends a code: it takes one email to the operator (``auth.operator_email``), or to
the address that is given. Every other command does what the admin UI does, so that it
can stand in for the UI: it makes a link for itself (acting as ``cli`` unless ``--name``
says otherwise), exchanges it for a session on Synapse's local listener
(``admin_api_base_url`` of the module config, or ``--url``), makes its calls and logs
out. ``call`` reaches every admin endpoint, those of other work packages included.

Whoever can read the admin link key file can act as the back end. The script ignores
proxy settings and does not follow redirects, so that the session never leaves this
machine. It prints no secret except the link that ``link`` is asked for.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Iterator, Mapping, Sequence
from contextlib import contextmanager, suppress
from dataclasses import dataclass, field
from datetime import datetime
from http.cookies import CookieError, SimpleCookie
from pathlib import Path
from typing import Any, TextIO

import yaml  # a dependency of Synapse itself

from usir_synapse.auth.admin import (
    ACTOR_RE,
    LINK_TTL_MS,
    MAX_LINK_TTL_MS,
    AdminLinkKey,
    make_link_token,
)
from usir_synapse.auth.mail import (
    DeliveryFailedError,
    SmtpClient,
    SmtpConfig,
    email_message,
    parse_email_config,
    parse_operator_email,
    trial_mail,
)
from usir_synapse.auth.service import parse_admin_link_key
from usir_synapse.common import constants
from usir_synapse.common.context import parse_config as parse_module_config
from usir_synapse.common.deliveries import CONNECT, LOGIN, MESSAGE, SENDER
from usir_synapse.common.router import ADMIN_SESSION_COOKIE

MODULE_NAMES = frozenset({"usir_synapse.UsirModule", "usir_synapse.module.UsirModule"})
#: Who acts, in the governance log, when a command does not say ``--name``.
CLI_ACTOR = "cli"
TIMEOUT_S = 30
MAX_INVITES_AT_ONCE = 100
DAY_MS = 86_400_000


class CliError(Exception):
    """Told to the operator. ``status`` 2 for a wrong config or command, 1 otherwise."""

    def __init__(self, message: str, status: int = 1) -> None:
        super().__init__(message)
        self.status = status


@dataclass(frozen=True)
class Settings:
    server_name: str
    #: Ends with "/"; the admin UI is at ``<public_baseurl>admin/``.
    public_baseurl: str
    #: The local listener, without a trailing "/".
    api_base_url: str
    link_key: AdminLinkKey
    #: The ``auth`` section of the module config as it is written, a password perhaps in it.
    auth: Mapping[str, Any] = field(repr=False)


# -- Synapse's config ---------------------------------------------------------------------


def load_synapse_config(paths: Sequence[str]) -> dict[str, Any]:
    """The config from ``-c`` files and directories, merged as Synapse merges them.

    A directory contributes its ``*.yaml`` files in name order; each file's top-level
    keys replace those of the files before it.
    """
    merged: dict[str, Any] = {}
    for raw in paths:
        path = Path(raw)
        if path.is_dir():
            files = sorted(p for p in path.iterdir() if p.is_file() and p.name.endswith(".yaml"))
        else:
            files = [path]
        for file in files:
            try:
                data = yaml.safe_load(file.read_text(encoding="utf-8"))
            except OSError:
                raise CliError(f"{file}：读不了", 2) from None
            except (yaml.YAMLError, UnicodeDecodeError):
                raise CliError(f"{file}：不是有效的 YAML", 2) from None
            if isinstance(data, dict):  # Synapse skips anything else, too
                merged.update(data)
    return merged


def settings_from(config: Mapping[str, Any], url: str | None = None) -> Settings:
    server_name = config.get("server_name")
    if not isinstance(server_name, str) or not server_name:
        raise CliError("配置里没有 server_name", 2)
    modules = config.get("modules") or []
    entries = [m for m in modules if isinstance(m, dict) and m.get("module") in MODULE_NAMES]
    if not entries:
        raise CliError("配置没有加载 usir_synapse.UsirModule", 2)
    try:
        usir = parse_module_config(entries[0].get("config") or {})
        auth = usir.sections.get("auth", {})
        key = parse_admin_link_key(auth)
    except ValueError as e:
        raise CliError(f"模块配置有误：{e}", 2) from None
    if key is None:
        raise CliError("模块配置里没有 auth.admin_link_key_path：谁都登录不了后台", 2)
    public = config.get("public_baseurl") or f"https://{server_name}/"
    if not isinstance(public, str):
        raise CliError("public_baseurl 不是网址", 2)
    base = url or usir.admin_api_base_url
    if not base.startswith(("http://", "https://")):
        raise CliError("--url 要以 http:// 或 https:// 开头", 2)
    return Settings(
        server_name=server_name,
        public_baseurl=public if public.endswith("/") else public + "/",
        api_base_url=base.rstrip("/"),
        link_key=key,
        auth=auth,
    )


# -- talking to the server ----------------------------------------------------------------


class _NoRedirects(urllib.request.HTTPRedirectHandler):
    """A redirect comes back as an error: the session cookie stays with this server."""

    def redirect_request(self, *args: Any, **kwargs: Any) -> None:
        return None


def local_opener() -> urllib.request.OpenerDirector:
    # An empty ProxyHandler: no HTTP_PROXY from the environment.
    return urllib.request.build_opener(urllib.request.ProxyHandler({}), _NoRedirects())


@dataclass
class AdminClient:
    """Calls under /_usir/admin/v1 with the session cookie."""

    base_url: str
    opener: urllib.request.OpenerDirector = field(default_factory=local_opener)
    cookie: str | None = None

    def call(self, method: str, path: str, body: Any = None) -> dict[str, Any]:
        return self.send(method, path, body)[0]

    def send(self, method: str, path: str, body: Any = None) -> tuple[dict[str, Any], list[str]]:
        """The answer and its ``Set-Cookie`` headers; ``CliError`` unless it is 200."""
        headers = {"Accept": "application/json"}
        data = None
        if body is not None:
            data = json.dumps(body, ensure_ascii=False).encode("utf-8")
            headers["Content-Type"] = "application/json"
        elif method in ("POST", "PUT", "PATCH"):
            data, headers["Content-Type"] = b"{}", "application/json"
        if self.cookie is not None:
            headers["Cookie"] = f"{ADMIN_SESSION_COOKIE}={self.cookie}"
        request = urllib.request.Request(  # noqa: S310 - the scheme was checked
            self.base_url + constants.HTTP_ADMIN_V1 + path,
            data=data,
            method=method,
            headers=headers,
        )
        try:
            with self.opener.open(request, timeout=TIMEOUT_S) as response:
                status, raw = response.status, response.read()
                cookies = response.headers.get_all("Set-Cookie") or []
        except urllib.error.HTTPError as e:
            status, raw, cookies = e.code, e.read(), []
        except (urllib.error.URLError, OSError) as e:
            reason = getattr(e, "reason", e)
            raise CliError(f"连不上 {self.base_url}：{reason}") from None
        try:
            answer = json.loads(raw or b"{}")
        except ValueError:
            answer = {}
        if not isinstance(answer, dict):
            answer = {"answer": answer}
        if status != 200:
            raise CliError(_refusal(method, path, status, answer))
        return answer, cookies


def _refusal(method: str, path: str, status: int, answer: Mapping[str, Any]) -> str:
    code = answer.get("errcode") or "?"
    message = answer.get("error") or ""
    return f"{method} {path}：{status} {code} {message}".rstrip()


def _session_cookie(set_cookies: Sequence[str]) -> str:
    for header in set_cookies:
        jar: SimpleCookie = SimpleCookie()
        try:
            jar.load(header)
        except CookieError:
            continue
        morsel = jar.get(ADMIN_SESSION_COOKIE)
        if morsel is not None and morsel.value:
            return morsel.value
    raise CliError("服务器没有给出后台会话")


@contextmanager
def admin_session(
    settings: Settings,
    actor: str,
    *,
    opener: urllib.request.OpenerDirector | None = None,
    clock_ms: Callable[[], int] | None = None,
) -> Iterator[AdminClient]:
    """A logged-in client; logs out at the end, whatever happened."""
    now = (clock_ms or _now_ms)()
    client = AdminClient(settings.api_base_url, opener or local_opener())
    token = make_link_token(settings.link_key, settings.server_name, actor, now)
    _, cookies = client.send("POST", "/session", {"v": 1, "link_token": token})
    client.cookie = _session_cookie(cookies)
    try:
        yield client
    finally:
        with suppress(CliError):  # else the session ends by itself after 8 hours
            client.call("DELETE", "/session")


# -- the commands -------------------------------------------------------------------------


def login_link(settings: Settings, actor: str, ttl_ms: int, now_ms: int) -> tuple[str, int]:
    """``<public_baseurl>admin/#link=<token>`` and when it expires."""
    token = make_link_token(settings.link_key, settings.server_name, actor, now_ms, ttl_ms)
    return f"{settings.public_baseurl}admin/#link={token}", now_ms + ttl_ms


def parse_value(text: str) -> Any:
    """A value on the command line: JSON (true, 8, 0.5, "8") or else a plain string."""
    try:
        return json.loads(text)
    except ValueError:
        return text


def parse_assignments(items: Sequence[str]) -> dict[str, Any]:
    values: dict[str, Any] = {}
    for item in items:
        key, sep, value = item.partition("=")
        if not sep or not key.strip():
            raise CliError(f"{item!r}：要写成 键=值，比如 auth.invite_code_required=true", 2)
        values[key.strip()] = parse_value(value.strip())
    return values


def _time(ts_ms: int) -> str:
    return datetime.fromtimestamp(ts_ms / 1000).astimezone().strftime("%Y-%m-%d %H:%M %z")


def _json(value: Any) -> str:
    return json.dumps(value, ensure_ascii=False)


def invite_line(invite: Mapping[str, Any], now_ms: int) -> str:
    max_uses = invite.get("max_uses")
    uses = f"已用 {invite['uses']}/{max_uses if max_uses is not None else '不限'}"
    expires_ts = invite.get("expires_ts")
    expires = f"到期 {_time(expires_ts)}" if expires_ts is not None else "不过期"
    if invite.get("revoked"):
        state = "已撤销"
    elif expires_ts is not None and expires_ts <= now_ms:
        state = "已过期"
    elif max_uses is not None and invite["uses"] >= max_uses:
        state = "已用完"
    else:
        state = "可用"
    return f"{invite['code']}  {uses}  {expires}  {state}"


def config_line(key: str, entry: Mapping[str, Any]) -> str:
    notes = [f"默认 {_json(entry.get('default'))}"]
    if "min" in entry or "max" in entry:
        notes.append(f"{_json(entry.get('min', '…'))} 到 {_json(entry.get('max', '…'))}")
    if entry.get("choices"):
        notes.append("可选 " + "、".join(_json(c) for c in entry["choices"]))
    return f"{key} = {_json(entry.get('value'))}  （{'，'.join(notes)}）"


def run_link(
    settings: Settings, args: argparse.Namespace, out: TextIO, err: TextIO, now_ms: int
) -> None:
    url, expires_ts = login_link(settings, args.name, int(args.minutes * 60_000), now_ms)
    print(url, file=out)
    print(f"在浏览器里打开。有效到 {_time(expires_ts)}，只能用一次。", file=err)


def run_test_email(
    settings: Settings, args: argparse.Namespace, out: TextIO, err: TextIO, now_ms: int
) -> None:
    if "email" not in settings.auth:
        raise CliError("这台服务器没有设置发信的邮件服务器（安装脚本的 --smtp-host）", 2)
    try:
        smtp = parse_email_config(settings.auth["email"])
        operator = settings.auth.get("operator_email")
        if operator is not None:
            operator = parse_operator_email(operator)
    except ValueError as e:
        raise CliError(f"模块配置有误：{e}", 2) from None
    to = args.address or operator
    if to is None:
        raise CliError("没有留过运营者的邮箱，请写明寄给谁：usir-admin test-email <邮箱>", 2)
    message = email_message(
        trial_mail(to, server_name=settings.server_name),
        sender=smtp.sender,
        server_name=settings.server_name,
        now_ms=now_ms,
    )
    try:
        SmtpClient(smtp, settings.server_name).deliver(message)
    except DeliveryFailedError as e:
        raise CliError(f"给 {to} 的信没有寄成：{not_sent(smtp, e)}") from None
    print(f"给 {to} 寄了一封，邮件服务器收下了。", file=out)
    missing = "几分钟里没有收到的，先看垃圾邮件；也没有，多半是地址写错了。"
    if to == operator:
        missing += "换一个：sudo usir-admin upgrade --operator-email <邮箱>"
    print(missing, file=out)


def not_sent(smtp: SmtpConfig, error: DeliveryFailedError) -> str:
    """Which step went wrong, and what to do about it."""
    server = f"邮件服务器 {smtp.host}:{smtp.port}"
    if error.step is None:
        what = f"{server} 不收这个地址，多半是写错了。没有写错的，过一会儿再试一次"
    else:
        what = {
            CONNECT: f"连不上{server}（{error.detail}）",
            LOGIN: f"{server} 不让这台服务器登录（{error.detail}）",
            SENDER: f"{server} 不让它用 {smtp.sender} 的名义发（{error.detail}）",
            MESSAGE: f"{server} 没有收下（{error.detail}）",
        }[error.step]
        what += "。验证码的邮件也一样发不出去，README.md 的“验证码发不出去”写着怎么办"
    if smtp.username is None and error.step != CONNECT:
        what += "。它要先登录才肯发信的，给 --smtp-user 和 --smtp-password-file"
    return what


def run_logout_operators(
    client: AdminClient, args: argparse.Namespace, out: TextIO, now: int
) -> None:
    answer = client.call("DELETE", "/sessions")
    if args.json:
        print(_json(answer), file=out)
        return
    ended = answer["ended"]
    print(f"已经结束 {ended} 个后台登录" if ended else "没有人登录着后台", file=out)
    print(
        "以前签发的登录链接也都作废了。要再进后台，签发新的：usir-admin link --name <你的名字>",
        file=out,
    )


def run_invite_create(client: AdminClient, args: argparse.Namespace, out: TextIO, now: int) -> None:
    body: dict[str, Any] = {"v": 1}
    if args.max_uses is not None:
        body["max_uses"] = args.max_uses
    if args.days is not None:
        body["expires_ts"] = now + int(args.days * DAY_MS)
    for _ in range(args.count):
        invite = client.call("POST", "/invite_codes", body)
        print(_json(invite) if args.json else invite["code"], file=out)


def run_invite_list(client: AdminClient, args: argparse.Namespace, out: TextIO, now: int) -> None:
    cursor: str | None = None
    while True:
        query = "?" + urllib.parse.urlencode({"cursor": cursor}) if cursor else ""
        page = client.call("GET", "/invite_codes" + query)
        for invite in page.get("items", []):
            print(_json(invite) if args.json else invite_line(invite, now), file=out)
        cursor = page.get("next_cursor")
        if not cursor:
            return


def run_invite_revoke(client: AdminClient, args: argparse.Namespace, out: TextIO, now: int) -> None:
    for code in args.codes:
        client.call("DELETE", "/invite_codes/" + urllib.parse.quote(code, safe=""))
        print(f"{code} 已撤销", file=out)


def _print_config(
    values: Mapping[str, Any], keys: Sequence[str], json_out: bool, out: TextIO
) -> None:
    unknown = [key for key in keys if key not in values]
    if unknown:
        raise CliError("没有这些可调数值：" + "、".join(unknown), 2)
    chosen = {key: values[key] for key in (keys or sorted(values))}
    if json_out:
        print(json.dumps(chosen, ensure_ascii=False, indent=2), file=out)
        return
    for key, entry in chosen.items():
        print(config_line(key, entry), file=out)


def run_config_get(client: AdminClient, args: argparse.Namespace, out: TextIO, now: int) -> None:
    _print_config(client.call("GET", "/config")["values"], args.keys, args.json, out)


def prepare_config_set(args: argparse.Namespace) -> None:
    args.values = parse_assignments(args.assignments)


def run_config_set(client: AdminClient, args: argparse.Namespace, out: TextIO, now: int) -> None:
    answer = client.call("PATCH", "/config", {"v": 1, "values": args.values})
    _print_config(answer["values"], list(args.values), args.json, out)


def prepare_login_guard_remove(args: argparse.Namespace) -> None:
    if not args.user_id.startswith("@") or ":" not in args.user_id:
        raise CliError("账号要写完整的 ID，比如 @someone:example.org；不能写手机号或邮箱", 2)


def run_login_guard_remove(
    client: AdminClient, args: argparse.Namespace, out: TextIO, now: int
) -> None:
    body: dict[str, Any] = {"v": 1}
    if args.note is not None:
        body["note"] = args.note
    path = f"/accounts/{urllib.parse.quote(args.user_id, safe='')}/login_guard"
    client.call("DELETE", path, body)
    print(f"{args.user_id} 的登录保护口令已经关掉，现在凭验证码就能登录", file=out)


def prepare_call(args: argparse.Namespace) -> None:
    if not args.path.startswith("/"):
        raise CliError("路径从 /_usir/admin/v1 之后写起，以 / 开头，比如 /reports", 2)
    args.parsed_body = None
    if args.body is not None:
        text = sys.stdin.read() if args.body == "-" else args.body
        try:
            args.parsed_body = json.loads(text)
        except ValueError:
            raise CliError("请求体不是有效的 JSON", 2) from None


def run_call(client: AdminClient, args: argparse.Namespace, out: TextIO, now: int) -> None:
    answer = client.call(args.method, args.path, args.parsed_body)
    print(json.dumps(answer, ensure_ascii=False, indent=2), file=out)


def _actor(value: str) -> str:
    if ACTOR_RE.fullmatch(value) is None:
        raise argparse.ArgumentTypeError(
            "名字是 1 到 32 个小写字母、数字或 _ . -，以字母或数字开头"
        )
    return value


def _minutes(value: str) -> float:
    minutes = float(value)
    if not 0 < minutes * 60_000 <= MAX_LINK_TTL_MS:
        raise argparse.ArgumentTypeError("有效期在 0 到 1440 分钟之间")
    return minutes


def _positive_int(value: str) -> int:
    number = int(value)
    if number < 1:
        raise argparse.ArgumentTypeError("至少是 1")
    return number


def _address(value: str) -> str:
    try:
        return parse_operator_email(value)
    except ValueError:
        raise argparse.ArgumentTypeError("要是一个邮箱地址，比如 you@example.org") from None


def _days(value: str) -> float:
    days = float(value)
    if not days > 0:
        raise argparse.ArgumentTypeError("天数要大于 0")
    return days


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="usir-admin",
        description="U社 服务器后台的命令行：登录链接、结束后台的登录、邀请码、可调数值、"
        "登录保护口令、寄一封信试试，以及任意后台接口。",
    )
    parser.add_argument(
        "-c",
        "--config",
        action="append",
        metavar="PATH",
        help="Synapse 的配置文件或配置目录，可以写多次；默认取 SYNAPSE_CONFIG_PATH",
    )
    parser.add_argument("--url", help="Synapse 本机监听的地址；默认取模块配置的 admin_api_base_url")
    parser.set_defaults(prepare=None, offline=None)
    commands = parser.add_subparsers(dest="command", required=True, metavar="命令")

    acting = argparse.ArgumentParser(add_help=False)
    acting.add_argument(
        "--name", type=_actor, default=CLI_ACTOR, help=f"记进治理日志的操作人，默认 {CLI_ACTOR}"
    )
    acting.add_argument("--json", action="store_true", help="原样输出 JSON")

    link = commands.add_parser("link", help="签发后台的一次性登录链接")
    link.add_argument("--name", type=_actor, required=True, help="用这个链接登录的人，记进治理日志")
    link.add_argument(
        "--minutes", type=_minutes, default=LINK_TTL_MS / 60_000, help="有效期，默认 15 分钟"
    )
    link.set_defaults(offline=run_link)

    trial = commands.add_parser("test-email", help="寄一封信试试，看邮件发不发得出去、收不收得到")
    trial.add_argument(
        "address",
        nargs="?",
        type=_address,
        metavar="邮箱",
        help="寄给谁，默认是安装时用 --operator-email 留的那个",
    )
    trial.set_defaults(offline=run_test_email)

    logout = commands.add_parser(
        "logout-operators",
        parents=[acting],
        help="结束所有人的后台登录，作废以前签发的登录链接；用户的登录不受影响",
    )
    logout.set_defaults(run=run_logout_operators)

    invite = commands.add_parser("invite", help="邀请码").add_subparsers(
        dest="invite_command", required=True, metavar="操作"
    )
    create = invite.add_parser("create", parents=[acting], help="发放邀请码")
    create.add_argument("--max-uses", type=_positive_int, help="能用几次，默认不限")
    create.add_argument("--days", type=_days, help="几天后过期，默认不过期")
    create.add_argument("--count", type=_positive_int, default=1, help="一次发几个，默认 1")
    create.set_defaults(run=run_invite_create)
    listing = invite.add_parser("list", parents=[acting], help="列出全部邀请码")
    listing.set_defaults(run=run_invite_list)
    revoke = invite.add_parser("revoke", parents=[acting], help="撤销邀请码")
    revoke.add_argument("codes", nargs="+", metavar="CODE")
    revoke.set_defaults(run=run_invite_revoke)

    config = commands.add_parser("config", help="可调数值").add_subparsers(
        dest="config_command", required=True, metavar="操作"
    )
    get = config.add_parser("get", parents=[acting], help="读取，默认全部")
    get.add_argument("keys", nargs="*", metavar="KEY")
    get.set_defaults(run=run_config_get)
    put = config.add_parser("set", parents=[acting], help="修改，立即生效")
    put.add_argument("assignments", nargs="+", metavar="KEY=VALUE")
    put.set_defaults(run=run_config_set, prepare=prepare_config_set)

    guard = commands.add_parser("login-guard", help="登录保护口令").add_subparsers(
        dest="login_guard_command", required=True, metavar="操作"
    )
    remove = guard.add_parser(
        "remove", parents=[acting], help="关掉一个账号的登录保护口令，给忘了口令的人用"
    )
    remove.add_argument("user_id", metavar="USER_ID", help="账号 ID，比如 @someone:example.org")
    remove.add_argument(
        "--note", help="记进治理日志的备注，比如怎样核实的；不要写姓名、手机号和邮箱"
    )
    remove.set_defaults(run=run_login_guard_remove, prepare=prepare_login_guard_remove)

    call = commands.add_parser("call", parents=[acting], help="调用任意后台接口")
    call.add_argument("method", choices=["GET", "POST", "PUT", "PATCH", "DELETE"], type=str.upper)
    call.add_argument("path", help="/_usir/admin/v1 之后的部分，比如 /reports")
    call.add_argument("body", nargs="?", help="JSON 请求体；写 - 就从标准输入读")
    call.set_defaults(run=run_call, prepare=prepare_call)

    # Handled on the host by the usir-admin wrapper, which reinstalls from a newer signed
    # release; declared here only so `usir-admin --help` lists it. main() stops it if it is
    # ever reached inside the container.
    commands.add_parser("upgrade", help="升级到更新的一版（在主机上运行：sudo usir-admin upgrade）")
    return parser


def _now_ms() -> int:
    return int(time.time() * 1000)


def main(
    argv: Sequence[str] | None = None,
    *,
    out: TextIO | None = None,
    err: TextIO | None = None,
    opener: urllib.request.OpenerDirector | None = None,
    clock_ms: Callable[[], int] | None = None,
) -> int:
    out, err = out or sys.stdout, err or sys.stderr
    args = build_parser().parse_args(argv)
    if args.command == "upgrade":  # the host-side usir-admin wrapper handles this
        print("usir-admin：升级要在主机上运行：sudo usir-admin upgrade", file=err)
        return 2
    clock = clock_ms or _now_ms
    try:
        paths = args.config or (
            [os.environ["SYNAPSE_CONFIG_PATH"]] if os.environ.get("SYNAPSE_CONFIG_PATH") else []
        )
        if not paths:
            raise CliError("用 -c 给出 Synapse 的配置文件", 2)
        settings = settings_from(load_synapse_config(paths), args.url)
        if args.prepare is not None:  # check the command line before logging in
            args.prepare(args)
        if args.offline is not None:  # without a session on this server
            args.offline(settings, args, out, err, clock())
            return 0
        with admin_session(settings, args.name, opener=opener, clock_ms=clock) as client:
            args.run(client, args, out, clock())
    except CliError as e:
        print(f"usir-admin：{e}", file=err)
        return e.status
    return 0


if __name__ == "__main__":
    sys.exit(main())
