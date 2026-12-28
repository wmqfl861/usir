-- SPDX-License-Identifier: AGPL-3.0-only
-- What the owner of a community that an operator closes reads in the app about why (``Told``
-- in admin-governance.yaml), as in 012_told.sql for the owner of a suspended account. The
-- note is for the operators alone.
ALTER TABLE usir_governance_closures ADD COLUMN told_reason TEXT;
ALTER TABLE usir_governance_closures ADD COLUMN told_message TEXT;
