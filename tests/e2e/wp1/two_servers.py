# SPDX-License-Identifier: AGPL-3.0-only
"""What phones and other computers do with two freshly installed servers, for two_servers.sh.

It runs in a container of its own on the network of the two machines, and knows of the
servers what their operators and users do: their names, and the invite codes and login
links that install.sh printed at the end (``/out/<machine>.txt``). Its steps:

``first``  the login links open each server's backend, once, and it lists the printed
    invite codes; a code registers one account, and without one there is none. The second
    server has a mail server: install.sh has sent its operator a letter to try it, and Bob
    signs up with his address and the code of another one. Alice on
    the first server and Bob on the second then write to each other in a direct chat,
    device to device and in a community of the first server, which Bob looks at and
    joins from his; he gets a file of hers, and what one sends through the relay of her
    server reaches the other through the relay of his, by each of the addresses that a
    relay has: UDP, TCP, and TCP on the port of the web server. Neither relay forwards
    to addresses inside. The community directory on the first server finds what either of
    the two lists, for the people of both; the backend of the first takes a community of
    the second out of it and puts it back, and that of the second may not. The website,
    under a name of its own, answers with its pages and nothing else. From outside
    there is nothing but the web server and the relay: no other TCP port is open, and no
    way of writing the path gets to Synapse's admin API or to what the module answers the
    ingress proxy only. At the end it asks each server and the directory for more than
    one address may, and claims to be another one;
``other``  a phone on another address, right after that, is not held up;
``published``  the website shows what its operator put on it (publish in two_servers.sh);
``away``   the second server is gone, and Alice writes to Bob;
``moved``  the second server is back on another machine and address, from its backup:
    Bob's device is still logged in, he gets what Alice wrote meanwhile, and they go on
    writing in both rooms; then he takes a new phone and logs in with his address;
``listed``  the first server is back from its backup, or has its directory again: the
    directory knows what it knew, what the backend noted included;
``unlisted``  the first server has no directory any more: its name answers nothing, and
    nobody finds a community;
``here``   the website has the first server's name, and the server is as reachable, and as
    closed, as before; the name that the website had answers nothing;
``siteless``  the first server has no website any more;
``elsewhere``  the first server's back end is for one address only, from which the operator
    goes on with ``listed``, and this is another one: neither the back end is there nor what
    it asks the directory, however the path is written, and everything else is.

Usage: ``two_servers.py STEP --ca ROOT_CERTIFICATE HS1 HS2 DIRECTORY WEBSITE MAIL <state
>next-state``; the state holds access tokens. What passed goes to standard error, without
tokens, codes or addresses.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import secrets
import socket
import struct
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any, TypeVar

# The directory of this script is on Python's path when it runs.
from mainland_probe import (
    ALLOCATE,
    MAGIC,
    NONCE,
    REALM,
    REQUESTED_TRANSPORT,
    UDP_PROTOCOL,
    USERNAME,
    XOR_RELAYED_ADDRESS,
    HttpError,
    StunLink,
    Target,
    connection,
    encode,
    parse_turn_uri,
    register,
    solve,
    tls_context,
)

if TYPE_CHECKING:
    import ssl

T = TypeVar("T")
MEGOLM = "m.megolm.v1.aes-sha2"
WAIT_S = 60.0
#: For a message sent while its server was away: the sender's Synapse is still trying to
#: deliver it, with up to 84 seconds between two tries (60 times a random 0.8 to 1.4).
AWAY_WAIT_S = 150.0
#: The web server and the relay (README.md of server/deploy, "需要准备的").
OPEN_TCP_PORTS = {80, 443, 3478}
#: Ways of writing a path that some servers take for the same one.
SPELLINGS = (
    "/{0}/{1}",
    "//{0}/{1}",
    "/{0}//{1}",
    "/{0}/./{1}",
    "/x/../{0}/{1}",
    "/{0}/x/../{1}",
    "/{0}/%2e/{1}",
    "/x/%2e%2e/{0}/{1}",
    "/{0}%2F{1}",
    "/%5F{2}/{1}",
    "/{0};x/{1}",
    "/{0}/{1}?x=/_matrix/client/versions",
    "/{0}/{1}/..%2f..%2f..%2f..%2fx",
    # Encoded twice: whoever decodes once more than the other sees another path.
    "/{0}%252f{1}",
    "/{0}/x/%252E%252E/{1}",
    # Browsers and Windows take this for a slash.
    "/{0}\\{1}",
    "/{0}/x\\..\\{1}",
)
#: One of Synapse's own pages that belong to the client API, and what it may still do.
LOGIN_PAGE = "/_matrix/client/v3/auth/m.login.registration_token/fallback/web?session=x"
SANDBOX = "sandbox; default-src 'none'; frame-ancestors 'none'"
#: Addresses behind the relay: this machine, Docker's network, private and cloud ones.
INSIDE = ("127.0.0.1", "172.17.0.1", "10.0.0.1", "192.168.0.1", "169.254.169.254")
# TURN (RFC 8656): what two allocations need to exchange something.
CREATE_PERMISSION, SEND, DATA_INDICATION = 0x0008, 0x0016, 0x0017
XOR_PEER_ADDRESS, DATA = 0x0012, 0x0013
#: Where the operator of the second server (two_servers.sh) and Bob get their letters: the
#: mail server keeps all of them, whatever the address.
OPERATOR, BOB = "operator@example.test", "bob@example.test"
#: The addresses of a relay, in the order that a phone tries them.
WAYS = ("turn:{}:3478?transport=udp", "turn:{}:3478?transport=tcp", "turn:{}:443?transport=tcp")
#: What the operator writes to a community in the directory.
NOTE = "下架过一次，已经恢复"
#: Pages of the website, those for the app at the addresses that it registers.
PAGES = ("/", "/en", "/u", "/u?x=1", "/c", "/oidc", "/download", "/privacy", "/delete-account")
#: And addresses that are none: near those, by a file's name, and with a way out of it.
NO_PAGES = ("/u/", "/%75", "/index.html", "/en/u", "/nothing", "/x/../u", "/..%2f..%2fetc%2fpasswd")
#: What its operator puts on it (publish in two_servers.sh).
PUBLISHED = {
    "/announcements": "两台服务器的公告",
    "/en/announcements": "两台服务器的公告",
    "/download": 'href="https://apps.apple.com/app/id1234567890"',
}


@dataclass(frozen=True)
class Open:
    """What anyone may ask for, and how often at once one address may."""

    method: str
    path: str
    body: Any
    at_once: int


#: And after that every two seconds.
CHALLENGE = Open("POST", "/_usir/client/v1/auth/challenge", {"v": 1, "method": "key"}, 20)
#: The directory's; and after that ten times a second.
CATEGORIES = Open("GET", "/v1/categories", None, 600)


def check(condition: bool, message: str) -> None:
    if not condition:
        sys.exit(f"没通过 {message}")


def passed(message: str) -> None:
    print(f"        通过  {message}", file=sys.stderr, flush=True)


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


@dataclass
class Answer:
    status: int
    headers: dict[str, str]
    body: bytes

    @property
    def json(self) -> Any:
        return json.loads(self.body or b"{}")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_: Any) -> None:
        return None


class Server:
    def __init__(self, name: str, ca: Path) -> None:
        self.name = name
        self.context: ssl.SSLContext = tls_context(ca)
        self._opener = urllib.request.build_opener(
            urllib.request.HTTPSHandler(context=self.context),
            urllib.request.ProxyHandler({}),
            NoRedirect,
        )

    def ask(
        self, method: str, path: str, body: Any = None, *, patient: bool = True, **headers: str
    ) -> Answer:
        """The answer, whatever its status; if ``patient``, waits when the server says so."""
        data = body if isinstance(body, bytes | None) else json.dumps(body).encode()
        url = path if "://" in path else f"https://{self.name}{path}"
        while True:
            request = urllib.request.Request(url, data=data, method=method)  # noqa: S310
            if data is not None:
                request.add_header("Content-Type", "application/json")
            for name, value in headers.items():
                request.add_header(name.replace("_", "-"), value)
            try:
                with self._opener.open(request, timeout=90) as response:
                    return Answer(response.status, dict(response.headers), response.read())
            except urllib.error.HTTPError as e:
                answer = Answer(e.code, dict(e.headers), e.read())
            if answer.status != 429 or not patient:
                return answer
            time.sleep(max(int(answer.json.get("retry_after_ms", 1000)), 50) / 1000)

    def register(self, code: str | None) -> str:
        conn = connection(Target(self.name, 443, None, self.context))
        try:
            return register(conn, self.name, code)[0]
        finally:
            conn.close()


@dataclass
class Phone:
    """One device of an account; it talks to the account's own server only."""

    server: str
    user_id: str
    device_id: str
    token: str
    since: str | None = None

    def ok(self, method: str, path: str, body: Any = None) -> Any:
        return self.raw(method, path, body).json

    def raw(self, method: str, path: str, body: Any = None) -> Answer:
        answer = SERVERS[self.server].ask(method, path, body, Authorization=f"Bearer {self.token}")
        check(
            answer.status == 200,
            f"{method} {path.split('?')[0].split('/!')[0]}：{answer.status}"
            f" {answer.body[:200].decode(errors='replace')}",
        )
        return answer

    def until(self, what: str, find: Callable[[Any], T | None], wait_s: float = WAIT_S) -> T:
        """Syncs until ``find`` makes something of an answer."""
        deadline = time.monotonic() + wait_s
        while time.monotonic() < deadline:
            path = "/_matrix/client/v3/sync?timeout=5000"
            if self.since:
                path += f"&since={q(self.since)}"
            answer = self.ok("GET", path)
            self.since = answer["next_batch"]
            found = find(answer)
            if found is not None:
                return found
        sys.exit(f"没通过 {what}：等了 {wait_s:.0f} 秒没有等到")

    def join(self, room: str, via: str) -> None:
        self.ok("POST", f"/_matrix/client/v3/join/{q(room)}?via={q(via)}", {})

    def write(self, room: str, kind: str, content: dict[str, Any]) -> None:
        path = f"/_matrix/client/v3/rooms/{q(room)}/send/{kind}/{secrets.token_hex(8)}"
        self.ok("PUT", path, content)

    def reads(self, room: str, text: str, what: str, wait_s: float = WAIT_S) -> None:
        """Waits for the event with this text in the room."""

        def find(answer: Any) -> bool | None:
            joined = answer.get("rooms", {}).get("join", {}).get(room, {})
            events = joined.get("timeline", {}).get("events", [])
            contents = [event.get("content", {}) for event in events]
            return any(text in (c.get("ciphertext"), c.get("body")) for c in contents) or None

        self.until(what, find, wait_s)


