# SPDX-License-Identifier: AGPL-3.0-only
"""Self-check of an installed U社 server, run inside its Synapse container.

``selfcheck.sh`` (installed as ``<USIR_HOME>/bin/selfcheck``) pipes this file into
``python -I -`` in the Synapse container, as Synapse's user, with these variables:

    USIR_CHECK_DOMAIN     the server name
    USIR_CHECK_TLS        acme or internal
    USIR_CHECK_CA         internal only: Caddy's root certificate (PEM)
    USIR_CHECK_RELAY_IP   the address of this host that relay clients reach
    USIR_CHECK_PUBLIC_IP  the public address the relay must hand out
    USIR_CHECK_PUSH_DOMAIN, USIR_CHECK_PUSH_APPS
                          where there is a push gateway: its name, and the apps in its
                          configuration, separated by spaces
    USIR_CHECK_DIRECTORY_DOMAIN, USIR_CHECK_DIRECTORY_PROBLEM
                          where the community directory is on this server: its name, and
                          what it says when it finds no listings of this server
    USIR_CHECK_SITE_DOMAIN
                          where the website is on this server: its name
    USIR_CHECK_ADMIN_FROM where the back end is for some addresses only: those addresses
                          and ranges, separated by spaces
    USIR_CHECK_BACKUP_DAILY, USIR_CHECK_BACKUP_TIMER, USIR_CHECK_BACKUP_RESULT
                          where a backup is made every day: at what time, whether its timer
                          runs, and how the last one ended, both as systemd puts it
    USIR_CHECK_COPY_TO, USIR_CHECK_COPY_WORKS, USIR_CHECK_COPY_SAYS
                          where the backups are stored in the cloud too: the host, "yes" when
                          it took something just now, and what bin/backup said about it
    USIR_CHECK_REFUSALS   what the ingress proxy last logged about certificates it did not
                          get, one JSON object a line

Every request goes to the ingress proxy on this host (127.0.0.1:443, with the server
name for SNI and the certificate check) or to the relay on USIR_CHECK_RELAY_IP (port
3478, and port 443, which the two share), so the check needs no DNS and leaves this
host only through its own addresses. It prints one line per check and exits 1 if any
failed. It prints no secret.

What the server was set up to use elsewhere (Google, Apple, a community directory, a mail
server: install.sh) is asked once, the way the module does it. The mail server only has to
let this server log in; nothing is sent. No answer is a note, not a failure: this server is
not at fault, and what needs the other one works again when it is back. A wrong password for
the mail server is a note too: install.sh takes a failed check for a failed upgrade, and
would tell the operator to go back to the version before. The project is asked for its newest
release, unless the server is not to look for one; an older one here is a note as well, for
an operator may be installing it on purpose.

The push gateway of the official server (ADR 0012) is asked with notifications that make
it send nothing. Whether Apple and Google take its keys shows only on a real phone. The
community directory there (ADR 0024) must take what this server's backend signs, and only
that, and must find this server's listings. The website there (ADR 0025) must answer at
the addresses that the app registers, and be about this server.

Room on the disk and the days of the certificates are judged as the backend's overview
judges them, and so are the letters to the operator (usir_synapse/governance/condition.py).
What needs somebody there is a note: the server works today. So is a daily backup that has
stopped or failed, and cloud storage that does not take the backups.

Services meant for this host alone (Caddy's health check, PostgreSQL, Synapse, the
relay's statistics and command line, the push gateway, the directory) must answer on
127.0.0.1 only, and PostgreSQL must want the password there: every program on the host reaches
127.0.0.1. The relay's traffic cap (ADR 0011) is checked with a session of its own: the
statistics take the module's user, the command line cancels the session, and the relay
reports what it relayed.

It runs twice. ``plant`` first waits for the certificates, then sends requests with
made-up client addresses in every forwarding header through the ingress proxy. The checks
follow, with the logs of every container on standard input (``USIR_CHECK_LOGS=stdin``):
the database and the logs must hold no address other than this host's and no email
address or phone number in plain text (技术方案“不保留 IP”). Findings are counted, never
printed.
"""

from __future__ import annotations

import hashlib
import hmac
import http.client
import importlib.util
import ipaddress
import json
import os
import re
import secrets
import socket
import ssl
import struct
import sys
import time
import urllib.error
import urllib.request
from collections import Counter
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from typing import Any

# Read again by main(); empty when the file is imported by its tests
# (server/synapse-modules/tests/deploy/).
DOMAIN = os.environ.get("USIR_CHECK_DOMAIN", "")
TLS = os.environ.get("USIR_CHECK_TLS", "acme")
CA = os.environ.get("USIR_CHECK_CA") or None
RELAY_IP = os.environ.get("USIR_CHECK_RELAY_IP", "")
PUBLIC_IP = os.environ.get("USIR_CHECK_PUBLIC_IP", "")
TURN_PORT = 3478
#: HAProxy passes it on to the ingress proxy or to the relay (port443/haproxy.cfg).
SHARED_PORT = 443
TURN_SECRET_PATH = "/run/usir/turn_secret"  # noqa: S105 - a path
# The relay's statistics and command line (compose.yaml, install.sh).
STATS_PORT, CLI_PORT = 6390, 5766
STATS_PASSWORD_PATH = "/run/usir/turn_stats_password"  # noqa: S105 - a path
CLI_PASSWORD_PATH = "/run/usir/turn_cli_password"  # noqa: S105 - a path
#: A certificate is usually there within a minute of the first start. When the CA refuses
#: it, Caddy tries again a minute later, and after that less and less often.
CERTIFICATE_WAIT_S = 100
REFUSALS = os.environ.get("USIR_CHECK_REFUSALS", "")
#: What install.sh wrote for this server; the module's settings are in it.
CONFIG_PATH = "/config/server.yaml"
OUTSIDE_TIMEOUT_S = 15
OUTSIDE_MAX_BYTES = 1 << 20
PUSH_DOMAIN = os.environ.get("USIR_CHECK_PUSH_DOMAIN", "")
PUSH_APPS = os.environ.get("USIR_CHECK_PUSH_APPS", "").split()
PUSH_PORT = 5000
PUSH_PATH = "/_matrix/push/v1/notify"
DIRECTORY_DOMAIN = os.environ.get("USIR_CHECK_DIRECTORY_DOMAIN", "")
DIRECTORY_PROBLEM = os.environ.get("USIR_CHECK_DIRECTORY_PROBLEM", "")
DIRECTORY_PORT = 8090
SITE_DOMAIN = os.environ.get("USIR_CHECK_SITE_DOMAIN", "")
ADMIN_FROM = os.environ.get("USIR_CHECK_ADMIN_FROM", "").split()
BACKUP_DAILY = os.environ.get("USIR_CHECK_BACKUP_DAILY", "")
BACKUP_TIMER = os.environ.get("USIR_CHECK_BACKUP_TIMER", "")
BACKUP_RESULT = os.environ.get("USIR_CHECK_BACKUP_RESULT", "")
COPY_TO = os.environ.get("USIR_CHECK_COPY_TO", "")
COPY_WORKS = os.environ.get("USIR_CHECK_COPY_WORKS", "") == "yes"
COPY_SAYS = os.environ.get("USIR_CHECK_COPY_SAYS", "")
#: This host has it too, but the ingress proxy lets only 127.0.0.1 in as "this host".
STRANGER = "127.0.0.2"

failures: list[str] = []


def report(ok: bool, text: str) -> None:
    print(("通过  " if ok else "没通过 ") + text, flush=True)
    if not ok:
        failures.append(text)


def note(text: str) -> None:
    print("      " + text, flush=True)


