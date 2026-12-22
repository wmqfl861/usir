-- SPDX-License-Identifier: AGPL-3.0-only
-- The service account takes a new device and token at every start and keeps the token
-- in memory only (usir_synapse.common.service), so no table holds one any more.
DROP TABLE usir_common_service_account;
