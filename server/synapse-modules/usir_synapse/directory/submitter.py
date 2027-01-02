# SPDX-License-Identifier: AGPL-3.0-only
"""Telling the directory that a community's listing data changed (C6).

The directory only uses what it pulls (``listing``), so a submission (``POST
/v1/submit``) names just this server and the space, and shows that it is this server's
(``asks``). Submitted are:

- a change of the card's state in a local community, or of whether the operator is
  closing it (``on_new_event``), and the dissolution of one (the
  ``community_dissolved`` notification), after ``DEBOUNCE_MS``, so that a burst of
  changes makes one submission;
- every listed community once a day, as the contract asks, so that one the directory
  delisted while this server was unreachable comes back;
- a community whose owner asks what became of the listing, when the last answer is no
  longer fresh (``renew``): the directory does not call when its operators remove a
  community or take that back.

A community that is not listed is never named to the directory, unless the directory
was last told that it was listed, or may have been: no answer does not mean that it heard
nothing. Then it hears again, until it has pulled, got 404 and delisted it.

What the directory answers is kept, for the community's owner and the operators
(``answers``). When it could not get the listing from this server, or has yet to try,
this server submits again sooner than the next day: after as long as it has lasted, so
that a server that is reachable again shows it, at the latest an hour later.

What is due lives in ``usir_directory_submissions`` and survives restarts. Besides the
delayed flush after a change, a periodic flush (every ``SUBMIT_TICK_MS``, in the
process that runs background tasks) catches up. Each row is claimed before it is
submitted, so two processes never submit the same community at once, and a change
that arrives during a submission is submitted again afterwards.
"""

from __future__ import annotations

import logging
import re
import secrets
from collections.abc import Callable
from dataclasses import dataclass, replace
from typing import Any

from synapse.module_api import ModuleApi

from usir_synapse.common.error_codes import USIR_DIRECTORY_REJECTED
from usir_synapse.common.tasks import Tasks
from usir_synapse.directory.asks import Asks
from usir_synapse.directory.client import DirectoryClient, DirectoryUnavailable, clamp_retry_ms
from usir_synapse.directory.listing import (
    AVATAR,
    DISSOLVED,
    FROZEN,
    LISTING,
    NAME,
    SETTINGS,
    TOPIC,
    Listings,
)
from usir_synapse.directory.removal import REMOVED, from_store, removal_in, to_store

logger = logging.getLogger(__name__)

MINUTE_MS = 60_000
HOUR_MS = 60 * MINUTE_MS
DAY_MS = 24 * HOUR_MS

#: State events whose change can change the card or whether it is listed.
WATCHED_TYPES = frozenset({NAME, TOPIC, AVATAR, LISTING, SETTINGS, DISSOLVED, FROZEN})
DEBOUNCE_MS = 5_000
SUBMIT_TICK_MS = MINUTE_MS
FLUSH_TASK = "directory_submit"
CHANGES_TASK = "directory_changes"
#: Submissions per flush; a full batch schedules the next flush.
MAX_PER_FLUSH = 20
RESUBMIT_MS = DAY_MS
RESUBMIT_JITTER_MS = HOUR_MS
#: An answer older than this is renewed for the owner who asks for it.
FRESH_MS = 10 * MINUTE_MS
#: A claimed row becomes due again after this if its process died while submitting.
CLAIM_MS = 5 * MINUTE_MS
BACKOFF_MIN_MS = MINUTE_MS
BACKOFF_MAX_MS = 6 * HOUR_MS
#: The longest wait while the directory cannot get the listing. It tries the communities
#: it lists as often itself (``outage_retry_ms`` in server/directory/config/example.toml).
UNREACHABLE_MAX_MS = HOUR_MS
#: A community that is no longer listed need not be told to a directory that cannot reach
#: this server for longer than this: after 7 days it does not list it any more.
GIVE_UP_MS = 8 * DAY_MS
#: After 429, every submission waits for the directory's retry_after_ms, within these.
PAUSE_DEFAULT_MS = MINUTE_MS
PAUSE_MAX_MS = HOUR_MS
#: ``DirectoryRefusal`` in contracts/http/client-governance.yaml.
_REASON_RE = re.compile(r"[a-z][a-z0-9_]{0,63}")

#: What an answer comes to (``answer`` in the table).
TAKEN = "taken"
UNREACHABLE = "unreachable"
REFUSED = "refused"


