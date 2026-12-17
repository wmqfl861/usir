-- SPDX-License-Identifier: AGPL-3.0-only
--
-- What operators did through the admin API (contracts/http/directory.yaml):
-- the governance backend's session as its assertion names it (an opaque ID,
-- never an account), the action and what it was done to. Notes stay with the
-- community or the report.
CREATE TABLE admin_actions (
    id bigserial PRIMARY KEY,
    ts bigint NOT NULL,
    session_id text NOT NULL,
    action text NOT NULL,
    target text NOT NULL
);

CREATE INDEX admin_actions_ts ON admin_actions (ts DESC, id DESC);

-- Resolved reports leave the queue some time after they were resolved.
CREATE INDEX reports_resolved ON reports (state_ts) WHERE state = 'resolved';
