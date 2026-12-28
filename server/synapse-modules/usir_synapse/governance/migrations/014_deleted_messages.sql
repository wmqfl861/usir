-- SPDX-License-Identifier: AGPL-3.0-only
-- Messages that an operator deleted from a channel of this server's communities
-- (admin-governance.yaml, deleteReportedMessages), once Synapse has done so. sender: who
-- wrote it, and who alone may ask why (told_*, ``Told`` in admin-governance.yaml). The note
-- is for the operators. No content: that went with the message.
CREATE TABLE usir_governance_deleted_messages (
    event_id TEXT NOT NULL PRIMARY KEY,
    room_id TEXT NOT NULL,
    sender TEXT NOT NULL,
    deleted_ts BIGINT NOT NULL,
    note TEXT,
    told_reason TEXT,
    told_message TEXT
);