SERVERS: dict[str, Server] = {}
#: The community directory on the first server, under a name of its own.
DIRECTORY: list[Server] = []
#: And the website, likewise; for a while it has the name of the server.
SITE: list[Server] = []
#: The mail server of the second server (Mailpit), by the address of its API.
MAIL: list[str] = []


def secret_text(text: str) -> dict[str, Any]:
    """An event as end-to-end encryption makes them; the servers do not look into it."""
    return {"algorithm": MEGOLM, "ciphertext": text}


def exchange(one: Phone, other: Phone, room: str, where: str, stamp: str) -> None:
    """Each writes in the room and reads what the other wrote."""
    encrypted = where == "私聊"
    for sender, reader in ((one, other), (other, one)):
        text = f"{stamp} {sender.user_id}"
        content = secret_text(text) if encrypted else {"msgtype": "m.text", "body": text}
        sender.write(room, "m.room.encrypted" if encrypted else "m.room.message", content)
        reader.reads(room, text, f"{sender.server} 的人在{where}里发的消息")


# -- the backend -----------------------------------------------------------------------


def printed(machine: str) -> tuple[list[str], str]:
    """The invite codes and the login link that install.sh printed."""
    text = Path(f"/out/{machine}.txt").read_text(encoding="utf-8")
    codes = re.findall(r"^  ([0-9A-Z]{4}(?:-[0-9A-Z]{4})+)$", text, re.MULTILINE)
    links = re.findall(r"^  (https://\S+/admin/#link=\S+)$", text, re.MULTILINE)
    check(len(codes) == 5, f"{machine} 应该打印 5 个邀请码，打印了 {len(codes)} 个")
    check(len(links) == 1, f"{machine} 应该打印 1 个后台的登录链接，打印了 {len(links)} 个")
    return codes, links[0]


