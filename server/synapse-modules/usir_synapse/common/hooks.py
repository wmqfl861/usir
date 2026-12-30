# SPDX-License-Identifier: AGPL-3.0-only
"""Hook points through which sub-packages tell each other about events.

Sub-packages never import each other; they register handlers on these hooks during
set-up and fire them when the event happens.

- ``before_deactivate(user_id)``: every handler runs before an account is deactivated
  (``auth``); a handler refuses by raising ``UsirError``, e.g. WP2 while the account
  still owns communities (``USIR_AUTH_OWNS_COMMUNITIES``).
- ``freeze_community(space_id, dissolves_ts)``: WP10 closes a community, which starts with
  some days in which nobody can do anything in it, WP2's; the operator can take it back
  until then. Returns once the community is marked, an error in that reaches the caller.
- ``unfreeze_community(space_id)``: the operator took it back: all is as it was before.
- ``close_community(space_id)``: the days are over; WP2's reconciler marks the community
  dissolved, has the directory delist it, stops rebuilding it, takes the members out of
  the space and deletes the rooms later. Returns once it is marked, because the rest takes
  minutes in a big community; an error in marking it reaches the caller. None of the three
  does anything about a community that is dissolved, or not of this server.
- ``recover_community(space_id)``: WP10 is about to go by what the space of a community says
  about its closing. If this server went back to a backup, WP2 first gets what it lost of the
  community from the other servers in it. Returns once that is done or nobody answers, at
  once if there is nothing to get; raises if they are still being asked after a minute.
- ``community_dissolved(space_id)``: a community was dissolved by its owner or closed. For
  one of another server, ``retention`` says so in every purge round while this server's
  copy of the space is there: handlers must not mind hearing it again.
- ``listing_changed(space_id)``: the listing data of a community changed.
- ``account_suspended(user_id)``: an account was suspended (``governance``).
- ``account_deactivated(user_id)``: ``auth`` deactivated an account at its owner's
  request and dropped what it kept of it; the relay ends its sessions. Not for
  deactivations through Synapse's admin API that bypass the module.
- ``admin_action(actor, action, target, note)``: an operator changed something through
  an admin endpoint outside ``governance`` (``auth``: invite codes, tunables);
  ``governance`` writes it into the governance log. ``action`` is ``<what>.<verb>``,
  ``target`` what it was done to and ``note`` more about it or ``None``: no codes,
  tokens or addresses. Fired before the change, which is not made if this fails; errors
  reach the caller. Only sessions are ended first and logged then.
- ``write_to_operator(subject, text)``: an email to whoever runs this server. ``auth``
  registers for it only if the operator left an address and there is a mail server, so
  ``owners`` says whether there is anybody to write to. Returns once the mail server has
  taken it and raises if it does not. Email is not encrypted: no accounts, names or
  contents, neither in the subject nor in the text.
- ``media_deleted(server_name, media_id)``: ``governance`` deleted a piece of this
  server's media through the admin API; WP2's media releases its claim on the file and
  gives the quota back.
- ``own_data(user_id)``: somebody wants a copy of what this server keeps about their account
  (``governance/own_data.py``). Each handler answers with what its sub-package has, as
  ``OwnData`` of client-governance.yaml names it, and nothing that is there to keep somebody
  out: no hashes, tokens or passwords.

``Hook`` handlers run one after another and the first error stops the call;
``Notification`` handlers all run and their errors are logged, not raised. ``Question``
handlers each answer with a part of the whole, and the first error is raised.
"""

from __future__ import annotations

import logging
from collections.abc import Awaitable, Callable
from typing import Any

logger = logging.getLogger(__name__)

Handler = Callable[..., Awaitable[Any]]


class _Point:
    def __init__(self, name: str) -> None:
        self.name = name
        self._handlers: list[tuple[str, Handler]] = []

    def register(self, owner: str, handler: Handler) -> None:
        self._handlers.append((owner, handler))

    @property
    def owners(self) -> list[str]:
        return [owner for owner, _ in self._handlers]


class Hook(_Point):
    """Every handler must succeed; the first error is raised to the caller."""

    async def __call__(self, *args: Any) -> None:
        for _owner, handler in self._handlers:
            await handler(*args)


class Notification(_Point):
    """Tell every handler; a failing handler does not stop the others."""

    async def __call__(self, *args: Any) -> None:
        for owner, handler in self._handlers:
            try:
                await handler(*args)
            except Exception:
                logger.exception("%s handler of %s failed", owner, self.name)


class Question(_Point):
    """Every handler has a part of the answer, under names of its own. The first error is raised
    to the caller, who would take a part that is missing for one that does not exist."""

    async def __call__(self, *args: Any) -> dict[str, Any]:
        answer: dict[str, Any] = {}
        for owner, handler in self._handlers:
            part = await handler(*args)
            if twice := sorted(answer.keys() & part.keys()):
                raise RuntimeError(f"{owner} answers {self.name} with what is there: {twice}")
            answer |= part
        return answer


class Hooks:
    def __init__(self) -> None:
        self.before_deactivate = Hook("before_deactivate")
        self.freeze_community = Hook("freeze_community")
        self.unfreeze_community = Hook("unfreeze_community")
        self.close_community = Hook("close_community")
        self.recover_community = Hook("recover_community")
        self.admin_action = Hook("admin_action")
        self.write_to_operator = Hook("write_to_operator")
        self.community_dissolved = Notification("community_dissolved")
        self.listing_changed = Notification("listing_changed")
        self.account_suspended = Notification("account_suspended")
        self.account_deactivated = Notification("account_deactivated")
        self.media_deleted = Notification("media_deleted")
        self.own_data = Question("own_data")