@dataclass(frozen=True)
class Submission:
    space_id: str
    listed: bool
    due_ts: int | None
    failures: int
    answered_ts: int | None
    rejected_reason: str | None
    answer: str | None
    since_ts: int | None
    changed_ts: int | None
    #: ``Removal`` of directory.yaml, with ``rejected_reason`` "removed".
    removal: dict[str, Any] | None


_COLUMNS = (
    "space_id, listed, due_ts, failures, answered_ts, rejected_reason, answer, since_ts,"
    " changed_ts, removal"
)
#: The directory has not got the community, or has not answered about its last change.
_PROBLEMS = (
    f"(changed_ts IS NULL AND answer IN ('{UNREACHABLE}', '{REFUSED}'))"
    " OR (changed_ts IS NOT NULL AND failures > 0)"
)


def _row(values: tuple[Any, ...]) -> Submission:
    space_id, listed, due_ts, failures, answered_ts = values[:5]
    reason, answer, since_ts, changed_ts, removal = values[5:]
    return Submission(
        str(space_id),
        bool(listed),
        _int(due_ts),
        int(failures),
        _int(answered_ts),
        _str(reason),
        _str(answer),
        _int(since_ts),
        _int(changed_ts),
        from_store(_str(removal)),
    )


def _get_txn(t: Any, space_id: str) -> Submission | None:
    t.execute(
        f"SELECT {_COLUMNS} FROM usir_directory_submissions WHERE space_id = ?",  # noqa: S608
        (space_id,),
    )
    row = t.fetchone()
    return None if row is None else _row(row)


def _int(value: Any) -> int | None:
    return None if value is None else int(value)


def _str(value: Any) -> str | None:
    return None if value is None else str(value)