def mention(text: str) -> None:
    """What the operator should know and what is no fault of this server."""
    print("注意  " + text, flush=True)


# ---- HTTPS through the ingress proxy ------------------------------------------------


def tls_context() -> ssl.SSLContext:
    if TLS == "internal":
        return ssl.create_default_context(cadata=CA)
    return ssl.create_default_context()


class LocalHTTPS(http.client.HTTPSConnection):
    """To the ingress proxy on this host, checked against the name it is made for."""

    #: The address it comes from.
    source = "127.0.0.1"

    def connect(self) -> None:
        there = ("127.0.0.1", SHARED_PORT)
        sock = socket.create_connection(there, self.timeout, source_address=(self.source, 0))
        self.sock = self._context.wrap_socket(sock, server_hostname=self.host)


def fetch(
    method: str,
    path: str,
    data: str | None = None,
    extra: dict[str, str] | None = None,
    domain: str = "",
    source: str = LocalHTTPS.source,
) -> tuple[int, dict[str, str], bytes]:
    """Status, headers (lower-case names) and body of one request through the ingress, to
    the server's name or to ``domain``."""
    conn = LocalHTTPS(domain or DOMAIN, 443, timeout=15, context=tls_context())
    conn.source = source
    headers = {"Host": domain or DOMAIN, **(extra or {})}
    if data is not None:
        headers["Content-Type"] = "application/json"
    try:
        conn.request(method, path, body=data, headers=headers)
        response = conn.getresponse()
        raw = response.read()
    finally:
        conn.close()
    return response.status, {k.lower(): v for k, v in response.getheaders()}, raw


def request(method: str, path: str, body: Any = None, domain: str = "") -> tuple[int, Any]:
    data = None if body is None else json.dumps(body)
    status, _, raw = fetch(method, path, data, domain=domain)
    try:
        answer = json.loads(raw) if raw else None
    except ValueError:
        answer = None
    return status, answer


#: By the kind of the CA's answer (RFC 8555, section 6.7): what to look at.
ADVICE = {
    "connection": "它连不上这台服务器。域名的 A 记录要是这台服务器的公网地址，"
    "有 AAAA 记录的话也一样；防火墙和云服务商的安全组要放行 TCP 80 和 443",
    "unauthorized": "它在域名指向的地址上找到的不是这台服务器。A 记录要直接指向这台服务器，"
    "中间不能有 CDN 或者代理；AAAA 记录指向别处的，改正或者删掉",
    "dns": "域名解析不出来。看 A 记录加了没有、有没有写错；刚加的要等几分钟",
    "caa": "域名的 CAA 记录不让它签发证书。在记录里加上 letsencrypt.org，或者把记录删掉",
    "rateLimited": "申请的次数太多了，过了上面写的时间再运行",
}
NO_ANSWER = "这台服务器问不到它。看能不能访问 https://acme-v02.api.letsencrypt.org/directory"


def refusal(domain: str) -> tuple[str, str] | None:
    """Why the CA has not issued the certificate of ``domain``, in its own words, and what
    to look at. None when the ingress proxy has logged no refusal."""
    last = None
    for line in REFUSALS.splitlines():
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        if isinstance(entry, dict) and entry.get("identifier") == domain and "error" in entry:
            last = str(entry["error"])
    if last is None:
        return None
    answer = re.search(r"urn:ietf:params:acme:error:(\w+) - (.+)", last, re.DOTALL)
    if answer is None:
        return last.rpartition("performing request: ")[2], NO_ANSWER
    return answer.group(2), ADVICE.get(answer.group(1), "看它的回答")


def wait_for_certificates() -> bool:
    """Whether the ingress proxy has its certificates, after CERTIFICATE_WAIT_S at most.
    Whoever watches the install sees what is waited for, and at once what the CA refused."""
    deadline = time.monotonic() + CERTIFICATE_WAIT_S
    # The website may have the server's own name.
    for domain in dict.fromkeys((DOMAIN, PUSH_DOMAIN, DIRECTORY_DOMAIN, SITE_DOMAIN)):
        if not domain:
            continue
        told = False
        while True:
            try:
                request("GET", "/", domain=domain)
                break
            except (OSError, http.client.HTTPException):
                if time.monotonic() > deadline:
                    return False  # the checks that follow report it
            if not told:
                told = True
                refused = refusal(domain)
                if refused is None:
                    note(f"等 {domain} 的证书，通常不到一分钟")
                else:
                    note(f"Let's Encrypt 没有签发 {domain} 的证书：{refused[0]}")
                    note(refused[1])
                    note("过一分钟会自动再申请一次，等它的结果")
            time.sleep(3)
    return True


def first_answer(path: str, domain: str) -> tuple[int, Any] | None:
    """The answer to a GET, which needs the certificate of ``domain``. None, and a failed
    check that says why there is none, when it did not get that far."""
    try:
        return request("GET", path, domain=domain)
    except (OSError, http.client.HTTPException) as e:
        refused = refusal(domain) if isinstance(e, ssl.SSLError) else None
        if refused is None:
            report(False, f"经入口代理连不上 {domain}，或者证书不对：{type(e).__name__}: {e}")
        else:
            report(
                False,
                f"没有 {domain} 的证书，Let's Encrypt 没有签发：{refused[0]}\n"
                f"      {refused[1]}。\n"
                "      改好后运行 sudo usir-admin upgrade，它会马上重新申请",
            )
        return None


def certificate_check() -> bool:
    first = first_answer("/_matrix/client/versions", DOMAIN)
    if first is None:
        return False
    status, answer = first
    ok = status == 200 and isinstance(answer, dict) and "versions" in answer
    report(ok, f"客户端接口经入口代理可以访问，证书有效（{status}）")
    return ok


def admin_from_check() -> None:
    """The back end is for the addresses that the operator named (install.sh --admin-from)."""
    # Unless they named that one too.
    if not ADMIN_FROM or any(
        ipaddress.ip_address(STRANGER) in ipaddress.ip_network(named, strict=False)
        for named in ADMIN_FROM
    ):
        return
    asked = [("/admin/", ""), ("/_usir/admin/v1/session", "")]
    if DIRECTORY_DOMAIN:
        asked.append(("/admin/v1/listings", DIRECTORY_DOMAIN))
    answers = [fetch("GET", path, domain=domain, source=STRANGER)[0] for path, domain in asked]
    report(
        set(answers) == {404},
        f"后台只让写明的 {len(ADMIN_FROM)} 个地址或者网段打开，别的地址看不到它"
        f"（{'、'.join(map(str, answers))}）",
    )


