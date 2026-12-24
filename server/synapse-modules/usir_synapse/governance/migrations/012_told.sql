-- SPDX-License-Identifier: AGPL-3.0-only
-- What the owner of a suspended account reads in the app about why (``Told`` in
-- admin-governance.yaml): the rule that the account broke, as one of the reasons of a
-- report, and the operator's words. Either may be missing. The note next to them is for the
-- operators alone.
ALTER TABLE usir_governance_accounts ADD COLUMN told_reason TEXT;
ALTER TABLE usir_governance_accounts ADD COLUMN told_message TEXT;
