-- SPDX-License-Identifier: AGPL-3.0-only
--
-- The report queue: reports of communities the directory knows, fetched back
-- from the servers that announced them (contracts/http/directory.yaml, report).
-- The details are the reporting server's copy without session keys; they never
-- name the reporter. Their evidence names the senders of the reported events,
-- the only accounts the directory keeps.
--   open      waiting for an operator
--   resolved  handled
CREATE TABLE reports (
    id text PRIMARY KEY,
    from_server text NOT NULL,
    source_report_id text NOT NULL,
    server_name text NOT NULL,
    space_id text NOT NULL,
    report jsonb NOT NULL,
    received_ts bigint NOT NULL,
    state text NOT NULL DEFAULT 'open',
    state_ts bigint NOT NULL,
    note text,
    CONSTRAINT reports_source UNIQUE (from_server, source_report_id),
    CONSTRAINT reports_state CHECK (state IN ('open', 'resolved'))
);

CREATE INDEX reports_queue ON reports (state, received_ts DESC, id);
CREATE INDEX reports_community ON reports (server_name, space_id);