def http_checks() -> None:
    status, answer = request("GET", "/.well-known/matrix/server")
    expected = f"{DOMAIN}:443"
    got = answer.get("m.server") if isinstance(answer, dict) else None
    report(status == 200 and got == expected, f"联邦走 443 端口（.well-known 答 {got}）")

    status, answer = request("GET", "/_matrix/key/v2/server")
    name = answer.get("server_name") if isinstance(answer, dict) else None
    report(status == 200 and name == DOMAIN, f"服务器的签名公钥可以取到（server_name {name}）")

    status, _ = request("GET", "/_matrix/federation/v1/version")
    report(status == 200, f"联邦接口可以访问（{status}）")

    status, answer = request("GET", "/_usir/client/v1/server_info")
    info = answer if isinstance(answer, dict) else {}
    report(status == 200 and bool(info), f"服务器信息接口可以访问（{status}）")
    registration = info.get("registration") or {}
    methods = registration.get("methods") or []
    report(bool(methods), f"开放的注册方式：{'、'.join(methods) if methods else '没有'}")
    required = registration.get("invite_code_required")
    note(f"注册{'要' if required else '不要'}邀请码（可调数值 auth.invite_code_required）")
    relay = info.get("relay") or {}
    report(relay.get("available") is True, "服务器信息里有中继")

    status, headers, body = fetch("GET", "/admin/")
    page = (
        status == 200
        and headers.get("content-type", "").startswith("text/html")
        and "frame-ancestors 'none'" in headers.get("content-security-policy", "")
        and b"<html" in body.lower()
    )
    report(page, f"后台的网页可以打开（/admin/，{status}）")
    admin_from_check()

    status, _ = request("POST", "/_usir/client/v1/auth/dev/login", {"v": 1})
    report(status == 404, f"开发登录的路径不存在（{status}）")
    # Without a token: 401 if the development package were there, 404 when it is not.
    status, _ = request("GET", "/_usir/client/v1/auth/dev/dm_rules")
    report(status == 404, f"关掉私聊规则的开关不存在，私聊规则全部生效（{status}）")

    status, _ = request("GET", "/_synapse/admin/v1/server_version")
    report(status == 404, f"Synapse 的管理接口不对外（{status}）")
    # Synapse would take the dots for the name of a room, and ask for a login: 401.
    status, _ = request("GET", "/_synapse/admin/v1/rooms/..%2f..%2f..%2f..%2fx")
    report(status == 404, f"路径里带 .. 的请求不往里转（{status}）")
    status, _ = request("GET", "/_usir/internal/v1/federation_check")
    report(status == 404, f"只给入口代理问的接口不对外（{status}）")
    status, _ = request("GET", "/_matrix/static/client/login/")
    report(status == 404, f"Synapse 自带的网页不对外（{status}）")

    status, _ = request("POST", "/_matrix/client/v3/register", {})
    report(status == 403, f"Synapse 自己的注册接口关闭（{status}）")

    status, answer = request("GET", "/_matrix/client/v3/login")
    flows = answer.get("flows", []) if isinstance(answer, dict) else []
    types = sorted({flow.get("type") for flow in flows if isinstance(flow, dict)})
    report(
        status == 200 and "m.login.password" not in types,
        f"没有密码登录（登录方式：{'、'.join(t for t in types if t) or '无'}）",
    )


def module_settings() -> dict[str, Any]:
    import yaml  # Synapse's own dependency

    with open(CONFIG_PATH, encoding="utf-8") as file:
        modules = yaml.safe_load(file)["modules"]
    settings: dict[str, Any] = modules[0]["config"]
    return settings


class Unanswered(Exception):
    """Why there is no answer from outside, in a word."""


def ask(url: str) -> bytes:
    """What ``url`` answers. Without a proxy and with the system's CAs, like the module's own
    requests."""
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(url, timeout=OUTSIDE_TIMEOUT_S) as response:
            return bytes(response.read(OUTSIDE_MAX_BYTES))
    except urllib.error.HTTPError as e:
        raise Unanswered(str(e.code)) from None
    except (OSError, http.client.HTTPException) as e:
        reason = getattr(e, "reason", None)
        name = type(reason if isinstance(reason, Exception) else e).__name__
        raise Unanswered(name) from None


def outside(url: str, member: str) -> str | None:
    """Why ``url`` did not answer a JSON object with ``member``, or None."""
    try:
        answer = json.loads(ask(url))
    except Unanswered as e:
        return str(e)
    except ValueError:
        answer = None
    return None if isinstance(answer, dict) and answer.get(member) else "应答不对"


def outside_checks(settings: dict[str, Any]) -> None:
    from usir_synapse.auth.oidc import DEFAULTS

    asked = [
        (f" {label} 的签名公钥", "核对不了它的身份令牌，用它的账号登录不了", url, "keys")
        for name, label in (("google", "Google"), ("apple", "Apple"))
        if name in settings["auth"]
        for url in (DEFAULTS[name].jwks_uri,)
    ]
    if "directory" in settings:
        url = settings["directory"]["url"] + "/v1/categories"
        asked.append(("社群目录", "搜索不了社群，也上架不了", url, "categories"))
    for what, effect, url, member in asked:
        problem = outside(url, member)
        if problem is None:
            report(True, f"连得上{what}")
        else:
            mention(f"现在连不上{what}（{problem}）：{effect}")


def mail_check(settings: dict[str, Any]) -> None:
    """Whether codes can go out by email, as far as that shows without sending one."""
    from usir_synapse.auth.mail import DeliveryFailedError, SmtpClient, parse_email_config
    from usir_synapse.common.deliveries import LOGIN

    if "email" not in settings["auth"]:
        return
    config = parse_email_config(settings["auth"]["email"])
    try:
        SmtpClient(config, DOMAIN).log_in()
    except DeliveryFailedError as e:
        if e.step == LOGIN:
            problem = f"邮件服务器不让这台服务器登录（{e.detail}），多半是用户名或者密码不对"
        else:
            problem = f"现在连不上邮件服务器（{e.detail}）"
        mention(f"{problem}：验证码的邮件发不出去，README.md 的“验证码发不出去”写着怎么办")
    else:
        report(True, "连得上邮件服务器" if config.username is None else "邮件服务器让它登录")


def release_check(settings: dict[str, Any]) -> None:
    """Whether there is a newer version (auth.updates, docs/adr/0019-newer-versions.md)."""
    from usir_synapse.auth.updates import installed_release, latest_from, trusted_release_keys

    own = installed_release()
    here = f"第 {own.release} 版（{own.date}）"
    if "updates" not in settings["auth"]:
        mention(f"这台是{here}。每天查新版本是关着的，请自己留意安全更新")
        return
    try:
        latest = latest_from(ask(settings["auth"]["updates"]["url"]), trusted_release_keys())
    except (Unanswered, ValueError) as e:
        problem = str(e) if isinstance(e, Unanswered) else "应答不对"
        mention(f"查不到有没有新版本（{problem}）。这台是{here}")
        return
    if latest.release <= own.release:
        report(True, f"版本：{here}，是最新的")
        return
    what = "有安全更新" if latest.security > own.release else "有新版本"
    newest = f"第 {latest.release} 版（{latest.date}）"
    mention(f"{what}：{newest}，这台是{here}。升级：sudo usir-admin upgrade")


# ---- the backups, the disk and the certificates ----------------------------------------


def backup_check() -> None:
    """The daily backup (install.sh --backup-daily), as selfcheck.sh found it on this host."""
    if not BACKUP_DAILY:
        return
    if BACKUP_TIMER != "active":
        mention(f"每天 {BACKUP_DAILY} 的自动备份停着")
        note("让它接着做：sudo systemctl enable --now usir-backup.timer")
    elif BACKUP_RESULT != "success":  # what it also is before the first one
        mention(f"每天 {BACKUP_DAILY} 自动备份，上一次没有做成")
        note("看为什么：sudo journalctl -u usir-backup -n 20")
    else:
        report(True, f"每天 {BACKUP_DAILY} 自动备份")


def copy_check() -> None:
    """The cloud storage for the backups (install.sh --backup-copy-url), which bin/backup has
    just tried."""
    if COPY_TO and COPY_WORKS:
        report(True, f"备份再存一份到 {COPY_TO}：{COPY_SAYS}")
    elif COPY_TO:
        mention(f"备份现在存不到 {COPY_TO} 去")
        for line in filter(None, (COPY_SAYS or "没有等到回答").splitlines()):
            note(line)
        note("改好以后，在安装目录里运行 sudo bin/backup --copy-check 再试一次")


#: Synapse's files, the uploads among them (compose.yaml).
DATA = "/data"


