-- SPDX-License-Identifier: AGPL-3.0-only
-- When somebody last ended every login to the back end (admin.py): a login link made at or
-- before that time starts no session any more. One row, 0 until it happens.
CREATE TABLE usir_auth_admin_links (
    void_until_ts BIGINT NOT NULL
);
INSERT INTO usir_auth_admin_links (void_until_ts) VALUES (0);
-- The fingerprint of the key that a session's link was made with: the session ends when the
-- key is replaced. The sessions of before do not say which it was, so they end now.
DELETE FROM usir_auth_admin_sessions;
ALTER TABLE usir_auth_admin_sessions ADD COLUMN link_key TEXT NOT NULL DEFAULT '';
