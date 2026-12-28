# SPDX-License-Identifier: AGPL-3.0-only
"""A homeserver with usir_synapse.auth on the fakes, and helpers to log in through it.

Imported by the tests as ``tests.auth.harness``; ``conftest.py`` makes ``server`` a fixture.
"""

from __future__ import annotations

import base64
import json
import re
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from enum import Enum
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError
from twisted.internet import defer

from tests import contracts
from tests.auth.oidc_provider import FakeProvider, JwksSender
from usir_synapse import UsirModule
from usir_synapse.auth import oidc
from usir_synapse.auth.identities import normalize_email
from usir_synapse.auth.invites import InviteCode
from usir_synapse.auth.mail import DeliveryFailedError, Mail
from usir_synapse.auth.pow import PowParams, solve
from usir_synapse.auth.service import AuthService
from usir_synapse.auth.sms import Sms
from usir_synapse.common import constants, signing
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, Group
from usir_synapse.common.testing import (
    FakeAdminApi,
    FakeModuleApi,
    FakeRequest,
    resolve,
    started,
)

VECTORS = Path(__file__).resolve().parents[4] / "contracts" / "testvectors"
CLIENT = constants.HTTP_CLIENT_V1
SERVER = "hs1.usir.test"
ADDRESS = "203.0.113.7"
#: Cheap puzzles, so that the tests solve them in milliseconds.
CHEAP_POW = {
    "auth.pow_memory_kib": 1024,
    "auth.pow_iterations": 1,
    **{f"auth.pow_difficulty_{m}": 2 for m in ("email", "phone", "google", "apple", "key")},
}


#: Test-only identity key and email settings; the mailer is replaced by RecordingMailer.
IDENTITY_KEY = base64.b64encode(bytes(range(32))).decode("ascii")
EMAIL = {"smtp_host": "mail.invalid", "smtp_security": "none", "from": "U社 <codes@hs1.usir.test>"}
WITH_EMAIL = {"auth": {"identity_key": IDENTITY_KEY, "email": EMAIL}}
#: SMS settings; the sender is replaced by RecordingSms.
SMS = {"provider": "webhook", "url": "http://sms.invalid/send"}
ADMIN_LINK_KEY = base64.b64encode(bytes(range(100, 132))).decode("ascii")
#: Google and Apple stand-ins: two client IDs each, for the system component and the
#: web flow (Apple: the bundle ID and the Services ID).
GOOGLE_CLIENT_IDS = (
    "1234-android.apps.googleusercontent.com",
    "1234-web.apps.googleusercontent.com",
)
APPLE_CLIENT_IDS = ("org.usir.app", "org.usir.web")


def fake_providers() -> dict[str, FakeProvider]:
    return {
        "google": FakeProvider(
            "google",
            "https://accounts.google.com",
            GOOGLE_CLIENT_IDS,
            "https://www.googleapis.com/oauth2/v3/certs",
        ),
        "apple": FakeProvider(
            "apple",
            "https://appleid.apple.com",
            APPLE_CLIENT_IDS,
            "https://appleid.apple.com/auth/keys",
        ),
    }


@dataclass
class RecordingMailer:
    """Keeps the emails instead of sending them; ``fail`` makes the next sends and checks fail,
    ``how`` says in which way."""

    sent: list[Mail] = field(default_factory=list)
    fail: int = 0
    how: DeliveryFailedError = field(default_factory=DeliveryFailedError)
    #: How often it was asked whether the mail server lets this server log in.
    checks: int = 0

    async def send(self, mail: Mail) -> None:
        self._fail()
        self.sent.append(mail)

    async def check(self) -> None:
        self.checks += 1
        self._fail()

    def _fail(self) -> None:
        if self.fail:
            self.fail -= 1
            raise self.how

    def to(self, address: str) -> list[Mail]:
        """The emails sent to ``address``, written in any form."""
        normal = normalize_email(address)
        return [mail for mail in self.sent if mail.to == normal]

    def code(self, address: str) -> str:
        """The code of the last email to ``address``."""
        mails = self.to(address)
        assert mails, f"no email to {address}"
        codes = set(re.findall(r"\b[0-9]{6}\b", mails[-1].text))
        assert len(codes) == 1, mails[-1].text
        return codes.pop()