class SubmissionStore:
    """``usir_directory_submissions``. Updates after a claim name the claim's due time,
    so that they leave a row alone that a newer change marked in the meantime."""

    def __init__(self, api: ModuleApi) -> None:
        self._api = api

    async def mark(self, space_id: str, changed_ts: int, due_ts: int) -> None:
        """A change: due at ``due_ts`` at the latest."""

        def txn(t: Any) -> None:
            t.execute(
                "INSERT INTO usir_directory_submissions"
                " (space_id, listed, due_ts, failures, changed_ts) VALUES (?, ?, ?, 0, ?)"
                " ON CONFLICT (space_id) DO UPDATE SET due_ts = CASE"
                " WHEN usir_directory_submissions.due_ts IS NOT NULL"
                " AND usir_directory_submissions.due_ts <= excluded.due_ts"
                " THEN usir_directory_submissions.due_ts ELSE excluded.due_ts END,"
                " changed_ts ="
                " COALESCE(usir_directory_submissions.changed_ts, excluded.changed_ts)",
                (space_id, False, due_ts, changed_ts),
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
        return await self._api.run_db_interaction("usir_directory_get", _get_txn, space_id)

    async def page(self, after: str, limit: int, *, problems: bool) -> list[Submission]:
        """In the order of the space IDs, those after ``after``."""
        only = f" AND ({_PROBLEMS})" if problems else ""

        def txn(t: Any) -> list[Submission]:
            t.execute(
                f"SELECT {_COLUMNS} FROM usir_directory_submissions"  # noqa: S608
                f" WHERE space_id > ?{only} ORDER BY space_id LIMIT ?",
                (after, limit),
            )
            return [_row(r) for r in t.fetchall()]

        return await self._api.run_db_interaction("usir_directory_page", txn)

    async def claim(self, space_id: str, due_ts: int, until_ts: int) -> Submission | None:
        """Take a due row, as it is now but for ``due_ts``, when it was due: it may have
        waited for others since it was read, and its community have changed. None if another
        process took it meanwhile."""

        def txn(t: Any) -> Submission | None:
            t.execute(
                "UPDATE usir_directory_submissions SET due_ts = ?"
                " WHERE space_id = ? AND due_ts = ?",
                (until_ts, space_id, due_ts),
            )
            row = _get_txn(t, space_id) if t.rowcount == 1 else None
            return None if row is None else replace(row, due_ts=due_ts)

        return await self._api.run_db_interaction("usir_directory_claim", txn)

    async def told(self, space_id: str) -> None:
        """The directory is about to hear of a listed community for the first time."""

        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_directory_submissions SET listed = ? WHERE space_id = ?",
                (True, space_id),
            )

        await self._api.run_db_interaction("usir_directory_told", txn)

    async def answered(
        self,
        space_id: str,
        claim_ts: int,
        *,
        answer: str,
        reason: str | None = None,
        removal: dict[str, Any] | None = None,
        answered_ts: int,
        next_ts: int,
    ) -> None:
        """The directory answered about a community that it was told is listed."""

        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_directory_submissions SET listed = ?, failures = 0, answered_ts = ?,"
                " since_ts = CASE WHEN answer = ? AND COALESCE(rejected_reason, '') = ?"
                " THEN since_ts ELSE ? END, answer = ?, rejected_reason = ?, removal = ?,"
                " changed_ts = CASE WHEN due_ts = ? THEN NULL ELSE changed_ts END,"
                " due_ts = CASE WHEN due_ts = ? THEN ? ELSE due_ts END"
                " WHERE space_id = ?",
                (
                    True,
                    answered_ts,
                    answer,
                    reason or "",
                    answered_ts,
                    answer,
                    reason,
                    to_store(removal),
                    claim_ts,
                    claim_ts,
                    next_ts,
                    space_id,
                ),
            )

        await self._api.run_db_interaction("usir_directory_answered", txn)

    async def delisted(self, space_id: str, claim_ts: int, answered_ts: int) -> None:
        """The directory knows that the community is not listed: it needs no row, unless
        something changed meanwhile."""

        def txn(t: Any) -> None:
            t.execute(
                "DELETE FROM usir_directory_submissions WHERE space_id = ? AND due_ts = ?",
                (space_id, claim_ts),
            )
            if t.rowcount == 0:
                t.execute(
                    "UPDATE usir_directory_submissions SET listed = ?, failures = 0,"
                    " answered_ts = ?, answer = NULL, rejected_reason = NULL, removal = NULL,"
                    " since_ts = NULL WHERE space_id = ?",
                    (False, answered_ts, space_id),
                )

        await self._api.run_db_interaction("usir_directory_delisted", txn)

    async def later(self, space_id: str, claim_ts: int, *, answered_ts: int, next_ts: int) -> None:
        """The directory was told and has yet to pull: what it said before stands."""

        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_directory_submissions SET listed = ?, failures = 0, answered_ts = ?,"
                " due_ts = CASE WHEN due_ts = ? THEN ? ELSE due_ts END WHERE space_id = ?",
                (True, answered_ts, claim_ts, next_ts, space_id),
            )

        await self._api.run_db_interaction("usir_directory_later", txn)

    async def retry(self, space_id: str, claim_ts: int, *, due_ts: int, failures: int) -> None:
        def txn(t: Any) -> None:
            t.execute(
                "UPDATE usir_directory_submissions SET failures = ?,"
                " due_ts = CASE WHEN due_ts = ? THEN ? ELSE due_ts END"
                " WHERE space_id = ?",
                (failures, claim_ts, due_ts, space_id),
            )

        await self._api.run_db_interaction("usir_directory_retry", txn)

    async def hurry(self, space_id: str, *, due_ts: int, after_ts: int) -> bool:
        """What is due after ``after_ts`` is due at ``due_ts``; whether that was so."""

        def txn(t: Any) -> bool:
            t.execute(
                "UPDATE usir_directory_submissions SET due_ts = ?"
                " WHERE space_id = ? AND due_ts > ?",
                (due_ts, space_id, after_ts),
            )
            return bool(t.rowcount == 1)

        return await self._api.run_db_interaction("usir_directory_hurry", txn)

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
        asks: Asks,
        store: SubmissionStore,
        tasks: Tasks,
        clock_ms: Callable[[], int],
        jitter: Callable[[int], int] = secrets.randbelow,
    ) -> None:
        self._server_name = server_name
        self._listings = listings
        self._client = client
        self._asks = asks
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
        now = self._clock_ms()
        await self.store.mark(space_id, now, now + DEBOUNCE_MS)
        self.schedule()

    async def renew(self, row: Submission) -> None:
        """Somebody wants to know: an answer that is not fresh any more is asked for again
        now, instead of with the next day's submission. What waits or is being tried again
        already goes on as it does."""
        now = self._clock_ms()
        if row.answered_ts is None or now - row.answered_ts < FRESH_MS:
            return
        if row.changed_ts is not None or row.failures > 0:
            return
        # What is being submitted right now is due again within CLAIM_MS.
        if await self.store.hurry(row.space_id, due_ts=now, after_ts=now + CLAIM_MS):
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
            claimed = await self.store.claim(row.space_id, row.due_ts, claim_ts)
            if claimed is None:
                continue
            try:
                await self._submit(claimed, claim_ts)
            except Exception:
                logger.exception("submitting a community to the directory failed")
                await self._failed(claimed, claim_ts)
            sent += 1
        return sent

    async def _submit(self, row: Submission, claim_ts: int) -> None:
        listed = await self._listings.listed(row.space_id)
        if not listed and not row.listed:
            await self.store.forget(row.space_id, claim_ts)
            return
        if not row.listed:
            await self.store.told(row.space_id)
        try:
            ask = await self._asks.of(row.space_id)
            answer = await self._client.submit(self._server_name, row.space_id, ask)
        except DirectoryUnavailable:
            await self._failed(row, claim_ts)
            return
        now = self._clock_ms()
        if answer.status == 202:
            await self._accepted(row, claim_ts, listed, answer.body.get("result"))
        elif answer.status == 403 and answer.errcode == USIR_DIRECTORY_REJECTED:
            await self._refused(row, claim_ts, listed, answer.body)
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

    async def _accepted(self, row: Submission, claim_ts: int, listed: bool, result: Any) -> None:
        """202, with the result of the pull (``Submitted`` in directory.yaml)."""
        now = self._clock_ms()
        if result == "taken" and listed:
            await self.store.answered(
                row.space_id, claim_ts, answer=TAKEN, answered_ts=now, next_ts=self._tomorrow(now)
            )
        elif result == "not_listed" and not listed:
            await self.store.delisted(row.space_id, claim_ts, now)
        elif result in ("unreachable", "not_listed"):
            # A listed community that is "not listed": the directory got through to
            # somebody else, whom this server's name leads to.
            since = row.since_ts if row.answer == UNREACHABLE and row.since_ts else now
            if not listed and now - since > GIVE_UP_MS:
                await self.store.delisted(row.space_id, claim_ts, now)
                return
            await self.store.answered(
                row.space_id,
                claim_ts,
                answer=UNREACHABLE,
                answered_ts=now,
                next_ts=now + self._wait(now - since, UNREACHABLE_MAX_MS),
            )
        elif row.changed_ts is None:
            await self.store.later(
                row.space_id, claim_ts, answered_ts=now, next_ts=self._tomorrow(now)
            )
        elif not listed and now - row.changed_ts > GIVE_UP_MS:
            await self.store.delisted(row.space_id, claim_ts, now)
        else:
            # Twice as long as after its last answer; but it may hear of the change only now,
            # or have had to begin again, because it was down.
            last_ts, waited_ms = row.answered_ts or 0, 0
            if row.failures == 0 and last_ts >= row.changed_ts:
                waited_ms = (row.due_ts or now) - last_ts
            wait_ms = self._wait(2 * waited_ms, RESUBMIT_MS)
            await self.store.later(row.space_id, claim_ts, answered_ts=now, next_ts=now + wait_ms)

    async def _refused(
        self, row: Submission, claim_ts: int, listed: bool, refusal: dict[str, Any]
    ) -> None:
        """403, with the reason of the refusal (``Rejected`` in directory.yaml)."""
        now = self._clock_ms()
        reason = refusal.get("reason")
        if not isinstance(reason, str) or not _REASON_RE.fullmatch(reason):
            reason = None
        logger.info("the directory refused a community: %s", reason or "without a reason")
        if not listed:
            await self.store.delisted(row.space_id, claim_ts, now)
            return
        removal = removal_in(refusal)
        if removal is None and reason == REMOVED:
            # The directory could not see this time whose submission it was: it still is
            # the removal that it told of before.
            removal = row.removal
        await self.store.answered(
            row.space_id,
            claim_ts,
            answer=REFUSED,
            reason=reason,
            removal=removal,
            answered_ts=now,
            next_ts=self._tomorrow(now),
        )

    def _tomorrow(self, now_ms: int) -> int:
        return now_ms + RESUBMIT_MS + self._jitter(RESUBMIT_JITTER_MS)

    def _wait(self, lasted_ms: int, longest_ms: int) -> int:
        """As long again as it has lasted, from ``BACKOFF_MIN_MS`` to ``longest_ms``."""
        wait_ms = min(max(lasted_ms, BACKOFF_MIN_MS), longest_ms)
        return wait_ms + self._jitter(wait_ms // 10 + 1)

    async def _failed(self, row: Submission, claim_ts: int) -> None:
        failures = row.failures + 1
        delay_ms = min(BACKOFF_MIN_MS * 2 ** min(failures - 1, 20), BACKOFF_MAX_MS)
        delay_ms += self._jitter(delay_ms // 10 + 1)
        await self.store.retry(
            row.space_id, claim_ts, due_ts=self._clock_ms() + delay_ms, failures=failures
        )