def condition_checks() -> None:
    from usir_synapse.governance import condition

    disk = condition.read_disk(("/", DATA))
    if disk is None:
        mention("看不出磁盘还剩多少")
    else:
        room = f"磁盘还剩 {condition.size(disk.free)}，一共 {condition.size(disk.total)}"
        if disk.left(condition.LOW) < 1:
            mention(f"{room}。满了以后数据库会停下来，README.md 的“磁盘、备份和证书”写着怎么办")
        else:
            report(True, room)
    domains = [name for name in (DOMAIN, PUSH_DOMAIN, DIRECTORY_DOMAIN, SITE_DOMAIN) if name]
    now = int(time.time() * 1000)
    late = {}
    # One that is not there is a failed check already.
    for name, certificate in condition.read_certificates(list(dict.fromkeys(domains))).items():
        expires = f"{name} 的证书 {condition.day_of(certificate.expires_ts)}（UTC）到期"
        if certificate.late(now):
            late[name] = expires
        else:
            report(True, f"{expires}，到期以前会自己续")
    for name, expires in late.items():
        mention(f"{expires}，早就该续了，还没有续上")
        refused = refusal(name)
        if refused is None:
            note("入口代理的日志里没有写为什么。在安装目录里运行 docker compose logs ingress 看全部的")
        else:
            note(f"Let's Encrypt 没有签发：{refused[0]}")
            note(refused[1])
    if late:
        # Caddy waits longer after every refusal, up to six hours, and what it logged of the
        # last one is said here until then. It begins anew when it starts.
        note(
            "改好以后在安装目录里运行 docker compose restart ingress，入口代理马上再申请一次，"
            "过一分钟再运行自检。不运行的话，最久要等六小时"
        )


# ---- the push gateway -----------------------------------------------------------------


def push_rejected(app: str) -> Any:
    """The push keys the gateway rejects of a notification for a device of ``app`` whose
    push key is "selfcheck".

    The notification has no event, like the ones Synapse sends with an unread count. The
    gateway drops it for every app it knows, so nothing goes to Apple, Google or a push
    service; an app it does not know is rejected.
    """
    device = {"app_id": app, "pushkey": "selfcheck", "data": {"events_only": True}}
    counts = {"id": "", "type": None, "sender": "", "counts": {"unread": 1}}
    body = {"notification": {**counts, "devices": [device]}}
    status, answer = request("POST", PUSH_PATH, body, domain=PUSH_DOMAIN)
    return answer.get("rejected") if status == 200 and isinstance(answer, dict) else status


def push_checks() -> None:
    first = first_answer("/", PUSH_DOMAIN)
    if first is None:
        return
    paths = ("/health", "/_matrix/client/versions", "/_synapse/admin/v1/server_version")
    answers = {"/": first[0], **{p: request("GET", p, domain=PUSH_DOMAIN)[0] for p in paths}}
    closed = all(status == 404 for status in answers.values())
    seen = "、".join(f"{path} {status}" for path, status in answers.items())
    report(closed, f"推送网关的证书有效，它的域名上没有别的接口（{seen}）")
    unknown = [app for app in PUSH_APPS if push_rejected(app) != []]
    other = push_rejected("selfcheck")
    report(
        bool(PUSH_APPS) and not unknown and other == ["selfcheck"],
        f"推送网关只收这几个 App 的推送：{'、'.join(PUSH_APPS) or '没有'}"
        + (f"，它不认得 {'、'.join(unknown)}" if unknown else "")
        + ("" if other == ["selfcheck"] else "，别的 App 的没有退回"),
    )
    problem = push_unreachable()
    if problem is not None:
        mention(f"这台服务器自己推不到推送网关（{problem}）：它上面的人收不到推送")


def push_unreachable() -> str | None:
    """Why the people of this server get no pushes, or None: its Synapse posts to the
    gateway's public name like every other server's, and to no private address."""
    try:
        found = socket.getaddrinfo(PUSH_DOMAIN, 443, type=socket.SOCK_STREAM)
    except OSError:
        return f"{PUSH_DOMAIN} 解析不到"
    addresses = sorted({str(info[4][0]) for info in found})
    private = [a for a in addresses if not ipaddress.ip_address(a).is_global]
    if private:
        return f"{PUSH_DOMAIN} 解析到 {'、'.join(private)}，不是公网地址"
    problem = outside(f"https://{PUSH_DOMAIN}/", "errcode")
    # Nothing is at /: the 404 is the ingress proxy's.
    return None if problem == "404" else problem


# ---- the community directory on this server --------------------------------------------


def directory_checks(settings: dict[str, Any]) -> None:
    first = first_answer("/", DIRECTORY_DOMAIN)
    if first is None:
        return
    paths = ("/health", "/_matrix/client/versions", "/_synapse/admin/v1/server_version")
    answers = {"/": first[0], **{p: request("GET", p, domain=DIRECTORY_DOMAIN)[0] for p in paths}}
    closed = all(status == 404 for status in answers.values())
    seen = "、".join(f"{path} {status}" for path, status in answers.items())
    report(closed, f"社群目录的证书有效，它的域名上没有别的接口（{seen}）")
    status, answer = request("GET", "/v1/categories", domain=DIRECTORY_DOMAIN)
    found = answer.get("categories") if isinstance(answer, dict) else None
    report(status == 200 and bool(found), f"社群目录可以访问（{status}）")
    signed = {"Authorization": f"Bearer {directory_assertion(settings)}"}
    path = "/admin/v1/session"
    ours, _, _ = fetch("GET", path, extra=signed, domain=DIRECTORY_DOMAIN)
    others, _, _ = fetch("GET", path, domain=DIRECTORY_DOMAIN)
    report(
        (ours, others) == (200, 401),
        f"目录的管理接口只认这台服务器的后台（后台的 {ours}，别人的 {others}）",
    )
    if not DIRECTORY_PROBLEM:
        report(True, "目录找得到这台服务器上架的社群")
    elif TLS == "internal":
        mention("目录不认测试证书，这台服务器的社群上不了架")
    else:
        report(False, f"目录找不到这台服务器上架的社群：{DIRECTORY_PROBLEM}")


def directory_assertion(settings: dict[str, Any]) -> str:
    """What the backend shows the directory, for a session that nobody has."""
    from usir_synapse.governance.assertions import AssertionKey, session_id_of

    key = AssertionKey.from_config(settings["governance"])
    if key is None:
        return ""
    now = int(time.time() * 1000)
    session = session_id_of("selfcheck")
    return key.assertion(DOMAIN, DIRECTORY_DOMAIN, session, now, now + 60_000)


# ---- the website on this server ---------------------------------------------------------

#: The home page, those that work with the app, at the addresses it registers, and the two
#: that the app stores want.
SITE_PAGES = ("/", "/en/", "/u", "/c", "/oidc", "/privacy", "/delete-account")


def site_checks() -> None:
    if first_answer("/", SITE_DOMAIN) is None:
        return
    answers = {path: fetch("GET", path, domain=SITE_DOMAIN) for path in SITE_PAGES}
    good = all(
        status == 200
        and headers.get("content-type", "").startswith("text/html")
        and "frame-ancestors 'none'" in headers.get("content-security-policy", "")
        for status, headers, _ in answers.values()
    )
    seen = "、".join(f"{path} {status}" for path, (status, _, _) in answers.items())
    none = "：还没有构建成过，运行 bin/publish-site 看原因" if answers["/"][0] == 404 else ""
    report(good, f"官网的证书有效，页面打得开，不跳转（{seen}）{none}")
    status, headers, _ = fetch("GET", "/u/", domain=SITE_DOMAIN)
    missing = status == 404 and headers.get("content-type", "").startswith("text/html")
    report(missing, f"官网上没有的地址说找不到（{status}）")
    page = answers["/delete-account"][2].decode(errors="replace")
    report(f'data-server="{DOMAIN}"' in page, "官网的注销页管的是这台服务器的账号")
    if SITE_DOMAIN != DOMAIN:
        status, headers, _ = fetch("GET", "/")
        led = (status, headers.get("location")) == (302, f"https://{SITE_DOMAIN}/")
        report(led, f"在浏览器里打开服务器的域名，转到官网（{status}）")