def backend(server: Server, codes: list[str], link: str) -> str:
    """Opens the login link as the page in the browser does; the session's cookie."""
    page, _, fragment = link.partition("#link=")
    check(page == f"https://{server.name}/admin/", "登录链接不是这台服务器的后台")
    shown = server.ask("GET", page)
    check(
        shown.status == 200 and shown.headers.get("Content-Type", "").startswith("text/html"),
        f"后台的网页打不开：{shown.status}",
    )
    body = {"v": 1, "link_token": fragment}
    session = server.ask("POST", "/_usir/admin/v1/session", body)
    check(session.status == 200, f"登录链接打不开后台：{session.status}")
    cookie = session.headers["Set-Cookie"].split(";")[0]
    again = server.ask("POST", "/_usir/admin/v1/session", body)
    check(again.status == 401, f"用过的登录链接又能用：{again.status}")
    check(set(uses(server, cookie)) == set(codes), "后台列出的邀请码不是打印的那些")
    return cookie


def uses(server: Server, cookie: str) -> dict[str, int]:
    """How often each invite code was used, from the backend."""
    listing = server.ask("GET", "/_usir/admin/v1/invite_codes", Cookie=cookie)
    check(listing.status == 200, f"后台看不了邀请码：{listing.status}")
    return {item["code"]: item["uses"] for item in listing.json["items"]}


def newcomer(server: Server, code: str) -> Phone:
    token = server.register(code)
    me = server.ask(
        "GET", "/_matrix/client/v3/account/whoami", Authorization=f"Bearer {token}"
    ).json
    return Phone(server.name, me["user_id"], me["device_id"], token)


def by_email(server: Server, code: str | None = None) -> Phone:
    """Logs in on a new phone with Bob's address; an invite code is for a new account."""
    auth = "/_usir/client/v1/auth"
    puzzle = server.ask("POST", f"{auth}/challenge", {"v": 1, "method": "email"}).json
    solved = {"challenge_id": puzzle["challenge_id"], "solution": solve(puzzle["params"])}
    body = {"v": 1, "address": BOB, "challenge": solved}
    if code:
        body["invite_code"] = code
    sent = server.ask("POST", f"{auth}/email/start", body)
    check(sent.status == 200, f"{server.name} 没有把验证码寄出去：{sent.status}")
    codes = set(re.findall(r"\b[0-9]{6}\b", letter(server, BOB)))
    check(len(codes) == 1, f"信里应该有 1 个 6 位的验证码，有 {len(codes)} 个")
    body = {"v": 1, "session_id": sent.json["session_id"], "code": codes.pop()}
    login = server.ask("POST", f"{auth}/email/verify", body)
    check(login.status == 200, f"{server.name} 不认自己寄出去的验证码：{login.status}")
    device = login.json["device_id"]
    body = {"type": "m.login.token", "token": login.json["login_token"], "device_id": device}
    me = server.ask("POST", "/_matrix/client/v3/login", body)
    check(me.status == 200, f"凭邮箱的验证码在 {server.name} 上登录不了：{me.status}")
    return Phone(server.name, me.json["user_id"], me.json["device_id"], me.json["access_token"])


def letter(server: Server, to: str) -> str:
    """The text of the one letter that there is, which is thrown away then. The server says
    that it has sent one only when the mail server has it."""
    letters = server.ask("GET", f"{MAIL[0]}/messages").json["messages"]
    check(len(letters) == 1, f"应该有 1 封信，有 {len(letters)} 封")
    found = server.ask("GET", f"{MAIL[0]}/message/{letters[0]['ID']}").json
    where = (found["From"]["Address"], [receiver["Address"] for receiver in found["To"]])
    check(where == (f"usir@{server.name}", [to]), "信的发件人或者收件人不对")
    check(server.ask("DELETE", f"{MAIL[0]}/messages").status == 200, "信没有删掉")
    return str(found["Text"])