@dataclass
class RecordingSms:
    """Keeps the SMS instead of sending them; ``fail`` makes the next sends fail, ``how`` says
    in which way."""

    sent: list[Sms] = field(default_factory=list)
    fail: int = 0
    how: DeliveryFailedError = field(default_factory=DeliveryFailedError)

    async def send(self, sms: Sms) -> None:
        if self.fail:
            self.fail -= 1
            raise self.how
        self.sent.append(sms)

    def to(self, number: str) -> list[Sms]:
        return [sms for sms in self.sent if sms.to == number]

    def code(self, number: str) -> str:
        """The code of the last SMS to ``number`` (in E.164 form)."""
        messages = self.to(number)
        assert messages, f"no SMS to {number}"
        last = messages[-1]
        # The text carries the same code that a template-based sender would send.
        assert set(re.findall(r"\b[0-9]{6}\b", last.text)) == {last.code}, last.text
        return last.code


def load_vectors(name: str) -> dict[str, Any]:
    return json.loads((VECTORS / name).read_text(encoding="utf-8"))


SIGNING_KEYS = {k["id"]: k for k in load_vectors("signing/ed25519.json")["keys"]}


def seed_of(key_id: str) -> bytes:
    return signing.b64url_decode(SIGNING_KEYS[key_id]["seed"])


def errcode(error: SynapseError) -> str:
    """The ``errcode`` the client sees (a callback's code replaces M_FORBIDDEN)."""
    code = error.error_dict(None)["errcode"]
    return code.value if isinstance(code, Enum) else str(code)


def reason(error: SynapseError) -> str:
    """The reason code at the end of a refused key signature's message (keys.refuse)."""
    message = str(getattr(error, "msg", ""))
    assert message.startswith("signature: "), message
    return message.removeprefix("signature: ")


@contextmanager
def drawing(module: ModuleType, value: bytes) -> Iterator[None]:
    """``module`` draws ``value`` as its random bytes: the challenge or ID of a vector."""

    def token_bytes(n: int) -> bytes:
        assert n == len(value)
        return value

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(module, "secrets", SimpleNamespace(token_bytes=token_bytes))
        yield


