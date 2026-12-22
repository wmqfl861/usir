# SPDX-License-Identifier: AGPL-3.0-only
"""Policy: whether this server deals with another server, or with a community, at all.

The interface is WP1's; the decisions are WP10's (``governance``): the servers the
operator blocked, the servers found not to work with this one, and the communities on
other servers the operator blocked (ADR 0004). ``governance`` installs its policy during
set-up; until then, and on a server without ``governance``, everything is allowed.

The first two questions come up on busy paths (directory results, community previews,
joins through the module, private-chat requests), so they are answered from memory,
without I/O and without waiting; the installed policy keeps its own copy up to date.

- ``server_allowed(server_name)``: False for a blocked server and for one that does
  not work with this one. ``server_name`` as in Matrix IDs: the part after the first
  colon, with the port if there is one (``server_of`` takes it from an ID).
  A server this one has not met yet counts as allowed until it is known better.
- ``community_blocked(space_id)``: True for a community this server blocked.
- ``await server_allowed_now(server_name)``: like ``server_allowed``, but finds out first
  when nothing is known about the server, with one request to it (10 seconds at most).
  Only where a person waits for that server anyway and an answer that turns out wrong a
  moment later would leave something behind. A server that cannot be reached counts as
  allowed: what the person asked for then fails on its own.

Joins and invites themselves are refused by ``governance`` through Synapse's callbacks
(``USIR_GOVERNANCE_COMMUNITY_BLOCKED``). The other sub-packages ask the policy so that
they can answer early and leave such servers and communities out of what they list.
"""

from __future__ import annotations

from typing import Protocol


class PolicyDecider(Protocol):
    def server_allowed(self, server_name: str) -> bool:
        """False for a blocked server, or one that does not work with this one."""

    async def server_allowed_now(self, server_name: str) -> bool:
        """The same, but asks a server it knows nothing about first."""

    def community_blocked(self, space_id: str) -> bool:
        """True for a community this server blocked."""


class AllowAll:
    def server_allowed(self, server_name: str) -> bool:
        return True

    async def server_allowed_now(self, server_name: str) -> bool:
        return True

    def community_blocked(self, space_id: str) -> bool:
        return False


def server_of(matrix_id: str) -> str:
    """The server name of a user, room or event ID: everything after the first colon."""
    _, sep, server_name = matrix_id.partition(":")
    if not sep or not server_name:
        raise ValueError("not a Matrix ID with a server name")
    return server_name


class Policy:
    def __init__(self) -> None:
        self._decider: PolicyDecider = AllowAll()
        self._owner: str | None = None

    def install(self, decider: PolicyDecider, *, owner: str) -> None:
        """Replace the default. Only one policy: the second ``install`` is a bug."""
        if self._owner is not None:
            raise RuntimeError(f"policy already installed by {self._owner}")
        self._decider = decider
        self._owner = owner

    def server_allowed(self, server_name: str) -> bool:
        return bool(self._decider.server_allowed(server_name))

    async def server_allowed_now(self, server_name: str) -> bool:
        return bool(await self._decider.server_allowed_now(server_name))

    def community_blocked(self, space_id: str) -> bool:
        return bool(self._decider.community_blocked(space_id))