def refused_registration(server: Server, code: str | None) -> bool:
    try:
        server.register(code)
    except HttpError as e:
        return e.status == 403
    return False


# -- the relay ---------------------------------------------------------------------------


def xor_peer(host: str, port: int) -> bytes:
    address = int.from_bytes(socket.inet_aton(host), "big") ^ MAGIC
    return struct.pack("!BBHI", 0, 1, port ^ (MAGIC >> 16), address)


def xor_address(value: bytes) -> tuple[str, int]:
    _, family, port, address = struct.unpack("!BBHI", value[:8])
    check(family == 1, "中继给的不是 IPv4 地址")
    return socket.inet_ntoa((address ^ MAGIC).to_bytes(4, "big")), port ^ (MAGIC >> 16)


class Relayed:
    """An allocation on the relay of a phone's own server, by the address ``way``."""

    def __init__(self, phone: Phone, way: int) -> None:
        answer = phone.ok("GET", "/_usir/client/v1/relay/credentials")
        ways = [uri.format(phone.server) for uri in WAYS]
        check(answer["uris"] == ways, f"中继的地址不是 {ways}：{answer['uris']}")
        _, host, port, transport = parse_turn_uri(answer["uris"][way])
        self.link = StunLink(transport, (host, port), None)
        want = [(REQUESTED_TRANSPORT, struct.pack("!B3x", UDP_PROTOCOL))]
        first = self.link.exchange(encode(ALLOCATE, want, None))
        realm, nonce = first.attributes.get(REALM, b""), first.attributes.get(NONCE, b"")
        login = f"{answer['username']}:{realm.decode()}:{answer['password']}"
        self._key = hashlib.md5(login.encode()).digest()  # noqa: S324 # TURN's own
        self._auth = [(USERNAME, answer["username"].encode()), (REALM, realm), (NONCE, nonce)]
        made = self.link.exchange(encode(ALLOCATE, [*want, *self._auth], self._key))
        check(XOR_RELAYED_ADDRESS in made.attributes, f"中继没有给地址：{made.error}")
        self.address = xor_address(made.attributes[XOR_RELAYED_ADDRESS])

    def permit(self, host: str) -> int | None:
        """Lets the other end send to this allocation; the error, if it is refused."""
        body = [(XOR_PEER_ADDRESS, xor_peer(host, 0)), *self._auth]
        return self.link.exchange(encode(CREATE_PERMISSION, body, self._key)).error

    def send(self, to: tuple[str, int], data: bytes) -> None:
        body = [(XOR_PEER_ADDRESS, xor_peer(*to)), (DATA, data)]
        self.link.sock.sendall(encode(SEND, body, None))

    def receive(self) -> tuple[tuple[str, int], bytes]:
        message = self.link.receive()
        check(message.kind == DATA_INDICATION, "中继送来的不是数据")
        return xor_address(message.attributes[XOR_PEER_ADDRESS]), message.attributes[DATA]


def relays(alice: Phone, bob: Phone, ways: tuple[int, int]) -> None:
    ends = Relayed(alice, ways[0]), Relayed(bob, ways[1])
    for end in ends:
        for host in INSIDE:
            check(end.permit(host) == 403, "中继肯转发到内网或者本机的地址")
    for end, other in (ends, ends[::-1]):
        check(end.permit(other.address[0]) is None, "中继不肯转发到另一台服务器的中继")
    for end, other in (ends, ends[::-1]):
        data = secrets.token_bytes(900)
        for attempt in range(3):  # UDP may lose one, between the relays at the latest
            end.send(other.address, data)
            try:
                sender, received = other.receive()
                break
            except TimeoutError:
                check(attempt < 2, "经两台服务器的中继，一头发的另一头收不到")
        check((sender, received) == (end.address, data), "经两台服务器的中继，收到的不是发的")
    for end in ends:
        end.link.close()


# -- the community directory ---------------------------------------------------------------


def finds(phone: Phone, spaces: set[str], what: str) -> None:
    """Waits until a search on the phone's own server finds these communities only."""
    deadline = time.monotonic() + WAIT_S
    while True:
        # Without words it finds every community listed.
        answer = phone.ok("POST", "/_usir/client/v1/directory/search", {"v": 1})
        found = {item["space_id"] for item in answer["items"]}
        if found == spaces:
            return
        check(
            time.monotonic() < deadline,
            f"{what}：{phone.server} 的人搜索到 {len(found)} 个社群，不是那 {len(spaces)} 个",
        )
        time.sleep(1)


def manage(method: str, path: str, cookie: str, body: Any = None) -> Answer:
    """The directory's admin API, as the first server's backend uses it in the browser:
    with what the module signed for its session, from the origin of its page."""
    server = next(iter(SERVERS.values()))
    asked = "/_usir/admin/v1/directory_assertion"
    signed = server.ask("POST", asked, {"v": 1}, Cookie=cookie)
    check(signed.status == 200, f"{server.name} 的后台拿不到给目录看的凭证：{signed.status}")
    where, origin = signed.json["directory_url"], f"https://{server.name}"
    check(where == f"https://{DIRECTORY[0].name}", f"后台以为目录在 {where}")
    bearer = f"Bearer {signed.json['assertion']}"
    answer = DIRECTORY[0].ask(method, path, body, Authorization=bearer, Origin=origin)
    allowed = answer.headers.get("Access-Control-Allow-Origin")
    check(allowed == origin, "目录不让后台的网页用它的管理接口")
    return answer


