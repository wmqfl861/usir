-- SPDX-License-Identifier: AGPL-3.0-only
-- The picture of a profile goes once the profile shows another one, or none
-- (usir_synapse.media.expiry). Its checked_ts is when this server last looked at the
-- profile.
UPDATE usir_media_claims SET checked_ts = confirmed_ts
    WHERE category = 'profile' AND state = 'confirmed';