def image_checks() -> None:
    absent = importlib.util.find_spec("usir_synapse_dev") is None
    report(absent, "镜像里没有开发登录的包 usir_synapse_dev")


# ---- nothing that identifies a client ---------------------------------------------

#: Documentation addresses (RFC 5737, RFC 3849), nobody's. ``plant`` sends them as the
#: client address in every forwarding header; neither may turn up anywhere.
PLANTED = ("203.0.113.7", "2001:db8::7")
FORWARDING_HEADERS = (
    "X-Forwarded-For",
    "X-Real-IP",
    "X-Usir-Client-Address",
    "X-Client-IP",
    "Client-IP",
    "True-Client-IP",
    "CF-Connecting-IP",
    "X-Cluster-Client-IP",
)
PLANTED_REQUESTS: tuple[tuple[str, str, Any], ...] = (
    ("GET", "/_matrix/client/versions", None),
    ("GET", "/_usir/client/v1/server_info", None),
    # The two path groups on which the proxy hands the module the client address.
    ("POST", "/_usir/client/v1/auth/challenge", {"v": 1, "method": "key"}),
    ("POST", "/_usir/client/v1/auth/key/verify", {"v": 1}),
    ("GET", "/_usir/public/v1/version", None),
    ("POST", "/_matrix/client/v3/login", {"type": "m.login.token", "token": "selfcheck"}),
    ("GET", "/_matrix/client/v3/account/whoami", None),
    ("GET", "/_matrix/federation/v1/version", None),
    ("GET", "/_synapse/admin/v1/server_version", None),
)
#: Where Synapse 1.167 keeps the addresses of clients.
ADDRESS_COLUMNS = (("user_ips", "ip"), ("devices", "ip"), ("ui_auth_sessions_ips", "ip"))
#: Synapse's own email addresses and phone numbers, which U社 does not use.
THREEPID_TABLES = (
    "user_threepids",
    "user_threepid_id_server",
    "threepid_validation_session",
    "threepid_validation_token",
)
#: The tables of the login, relay, DM and shared parts, which keep email addresses,
#: phone numbers and third-party accounts only as keyed hashes. The other parts' tables
#: hold what users and operators wrote (community descriptions, reports, notes).
OWN_TABLES = ("usir\\_auth\\_%", "usir\\_common\\_%", "usir\\_relay\\_%", "usir\\_dm\\_%")
DATABASE = {
    "host": "127.0.0.1",
    "port": 5432,
    "dbname": "synapse",
    "user": "synapse",
    "passfile": "/run/usir/pgpass",
}

_IPV4 = re.compile(r"(?<![\w.])\d{1,3}(?:\.\d{1,3}){3}(?!\.?\d)(?![\w])")
_IPV6 = re.compile(
    r"(?<![\w:.])[0-9A-Fa-f]{0,4}(?::[0-9A-Fa-f]{0,4}){2,7}(?:%[\w.-]+)?(?![\w:]|\.\d)"
)
_EMAIL = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}(?![\w-])")
_PHONE = re.compile(r"(?<![\w+])\+[1-9][0-9]{6,14}(?![\w])")
#: A line of ``docker compose logs --no-color``: "synapse-1  | ...".
_LOG_LINE = re.compile(r"([a-z0-9_.-]+?)(?:-[0-9]+)?\s+\| ?(.*)")

Address = ipaddress.IPv4Address | ipaddress.IPv6Address


def host_addresses(
    fib_trie: str = "/proc/net/fib_trie", if_inet6: str = "/proc/net/if_inet6"
) -> set[Address]:
    """The addresses of this host's interfaces (the container shares its network)."""
    found: set[Address] = set()
    try:
        with open(fib_trie, encoding="ascii") as lines:
            last = None
            for line in lines:
                text = line.strip()
                if text.startswith("|-- "):
                    last = text[4:]
                elif text == "/32 host LOCAL" and last:
                    found.add(ipaddress.IPv4Address(last))
    except (OSError, ValueError):
        pass
    try:
        with open(if_inet6, encoding="ascii") as lines:
            for line in lines:
                raw = line.split()[0] if line.strip() else ""
                if len(raw) == 32:
                    found.add(ipaddress.IPv6Address(int(raw, 16)))
    except (OSError, ValueError):
        pass
    return found


def _address(text: str) -> Address | None:
    try:
        address = ipaddress.ip_address(text)
    except ValueError:
        return None
    if isinstance(address, ipaddress.IPv6Address) and address.ipv4_mapped is not None:
        return address.ipv4_mapped
    return address


def is_local(address: Address, own: set[Address]) -> bool:
    return address.is_loopback or address.is_unspecified or address in own


def identifying(text: str, own: set[Address]) -> Counter[str]:
    """Counts of what in ``text`` could identify a client: an address other than this
    host's, an email address, a phone number in international form."""
    counts: Counter[str] = Counter()
    if "." in text or ":" in text:
        for pattern in (_IPV4, _IPV6):
            for match in pattern.finditer(text):
                address = _address(match.group())
                if address is not None and not is_local(address, own):
                    counts["本机以外的地址"] += 1
    if "@" in text:
        counts["邮箱"] += len(_EMAIL.findall(text))
    if "+" in text:
        counts["手机号"] += len(_PHONE.findall(text))
    return +counts


def _planted(text: str) -> bool:
    return any(address in text for address in PLANTED) or "2001:DB8::7" in text.upper()


def plant() -> int:
    """Requests whose every forwarding header names a made-up client."""
    if not wait_for_certificates():
        return 0
    sent = 0
    for address in PLANTED:
        name = f'"[{address}]"' if ":" in address else address
        headers = {header: address for header in FORWARDING_HEADERS}
        headers["Forwarded"] = f"for={name}"
        for method, path, body in PLANTED_REQUESTS:
            data = None if body is None else json.dumps(body)
            try:
                fetch(method, path, data, headers)
                sent += 1
            except (OSError, http.client.HTTPException):
                pass
        for domain, path in (
            (PUSH_DOMAIN, PUSH_PATH),
            (DIRECTORY_DOMAIN, "/v1/search"),
            (SITE_DOMAIN, "/u"),
        ):
            if not domain:
                continue
            try:
                fetch("POST", path, "{}", headers, domain)
                sent += 1
            except (OSError, http.client.HTTPException):
                pass
    note(f"发出 {sent} 个带编造的客户端地址的请求（{'、'.join(PLANTED)}）")
    return 0


def _summary(counts: dict[str, Counter[str]]) -> str:
    parts = []
    for kind in ("本机以外的地址", "邮箱", "手机号"):
        where = sorted(place for place, found in counts.items() if found[kind])
        if where:
            total = sum(found[kind] for found in counts.values())
            parts.append(f"{kind} {total} 处（{'、'.join(where)}）")
    return "；".join(parts)


#: Not the database's password: with it, a login must be refused.
WRONG_PASSWORD = "selfcheck-wrong-password"  # noqa: S105


