-- SPDX-License-Identifier: AGPL-3.0-only
-- From when to when this server knows nothing, for each time it went back to a backup
-- (usir_synapse.common.lost_rooms). server/deploy/postgres/after-restore.sql writes it, and
-- creates the table before this script does if the backup is older.
CREATE TABLE IF NOT EXISTS usir_common_restores (
    backup_ts BIGINT NOT NULL,
    restored_ts BIGINT NOT NULL
);
