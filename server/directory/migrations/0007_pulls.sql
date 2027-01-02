-- SPDX-License-Identifier: AGPL-3.0-only
--
-- Pulls of one community can overtake each other. So each takes a number when it is asked
-- for. An entry keeps the number of the latest one, and of the one whose answer it shows:
-- what a pull with a lower number brings is older than that and changes nothing.
CREATE SEQUENCE pull_numbers;
ALTER TABLE entries ADD COLUMN latest_pull bigint NOT NULL DEFAULT 0;
ALTER TABLE entries ADD COLUMN shown_pull bigint NOT NULL DEFAULT 0;