def password_check(psycopg2: Any) -> None:
    """Over TCP the database wants the password, even on 127.0.0.1.

    Every container uses the host's network, so without it any program on this
    machine, the relay and the ingress proxy included, would own the database.
    Called after a login with the password worked, so a refusal here is the
    password's doing.
    """
    try:
        psycopg2.connect(
            connect_timeout=10, **{**DATABASE, "password": WRONG_PASSWORD, "passfile": os.devnull}
        ).close()
    except psycopg2.OperationalError:
        report(True, "数据库在 127.0.0.1 上也要密码：密码不对就登录不了")
    else:
        report(False, "数据库在 127.0.0.1 上不用密码也能登录：这台机器上的任何程序都能读写它")


def database_checks(own: set[Address]) -> None:
    try:
        import psycopg2  # in Synapse's image
    except ImportError:
        report(False, "检查数据库要用 psycopg2，Synapse 的镜像里没有")
        return
    try:
        conn = psycopg2.connect(connect_timeout=10, **DATABASE)
    except psycopg2.Error as e:
        report(False, f"连不上数据库：{type(e).__name__}")
        return
    password_check(psycopg2)
    try:
        with conn.cursor() as cur:
            planted = False
            seen: set[str] = set()
            for table, column in ADDRESS_COLUMNS:
                cur.execute(f"SELECT DISTINCT {column} FROM {table} WHERE {column} IS NOT NULL")  # noqa: S608
                seen.update(str(value) for (value,) in cur.fetchall())
            outside = 0
            for value in seen:
                address = _address(value)
                planted = planted or _planted(value)
                if address is None or not is_local(address, own):
                    outside += 1
            report(
                outside == 0,
                f"Synapse 记下的客户端地址都是本机的（{len(seen)} 个不同的地址，"
                f"本机以外的 {outside} 个）",
            )
            kept = 0
            for table in THREEPID_TABLES:
                cur.execute("SELECT to_regclass(%s)", (table,))
                if cur.fetchone()[0] is None:
                    continue
                cur.execute(f"SELECT count(*) FROM {table}")  # noqa: S608
                kept += cur.fetchone()[0]
            report(kept == 0, f"Synapse 自己没有存邮箱和手机号（第三方标识的表里有 {kept} 行）")
            cur.execute(
                "SELECT table_name, column_name FROM information_schema.columns"
                " WHERE table_schema = current_schema() AND table_name LIKE ANY (%s)"
                " AND data_type IN ('text', 'character varying', 'json', 'jsonb')"
                " ORDER BY table_name, column_name",
                (list(OWN_TABLES),),
            )
            columns = cur.fetchall()
            counts: dict[str, Counter[str]] = {}
            for table, column in columns:
                cur.execute(f'SELECT "{column}"::text FROM "{table}" WHERE "{column}" IS NOT NULL')  # noqa: S608
                for (value,) in cur.fetchall():
                    counts.setdefault(table, Counter()).update(identifying(value, own))
                    planted = planted or _planted(value)
            tables = len({table for table, _ in columns})
            found = _summary(counts)
            report(
                not found,
                f"登录、中继和私聊的表里没有地址、明文邮箱和手机号（{tables} 张表）"
                + (f"：{found}" if found else ""),
            )
            report(not planted, f"数据库里没有编造的客户端地址（{'、'.join(PLANTED)}）")
    except psycopg2.Error as e:
        report(False, f"检查数据库时出错：{type(e).__name__}")
    finally:
        conn.close()


def _about_certificates(text: str) -> bool:
    """A line of the ingress proxy's certificate manager. It may name addresses, but those
    of the CA and of what the domain points to, never a client's."""
    if not text.startswith("{"):
        return False
    try:
        entry = json.loads(text)
    except ValueError:
        return False
    logger = str(entry.get("logger", "")) if isinstance(entry, dict) else ""
    return logger.startswith(("tls.obtain", "tls.renew", "tls.issuance"))


def log_checks(lines: Iterable[str], own: set[Address]) -> None:
    counts: dict[str, Counter[str]] = {}
    planted: set[str] = set()
    total = 0
    for raw in lines:
        total += 1
        match = _LOG_LINE.fullmatch(raw.rstrip("\n"))
        service, text = (match.group(1), match.group(2)) if match else ("?", raw)
        found_here = counts.setdefault(service, Counter())
        if not (service == "ingress" and _about_certificates(text)):
            found_here.update(identifying(text, own))
        if _planted(text):
            planted.add(service)
    services = "、".join(sorted(counts)) or "没有"
    found = _summary(counts)
    report(
        total > 0 and not found,
        f"各容器的日志里没有本机以外的地址、邮箱和手机号（{services}，共 {total} 行）"
        + (f"：{found}" if found else ""),
    )
    report(
        not planted,
        f"日志里没有编造的客户端地址（{'、'.join(PLANTED)}）"
        + (f"：出现在 {'、'.join(sorted(planted))}" if planted else ""),
    )


# ---- STUN and TURN (RFC 8489, RFC 8656) -------------------------------------------

MAGIC = 0x2112A442
BINDING, ALLOCATE, REFRESH, CREATE_PERMISSION = 0x001, 0x003, 0x004, 0x008
REQUEST, SUCCESS, ERROR = 0x000, 0x100, 0x110
USERNAME, MESSAGE_INTEGRITY, ERROR_CODE, LIFETIME = 0x0006, 0x0008, 0x0009, 0x000D
XOR_PEER_ADDRESS, REALM, NONCE, XOR_RELAYED_ADDRESS = 0x0012, 0x0014, 0x0015, 0x0016
REQUESTED_TRANSPORT, XOR_MAPPED_ADDRESS = 0x0019, 0x0020
UDP_PROTOCOL = 17


@dataclass
class Message:
    kind: int
    attributes: dict[int, bytes] = field(default_factory=dict)

    @property
    def error(self) -> int | None:
        value = self.attributes.get(ERROR_CODE)
        if value is None or len(value) < 4:
            return None
        return value[2] * 100 + value[3]


def _attribute(kind: int, value: bytes) -> bytes:
    padding = b"\0" * (-len(value) % 4)
    return struct.pack("!HH", kind, len(value)) + value + padding


def encode(
    method: int,
    attributes: list[tuple[int, bytes]],
    key: bytes | None,
    txid: bytes | None = None,
) -> bytes:
    """A request; with ``key`` (long-term credentials) it ends with MESSAGE-INTEGRITY."""
    txid = txid or secrets.token_bytes(12)
    body = b"".join(_attribute(kind, value) for kind, value in attributes)
    if key is None:
        return struct.pack("!HHI", method | REQUEST, len(body), MAGIC) + txid + body
    # MESSAGE-INTEGRITY covers the header with the length that includes it.
    header = struct.pack("!HHI", method | REQUEST, len(body) + 24, MAGIC) + txid
    digest = hmac.new(key, header + body, hashlib.sha1).digest()
    return header + body + _attribute(MESSAGE_INTEGRITY, digest)


def decode(data: bytes) -> Message:
    kind, length, magic = struct.unpack("!HHI", data[:8])
    if magic != MAGIC or len(data) < 20 + length:
        raise ValueError("not a STUN message")
    attributes: dict[int, bytes] = {}
    offset = 20
    while offset + 4 <= 20 + length:
        attr, size = struct.unpack("!HH", data[offset : offset + 4])
        attributes.setdefault(attr, data[offset + 4 : offset + 4 + size])
        offset += 4 + size + (-size % 4)
    return Message(kind, attributes)