def list_community(owner: Phone, space: str) -> None:
    listing = {"v": 1, "listed": True, "category": "games", "tags": ["检查"], "lang": "zh-Hans"}
    path = f"/_matrix/client/v3/rooms/{q(space)}/state/org.usir.community.listing/"
    owner.ok("PUT", path, listing)


def directory(alice: Phone, bob: Phone, spaces: tuple[str, str], cookies: list[str]) -> None:
    """Both list a community. The directory gets the one on its own machine by another way
    than the other (``fetch.own_server``), and each server asks it on its own."""
    for owner, space in ((alice, spaces[0]), (bob, spaces[1])):
        list_community(owner, space)
    for phone in (alice, bob):
        finds(phone, set(spaces), "两台服务器上架的社群")
    path = f"/admin/v1/listings/{q(bob.server)}/{q(spaces[1])}"
    taken = manage("PATCH", path, cookies[0], {"v": 1, "listed": False, "note": NOTE})
    check(taken.status == 200, f"后台下架不了另一台服务器的社群：{taken.status}")
    for phone in (alice, bob):
        finds(phone, {spaces[0]}, "下架一个以后")
    back = manage("PATCH", path, cookies[0], {"v": 1, "listed": True})
    check(back.status == 200, f"后台恢复不了下架的社群：{back.status}")
    for phone in (alice, bob):
        finds(phone, set(spaces), "恢复下架的社群以后")
    method, path = "POST", "/_usir/admin/v1/directory_assertion"
    other = SERVERS[bob.server].ask(method, path, {"v": 1}, Cookie=cookies[1])
    check(other.status == 404, f"另一台服务器的后台也管理目录：{other.status}")


# -- the website ------------------------------------------------------------------------


def website(site: Server, server: str) -> None:
    """Its pages at their addresses, as a browser and the phones' systems want them, and a
    page that says so at every other."""
    for path in PAGES:
        page = site.ask("GET", path)
        kind = page.headers.get("Content-Type")
        check(
            (page.status, kind) == (200, "text/html; charset=utf-8"),
            f"官网的 {path} 打不开：{page.status}，{kind}",
        )
        policy = page.headers.get("Content-Security-Policy", "")
        check("frame-ancestors 'none'" in policy, f"别的网站能把官网的 {path} 放进自己的页面里")
    # It is this server that it asks to delete an account.
    page = site.ask("GET", "/delete-account")
    told = f'data-server="{server}" data-api="https://{server}"'
    check(told.encode() in page.body, "官网的注销页管的不是这台服务器的账号")
    check(page.headers.get("Cache-Control") == "no-store", "官网的注销页会留在浏览器的缓存里")
    for path in NO_PAGES:
        page = site.ask("GET", path)
        check(page.status == 404, f"官网上不该有的 {path} 有应答：{page.status}")
    check(site.ask("POST", "/", {}).status == 405, "官网收下了 POST 请求")


def gone(server: Server) -> bool:
    """Whether a name that led to a site answers nothing: there is no certificate for it."""
    try:
        server.ask("GET", "/")
    except OSError:
        return True
    return False


# -- from outside -----------------------------------------------------------------------


def statuses(server: Server, what: Open, times: int, **headers: str) -> set[int]:
    """Of so many requests in a short time, sixteen at once."""

    def ask(_: int) -> int:
        return server.ask(what.method, what.path, what.body, patient=False, **headers).status

    with ThreadPoolExecutor(16) as pool:
        return set(pool.map(ask, range(times)))


def used_up(server: Server, what: Open) -> None:
    """Asks for more than one address may, and claims to be another one: in the headers,
    and in front of the connection, as the program on port 443 tells the ingress proxy."""
    seen = statuses(server, what, 2 * what.at_once)
    check(seen == {200, 429}, f"{server.name} 不限制一个地址问多少次：{seen}")
    claimed = "44.128.7.99"
    for name in ("X_Usir_Client_Address", "X_Forwarded_For", "X_Real_IP"):
        seen = statuses(server, what, CHALLENGE.at_once, **{name: claimed})
        check(429 in seen, f"{server.name} 相信客户端在 {name} 里自称的地址")
    addresses = socket.inet_aton(claimed) + socket.inet_aton(socket.gethostbyname(server.name))
    for claim in (
        f"PROXY TCP4 {claimed} {claimed} 50000 443\r\n".encode(),
        b"\r\n\r\n\x00\r\nQUIT\n\x21\x11\x00\x0c" + addresses + struct.pack("!HH", 50000, 443),
    ):
        with socket.create_connection((server.name, 443), timeout=10) as sock:
            sock.sendall(claim)
            try:
                server.context.wrap_socket(sock, server_hostname=server.name)
            except OSError:  # no TLS: taken for data
                continue
            check(False, f"{server.name} 的 443 端口收下了客户端自己写的 PROXY 头")


def open_ports(host: str) -> set[int]:
    address = socket.gethostbyname(host)

    def is_open(port: int) -> bool:
        with socket.socket() as sock:
            sock.settimeout(3)
            return sock.connect_ex((address, port)) == 0

    ports = range(1, 65536)
    with ThreadPoolExecutor(16) as pool:
        return {port for port, yes in zip(ports, pool.map(is_open, ports), strict=True) if yes}


