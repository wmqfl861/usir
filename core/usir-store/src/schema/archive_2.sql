-- SPDX-License-Identifier: AGPL-3.0-only
-- Version 2 of the archive's own tables: two more ways to a message.

-- By its event, where that is not its ID: a message that this account sent
-- had its ID before the server gave it the one of the event.
CREATE INDEX archive_message_event ON archive_message (conversation, event_id)
    WHERE event_id <> id;

-- By the stamp of its sender's phone, which this phone notes in the content
-- (usir_types::archive::Marks).
CREATE INDEX archive_message_stamp
    ON archive_message (conversation, json_extract(content, '$."org.usir.local".stamp'))
    WHERE json_extract(content, '$."org.usir.local".stamp') IS NOT NULL;