def xor_address(value: bytes) -> tuple[str, int]:
    family, port = value[1], struct.unpack("!H", value[2:4])[0] ^ (MAGIC >> 16)
    if family == 1:
        raw = struct.unpack("!I", value[4:8])[0] ^ MAGIC
        return str(ipaddress.IPv4Address(raw)), port
    raise ValueError("only IPv4 addresses are checked")


def peer(address: str) -> bytes:
    raw = int(ipaddress.IPv4Address(address)) ^ MAGIC
    return struct.pack("!BBHI", 0, 1, 0 ^ (MAGIC >> 16), raw)


class Udp:
    def __init__(self, address: tuple[str, int]) -> None:
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.settimeout(2)
        self.address = address

    def exchange(self, data: bytes) -> Message:
        for _ in range(3):
            self.sock.sendto(data, self.address)
            try:
                return decode(self.sock.recv(65535))
            except TimeoutError:
                continue
        raise TimeoutError("no answer over UDP")

    def close(self) -> None:
        self.sock.close()


class Tcp:
    def __init__(self, address: tuple[str, int]) -> None:
        self.sock = socket.create_connection(address, timeout=5)

    def _read(self, size: int) -> bytes:
        data = b""
        while len(data) < size:
            chunk = self.sock.recv(size - len(data))
            if not chunk:
                raise ConnectionError("the relay closed the connection")
            data += chunk
        return data

    def exchange(self, data: bytes) -> Message:
        self.sock.sendall(data)
        header = self._read(20)
        length = struct.unpack("!H", header[2:4])[0]
        return decode(header + self._read(length))

    def close(self) -> None:
        self.sock.close()


def stun_check(name: str, connect: Callable[[], Udp | Tcp]) -> None:
    """An address request without credentials. The app sends one to every address of the
    relay to find the first that works: unlike an allocation it takes no relay port."""
    try:
        link = connect()
    except OSError as e:
        report(False, f"中继（{name}）连不上：{e}")
        return
    try:
        answer = link.exchange(encode(BINDING, [], None))
        report(
            answer.kind == BINDING | SUCCESS and XOR_MAPPED_ADDRESS in answer.attributes,
            f"中继（{name}）回答不带凭据的地址探测（STUN）",
        )
    except (OSError, ValueError) as e:
        report(False, f"中继（{name}）不回答地址探测（STUN）：{type(e).__name__}: {e}")
    finally:
        link.close()


def turn_credentials(label: str = "selfcheck") -> tuple[str, str]:
    """Credentials as the module signs them. The module counts no traffic under the
    default label: it is not one of its labels (22 characters)."""
    from usir_synapse.relay.service import turn_password

    with open(TURN_SECRET_PATH, encoding="utf-8") as f:
        secret = f.read().strip().encode("utf-8")
    username = f"{int(time.time()) + 600}:{label}"
    return username, turn_password(secret, username)


def long_term_key(username: str, realm: str, password: str) -> bytes:
    """RFC 8489 section 9.2.2; the values here need no SASLprep."""
    return hashlib.md5(f"{username}:{realm}:{password}".encode()).digest()  # noqa: S324


def turn_check(name: str, connect: Callable[[], Udp | Tcp], check_peers: bool) -> None:
    try:
        username, password = turn_credentials()
    except OSError as e:
        report(False, f"读不到中继的共享密钥：{e.strerror}")
        return
    transport = struct.pack("!B3x", UDP_PROTOCOL)
    try:
        link = connect()
    except OSError as e:
        report(False, f"中继（{name}）连不上：{e}")
        return
    try:
        first = link.exchange(encode(ALLOCATE, [(REQUESTED_TRANSPORT, transport)], None))
        realm, nonce = first.attributes.get(REALM, b""), first.attributes.get(NONCE, b"")
        if first.error != 401 or not nonce:
            report(False, f"中继（{name}）没有要求凭据（{first.error}）")
            return
        report(realm.decode() == DOMAIN, f"中继（{name}）的 realm 是服务器名（{realm.decode()}）")
        key = long_term_key(username, realm.decode(), password)
        auth = [(USERNAME, username.encode()), (REALM, realm), (NONCE, nonce)]
        answer = link.exchange(encode(ALLOCATE, [(REQUESTED_TRANSPORT, transport), *auth], key))
        if answer.kind != ALLOCATE | SUCCESS:
            report(False, f"中继（{name}）不认模块签发的凭据（{answer.error}）")
            return
        relayed = xor_address(answer.attributes[XOR_RELAYED_ADDRESS])[0]
        report(
            relayed == PUBLIC_IP,
            f"中继（{name}）接受模块签发的凭据，转发地址是 {relayed}（应为 {PUBLIC_IP}）",
        )
        if check_peers:
            for address in ("10.1.2.3", "127.0.0.1", "192.168.1.1"):
                refused = link.exchange(
                    encode(CREATE_PERMISSION, [(XOR_PEER_ADDRESS, peer(address)), *auth], key)
                )
                report(refused.error == 403, f"中继拒绝转发到 {address}（{refused.error}）")
            if ipaddress.ip_address(PUBLIC_IP).is_global:
                allowed = link.exchange(
                    encode(CREATE_PERMISSION, [(XOR_PEER_ADDRESS, peer(PUBLIC_IP)), *auth], key)
                )
                report(
                    allowed.kind == CREATE_PERMISSION | SUCCESS,
                    f"中继可以转发到本服务器的公网地址（{allowed.error or '成功'}）",
                )
        link.exchange(encode(REFRESH, [(LIFETIME, struct.pack("!I", 0)), *auth], key))
    except (OSError, KeyError, ValueError) as e:
        report(False, f"中继（{name}）的应答不对：{type(e).__name__}: {e}")
    finally:
        link.close()


def relay_checks() -> None:
    """The three addresses that the module gives to the apps, in the same order."""
    links: tuple[tuple[str, Callable[[], Udp | Tcp]], ...] = (
        ("UDP", lambda: Udp((RELAY_IP, TURN_PORT))),
        ("TCP", lambda: Tcp((RELAY_IP, TURN_PORT))),
        (f"TCP {SHARED_PORT}", lambda: Tcp((RELAY_IP, SHARED_PORT))),
    )
    for name, connect in links:
        stun_check(name, connect)
        turn_check(name, connect, check_peers=name == "UDP")


# ---- services on 127.0.0.1 only, the relay's traffic cap ----------------------------

#: TCP ports that only this host may reach (compose.yaml).
LOCAL_ONLY = (
    (2080, "入口代理的健康检查"),
    (5432, "数据库"),
    (8008, "Synapse"),
    (STATS_PORT, "中继的统计"),
    (CLI_PORT, "中继的命令行"),
)
#: coturn reports an allocation's last traffic as it ends.
REPORT_WAIT_S = 10


def reaches(address: Address, port: int) -> bool:
    try:
        with socket.create_connection((str(address), port), timeout=2):
            return True
    except OSError:
        return False


def other_addresses(own: set[Address]) -> list[Address]:
    """This host's addresses but the loopback and link-local ones, IPv4 first."""
    return sorted(
        (a for a in own if not (a.is_loopback or a.is_link_local or a.is_unspecified)),
        key=lambda a: (a.version, a),
    )


def local_only_check(addresses: list[Address]) -> None:
    """The services on 127.0.0.1 answer on none of ``addresses`` (this host's others)."""
    if not addresses:
        print("      本机没有别的地址，不用核对只在本机的服务")
        return
    push = ((PUSH_PORT, "推送网关"),) if PUSH_DOMAIN else ()
    directory = ((DIRECTORY_PORT, "社群目录"),) if DIRECTORY_DOMAIN else ()
    for port, name in (*LOCAL_ONLY, *push, *directory):
        reached = [str(a) for a in addresses if reaches(a, port)]
        where = f"，从 {'、'.join(reached)} 也连得上" if reached else ""
        report(not reached, f"{name}（TCP {port}）只在 127.0.0.1 上{where}")


