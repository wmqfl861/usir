-- SPDX-License-Identifier: AGPL-3.0-only
--
-- install.sh --restore runs this on the restored database, before Synapse
-- starts on it.
--
-- A device keeps the token of its last sync. A token from after the backup is
-- ahead of the restored streams, and Synapse takes such a token for their end
-- (EventSources.bound_future_token): what others sent since the restore would
-- be skipped, and to-device messages, the room keys among them, deleted without
-- having been delivered. So every stream that a token has a position in goes on
-- above any position handed out before: Synapse takes a stream's position from
-- its sequence when it starts (MultiWriterIdGenerator._load_current_ids).
--
-- 100 million is more than a server uses up between a backup and its restore,
-- and the narrowest of the columns (32 bits, thread_subscriptions.stream_id)
-- has room for twenty restores. A stream that the backup's version of Synapse
-- did not have yet is in no token either. tests/deploy/test_deploy_files.py
-- compares the list with Synapse's code.
SELECT setval(name, nextval(name) + 100000000)
FROM (
  SELECT to_regclass(stream) AS name
  FROM unnest(ARRAY[
    'events_stream_seq',
    'presence_stream_sequence',
    'receipts_sequence',
    'account_data_sequence',
    'push_rules_stream_sequence',
    'device_inbox_sequence',
    'device_lists_sequence',
    'un_partial_stated_room_stream_sequence',
    'thread_subscriptions_sequence',
    'sticky_events_sequence',
    'quarantined_media_id_seq',
    'profile_updates_sequence'
  ]) AS stream
) AS streams
WHERE name IS NOT NULL;

-- What this server keeps of the devices of other servers' users is from the time of the
-- backup as well, and Synapse takes it for current: whoever got a new phone since then was
-- reported before the restore and is not again, so nothing that is encrypted for them here
-- could be read on it. Synapse asks for the lists in this table anew: when somebody wants to
-- write to one of them, and for the rest one by one from half a minute after its start.
INSERT INTO device_lists_remote_resync (user_id, added_ts)
SELECT user_id, (extract(epoch FROM now()) * 1000)::bigint
FROM device_lists_remote_extremeties
ON CONFLICT DO NOTHING;

-- What happened since the backup in the communities of this server, the other servers in
-- them still have: who came, who was banned, which channels there are. Before it takes
-- anybody for a stranger, this server asks them about each community that is marked here
-- (usir_synapse/community/recovery.py). The mark is the place in the stream of events, as
-- moved ahead above: what is stored from now on lies behind it.
UPDATE usir_community_spaces SET pending_since = -(SELECT last_value FROM events_stream_seq);

-- What an operator set for a later day, and could take back until then, may have been taken
-- back since the backup: nobody here knows that any more. If that day is over by now, it
-- would happen as soon as Synapse has started, and what it deletes is gone for good. So the
-- days count anew from now on, and the operator can take it back once more (README.md):
-- - a community that is being closed, which is dissolved then
--   (usir_synapse/governance/communities.py);
-- - a shorter time for which something is kept (LOWER_WAIT_DAYS in
--   usir_synapse/common/tunables.py), unless that had taken effect by the last event in the
--   backup.
-- A backup of an older version of the module has neither.
DO $$
DECLARE
  now_ms CONSTANT bigint := extract(epoch FROM now()) * 1000;
BEGIN
  IF to_regclass('usir_governance_closures') IS NOT NULL THEN
    UPDATE usir_governance_closures SET dissolves_ts = now_ms + dissolves_ts - closed_ts
    WHERE state = 'closing';
  END IF;
  IF EXISTS (
    SELECT FROM pg_attribute
    WHERE attrelid = to_regclass('usir_common_tunables') AND attname = 'before_until_ts'
  ) THEN
    UPDATE usir_common_tunables SET before_until_ts = now_ms + 7 * 86400000
    WHERE before_until_ts > (SELECT received_ts FROM events ORDER BY stream_ordering DESC LIMIT 1);
  END IF;
END
$$;

-- What the operator was told about the disk, the certificates and the backups
-- (usir_synapse/governance/condition.py) was about the machine that the backup is from. This
-- one begins anew, also with the days that it has for a first backup of its own.
DO $$
BEGIN
  IF to_regclass('usir_governance_meta') IS NOT NULL THEN
    DELETE FROM usir_governance_meta WHERE name = 'condition';
  END IF;
END
$$;

-- Rooms of other servers that its users came into since the backup, and private chats that
-- they began, are unknown here, and Synapse drops what comes for them. When something comes,
-- this server asks for them (usir_synapse/common/lost_rooms.py). It needs to know since when
-- it knows nothing, the last event it has, and until when. The table is one of its own, as
-- its migrations create it; a backup from before that does not have it.
CREATE TABLE IF NOT EXISTS usir_common_restores (
    backup_ts BIGINT NOT NULL,
    restored_ts BIGINT NOT NULL
);
INSERT INTO usir_common_restores (backup_ts, restored_ts)
SELECT received_ts, (extract(epoch FROM now()) * 1000)::bigint
FROM events WHERE received_ts IS NOT NULL
ORDER BY stream_ordering DESC LIMIT 1;
