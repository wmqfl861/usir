-- SPDX-License-Identifier: AGPL-3.0-only
-- The operator's announcements (admin-governance.yaml, announcements), published in
-- server_info. id: 16 random bytes as unpadded base64url, made up by the server.
-- ts: when it was published or last changed; the list is newest first. title and
-- lang may be empty (NULL); body is the text the apps show.
CREATE TABLE usir_governance_announcements (
    id TEXT NOT NULL PRIMARY KEY,
    ts BIGINT NOT NULL,
    title TEXT,
    body TEXT NOT NULL,
    lang TEXT
);
