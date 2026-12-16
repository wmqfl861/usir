-- SPDX-License-Identifier: AGPL-3.0-only
-- What this server has to tell the directory about its communities (POST /v1/submit).
-- A row exists from the first change of a community's listing data until there is
-- nothing left to tell: the community is not listed and the directory was last told
-- about it as not listed (or never told).
-- listed: the community was listed when the directory last answered (202 or 403).
-- due_ts: when to submit next, NULL when nothing is due. failures: failed attempts in
-- a row (unreachable, too slow, 5xx). answered_ts and rejected_reason: the last answer,
-- with the directory's reason when it refused the community.
CREATE TABLE usir_directory_submissions (
    space_id TEXT NOT NULL PRIMARY KEY,
    listed BOOLEAN NOT NULL,
    due_ts BIGINT,
    failures INTEGER NOT NULL,
    answered_ts BIGINT,
    rejected_reason TEXT
);
CREATE INDEX usir_directory_submissions_due ON usir_directory_submissions (due_ts);
