# SPDX-License-Identifier: AGPL-3.0-only
"""What the directory said about a community, for those who can do something about it (C3).

A listing is in effect here as soon as the owner set it, but the directory decides for
itself: it may refuse the community, or not get through to this server. The submitter
keeps what it answered, and

- ``GET /_usir/client/v1/directory/communities/{space_id}`` tells the owner;
- ``GET /_usir/admin/v1/listed_communities`` tells the operators, about all of them.

Neither waits for the directory. For the owner an answer that is not fresh any more is
asked for again meanwhile, so that they hear within seconds when they look again. The
directory does not say that a listing is held for manual review, so neither do these.
"""

from __future__ import annotations

from typing import Any

from synapse.module_api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import USIR_DIRECTORY_UNAVAILABLE
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import Call
from usir_synapse.directory.listing import SPACE_ID_RE, Listings
from usir_synapse.directory.submitter import REFUSED, UNREACHABLE, Submission, Submitter

PAGE = 50

NOT_LISTED = "not_listed"
WAITING = "waiting"
NO_ANSWER = "no_answer"
PROBLEMS = frozenset({NO_ANSWER, UNREACHABLE, REFUSED})


def describe(listed: bool, row: Submission | None) -> dict[str, Any]:
    """state, reason, removal, since_ts and answered_ts of ``DirectoryListing``."""
    if row is None:
        return {"state": WAITING if listed else NOT_LISTED}
    since_ts = row.changed_ts
    if not listed and not row.listed:
        state = NOT_LISTED
        since_ts = None
    elif row.changed_ts is not None:
        state = NO_ANSWER if row.failures > 0 else WAITING
    elif row.answer is None:
        state = WAITING
    else:
        state, since_ts = row.answer, row.since_ts
    body: dict[str, Any] = {"state": state}
    if state == REFUSED and row.rejected_reason is not None:
        body["reason"] = row.rejected_reason
        if row.removal is not None:
            body["removal"] = row.removal
    if since_ts is not None:
        body["since_ts"] = since_ts
    if row.answered_ts is not None:
        body["answered_ts"] = row.answered_ts
    return body


class Answers:
    """Both ``submitter`` and ``directory``, the host name of the directory, are None when
    this server takes part in none."""

    def __init__(
        self, listings: Listings, submitter: Submitter | None, directory: str | None
    ) -> None:
        self._listings = listings
        self._submitter = submitter
        self._directory = directory

    async def for_owner(self, call: Call) -> tuple[int, dict[str, Any]]:
        if self._submitter is None:
            raise UsirError(USIR_DIRECTORY_UNAVAILABLE, "this server has no directory")
        space_id = call.params["space_id"]
        community = await self._listings.community(space_id)
        # One answer for all: it does not say whether there is such a community.
        if community is None or community.owner != call.user_id:
            raise SynapseError(403, "only the community's owner may ask", Codes.FORBIDDEN)
        row = await self._submitter.store.get(space_id)
        if row is not None:
            await self._submitter.renew(row)
        return 200, {
            "v": 1,
            **describe(community.listed, row),
            "directory": self._directory,
        }

    async def for_operators(self, call: Call) -> tuple[int, dict[str, Any]]:
        problems = call.query("problems")
        if problems not in (None, "true", "false"):
            raise SynapseError(400, "problems is true or false", Codes.INVALID_PARAM)
        after = call.query("cursor") or ""
        if after and not SPACE_ID_RE.fullmatch(after):
            raise SynapseError(400, "cursor is not valid", Codes.INVALID_PARAM)
        if self._submitter is None:
            return 200, {"v": 1, "items": []}
        rows = await self._submitter.store.page(after, PAGE + 1, problems=problems == "true")
        items = []
        for row in rows[:PAGE]:
            community = await self._listings.community(row.space_id)
            item = describe(community is not None and community.listed, row)
            if item["state"] == NOT_LISTED or (
                problems == "true" and item["state"] not in PROBLEMS
            ):
                continue
            if community is not None and community.name is not None:
                item["name"] = community.name.replace("\x00", "\ufffd")
            if row.due_ts is not None:
                item["next_ts"] = row.due_ts
            items.append({"space_id": row.space_id, **item})
        body: dict[str, Any] = {"v": 1, "directory": self._directory, "items": items}
        if len(rows) > PAGE:
            body["next_cursor"] = rows[PAGE - 1].space_id
        return 200, body
