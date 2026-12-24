-- SPDX-License-Identifier: AGPL-3.0-only
-- The applications to a community that gave an answer, for as long as it is there: once an
-- application is over the server erases the answer (community/knocks.py) and the row.
CREATE TABLE usir_community_answers (
    event_id TEXT NOT NULL PRIMARY KEY,
    space_id TEXT NOT NULL,
    user_id TEXT NOT NULL
);
CREATE INDEX usir_community_answers_space ON usir_community_answers (space_id);
