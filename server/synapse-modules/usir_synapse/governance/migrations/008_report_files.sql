-- SPDX-License-Identifier: AGPL-3.0-only
-- The files of reported messages that this server keeps until the content of the report
-- is deleted (kept.py). file_id: the name of the file in usir_reports, under Synapse's
-- media store. size: its length in bytes, counted against the tunable
-- governance.report_files_bytes of whoever the report came from.
CREATE TABLE usir_governance_report_files (
    report_id TEXT NOT NULL,
    server_name TEXT NOT NULL,
    media_id TEXT NOT NULL,
    file_id TEXT NOT NULL,
    size BIGINT NOT NULL,
    PRIMARY KEY (report_id, server_name, media_id)
);
CREATE UNIQUE INDEX usir_governance_report_files_id ON usir_governance_report_files (file_id);
CREATE INDEX usir_governance_report_files_media ON usir_governance_report_files (server_name, media_id);
CREATE INDEX usir_governance_reports_reporter ON usir_governance_reports (reporter);