def shared_port_check(addresses: list[Address]) -> None:
    """Port 443 answers on ``addresses`` (this host's others), on those of IPv6 too: whether
    there is IPv6, HAProxy's container looks only as it starts (compose.yaml)."""
    if not addresses:
        return
    closed = [str(a) for a in addresses if not reaches(a, SHARED_PORT)]
    where = f"，{'、'.join(closed)} 连不上" if closed else ""
    kinds = Counter(a.version for a in addresses)
    counted = "、".join(f"IPv{version} {n} 个" for version, n in sorted(kinds.items()))
    report(
        not closed,
        f"网页和中继共用的 TCP {SHARED_PORT} 在本机别的地址上都连得上（{counted}）{where}",
    )
    if closed:
        note("机器后来才有 IPv6 的，在安装目录里运行 docker compose restart port443，再自检一次")


def stats_acl_check(endpoint: Any) -> None:
    """Without a password the relay's statistics do nothing; the module's user may only
    subscribe to the traffic reports, not to the status messages (they carry the phones'
    addresses) or any key."""
    from usir_synapse.relay import traffic

    def ask(*args: str) -> str:
        sock.sendall(traffic.command(*args))
        try:
            traffic.read_reply(reader)
        except traffic.ProtocolError as e:
            return str(e)
        return "可以"

    with socket.create_connection((endpoint.host, endpoint.port), timeout=5) as sock:
        sock.settimeout(5)
        reader = traffic.Reader(sock)
        anonymous = [ask("PSUBSCRIBE", "turn/*"), ask("KEYS", "*")]
        report(
            anonymous == ["NOPERM"] * 2,
            f"中继的统计不登录什么都做不了（订阅、读键：{'、'.join(anonymous)}）",
        )
        if ask("AUTH", endpoint.user, endpoint.password) != "可以":
            report(False, "中继的统计不认模块的用户和密码")
            return
        status = "turn/realm/*/user/*/allocation/*/status"
        module = [ask("PSUBSCRIBE", status), ask("KEYS", "*"), ask("PUBLISH", "turn/x", "x")]
        report(
            module == ["NOPERM"] * 3,
            f"模块的用户只能订阅流量报告（状态消息、读键、发布：{'、'.join(module)}）",
        )


def traffic_check() -> None:
    """The module hears what the relay relays and can end a session (ADR 0011): a
    session of the check's own, under a label no account has."""
    from usir_synapse.relay import traffic

    try:
        config = traffic.parse_traffic(
            {
                "stats": {"port": STATS_PORT, "password_path": STATS_PASSWORD_PATH},
                "cli": {"port": CLI_PORT, "password_path": CLI_PASSWORD_PATH},
            }
        )
        label = "selfcheck-" + secrets.token_hex(6)
        username, password = turn_credentials(label)
    except (OSError, ValueError) as e:
        report(False, f"中继的流量统计没有配好：{e}")
        return
    try:
        stats_acl_check(config.stats)
    except (OSError, ValueError, traffic.ProtocolError) as e:
        report(False, f"连不上中继的统计：{type(e).__name__}")
        return
    heard: list[int] = []

    def on_report(realm: str, got: str, size: int) -> None:
        if (realm, got) == (DOMAIN, label):
            heard.append(size)

    listener = traffic.StatsListener(config.stats, on_report)
    listener.start()
    link = None
    try:
        connected = listener.connected.wait(REPORT_WAIT_S)
        report(connected, f"模块能收到中继的流量统计（{listener.failure or '连上了'}）")
        if not connected:
            return
        link = Udp((RELAY_IP, TURN_PORT))
        transport = struct.pack("!B3x", UDP_PROTOCOL)
        first = link.exchange(encode(ALLOCATE, [(REQUESTED_TRANSPORT, transport)], None))
        realm = first.attributes[REALM]
        auth = [(USERNAME, username.encode()), (REALM, realm), (NONCE, first.attributes[NONCE])]
        key = long_term_key(username, realm.decode(), password)
        answer = link.exchange(encode(ALLOCATE, [(REQUESTED_TRANSPORT, transport), *auth], key))
        if answer.kind != ALLOCATE | SUCCESS:
            report(False, f"中继没有给流量的自检分配地址（{answer.error}）")
            return
        cancelled = traffic.cancel_sessions(config.cli, [label])
        # A cancelled allocation is gone: refreshing it fails, credentials or not.
        refreshed = link.exchange(encode(REFRESH, [(LIFETIME, struct.pack("!I", 600)), *auth], key))
        report(
            cancelled == 1 and refreshed.error == 437,
            f"模块能从中继的命令行切断会话（切断 {cancelled} 个，之后中继答 {refreshed.error}）",
        )
        deadline = time.monotonic() + REPORT_WAIT_S
        while not heard and time.monotonic() < deadline:
            time.sleep(0.2)
        report(bool(heard), f"中继报告了这个会话经过的流量（{sum(heard)} 字节）")
    except (OSError, KeyError, ValueError, traffic.ProtocolError) as e:
        report(False, f"流量的自检出错：{type(e).__name__}")
    finally:
        if link is not None:
            link.close()
        listener.stop()


def main(argv: list[str]) -> int:
    missing = [
        name
        for name in ("USIR_CHECK_DOMAIN", "USIR_CHECK_RELAY_IP", "USIR_CHECK_PUBLIC_IP")
        if not os.environ.get(name)
    ]
    if missing:
        print(f"缺少环境变量 {'、'.join(missing)}：请用 selfcheck.sh 运行", file=sys.stderr)
        return 2
    if argv[1:] == ["plant"]:
        return plant()
    print(f"自检 {DOMAIN}", flush=True)
    image_checks()
    if certificate_check():
        try:
            http_checks()
        except (OSError, http.client.HTTPException) as e:
            report(False, f"经入口代理的请求出错：{type(e).__name__}: {e}")
    if PUSH_DOMAIN:
        try:
            push_checks()
        except (OSError, http.client.HTTPException) as e:
            report(False, f"对推送网关的请求出错：{type(e).__name__}: {e}")
    settings = module_settings()
    if DIRECTORY_DOMAIN:
        try:
            directory_checks(settings)
        except (OSError, http.client.HTTPException) as e:
            report(False, f"对社群目录的请求出错：{type(e).__name__}: {e}")
    if SITE_DOMAIN:
        try:
            site_checks()
        except (OSError, http.client.HTTPException) as e:
            report(False, f"对官网的请求出错：{type(e).__name__}: {e}")
    outside_checks(settings)
    mail_check(settings)
    release_check(settings)
    relay_checks()
    traffic_check()
    relay = _address(RELAY_IP)
    others = other_addresses(host_addresses() | ({relay} if relay is not None else set()))
    shared_port_check(others)
    local_only_check(others)
    own = host_addresses() | {a for a in map(_address, (RELAY_IP, PUBLIC_IP)) if a is not None}
    database_checks(own)
    if os.environ.get("USIR_CHECK_LOGS") == "stdin":
        log_checks((raw.decode("utf-8", "replace") for raw in sys.stdin.buffer), own)
    else:
        report(False, "没有拿到各容器的日志：请用 selfcheck.sh 运行")
    backup_check()
    copy_check()
    condition_checks()
    if failures:
        # Again at the end: the list is long.
        print(f"{len(failures)} 项没通过：", flush=True)
        for text in failures:
            print(f"- {text}", flush=True)
        return 1
    print("全部通过。", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
