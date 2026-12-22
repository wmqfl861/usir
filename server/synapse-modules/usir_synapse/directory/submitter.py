# SPDX-License-Identifier: AGPL-3.0-only
"""Telling the directory that a community's listing data changed (C6).

The directory only uses what it pulls (``listing``), so a submission names just this
server and the space (``POST /v1/submit``). Submitted are:

- a change of the card's state in a local community (``on_new_event``), and the
  dissolution or closure of one (the ``community_dissolved`` notification), after
  ``DEBOUNCE_MS``, so that a burst of changes makes one submission;
- every listed community once a day, as the contract asks, so that one the directory
  delisted while this server was unreachable comes back.

A community that is not listed is never named to the directory, unless the directory
was last told that it was listed: then it hears once more, pulls, gets 404 and delists.

What is due lives in ``usir_directory_submissions`` and survives restarts. Besides the
delayed flush after a change, a periodic flush (every ``SUBMIT_TICK_MS``, in the
process that runs background tasks) catches up. Each row is claimed before it is
submitted, so two processes never submit the same community at once, and a change
that arrives during a submission is submitted again afterwards.
"""

from __future__ import annotations

import logging
import secrets
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from synapse.module_api import ModuleApi

from usir_synapse.common.error_codes import USIR_DIRECTORY_REJECTED
from usir_synapse.common.tasks import Tasks
from usir_synapse.directory.client import DirectoryClient, DirectoryUnavailable, clamp_retry_ms
from usir_synapse.directory.listing import (
    AVATAR,
    DISSOLVED,
    LISTING,
    NAME,
    SETTINGS,
    TOPIC,
    Listings,
)

logger = logging.getLogger(__name__)

MINUTE_MS = 60_000
HOUR_MS = 60 * MINUTE_MS
DAY_MS = 24 * HOUR_MS

#: State events whose change can change the card or whether it is listed.
WATCHED_TYPES = frozenset({NAME, TOPIC, AVATAR, LISTING, SETTINGS, DISSOLVED})
DEBOUNCE_MS = 5_000
SUBMIT_TICK_MS = MINUTE_MS
FLUSH_TASK = "directory_submit"
CHANGES_TASK = "directory_changes"
#: Submissions per flush; a full batch schedules the next flush.
MAX_PER_FLUSH = 20
RESUBMIT_MS = DAY_MS
RESUBMIT_JITTER_MS = HOUR_MS
#: A claimed row becomes due again after this if its process died while submitting.
CLAIM_MS = 5 * MINUTE_MS
BACKOFF_MIN_MS = MINUTE_MS
BACKOFF_MAX_MS = 6 * HOUR_MS
#: After 429, every submission waits for the directory's retry_after_ms, within these.
PAUSE_DEFAULT_MS = MINUTE_MS
PAUSE_MAX_MS = HOUR_MS
MAX_REASON = 64


@dataclass(frozen=True)
class Submission:
    space_id: str
    listed: bool
    due_ts: int | None
    failures: int
    answered_ts: int | None
    rejected_reason: str | None


_COLUMNS = "space_id, listed, due_ts, failures, answered_ts, rejected_reason"


def _row(values: tuple[Any, ...]) -> Submission:
    space_id, listed, due_ts, failures, answered_ts, reason = values
    return Submission(
        str(space_id),
        bool(listed),
        None if due_ts is None else int(due_ts),
        int(failures),
        None if answered_ts is None else int(answered_ts),
        None if reason is None else str(reason),
    )


