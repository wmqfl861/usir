# SPDX-License-Identifier: AGPL-3.0-only
"""How to reach the operator: ``getContact`` and ``setContact`` of admin-governance.yaml,
``server_info.contact`` of client-auth.yaml (WP1), and ``/.well-known/matrix/support`` of the
Matrix specification. That a real Synapse serves the last one is in
``tests/integration/test_synapse.py``."""

from __future__ import annotations

import json
import logging
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import Mock

import pytest
import yaml
from jsonschema import Draft202012Validator
from synapse.api.errors import NotFoundError
from synapse.server import HomeServer
from twisted.internet import defer
from wp10_report_fakes import COOKIE, HERE, World

from usir_synapse.common import constants
from usir_synapse.common.router import ADMIN_SESSION_COOKIE, Gate, Group
from usir_synapse.common.testing import FakeModuleApi, FakeRequest, resolve
from usir_synapse.governance.contact import (
    EMAIL_MAX,
    PAGE_MAX,
    WELL_KNOWN,
    Contact,
    SupportResource,
    register_support,
)

CONTRACT = Path(__file__).resolve().parents[4] / "contracts/http/admin-governance.yaml"
EMAIL, PAGE = "ops@example.org", "https://example.org/contact"
BOTH = {"email": EMAIL, "page": PAGE}


def in_contract(contact: dict[str, Any]) -> bool:
    schema = yaml.safe_load(CONTRACT.read_text("utf-8"))["components"]["schemas"]["Contact"]
    del schema["properties"]["v"]  # which stands in another file
    return Draft202012Validator(schema).is_valid({"v": 1, **contact})


class Server(World):
    def set(self, contact: Any) -> tuple[int, dict[str, Any]]:
        return self.admin("PUT", "/contact", {"v": 1, **contact})

    def shown(self) -> dict[str, Any]:
        status, answer = self.admin("GET", "/contact")
        assert status == 200 and answer.pop("v") == 1
        return answer

    def server_info(self) -> dict[str, Any]:
        request = FakeRequest("GET", constants.HTTP_CLIENT_V1 + "/server_info")
        status, info = resolve(self.module.ctx.router.dispatch(Group.CLIENT, request))  # type: ignore[arg-type]
        assert status == 200
        return dict(info["contact"])

    def support(self) -> dict[str, Any] | None:
        """``/.well-known/matrix/support``; None for 404."""
        file = SupportResource(self.module.ctx.gate, self.governance.contact.support)
        try:
            status, answer = resolve(file._async_render_GET(None))  # type: ignore[arg-type]
        except NotFoundError as e:
            assert (e.code, e.errcode) == (404, "M_NOT_FOUND")
            return None
        assert status == 200
        return dict(answer)


@pytest.fixture
def server() -> Server:
    return Server()


def test_nothing_is_said_at_first(server: Server) -> None:
    assert server.shown() == {}
    assert server.server_info() == {}
    assert server.support() is None


def test_what_the_operator_writes_is_there_for_everybody_at_once(server: Server) -> None:
    assert server.set(BOTH) == (200, {"v": 1, **BOTH})
    assert server.shown() == BOTH
    assert server.server_info() == BOTH
    assert server.support() == {
        "contacts": [{"email_address": EMAIL, "role": "m.role.admin"}],
        "support_page": PAGE,
    }


def test_one_of_the_two_is_enough(server: Server) -> None:
    server.set({"email": EMAIL})
    assert server.server_info() == {"email": EMAIL}
    assert server.support() == {"contacts": [{"email_address": EMAIL, "role": "m.role.admin"}]}
    # What is left out is taken away.
    server.set({"page": PAGE, "email": None})
    assert server.server_info() == {"page": PAGE}
    assert server.support() == {"support_page": PAGE}
    server.set({})
    assert server.shown() == server.server_info() == {}
    assert server.support() is None


def test_it_is_still_there_after_a_restart(server: Server) -> None:
    server.set(BOTH)
    again = Contact(server.api)
    assert again.published() == {}
    resolve(again.load())
    assert again.published() == BOTH


def test_the_log_says_who_and_not_what(server: Server, caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.DEBUG)
    server.set(BOTH)
    server.set({"email": "no address: secret"})
    assert server.actions() == [("ak", "contact.set", HERE, None)]
    logged = "\n".join(r.getMessage() for r in caplog.records)
    assert "contact.set" in logged
    for private in (EMAIL, "example.org", "secret"):
        assert private not in logged


