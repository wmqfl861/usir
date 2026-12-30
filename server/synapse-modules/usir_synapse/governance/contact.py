# SPDX-License-Identifier: AGPL-3.0-only
"""How to reach this server's operator: an email address, a web page, or both
(admin-governance.yaml, ``getContact`` and ``setContact``).

The app sends people to the operator of their server: to appeal when their account is
suspended or their community is being closed, when they have forgotten the login
passphrase, or do not agree with what became of a report. On the project's own server the
website says how. Any other server says it here, to everybody and before login, since some
of these people cannot log in:

- ``server_info.contact`` (client-auth.yaml, WP1), which the app reads;
- ``/.well-known/matrix/support``, the place that the Matrix specification has for it
  (client-server API, server discovery), for the operators of other servers.

Nobody checks whose address it is, and whoever has a session of the back end can change it.
So the app shows it as the operator's words, a text to copy and no link. Here only the form
is checked: what is published is one address, and one URL with https, and nothing else.

Kept in ``usir_governance_meta`` and in memory, from which it is published. A change is
written to the governance log as ``contact.set``, without the address.
"""

from __future__ import annotations

import json
import re
from collections.abc import Callable, Mapping
from typing import TYPE_CHECKING, Any

from synapse.api.errors import NotFoundError
from synapse.module_api import DirectServeJsonResource, SynapseRequest

# How Synapse serves its own two files beside ours is not part of the module API; pinned
# together with Synapse (requirements-dev.txt).
from synapse.rest.well_known import well_known_resource
from synapse.server import HomeServer
from twisted.internet.defer import DeferredLock

from usir_synapse.common.router import Access, Call, Group
from usir_synapse.governance.admin import OWNER, actor, check_version, invalid
from usir_synapse.governance.turns import turn

if TYPE_CHECKING:
    from usir_synapse.common.migrations import DatabaseRunner
    from usir_synapse.common.router import Gate, Router
    from usir_synapse.governance.actions import ActionLog

ROUTE = "/contact"
#: Its name in ``usir_governance_meta``.
META = "contact"
EMAIL_MAX = 254
PAGE_MAX = 500
_NAME = r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"
_HOST = rf"{_NAME}(?:\.{_NAME})+"
#: What a browser takes in a field for an address, with a dot in the domain.
EMAIL_RE = re.compile(rf"[A-Za-z0-9.!#$%&'*+/=?^_`{{|}}~-]{{1,64}}@{_HOST}")
#: With nothing in it that no URL has, such as a space, and no name of a user before the host.
PAGE_RE = re.compile(
    rf"https://{_HOST}(?::[0-9]{{1,5}})?(?:[/?#][A-Za-z0-9._~:/?#\[\]@!$&'()*+,;=%-]*)?"
)
#: The fields, and what fits them.
FIELDS: Mapping[str, tuple[re.Pattern[str], int]] = {
    "email": (EMAIL_RE, EMAIL_MAX),
    "page": (PAGE_RE, PAGE_MAX),
}
WELL_KNOWN = "/.well-known"
#: Who answers there, in the words of the Matrix specification: for any question.
ROLE = "m.role.admin"


def _fits(name: str, value: Any) -> bool:
    form, longest = FIELDS[name]
    return isinstance(value, str) and len(value) <= longest and form.fullmatch(value) is not None


class Contact:
    """What the operator has written, or nothing. This process is the only writer."""

    def __init__(self, db: DatabaseRunner | None) -> None:
        self._db = db
        self._now: dict[str, str] = {}
        self._writing = DeferredLock()

    async def load(self) -> None:
        if self._db is not None:
            self._now = await self._db.run_db_interaction("usir_governance_contact", _load_txn)

    def published(self) -> dict[str, str]:
        """The provider of ``server_info.contact``: from memory, a new object."""
        return dict(self._now)

    def support(self) -> dict[str, Any] | None:
        """``/.well-known/matrix/support``; None while there is nothing to say in it."""
        answer: dict[str, Any] = {}
        if "email" in self._now:
            answer["contacts"] = [{"email_address": self._now["email"], "role": ROLE}]
        if "page" in self._now:
            answer["support_page"] = self._now["page"]
        return answer or None

    async def set(self, contact: dict[str, str], along: DatabaseRunner) -> None:
        """Takes the place of what was there. ``along`` logs the change with it."""
        async with turn(self._writing):
            await along.run_db_interaction("usir_governance_contact_set", _set_txn, contact)
            self._now = dict(contact)


def _load_txn(txn: Any) -> dict[str, str]:
    txn.execute("SELECT value FROM usir_governance_meta WHERE name = ?", (META,))
    row = txn.fetchone()
    return json.loads(row[0]) if row else {}


def _set_txn(txn: Any, contact: dict[str, str]) -> None:
    txn.execute(
        "INSERT INTO usir_governance_meta (name, value) VALUES (?, ?)"
        " ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        (META, json.dumps(contact)),
    )


def contact_in(call: Call) -> dict[str, str]:
    """The body of ``setContact``: ``{"v": 1, "email"?, "page"?}``."""
    body = call.json()
    check_version(body)
    given = {name: body[name] for name in FIELDS if body.get(name) is not None}
    for name, value in given.items():
        if not _fits(name, value):
            raise invalid(name)
    return given


class ContactAdmin:
    def __init__(self, contact: Contact, log: ActionLog, server_name: str) -> None:
        self._contact = contact
        self._log = log
        self._server_name = server_name

    def register(self, router: Router) -> None:
        for method, handler in (("GET", self.show), ("PUT", self.set)):
            router.add(Group.ADMIN, method, ROUTE, handler, access=Access.ADMIN, owner=OWNER)

    async def show(self, _call: Call) -> tuple[int, dict[str, Any]]:
        return 200, {"v": 1, **self._contact.published()}

    async def set(self, call: Call) -> tuple[int, dict[str, Any]]:
        who = actor(call)
        contact = contact_in(call)
        entry = ("contact.set", self._server_name, None)
        await self._contact.set(contact, self._log.along(who, lambda _: [entry]))
        return 200, {"v": 1, **contact}


class SupportResource(DirectServeJsonResource):
    """``/.well-known/matrix/support``."""

    isLeaf = True

    def __init__(self, gate: Gate, answer: Callable[[], dict[str, Any] | None]) -> None:
        super().__init__()
        self._gate = gate
        self._answer = answer

    async def _async_render_GET(self, _request: SynapseRequest) -> tuple[int, dict[str, Any]]:
        await self._gate.wait()
        answer = self._answer()
        if answer is None:
            raise NotFoundError("No server support information available")
        return 200, answer


def register_support(api: Any, support: SupportResource) -> None:
    """Puts ``support`` beside the two files of ``/.well-known/matrix/`` that Synapse serves.

    A module cannot do that by the path of the file: Synapse attaches its two as one tree,
    and to look for a place inside a tree that it did not build itself ends its start
    (``create_resource_tree``). What it does take from a module is a whole tree in the place
    of its own, so this is the same one with one more file in it.
    """
    hs = getattr(api, "_hs", None)
    if not isinstance(hs, HomeServer):  # a stand-in, which serves nothing itself
        return
    tree = well_known_resource(hs)
    tree.children[b"matrix"].putChild(b"support", support)
    api.register_web_resource(WELL_KNOWN, tree)