def closed(server: Server, *more: tuple[str, str]) -> None:
    # Synapse itself answers them all with 200, without a login; the second also with "//"
    # and "%5F" in front, and with anything behind it. The last two are web pages.
    for prefix, rest in (
        ("_synapse", "admin/v1/server_version"),
        ("_usir", "internal/v1/federation_check"),
        ("_synapse", "client/media_upload_limit_exceeded"),
        ("_matrix", "static/client/login/"),
        *more,
    ):
        for spelling in SPELLINGS:
            path = spelling.format(prefix, rest, prefix.removeprefix("_"))
            status = server.ask("GET", path).status
            check(status == 404, f"{server.name} 从外面访问得到 {path}：{status}")
    # Synapse takes the dots for a name: 401. The proxy would take them for a way out of
    # what it does not pass on, or asks the module about first.
    for path in ("/_synapse/admin/v1/rooms/", "/_matrix/federation/v1/event/"):
        status = server.ask("GET", path + "..%2f..%2f..%2f..%2fx").status
        check(status == 404, f"{server.name} 的 {path} 用 .. 绕得过入口代理的规则：{status}")
    plain = server.ask("GET", f"http://{server.name}/_synapse/admin/v1/server_version")
    check(
        plain.status == 308 and plain.headers["Location"].startswith(f"https://{server.name}/"),
        f"{server.name} 的 80 端口答的不是转到 HTTPS：{plain.status}",
    )


def harmless(server: Server) -> None:
    """A page of Synapse's that belongs to the client API cannot act as the back end, which
    has the same address: no script of it runs, and it has no origin."""
    page = server.ask("GET", LOGIN_PAGE)
    kind = page.headers.get("Content-Type", "")
    check(page.status == 200 and kind.startswith("text/html"), f"{LOGIN_PAGE} 不是网页：{kind}")
    policy = page.headers.get("Content-Security-Policy")
    check(policy == SANDBOX, f"{server.name} 上 Synapse 自带的网页没有关进沙盒：{policy}")


# -- the steps -------------------------------------------------------------------------


