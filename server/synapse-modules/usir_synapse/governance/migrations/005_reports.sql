-- SPDX-License-Identifier: AGPL-3.0-only
-- Reports (admin-governance.yaml, reports): made by this server's users (origin local)
-- or handed over by other servers (origin inbound). reporter: local reports only, never
-- handed over. target: ReportTarget as JSON. listed: whether the community was listed
-- when the report was made, NULL when unknown. evidence: the check results
-- (EvidenceResult) as JSON, without content. recipients: where the report goes besides
-- this server, as JSON. content: what the checks revealed (event types and content,
-- direct messages), sealed with the evidence key, NULL when there is none or it was
-- deleted after the retention period. Session keys are never stored. outcome,
-- resolution_note and resolved_ts: the operator's resolution, NULL while open.
CREATE TABLE usir_governance_reports (
    report_id TEXT NOT NULL PRIMARY KEY,
    origin TEXT NOT NULL,
    from_server TEXT NOT NULL,
    source_report_id TEXT,
    reporter TEXT,
    created_ts BIGINT NOT NULL,
    received_ts BIGINT NOT NULL,
    target TEXT NOT NULL,
    reason TEXT NOT NULL,
    comment TEXT,
    listed BOOLEAN,
    evidence TEXT NOT NULL,
    recipients TEXT NOT NULL,
    content TEXT,
    evidence_viewed_ts BIGINT,
    outcome TEXT,
    resolution_note TEXT,
    resolved_ts BIGINT
);
CREATE INDEX usir_governance_reports_received ON usir_governance_reports (received_ts, report_id);
CREATE INDEX usir_governance_reports_resolved ON usir_governance_reports (resolved_ts);
