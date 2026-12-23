-- SPDX-License-Identifier: AGPL-3.0-only
-- forgotten: the report was resolved for the retention period (reports.py), so its
-- content, reporter and comment are gone, and of a private chat's report the room and
-- the numbers of its events as well: the members of the room tell who reported. Reports
-- from before this column kept those, so the next round takes every one of them again.
ALTER TABLE usir_governance_reports ADD COLUMN forgotten BOOLEAN NOT NULL DEFAULT FALSE;
