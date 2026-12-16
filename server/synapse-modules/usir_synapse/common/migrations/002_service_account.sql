-- SPDX-License-Identifier: AGPL-3.0-only
-- Access token of the service account's single device (usir_synapse.common.service).
-- The module calls the local Synapse admin API with it. Kept so that restarts do not
-- pile up tokens; replaced, and the old one revoked, when it stops working.
CREATE TABLE usir_common_service_account (
    user_id TEXT NOT NULL PRIMARY KEY,
    device_id TEXT NOT NULL,
    access_token TEXT NOT NULL,
    created_ts BIGINT NOT NULL
);