class SubmissionStore:
    """``usir_directory_submissions``. Updates after a claim name the claim's due time,
    so that they leave a row alone that a newer change marked in the meantime."""

    def __init__(self, api: ModuleApi) -> None:
        self._api = api

    async def mark(self, space_id: str, due_ts: int) -> None:
        """Due at ``due_ts`` at the latest."""

        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_directory_submissions (space_id, listed, due_ts, failures)"
                " VALUES (?, ?, ?, 0)"
                " ON CONFLICT (space_id) DO UPDATE SET due_ts = CASE"
                " WHEN usir_directory_submissions.due_ts IS NOT NULL"
                " AND usir_directory_submissions.due_ts <= excluded.due_ts"
                " THEN usir_directory_submissions.due_ts ELSE excluded.due_ts END",
                (space_id, False, due_ts),
            )

        await self._api.run_db_interaction("usir_directory_mark", txn)

    async def due(self, now_ms: int, limit: int) -> list[Submission]:
        def txn(t: Any) -> list[Submission]:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_directory_submissions"  # noqa: S608
                " WHERE due_ts IS NOT NULL AND due_ts <= ? ORDER BY due_ts LIMIT ?",
                (now_ms, limit),
            )
            return [_row(r) for r in t.fetchall()]

        return await self._api.run_db_interaction("usir_directory_due", txn)

    async def get(self, space_id: str) -> Submission | None:
        def txn(t: Any) -> Submission | None:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_directory_submissions"  # noqa: S608
                " WHERE space_id = ?",
                (space_id,),
            )
            row = t.fetchone()
            return None if row is None else _row(row)

        return await self._api.run_db_interaction("usir_directory_get", txn)

    async def claim(self, space_id: str, due_ts: int, until_ts: int) -> bool:
        """Take a due row; False if another process took it or it changed meanwhile."""

        def txn(t: Any) -> bool:
            t.execute(
                "UPDATE usir_directory_submissions SET due_ts = ?"
                " WHERE space_id = ? AND due_ts = ?",
                (until_ts, space_id, due_ts),
            )
            return bool(t.rowcount == 1)

        return await self._api.run_db_interaction("usir_directory_claim", txn)

    async def answered(
        self,
        space_id: str,
        claim_ts: int,
        *,
        listed: bool,
        answered_ts: int,
        next_ts: int | None,
        reason: str | None,
    ) -> None:
        """The directory answered: a community no longer listed needs no row."""

        def txn(t: Any) -> None:
            if not listed:
                t.execute(
                    "DELETE FROM usir_directory_submissions WHERE space_id = ? AND due_ts = ?",
                    (space_id, claim_ts),
                )
                if t.rowcount == 1:
                    return
            t.execute(
                "UPDATE usir_directory_submissions SET listed = ?, failures = 0,"
                " answered_ts = ?, rejected_reason = ?,"
                " due_ts = CASE WHEN due_ts = ? THEN ? ELSE due_ts END"
                " WHERE space_id = ?",
                (listed, answered_ts, reason, claim_ts, next_ts, space_id),
            )

        await self._api.run_db_interaction("usir_directory_answered", txn)

    async def retry(self, space_id: str, claim_ts: int, *, due_ts: int, failures: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_directory_submissions SET failures = ?,"
                " due_ts = CASE WHEN due_ts = ? THEN ? ELSE due_ts END"
                " WHERE space_id = ?",
                (failures, claim_ts, due_ts, space_id),
            )

        await self._api.run_db_interaction("usir_directory_retry", txn)

    async def forget(self, space_id: str, claim_ts: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "DELETE FROM usir_directory_submissions WHERE space_id = ? AND due_ts = ?",
                (space_id, claim_ts),
            )

        await self._api.run_db_interaction("usir_directory_forget", txn)


