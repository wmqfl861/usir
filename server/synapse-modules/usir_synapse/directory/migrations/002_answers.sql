-- SPDX-License-Identifier: AGPL-3.0-only
-- What the directory said about a community, for its owner and the operators (answers.py).
-- answer: what the last answer came to that says so: taken, unreachable (the directory
-- could not get the listing from this server) or refused, with the reason in
-- rejected_reason; NULL before the first. since_ts: when the first of the answers in a
-- row came that said the same.
-- changed_ts: the first change that the directory has not answered since, NULL when it
-- has answered about all of them.
-- listed, from 001: what the directory was last told, and still goes by when it could
-- not fetch that a community is no longer listed.
ALTER TABLE usir_directory_submissions ADD COLUMN answer TEXT;
ALTER TABLE usir_directory_submissions ADD COLUMN since_ts BIGINT;
ALTER TABLE usir_directory_submissions ADD COLUMN changed_ts BIGINT;
UPDATE usir_directory_submissions SET answer = 'refused', since_ts = answered_ts
    WHERE rejected_reason IS NOT NULL;
-- Of the other answers only the time was kept: these communities are submitted again at
-- once, as after a change that the directory has not answered.
UPDATE usir_directory_submissions
    SET changed_ts = COALESCE(answered_ts, due_ts), due_ts = COALESCE(answered_ts, due_ts)
    WHERE answer IS NULL AND due_ts IS NOT NULL;
