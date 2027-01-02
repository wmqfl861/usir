-- SPDX-License-Identifier: AGPL-3.0-only
-- looks: what the community and the people in a report looked like when it came in, and the
-- people when they sent the messages (people.py, ``People.then``), as JSON. NULL when this
-- server knew nothing to keep, for reports from before this column, and once the content of
-- the report is deleted.
ALTER TABLE usir_governance_reports ADD COLUMN looks TEXT;