def step_first(state: dict[str, Any]) -> None:
    hs1, hs2 = SERVERS.values()
    check(hs2.name in letter(hs2, OPERATOR), "寄给运营者试试的信里没有服务器的名字")
    phones, cookies = [], []
    for server, machine in ((hs1, "m1"), (hs2, "m2")):
        codes, link = printed(machine)
        cookie = backend(server, codes, link)
        cookies.append(cookie)
        check(refused_registration(server, None), f"{server.name} 没有邀请码也能注册")
        phones.append((newcomer if server is hs1 else by_email)(server, codes[0]))
        check(refused_registration(server, codes[0]), f"{server.name} 用过的邀请码又能注册")
        check(
            uses(server, cookie) == {code: int(code == codes[0]) for code in codes},
            f"{server.name} 的后台记的邀请码用了几次不对",
        )
    alice, bob = phones
    passed(
        "打印的登录链接打得开后台，只能用一次；打印的邀请码每个注册一个账号，没有就注册不了；"
        "第二台经加密的邮件服务器寄到了两封信，一封是给运营者试试的，一封是注册用的验证码"
    )

    initial = [
        {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": MEGOLM}},
        {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
    ]
    body = {"invite": [bob.user_id], "is_direct": True, "initial_state": initial}
    dm = alice.ok("POST", "/_matrix/client/v3/createRoom", body)["room_id"]
    bob.until(
        "另一台服务器收到私聊的邀请",
        lambda answer: answer.get("rooms", {}).get("invite", {}).get(dm),
    )
    bob.join(dm, hs1.name)
    exchange(alice, bob, dm, "私聊", "first")
    for sender, reader in ((alice, bob), (bob, alice)):
        text = secrets.token_hex(8)
        messages = {reader.user_id: {reader.device_id: secret_text(text)}}
        path = f"/_matrix/client/v3/sendToDevice/m.room.encrypted/{text}"
        sender.ok("PUT", path, {"messages": messages})
        reader.until(
            "直接发给另一台服务器上的设备的密钥消息",
            lambda answer, text=text: (
                any(
                    event["content"].get("ciphertext") == text
                    for event in answer.get("to_device", {}).get("events", [])
                )
                or None
            ),
        )
    passed("两台服务器上的人开了私聊，双方的消息和设备之间的密钥消息都送得到")

    body = {"v": 1, "name": "两台服务器", "join_mode": "open"}
    space = alice.ok("POST", "/_usir/client/v1/communities", body)["space_id"]
    query = f"server_name={q(hs1.name)}&space_id={q(space)}"
    preview = bob.ok("GET", f"/_usir/client/v1/communities/preview?{query}")
    check(preview["name"] == "两台服务器", "经自己的服务器预览另一台上的社群，名字不对")
    channel = chat_channel(alice, space)
    bob.join(space, hs1.name)
    bob.join(channel, hs1.name)
    exchange(alice, bob, channel, "社群", "first")
    data = secrets.token_bytes(20_000)
    path = "/_matrix/media/v3/upload?filename=file"
    uri = (
        SERVERS[alice.server]
        .ask("POST", path, data, Authorization=f"Bearer {alice.token}")
        .json["content_uri"]
    )
    path = f"/_matrix/client/v1/media/download/{uri.removeprefix('mxc://')}"
    check(bob.raw("GET", path).body == data, "从自己的服务器取到的另一台上的文件不一样")
    passed("另一台服务器上的人预览、加入社群，双方在频道里收发消息，取得到对方的文件")

    body = {"v": 1, "name": "另一台服务器", "join_mode": "open"}
    other_space = bob.ok("POST", "/_usir/client/v1/communities", body)["space_id"]
    spaces = (space, other_space)
    directory(alice, bob, spaces, cookies)
    passed(
        "两台服务器都能把社群上架到第一台上的目录，两边的人都搜索得到；第一台的后台"
        "下架、恢复另一台的社群，另一台的后台管不了目录"
    )

    website(SITE[0], hs1.name)
    # Whoever types a server's name into a browser gets to its website, if it has one.
    led = hs1.ask("GET", "/")
    there = (led.status, led.headers.get("Location")) == (302, f"https://{SITE[0].name}/")
    check(there, f"在浏览器里打开 {hs1.name} 到不了官网：{led.status}")
    check(hs2.ask("GET", "/").status == 404, f"{hs2.name} 没有官网，打开它却有页面")
    passed(
        "官网的页面都打得开，App 登记的地址不跳转；别的地址说找不到，别的网站嵌不进它；"
        "在浏览器里打开服务器自己的域名，转到官网"
    )

    for way in range(len(WAYS)):
        relays(alice, bob, (way, (way + 1) % len(WAYS)))
    passed(
        "一头经自己服务器的中继发，另一头经对方服务器的中继收，UDP 3478、TCP 3478、TCP 443 都行；"
        "两个中继都不转发到里面的地址"
    )

    for server in (hs1, hs2):
        closed(server)
        harmless(server)
        found = open_ports(server.name)
        check(found == OPEN_TCP_PORTS, f"{server.name} 从外面连得到的 TCP 端口是 {sorted(found)}")
    # On the directory's name neither its own health check nor what the server there has.
    closed(DIRECTORY[0], ("v1/..", "health"), ("_matrix", "client/versions"))
    closed(SITE[0], ("_matrix", "client/versions"), ("_usir", "client/v1/server_info"))
    passed(
        "从外面只连得到 TCP 80、443、3478；换着写法也访问不到 /_synapse/admin 和 Synapse 自带的"
        "网页，目录的域名上只有目录，官网的域名上只有官网"
    )
    for server in (hs1, hs2):
        used_up(server, CHALLENGE)
    used_up(DIRECTORY[0], CATEGORIES)
    state.update(alice=asdict(alice), bob=asdict(bob), dm=dm, channel=channel)
    state.update(spaces=spaces, cookie=cookies[0])


def chat_channel(owner: Phone, space: str) -> str:
    """The room of the chat channel that the server makes for a new community. It makes two
    more, for announcements, where members cannot write, and for files, and Synapse lists
    the rooms of a space in no particular order."""
    deadline = time.monotonic() + WAIT_S
    while time.monotonic() < deadline:
        joined = owner.ok("GET", "/_matrix/client/v3/joined_rooms")["joined_rooms"]
        for event in owner.ok("GET", f"/_matrix/client/v3/rooms/{q(space)}/state"):
            room = str(event["state_key"])
            if event["type"] == "m.space.child" and event["content"].get("via") and room in joined:
                path = f"/_matrix/client/v3/rooms/{q(room)}/state/org.usir.channel"
                if owner.ok("GET", path)["kind"] == "chat":
                    return room
        time.sleep(0.5)
    sys.exit("没通过 新的社群没有聊天频道")


def step_other(_: dict[str, Any]) -> None:
    # The address that used up its share would get one or two, or a few dozen from the
    # directory, which comes first for that.
    asked = [(DIRECTORY[0], CATEGORIES), *((server, CHALLENGE) for server in SERVERS.values())]
    for server, what in asked:
        seen = statuses(server, what, what.at_once // 2)
        check(seen == {200}, f"{server.name} 把两个地址算成了一个：{seen}")
    passed("一个地址问得太多被拒绝，自称别的地址也没有用；同时另一个地址不受影响")


def step_away(state: dict[str, Any]) -> None:
    alice = Phone(**state["alice"])
    alice.write(state["dm"], "m.room.encrypted", secret_text("while away"))
    state["alice"] = asdict(alice)
    passed("另一台服务器不在的时候，照样发得出消息")


def step_moved(state: dict[str, Any]) -> None:
    alice, bob = Phone(**state["alice"]), Phone(**state["bob"])
    bob.write(state["dm"], "m.room.encrypted", secret_text("moved"))
    alice.reads(state["dm"], "moved", "搬家以后发的消息")
    bob.reads(state["dm"], "while away", "搬家的时候对方发的消息", AWAY_WAIT_S)
    exchange(alice, bob, state["dm"], "私聊", "after")
    exchange(alice, bob, state["channel"], "社群", "after")
    passed("搬家以后设备还登录着，这段时间里对方发的消息收得到，私聊和社群里照常收发")

    old, bob = bob, by_email(SERVERS[bob.server])
    check(bob.user_id == old.user_id, "搬家以后用原来的邮箱登录，得到的是另一个账号")
    exchange(alice, bob, state["dm"], "私聊", "new phone")
    exchange(alice, bob, state["channel"], "社群", "new phone")
    state.update(alice=asdict(alice), bob=asdict(bob))
    passed("搬家以后照样寄得出验证码，在新手机上凭它登录，还是原来的账号，两边照常收发")


def step_listed(state: dict[str, Any]) -> None:
    alice, bob = Phone(**state["alice"]), Phone(**state["bob"])
    for phone in (alice, bob):
        finds(phone, set(state["spaces"]), "目录回来以后")
    page = manage("GET", "/admin/v1/listings", state["cookie"])
    check(page.status == 200, f"后台看不了目录里的社群：{page.status}")
    notes = {item["space_id"]: item.get("note") for item in page.json["items"]}
    check(notes.get(state["spaces"][1]) == NOTE, "目录不记得后台给社群写的备注")
    passed("目录回来以后两边的人都搜索得到上架的社群，后台写的备注还在")


def step_unlisted(state: dict[str, Any]) -> None:
    alice, bob = Phone(**state["alice"]), Phone(**state["bob"])
    for phone in (alice, bob):
        bearer, path = f"Bearer {phone.token}", "/_usir/client/v1/directory/search"
        status = SERVERS[phone.server].ask("POST", path, {"v": 1}, Authorization=bearer).status
        check(status == 503, f"没有目录以后，{phone.server} 上搜索的应答是 {status}")
    check(gone(DIRECTORY[0]), "去掉目录以后它的域名还有应答")
    passed("去掉目录以后它的域名没有应答，两台服务器上都搜索不了社群")


def published(site: Server) -> None:
    for path, words in PUBLISHED.items():
        page = site.ask("GET", path)
        check(words.encode() in page.body, f"官网的 {path} 上没有运营者放上去的内容")


def step_published(_: dict[str, Any]) -> None:
    published(SITE[0])
    passed("官网上有运营者放上去的公告和 App 在 App Store 里的链接")


def step_here(state: dict[str, Any]) -> None:
    alice, bob = Phone(**state["alice"]), Phone(**state["bob"])
    server = SERVERS[alice.server]
    website(server, server.name)
    published(server)
    # The phones, the other server and the operator's browser find what they did before.
    exchange(alice, bob, state["channel"], "社群", "here")
    state.update(alice=asdict(alice), bob=asdict(bob))
    page = server.ask("GET", "/admin/")
    check(
        page.status == 200 and b"/delete-account" not in page.body,
        f"官网和服务器同一个域名以后，后台打不开：{page.status}",
    )
    closed(server)
    harmless(server)
    check(gone(SITE[0]), "官网换了域名以后，原来的域名还有应答")
    passed(
        "官网换到服务器的域名以后，页面和服务器的接口、后台都在，该关的还关着；原来的域名没有应答"
    )


def step_siteless(state: dict[str, Any]) -> None:
    server = SERVERS[Phone(**state["alice"]).server]
    for path in PAGES:
        status = server.ask("GET", path).status
        check(status == 404, f"去掉官网以后，它的 {path} 还在：{status}")
    check(gone(SITE[0]), "去掉官网以后，它原来的域名有应答")
    passed("去掉官网以后，服务器的域名上只有服务器")


def step_elsewhere(state: dict[str, Any]) -> None:
    alice, bob = Phone(**state["alice"]), Phone(**state["bob"])
    server = SERVERS[alice.server]
    for where, prefix, rest in (
        (server, "admin", ""),
        (server, "admin", "assets/index.js"),
        (server, "_usir", "admin/v1/session"),
        (DIRECTORY[0], "admin", "v1/listings"),
    ):
        for spelling in SPELLINGS:
            path = spelling.format(prefix, rest, prefix.removeprefix("_"))
            # Of a login too, which it would have had to look at to refuse it.
            answer = where.ask("GET", path, Cookie=state["cookie"])
            check(
                answer.status == 404 and answer.json.get("errcode") == "M_UNRECOGNIZED",
                f"别的地址也访问得到 {where.name} 的 {path}：{answer.status}",
            )
    for phone in (alice, bob):
        finds(phone, set(state["spaces"]), "后台只让一个地址打开以后")
    exchange(alice, bob, state["channel"], "社群", "elsewhere")
    state.update(alice=asdict(alice), bob=asdict(bob))
    passed("后台和目录的管理接口只有写明的地址看得到，从别的地址怎样写路径都不在；别的照常")


def main() -> None:
    steps = {
        "first": step_first,
        "other": step_other,
        "away": step_away,
        "moved": step_moved,
        "published": step_published,
        "listed": step_listed,
        "unlisted": step_unlisted,
        "here": step_here,
        "siteless": step_siteless,
        "elsewhere": step_elsewhere,
    }
    parser = argparse.ArgumentParser(description="the outside of two_servers.sh")
    parser.add_argument("step", choices=steps)
    parser.add_argument("--ca", type=Path, required=True)
    parser.add_argument("servers", nargs=2)
    parser.add_argument("directory")
    parser.add_argument("website")
    parser.add_argument("mail")
    args = parser.parse_args()
    SERVERS.update({name: Server(name, args.ca) for name in args.servers})
    DIRECTORY.append(Server(args.directory, args.ca))
    SITE.append(Server(args.website, args.ca))
    MAIL.append(f"http://{args.mail}:8025/api/v1")
    state = json.loads(sys.stdin.read() or "{}")
    steps[args.step](state)
    print(json.dumps(state))


if __name__ == "__main__":
    main()