@dataclass
class Server:
    api: FakeModuleApi
    module: UsirModule
    admin: FakeAdminApi
    #: Google and Apple stand-ins, with ``make_server(..., oidc=True)``.
    providers: dict[str, FakeProvider] = field(default_factory=dict)

    @property
    def auth(self) -> AuthService:
        part = self.module.part("auth")
        assert isinstance(part, AuthService)
        return part

    @property
    def mailer(self) -> RecordingMailer:
        mailer = self.auth.mailer
        assert isinstance(mailer, RecordingMailer), "make_server(..., email=True)"
        return mailer

    @property
    def sms(self) -> RecordingSms:
        sender = self.auth.sms
        assert isinstance(sender, RecordingSms), "make_server(..., sms=True)"
        return sender

    def request(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        token: str | None = None,
        address: str = ADDRESS,
    ) -> tuple[int, dict[str, Any]]:
        request = FakeRequest(
            method,
            CLIENT + path,
            json_body=body,
            access_token=token,
            client_address=address,
        )
        return contracts.dispatch(self.module.ctx.router, Group.CLIENT, request)

    def under_way(
        self, method: str, path: str, body: Any = None
    ) -> defer.Deferred[tuple[int, dict[str, Any]]]:
        """A request whose answer may take a while; ``resolve`` gives it once it is there."""
        request = FakeRequest(method, CLIENT + path, json_body=body, client_address=ADDRESS)
        return started(self.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]

    def admin_request(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        cookie: str | None = None,
        headers: dict[str, str] | None = None,
        query: dict[str, str] | None = None,
        address: str = ADDRESS,
    ) -> tuple[int, dict[str, Any], FakeRequest]:
        """A call under /_usir/admin/v1; also returns the request, for its cookies.

        Unlike :meth:`request`, a refusal comes back as its status and body.
        """
        request = FakeRequest(
            method,
            constants.HTTP_ADMIN_V1 + path,
            json_body=body,
            headers=headers,
            cookies={ADMIN_SESSION_COOKIE: cookie} if cookie is not None else None,
            query=query,
            client_address=address,
        )
        try:
            status, answer = contracts.dispatch(self.module.ctx.router, Group.ADMIN, request)
        except SynapseError as e:
            answer = e.error_dict(None)
            answer["errcode"] = errcode(e)
            return e.code, answer, request
        return status, answer, request

    def invite(self, **limits: int | None) -> InviteCode:
        """An invite code that can be used, as the operators issue them."""
        invite = self.auth.invites.new(**limits)
        resolve(self.auth.invites.add(invite))
        return invite

    def admin_login(self, actor: str = "ak") -> str:
        """A session cookie value, from a fresh login link."""
        from usir_synapse.auth.admin import make_link_token

        key = self.auth.config.admin_link_key
        assert key is not None, "make_server(..., admin=True)"
        token = make_link_token(key, self.api.server_name, actor, self.api.clock.now_ms)
        status, answer, request = self.admin_request(
            "POST", "/session", {"v": 1, "link_token": token}
        )
        assert status == 200, answer
        return str(request.set_cookies[ADMIN_SESSION_COOKIE]["value"])

    def post(self, path: str, body: Any = None, **kwargs: Any) -> dict[str, Any]:
        status, answer = self.request("POST", path, body, **kwargs)
        assert status == 200, answer
        return answer

    def fails(self, method: str, path: str, body: Any = None, **kwargs: Any) -> SynapseError:
        with pytest.raises(SynapseError) as raised:
            self.request(method, path, body, **kwargs)
        return raised.value

    def post_text(
        self, path: str, text: str, *, token: str | None = None
    ) -> tuple[int, dict[str, Any]]:
        """POST a body exactly as written, as the router reads it from the wire. A refusal
        comes back as its status, ``errcode`` and message (``msg``)."""
        request = FakeRequest(
            "POST",
            CLIENT + path,
            body=text.encode("utf-8"),
            access_token=token,
            client_address=ADDRESS,
        )
        try:
            return contracts.dispatch(self.module.ctx.router, Group.CLIENT, request)
        except SynapseError as e:
            return e.code, {"errcode": errcode(e), "msg": getattr(e, "msg", "")}

    # -- proof of work ------------------------------------------------------

    def challenge(self, method: str, **kwargs: Any) -> dict[str, Any]:
        """A solved puzzle, ready to go into a registration request."""
        puzzle = self.post("/auth/challenge", {"v": 1, "method": method}, **kwargs)
        params = puzzle["params"]
        solution = solve(
            signing.b64url_decode(params["salt"]),
            PowParams(params["memory_kib"], params["iterations"], params["difficulty"]),
        )
        return {"challenge_id": puzzle["challenge_id"], "solution": signing.b64url(solution)}

    # -- key identities ---------------------------------------------------------

    def key_signature(
        self,
        seed: bytes,
        *,
        server_name: str | None = None,
        ts: int | None = None,
        address: str = ADDRESS,
    ) -> dict[str, Any]:
        challenge = self.post("/auth/key/challenge", {"v": 1}, address=address)["challenge"]
        unsigned = {
            "v": 1,
            "ctx": "usir:key-login:v1",
            "server_name": server_name or self.api.server_name,
            "challenge": challenge,
            "ts": self.api.clock.now_ms if ts is None else ts,
        }
        return signing.sign(unsigned, seed)

    def key_body(
        self,
        seed: bytes,
        *,
        register: bool = True,
        user_id: str | None = None,
        address: str = ADDRESS,
        **extra: Any,
    ) -> dict[str, Any]:
        """A key/verify body; ``register`` adds a solved puzzle."""
        body: dict[str, Any] = {
            "v": 1,
            "public_key": signing.b64url(signing.public_key_of(seed)),
            "signature": self.key_signature(seed, address=address),
        }
        if register:
            body["challenge"] = self.challenge("key", address=address)
        if user_id is not None:
            body["user_id"] = user_id
        body.update(extra)
        return body

    def key_login(self, seed: bytes, *, address: str = ADDRESS, **kwargs: Any) -> dict[str, Any]:
        body = self.key_body(seed, address=address, **kwargs)
        return self.post("/auth/key/verify", body, address=address)

    # -- Google and Apple ---------------------------------------------------------

    @property
    def jwks(self) -> JwksSender:
        sender = self.auth.oidc.sender
        assert isinstance(sender, JwksSender), "make_server(..., oidc=True)"
        return sender

    def now_s(self) -> int:
        return self.api.clock.now_ms // 1000

    def oidc_nonce(self, provider: str, *, address: str = ADDRESS) -> bytes:
        answer = self.post("/auth/oidc/nonce", {"v": 1, "provider": provider}, address=address)
        return signing.b64url_decode(answer["server_nonce"])

    def id_token(
        self,
        provider: str,
        server_nonce: bytes,
        *,
        sub: str = "108345762298516433777",
        server_name: str | None = None,
        **claims: Any,
    ) -> str:
        """A token from the stand-in, its nonce made for ``server_nonce`` and this server."""
        nonce = oidc.oidc_nonce(server_nonce, server_name or self.api.server_name)
        return self.providers[provider].token(self.now_s(), sub=sub, nonce=nonce, **claims)

    def oidc_body(
        self,
        provider: str,
        *,
        register: bool = True,
        address: str = ADDRESS,
        **claims: Any,
    ) -> dict[str, Any]:
        """An oidc/<provider> body for a fresh server nonce; ``register`` adds a puzzle."""
        server_nonce = self.oidc_nonce(provider, address=address)
        body: dict[str, Any] = {
            "v": 1,
            "id_token": self.id_token(provider, server_nonce, **claims),
            "server_nonce": signing.b64url(server_nonce),
        }
        if register:
            body["challenge"] = self.challenge(provider, address=address)
        return body

    def oidc_login(
        self, provider: str, *, register: bool = True, address: str = ADDRESS, **claims: Any
    ) -> dict[str, Any]:
        body = self.oidc_body(provider, register=register, address=address, **claims)
        return self.post(f"/auth/oidc/{provider}", body, address=address)

    # -- email codes ------------------------------------------------------------

    def email_start(self, email: str, *, address: str = ADDRESS, **extra: Any) -> dict[str, Any]:
        body = {"v": 1, "address": email, "challenge": self.challenge("email", address=address)}
        body.update(extra)
        return self.post("/auth/email/start", body, address=address)

    def email_verify(
        self, session_id: str, code: str, *, address: str = ADDRESS, **extra: Any
    ) -> dict[str, Any]:
        body = {"v": 1, "session_id": session_id, "code": code, **extra}
        return self.post("/auth/email/verify", body, address=address)

    def email_login(self, email: str, *, address: str = ADDRESS, **extra: Any) -> dict[str, Any]:
        """Start, read the code from the outbox, verify: a LoginResult."""
        started = self.email_start(email, address=address, **extra)
        return self.email_verify(started["session_id"], self.mailer.code(email), address=address)

    # -- SMS codes --------------------------------------------------------------

    def phone_start(self, number: str, *, address: str = ADDRESS, **extra: Any) -> dict[str, Any]:
        body = {"v": 1, "address": number, "challenge": self.challenge("phone", address=address)}
        body.update(extra)
        return self.post("/auth/phone/start", body, address=address)

    def phone_verify(
        self, session_id: str, code: str, *, address: str = ADDRESS, **extra: Any
    ) -> dict[str, Any]:
        body = {"v": 1, "session_id": session_id, "code": code, **extra}
        return self.post("/auth/phone/verify", body, address=address)

    def phone_login(self, number: str, *, address: str = ADDRESS, **extra: Any) -> dict[str, Any]:
        """Start, read the code from the SMS, verify: a LoginResult."""
        started = self.phone_start(number, address=address, **extra)
        return self.phone_verify(started["session_id"], self.sms.code(number), address=address)

    # -- second verification ------------------------------------------------------

    def reauth_start(
        self,
        purpose: str,
        method: str,
        *,
        email: str | None = None,
        address: str = ADDRESS,
        **fields: Any,
    ) -> dict[str, Any]:
        """reauth/start; ``email`` goes into the body's ``address``, with a solved puzzle."""
        body: dict[str, Any] = {"v": 1, "purpose": purpose, "method": method, **fields}
        if email is not None:
            body["address"] = email
            body.setdefault("challenge", self.challenge("email", address=address))
        return self.post("/auth/reauth/start", body, address=address)

    def reauth_email(
        self, email: str, purpose: str = "deactivate", **fields: Any
    ) -> dict[str, Any]:
        """Start, read the code from the outbox, verify: the credential answer."""
        started = self.reauth_start(purpose, "email", email=email, **fields)
        body = {"v": 1, "reauth_id": started["reauth_id"], "code": self.mailer.code(email)}
        return self.post("/auth/reauth/verify", body)

    def reauth_signature(
        self, seed: bytes, reauth_id: str, purpose: str = "deactivate", **override: Any
    ) -> dict[str, Any]:
        """A second-verification signature (``usir:key-reauth:v1``) over ``reauth_id``."""
        unsigned = {
            "v": 1,
            "ctx": "usir:key-reauth:v1",
            "server_name": self.api.server_name,
            "reauth_id": reauth_id,
            "purpose": purpose,
            "ts": self.api.clock.now_ms,
            **override,
        }
        return signing.sign(unsigned, seed)

    def reauth_key(
        self, seed: bytes, user_id: str, purpose: str = "deactivate", **fields: Any
    ) -> dict[str, Any]:
        """Start, sign the reauth ID with ``seed``, verify: the credential answer."""
        started = self.reauth_start(purpose, "key", user_id=user_id, **fields)
        signature = self.reauth_signature(seed, started["reauth_id"], purpose)
        body = {"v": 1, "reauth_id": started["reauth_id"], "signature": signature}
        return self.post("/auth/reauth/verify", body)

    def reauth_token(
        self,
        provider: str,
        reauth_id: str,
        *,
        sub: str = "108345762298516433777",
        server_name: str | None = None,
        **claims: Any,
    ) -> str:
        """A token from the stand-in, its nonce made for a second verification."""
        nonce = oidc.reauth_nonce(
            signing.b64url_decode(reauth_id), server_name or self.api.server_name
        )
        return self.providers[provider].token(self.now_s(), sub=sub, nonce=nonce, **claims)

    def reauth_oidc(
        self, provider: str, purpose: str = "deactivate", *, sub: str, **fields: Any
    ) -> dict[str, Any]:
        """Start, get a token for the reauth ID, verify: the credential answer."""
        started = self.reauth_start(purpose, provider, **fields)
        token = self.reauth_token(provider, started["reauth_id"], sub=sub)
        body = {"v": 1, "reauth_id": started["reauth_id"], "id_token": token}
        return self.post("/auth/reauth/verify", body)

    def uia(self, user_id: str, credential: str, session: str, **override: Any) -> str:
        """One Matrix UIA stage of type org.usir.reauth, as the account ``user_id``."""
        auth = {
            "type": "org.usir.reauth",
            "session": session,
            "credential": credential,
            "identifier": {"type": "m.id.user", "user": user_id},
            **override,
        }
        return resolve(self.api.user_interactive_auth(user_id, auth))

    # -- Matrix login -----------------------------------------------------------

    def matrix_login(self, result: dict[str, Any], *, device_id: Any = "granted") -> str:
        """``m.login.token`` with the login result; returns the access token."""
        device = result["device_id"] if device_id == "granted" else device_id
        login = resolve(self.api.matrix_login(result["login_token"], device))
        return login.access_token

    def run_sweep(self) -> None:
        resolve(self.module.ctx.tasks.run_now("auth_sweep"))