class Submitter:
    def __init__(
        self,
        *,
        server_name: str,
        listings: Listings,
        client: DirectoryClient,
        store: SubmissionStore,
        tasks: Tasks,
        clock_ms: Callable[[], int],
        jitter: Callable[[int], int] = secrets.randbelow,
    ) -> None:
        self._server_name = server_name
        self._listings = listings
        self._client = client
        self.store = store
        self._tasks = tasks
        self._clock_ms = clock_ms
        self._jitter = jitter
        self._scheduled = False
        self._flushing = False
        self._again = False
        self._changed_rooms: set[str] = set()
        self._paused_until = 0

    # -- triggers -------------------------------------------------------------

    async def on_new_event(self, event: Any, state_events: Any) -> None:
        """Synapse's ``on_new_event``, called for every event.

        Synapse waits for these callbacks before it tells clients about the event, so
        this one only looks at the event's type and leaves the rest to a task.
        """
        if event.type not in WATCHED_TYPES or event.get_state_key() != "":
            return
        self._changed_rooms.add(str(event.room_id))
        # One task for all rooms: task names end up in Synapse's metrics labels, so
        # they must not carry room IDs.
        self._tasks.later(CHANGES_TASK, 0, self._note_changes)

    async def _note_changes(self) -> None:
        while self._changed_rooms:
            room_id = self._changed_rooms.pop()
            try:
                if await self._listings.is_local_space(room_id):
                    await self.changed(room_id)
            except Exception:
                logger.exception("could not note a change of listing data")

    async def changed(self, space_id: str) -> None:
        """The listing data of a local community may have changed; also its dissolution."""
        await self.store.mark(space_id, self._clock_ms() + DEBOUNCE_MS)
        self.schedule()

    def schedule(self) -> None:
        """A flush after ``DEBOUNCE_MS``. If one is already waiting, another follows it:
        what is marked now is due only after the waiting one has run."""
        if self._scheduled:
            self._again = True
            return
        self._scheduled = True
        self._tasks.later(FLUSH_TASK, DEBOUNCE_MS, self._scheduled_flush)

    async def _scheduled_flush(self) -> None:
        self._scheduled = False
        await self.flush()

    # -- submitting -----------------------------------------------------------

    async def flush(self) -> None:
        """Submit what is due, at most ``MAX_PER_FLUSH``; one flush at a time."""
        if self._flushing:
            self._again = True
            return
        self._flushing = True
        try:
            sent = await self._flush_batch()
        finally:
            self._flushing = False
        if self._again or sent >= MAX_PER_FLUSH:
            self._again = False
            self.schedule()

    async def _flush_batch(self) -> int:
        if self._clock_ms() < self._paused_until:
            return 0
        sent = 0
        for row in await self.store.due(self._clock_ms(), MAX_PER_FLUSH):
            now = self._clock_ms()
            if now < self._paused_until or row.due_ts is None:
                break
            claim_ts = now + CLAIM_MS
            if not await self.store.claim(row.space_id, row.due_ts, claim_ts):
                continue
            try:
                await self._submit(row, claim_ts)
            except Exception:
                logger.exception("submitting a community to the directory failed")
                await self._failed(row, claim_ts)
            sent += 1
        return sent

    async def _submit(self, row: Submission, claim_ts: int) -> None:
        listed = await self._listings.listed(row.space_id)
        if not listed and not row.listed:
            await self.store.forget(row.space_id, claim_ts)
            return
        try:
            answer = await self._client.submit(self._server_name, row.space_id)
        except DirectoryUnavailable:
            await self._failed(row, claim_ts)
            return
        now = self._clock_ms()
        next_ts = now + RESUBMIT_MS + self._jitter(RESUBMIT_JITTER_MS) if listed else None
        if answer.status == 202:
            await self.store.answered(
                row.space_id, claim_ts, listed=listed, answered_ts=now, next_ts=next_ts, reason=None
            )
        elif answer.status == 403 and answer.errcode == USIR_DIRECTORY_REJECTED:
            reason = answer.body.get("reason")
            if not isinstance(reason, str) or not 1 <= len(reason) <= MAX_REASON:
                reason = "unknown"
            logger.info("the directory refused a community: %s", reason)
            await self.store.answered(
                row.space_id,
                claim_ts,
                listed=listed,
                answered_ts=now,
                next_ts=next_ts,
                reason=reason,
            )
        elif answer.status == 429:
            pause_ms = clamp_retry_ms(
                answer.retry_after_ms, default_ms=PAUSE_DEFAULT_MS, max_ms=PAUSE_MAX_MS
            )
            self._paused_until = now + pause_ms
            logger.info("the directory asked to wait %d ms before submitting again", pause_ms)
            await self.store.retry(
                row.space_id, claim_ts, due_ts=now + pause_ms, failures=row.failures
            )
        else:
            logger.warning(
                "the directory answered a submission with %d %s",
                answer.status,
                answer.errcode or "",
            )
            await self._failed(row, claim_ts)

    async def _failed(self, row: Submission, claim_ts: int) -> None:
        failures = row.failures + 1
        delay_ms = min(BACKOFF_MIN_MS * 2 ** min(failures - 1, 20), BACKOFF_MAX_MS)
        delay_ms += self._jitter(delay_ms // 10 + 1)
        await self.store.retry(
            row.space_id, claim_ts, due_ts=self._clock_ms() + delay_ms, failures=failures
        )
