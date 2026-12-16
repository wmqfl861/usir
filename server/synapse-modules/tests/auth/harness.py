# SPDX-License-Identifier: AGPL-3.0-only
"""A homeserver with usir_synapse.auth on the fakes, and helpers to log in through it.

Imported by the tests as ``tests.auth.harness``; ``conftest.py`` makes ``server`` a fixture.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from usir_synapse import UsirModule
from usir_synapse.auth.pow import PowParams, solve
from usir_synapse.auth.service import AuthService
from usir_synapse.common import constants, signing
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve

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


def load_vectors(name: str) -> dict[str, Any]:
    return json.loads((VECTORS / name).read_text(encoding="utf-8"))


SIGNING_KEYS = {k["id"]: k for k in load_vectors("signing/ed25519.json")["keys"]}


def seed_of(key_id: str) -> bytes:
    return signing.b64url_decode(SIGNING_KEYS[key_id]["seed"])


def errcode(error: SynapseError) -> str:
    """The ``errcode`` the client sees (a callback's code replaces M_FORBIDDEN)."""
    code = error.error_dict(None)["errcode"]
    return code.value if isinstance(code, Enum) else str(code)


@dataclass
class Server:
    api: FakeModuleApi
    module: UsirModule
    admin: FakeAdminApi

    @property
    def auth(self) -> AuthService:
        part = self.module.part("auth")
        assert isinstance(part, AuthService)
        return part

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
        return resolve(self.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]

    def post(self, path: str, body: Any = None, **kwargs: Any) -> dict[str, Any]:
        status, answer = self.request("POST", path, body, **kwargs)
        assert status == 200, answer
        return answer

    def fails(self, method: str, path: str, body: Any = None, **kwargs: Any) -> SynapseError:
        with pytest.raises(SynapseError) as raised:
            self.request(method, path, body, **kwargs)
        return raised.value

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
) -> Server:
    api = FakeModuleApi(server_name=server_name)
    admin = FakeAdminApi(api)
    config = dict(raw or {})
    config["tunables"] = {**CHEAP_POW, **(tunables or {}), **config.get("tunables", {})}
    module = UsirModule(UsirModule.parse_config(config), api, http=admin)  # type: ignore[arg-type]
    assert resolve(module.started)
    return Server(api, module, admin)