def make_server(
    raw: dict[str, Any] | None = None,
    *,
    tunables: dict[str, Any] | None = None,
    server_name: str = SERVER,
    email: bool = False,
    sms: bool = False,
    admin: bool = False,
    oidc: bool = False,
    restart_of: Server | None = None,
    expect_start: bool = True,
) -> Server:
    """A started module; ``email`` configures email codes with a ``RecordingMailer``,
    ``sms`` SMS codes with a ``RecordingSms``, ``admin`` the admin link key, ``oidc``
    Google and Apple with stand-ins (``Server.providers``) and a ``JwksSender``.

    ``restart_of`` starts a new process on the database and accounts of an earlier server.
    """
    api = FakeModuleApi(server_name=server_name)
    if restart_of is not None:
        api.db, api.users, api.clock = restart_of.api.db, restart_of.api.users, restart_of.api.clock
    admin_api = FakeAdminApi(api)
    auth: dict[str, Any] = {}
    if email:
        auth.update(WITH_EMAIL["auth"])
    if sms:
        auth.update({"identity_key": IDENTITY_KEY, "sms": SMS})
    if admin:
        auth["admin_link_key"] = ADMIN_LINK_KEY
    providers = fake_providers() if oidc else {}
    if providers:
        auth["identity_key"] = IDENTITY_KEY
        auth.update({name: provider.config() for name, provider in providers.items()})
    config = {**({"auth": auth} if auth else {}), **(raw or {})}
    config["tunables"] = {**CHEAP_POW, **(tunables or {}), **config.get("tunables", {})}
    module = UsirModule(UsirModule.parse_config(config), api, http=admin_api)  # type: ignore[arg-type]
    part = module.part("auth")
    if email and isinstance(part, AuthService):
        part.mailer = RecordingMailer()
    if sms and isinstance(part, AuthService):
        part.sms = RecordingSms()
    if providers and isinstance(part, AuthService):
        part.oidc.sender = JwksSender(providers)
    assert resolve(module.started) is expect_start
    return Server(api, module, admin_api, providers)
