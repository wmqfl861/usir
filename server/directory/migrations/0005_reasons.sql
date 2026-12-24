-- SPDX-License-Identifier: AGPL-3.0-only
--
-- What a report was made for, beside its details, so that the queue can be searched and
-- counted by it without opening every report.
ALTER TABLE reports ADD COLUMN reason text GENERATED ALWAYS AS (report ->> 'reason') STORED;
