-- SPDX-License-Identifier: AGPL-3.0-only
-- Hand-overs of this server's reports (public-governance.yaml, receiveReport and
-- fetchReport): one row per report and recipient, in the order of the submit answer
-- (ordinal). token_hash: the SHA-256 of the pickup token in hex, NULL once picked up
-- or expired. The token itself is never stored. expires_ts: the end of the token, 1
-- hour after the report. announced_ts: when the recipient took the announcement.
-- next_try_ts: when to announce it again, NULL when not to. attempts: announcements
-- that failed. picked_up_ts: when the recipient fetched the details.
CREATE TABLE usir_governance_handovers (
    report_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    kind TEXT NOT NULL,
    server_name TEXT NOT NULL,
    token_hash TEXT,
    created_ts BIGINT NOT NULL,
    expires_ts BIGINT NOT NULL,
    announced_ts BIGINT,
    attempts INTEGER NOT NULL,
    next_try_ts BIGINT,
    picked_up_ts BIGINT,
    PRIMARY KEY (report_id, kind)
);
CREATE UNIQUE INDEX usir_governance_handovers_token ON usir_governance_handovers (token_hash);
CREATE INDEX usir_governance_handovers_due ON usir_governance_handovers (next_try_ts);
-- A report another server handed over is kept once.
CREATE UNIQUE INDEX usir_governance_reports_source ON usir_governance_reports (from_server, source_report_id);