def test_only_an_operator_changes_it(server: Server) -> None:
    for method, body in (("GET", None), ("PUT", {"v": 1, **BOTH})):
        status, answer = server.admin(method, "/contact", body, cookie=None)
        assert (status, answer["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    assert server.server_info() == {}


@pytest.mark.parametrize(
    "contact",
    [
        {"email": "a@b.co"},
        {"email": "First.Last+usir@mail.example-site.org"},
        {"email": "ops@xn--fsqu00a.xn--0zwm56d"},
        {"email": "a" * 64 + "@example.org"},
        {"page": "https://example.org"},
        {"page": "https://example.org/"},
        {"page": "https://t.me/a_group"},
        {"page": "https://chat.example.org:8443/a/b?c=d&e=%E4%BD%A0#f"},
        {"page": "https://example.org?mail=ops@example.org"},
        {"page": "https://example.org/" + "a" * (PAGE_MAX - 20)},
    ],
)
def test_what_fits(server: Server, contact: dict[str, str]) -> None:
    assert in_contract(contact)
    assert server.set(contact) == (200, {"v": 1, **contact})
    assert server.server_info() == contact


@pytest.mark.parametrize(
    "contact",
    [
        {"email": ""},
        {"email": "ops"},
        {"email": "ops@localhost"},
        {"email": "ops@example.org "},
        {"email": "ops@example.org, more@example.org"},
        {"email": "Ops <ops@example.org>"},
        {"email": "ops@example..org"},
        {"email": "a b@example.org"},
        {"email": "a@b@example.org"},
        {"email": "a" * 65 + "@example.org"},
        {"email": "a@" + "b." * (EMAIL_MAX // 2) + "org"},
        {"email": 7},
        {"email": [EMAIL]},
        {"page": ""},
        {"page": "example.org/contact"},
        {"page": "http://example.org/contact"},
        {"page": "HTTPS://example.org/contact"},
        {"page": "javascript:alert(1)"},
        {"page": "https://localhost/contact"},
        {"page": "https://"},
        {"page": "https://example.org/a b"},
        {"page": "https://例子.example/"},
        {"page": "https://example.org/" + "a" * (PAGE_MAX - 19)},
        {"page": {"url": PAGE}},
    ],
)
def test_what_does_not_fit(server: Server, contact: dict[str, Any]) -> None:
    server.set(BOTH)
    assert not in_contract(contact)
    status, answer = server.set(contact)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    assert json.dumps(contact) not in json.dumps(answer)
    assert server.server_info() == BOTH
    assert len(server.actions()) == 1


@pytest.mark.parametrize(
    "contact",
    [
        # A browser goes to the host after the last @, whatever name stands before it.
        {"page": "https://example.org@evil.example/contact"},
        {"page": "https://example.org:443@evil.example/contact"},
        # And takes a backslash for a slash.
        {"page": "https://example.org\\@evil.example/"},
        {"page": 'https://example.org/"><script>'},
        {"page": "https://example.org/\u202emoc.elpmaxe"},
        {"page": "https://-example.org/"},
        {"email": "ops@-example.org"},
        {"email": "你好@example.org"},
        {"email": '"a b"@example.org'},
        {"email": "ops@example.org\n"},
        {"page": "https://example.org/contact\n"},
    ],
)
def test_what_could_be_read_in_two_ways_does_not_fit(
    server: Server, contact: dict[str, Any]
) -> None:
    status, answer = server.set(contact)
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    assert server.server_info() == {}


def test_a_body_without_its_version_is_refused(server: Server) -> None:
    status, answer = server.admin("PUT", "/contact", BOTH)
    assert (status, answer["errcode"]) == (400, "M_MISSING_PARAM")
    status, answer = server.admin("PUT", "/contact", {"v": 2, **BOTH})
    assert (status, answer["errcode"]) == (400, "M_INVALID_PARAM")
    assert server.server_info() == {}


def test_of_two_changes_the_last_one_stays(server: Server) -> None:
    """In memory as in the database, whichever answer of the database comes first."""

    def change(email: str) -> FakeRequest:
        return FakeRequest(
            "PUT",
            constants.HTTP_ADMIN_V1 + "/contact",
            json_body={"v": 1, "email": email},
            headers={"Content-Type": "application/json"},
            cookies={ADMIN_SESSION_COOKIE: COOKIE},
        )

    for email in ("first@example.org", "second@example.org"):
        resolve(server.module.ctx.router.dispatch(Group.ADMIN, change(email)))  # type: ignore[arg-type]
    again = Contact(server.api)
    resolve(again.load())
    assert again.published() == server.server_info() == {"email": "second@example.org"}


def test_nobody_is_answered_before_the_module_has_started() -> None:
    gate = Gate()
    asked: list[int] = []

    def answer() -> dict[str, Any]:
        asked.append(1)
        return {"support_page": PAGE}

    waiting = SupportResource(gate, answer)._async_render_GET(None)  # type: ignore[arg-type]
    answered = defer.ensureDeferred(waiting)
    assert not answered.called and asked == []
    gate.open()
    assert answered.result == (200, {"support_page": PAGE})


def test_the_file_stands_beside_the_two_of_synapse() -> None:
    server = SimpleNamespace(server_name=HERE, serve_server_wellknown=True)
    api = FakeModuleApi()
    api._hs = Mock(spec=HomeServer, config=SimpleNamespace(server=server))  # type: ignore[attr-defined]
    support = SupportResource(Gate(), dict)
    register_support(api, support)
    matrix = api.resources[WELL_KNOWN].children[b"matrix"].children
    assert matrix.keys() == {b"client", b"server", b"support"}
    assert matrix[b"support"] is support
