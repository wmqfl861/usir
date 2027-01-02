# SPDX-License-Identifier: AGPL-3.0-only
"""What is missing in a room stays known when its old messages go.

A server that was away for an hour or more is not sent all that it missed. It writes down what it
lacks: the messages that one it has names as those before it. Once somebody pages back to there,
it asks the other servers for them (``common.missed_messages``).

When Synapse 1.167 deletes the old messages of a room, it makes that list anew, out of those that
it just deleted, and forgets what else was on it. So a server had forgotten every gap in a room by
the next round that found something old there. Nobody was asked for those messages any more, however
recent they were, and phones showed what was before and after them as if nothing was in between.

Here the list says afterwards what it said before, as long as the message stays that names what is
missing. What the purge deleted is not missing, and does not get on the list. The other servers
delete it as well, and were asked for it in vain when somebody reached the beginning of the room.

Not part of the module API: it writes to a table of Synapse, pinned together with Synapse 1.167.1
(requirements-dev.txt). ``tests/retention/test_gaps.py`` runs Synapse's own purge.
"""

from __future__ import annotations

from typing import Any

#: What this server lacks of a room, if a message names it that is at least as deep as this: a
#: purge deletes those that are less deep.
LACKING = """
    SELECT DISTINCT missing.event_id
    FROM event_backward_extremities AS missing
    INNER JOIN event_edges AS edge ON edge.prev_event_id = missing.event_id
    INNER JOIN events AS newer ON newer.event_id = edge.event_id
    WHERE missing.room_id = ? AND newer.room_id = missing.room_id AND NOT newer.outlier
        AND newer.topological_ordering >= ?
"""


def install(api: Any) -> None:
    hs = getattr(api, "_hs", None)
    if hs is None:
        return  # a test double of ModuleApi
    store = hs.get_datastores().main
    purge = store._purge_history_txn

    def _purge_history_txn(txn: Any, room_id: str, token: Any, delete_local_events: bool) -> Any:
        txn.execute(LACKING, (room_id, token.topological))
        lacking = txn.fetchall()
        state_groups = purge(txn, room_id, token, delete_local_events)
        txn.execute("DELETE FROM event_backward_extremities WHERE room_id = ?", (room_id,))
        txn.execute_batch(
            "INSERT INTO event_backward_extremities (room_id, event_id) VALUES (?, ?)",
            [(room_id, event_id) for (event_id,) in lacking],
        )
        return state_groups

    store._purge_history_txn = _purge_history_txn
