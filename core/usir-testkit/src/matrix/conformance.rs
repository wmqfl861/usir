// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix conformance suite: [`FakeMatrix`](super::FakeMatrix) and the
//! real client in `usir-matrix` must behave the same. The real side runs it
//! against a local Synapse (`cargo test --workspace --features usir-matrix/devserver --test devserver`).
//!
//! Run it with [`matrix_conformance_tests!`](crate::matrix_conformance_tests)
//! and a [`MatrixHarness`]. Every case creates its own accounts, so cases
//! can run in parallel against one server. A new case is an `async fn` here
//! plus its name in the macro.
//!
//! The cases only look for the items they expect and never assume the exact
//! sequence of a sync: a real server sends more state events than the fake.
//!
//! The adversarial cases of the key recipient rules (WP3 acceptance item 5)
//! are [`community_creators_never_get_room_keys`] and
//! [`direct_chats_keep_third_accounts_out`]; the account that plays the
//! server's part there acts through the ordinary interface, which a
//! dishonest server can do on its own as well.
//!
//! The cases of secret storage change the account data through the harness
//! as a dishonest server could ([`MatrixHarness::put_account_data`]). Each
//! passphrase costs the real client a key derivation of seconds, so most
//! cases use recovery keys.
//!
//! The cases of resetting cross-signing need accounts that can pass the
//! second verification of C3 ([`MatrixHarness::new_reauth_account`],
//! [`MatrixHarness::reauth_credential`]); on the development server those
//! register with the Google stand-in, which the server limits per client
//! address, so only these cases use them.
//!
//! The cases of the key backup read its versions as the server shows them
//! ([`MatrixHarness::key_backup`]), and delete or add one as another client
//! of the account could ([`MatrixHarness::delete_key_backup`],
//! [`MatrixHarness::add_key_backup`]). The real client uploads room keys in
//! the background after a sync, so they wait for a version to hold the
//! room keys before another device reads it; the end of a key rotation waits
//! for the upload itself. A device that does not have a room key asks the
//! account's other devices for it, and those that sync afterwards could pass
//! it on: so once a device that restores from the backup exists, the devices
//! that hold the room keys sync no more.
//!
//! The cases of a key rotation and of a reset of cross-signing are in
//! [`rotation`], those of the keys in a backup file in [`backup_file`],
//! those of the rooms of a community in [`community`], those of the
//! registrations and the rules for push in [`push`], those of nudges in
//! [`nudges`], those of messages that are sent once more in [`sending`], those
//! of verifying a new device with an old one in [`verification`], those of a
//! key backup whose key only secret storage has in [`stored_backup_key`], and
//! those of a server that shows an identity from before a reset in
//! [`replaced_identity`]. The last ones and [`false_creations_are_found_out`]
//! need a server that answers what the test wants
//! ([`MatrixHarness::new_deceivable_account`]): the real client has one in
//! front of Synapse, which neither takes earlier public keys again nor lies
//! about a room.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use ed25519_dalek::{Signature, VerifyingKey};
use futures::{FutureExt, StreamExt, TryStreamExt};
use serde_json::{Map, Value, json};
use usir_types::crypto::{
    KeyDerivation, ReauthCredential, RecoveryKey, RecoveryKeyCheck, RecoveryNote, RecoveryOutcome, RecoveryPassphrase,
    RecoverySecret, RecoveryState,
};
use usir_types::error::codes::{
    INVALID_INPUT, M_BAD_STATE, M_FORBIDDEN, M_INVALID_PARAM, M_KEY_TOO_LARGE, M_NOT_FOUND, M_PROFILE_TOO_LARGE,
};
use usir_types::matrix::{
    CreateRoom, DeviceTarget, EventEncryption, KeyRule, KeyRuleAlert, Member, Membership, NEVER_ENCRYPTED_TYPES,
    PLAIN_TO_DEVICE_TYPES, RoomEvent, RoomProfile, SentMessage, StateEvent, SyncItem, TimelineGap, ToDeviceEvent,
    codes,
};
use usir_types::push::PushRuleKind;
use usir_types::{
    CryptoGateway, DeviceId, ErrorKind, EventId, MasterKey, MatrixGateway, MediaUri, PushRules, Pushers, RoomId,
    RoomKeyId, SecretBytes, Timestamp, UserId, UsirError,
};

mod asked_keys;
mod backup_file;
mod community;
mod deletion;
mod device_removal;
mod gaps;
mod ignoring;
mod members;
mod nudges;
mod push;
mod replaced_identity;
mod rotation;
mod sending;
mod stored_backup_key;
mod syncs;
mod verification;

pub use asked_keys::*;
pub use backup_file::*;
pub use community::*;
pub use deletion::*;
pub use device_removal::*;
pub use gaps::*;
pub use ignoring::*;
pub use members::*;
pub use nudges::*;
pub use push::*;
pub use replaced_identity::*;
pub use rotation::*;
pub use sending::*;
pub use stored_backup_key::*;
pub use syncs::*;
pub use verification::*;

/// One logged-in device of a test account.
pub struct TestAccount {
    /// The account.
    pub user_id: UserId,
    /// Its device as a [`MatrixGateway`].
    pub matrix: Arc<dyn MatrixGateway>,
    /// The same device as a [`CryptoGateway`].
    pub crypto: Arc<dyn CryptoGateway>,
    /// The same device as [`Pushers`].
    pub pushers: Arc<dyn Pushers>,
    /// The same device as [`PushRules`].
    pub push_rules: Arc<dyn PushRules>,
}

impl TestAccount {
    /// Wraps a logged-in client.
    pub fn new<C: MatrixGateway + CryptoGateway + Pushers + PushRules + 'static>(client: Arc<C>) -> Self {
        let user_id = client.session().expect("the test account is logged in").user_id;
        Self {
            user_id,
            matrix: client.clone(),
            crypto: client.clone(),
            pushers: client.clone(),
            push_rules: client,
        }
    }

    /// The device ID of the session.
    pub fn device_id(&self) -> DeviceId {
        self.matrix.session().expect("the test account is logged in").device_id
    }
}

/// A version of an account's key backup as the server shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyBackupVersion {
    /// The version, as the server names it.
    pub version: String,
    /// How many room keys it holds.
    pub count: u64,
}

/// What a conformance run needs from the implementation under test.
#[async_trait]
pub trait MatrixHarness: Send + Sync {
    /// A new account with a fresh random name, logged in on a new device,
    /// without cross-signing.
    async fn new_account(&self) -> TestAccount;

    /// Another device of the account of `account`, logged in with a new
    /// device ID and nothing on it yet.
    async fn new_device(&self, account: &TestAccount) -> TestAccount;

    /// The app of `account` ends in the middle of whatever it does, and
    /// starts again: another client on the same store with the saved
    /// session, which has not synced yet.
    async fn reopen(&self, account: TestAccount) -> TestAccount;

    /// [`Self::reopen`] for an app that has stored what its syncs brought.
    async fn restart(&self, account: TestAccount) -> TestAccount {
        let taken = account.matrix.taken(account.matrix.position()).await;
        taken.expect("the syncs are taken");
        self.reopen(account).await
    }

    /// The app of `account` ends as in [`Self::reopen`], and its stores are
    /// mended before it starts again
    /// ([`Devices::mend`](usir_types::matrix::Devices::mend)).
    async fn mend(&self, account: TestAccount) -> TestAccount;

    /// The global account data `event_type` of `account` as the server
    /// keeps it; `None` when there is none.
    async fn account_data(&self, account: &TestAccount, event_type: &str) -> Option<Value>;

    /// The server changes the global account data `event_type` of
    /// `account`, as a dishonest one could.
    async fn put_account_data(&self, account: &TestAccount, event_type: &str, content: Value);

    /// Another app of `account` switches the push rule of `kind` with the
    /// name `id` off (`PUT /pushrules/global/{kind}/{id}/enabled`); the
    /// account must have it.
    async fn switch_push_rule_off(&self, account: &TestAccount, kind: PushRuleKind, id: &str);

    /// Another app of `account` writes `text` as secret `name` under the
    /// secret storage key `key_id`, which `recovery` opens, next to the
    /// copies that the secret has under other keys.
    async fn write_secret(
        &self,
        account: &TestAccount,
        key_id: &str,
        recovery: &RecoverySecret,
        name: &str,
        text: &str,
    );

    /// Version `version` of the key backup of `account` as the server shows
    /// it (`GET /room_keys/version/{version}`), or the current version for
    /// `None`; `None` when there is no such version.
    async fn key_backup(&self, account: &TestAccount, version: Option<&str>) -> Option<KeyBackupVersion>;

    /// Version `version` of the key backup of `account` is deleted, as
    /// another client of the account could (`DELETE
    /// /room_keys/version/{version}`); it must exist.
    async fn delete_key_backup(&self, account: &TestAccount, version: &str);

    /// The server gets a new key backup version of `account` whose key no
    /// device holds (`POST /room_keys/version`), as a reset whose answer was
    /// lost leaves it; returns the version.
    async fn add_key_backup(&self, account: &TestAccount) -> String;

    /// The server shows version `version` of the key backup of `account`
    /// with another public key, as a dishonest one could.
    async fn swap_backup_key(&self, account: &TestAccount, version: &str);

    /// `sender` sends an unencrypted to-device message to every device of
    /// `receiver`, as an account without device keys does (the service
    /// account of a community's server).
    async fn send_plain_to_device(
        &self,
        sender: &TestAccount,
        receiver: &TestAccount,
        event_type: &str,
        content: Value,
    );

    /// The homeserver makes up a device under the account and the device ID
    /// of `claimed`, with keys that the account never signed, and `receiver`
    /// gets an encrypted to-device message from it.
    async fn forge_to_device(&self, claimed: &TestAccount, receiver: &TestAccount, event_type: &str, content: Value);

    /// The same for an `m.room.message` in the encrypted `room`: the made-up
    /// device gives its room key to `receiver`. Returns the ID of the event.
    async fn forge_message(
        &self,
        claimed: &TestAccount,
        receiver: &TestAccount,
        room: &RoomId,
        content: Value,
    ) -> EventId;

    /// The homeserver shows `event`, an encrypted message of `sender` in
    /// `room`, once more as another event, of which it returns the ID.
    async fn replay_message(&self, sender: &TestAccount, room: &RoomId, event: &EventId) -> EventId;

    /// The ID of the Megolm session that encrypted `event` in `room`, as the
    /// server's copy of it names the session; `account` can fetch it.
    async fn session_of(&self, account: &TestAccount, room: &RoomId, event: &EventId) -> String;

    /// Whether `key` opens the server's copy of `event` in `room`, tried as
    /// whoever reads a report does (C3 `MegolmMessageKey`); `account` can
    /// fetch it.
    async fn opens(&self, account: &TestAccount, room: &RoomId, event: &EventId, key: &SecretBytes) -> bool;

    /// A new account like [`Self::new_account`] that can also pass the
    /// second verification of C3 (`reauth/start`, `reauth/verify`). On the
    /// development server it registers with the Google stand-in of `fakes`.
    async fn new_reauth_account(&self) -> TestAccount;

    /// The credential of a second verification of `account`, an account of
    /// [`Self::new_reauth_account`], for the Matrix UIA session
    /// `uia_session` (purpose `matrix_uia`).
    async fn reauth_credential(&self, account: &TestAccount, uia_session: &str) -> ReauthCredential;

    /// A new account like [`Self::new_reauth_account`] whose server can lie
    /// to it, about its identity ([`Self::show_identity`]) or a room
    /// ([`Self::show_creation`]).
    async fn new_deceivable_account(&self) -> TestAccount;

    /// The cross-signing identity of `account`, which must have one, as the
    /// server shows it to the account's devices: its public keys, for
    /// [`Self::show_identity`].
    async fn shown_identity(&self, account: &TestAccount) -> Value;

    /// From now on the server shows `identity`, an earlier answer of
    /// [`Self::shown_identity`], to every device of `account`, one of
    /// [`Self::new_deceivable_account`], as a dishonest one could.
    async fn show_identity(&self, account: &TestAccount, identity: &Value);

    /// From now on the server says to `account`, one of
    /// [`Self::new_deceivable_account`] that is not in `room` yet, that
    /// `creator` created `room`.
    async fn show_creation(&self, account: &TestAccount, room: &RoomId, creator: &UserId);

    /// The clock of the devices moves on by `duration`.
    fn pass(&self, duration: Duration);

    /// The server deletes `room` with everyone in it and tells nobody, as it
    /// does with the channels of a dissolved community. `member` is in it.
    async fn delete_room(&self, member: &TestAccount, room: &RoomId);

    /// A gap that the server does not take.
    async fn refused_gap(&self) -> TimelineGap;

    /// How long one sync may wait for news.
    fn sync_timeout(&self) -> Duration {
        Duration::ZERO
    }

    /// How many syncs to try before a case gives up waiting for an item.
    fn max_syncs(&self) -> usize {
        10
    }

    /// Optional check that the server stores `event` only as ciphertext:
    /// `plaintext` appears nowhere in it. The real side fetches it from the
    /// server as `reader`.
    async fn check_room_event_encrypted(
        &self,
        _reader: &TestAccount,
        _room: &RoomId,
        _event: &EventId,
        _plaintext: &str,
    ) {
    }

    /// Optional check that the to-device messages waiting for `receiver` are
    /// only ciphertext: neither `event_type` nor `plaintext` appears in them.
    /// Called before the receiver syncs.
    async fn check_to_device_encrypted(&self, _receiver: &TestAccount, _event_type: &str, _plaintext: &str) {}

    /// Optional check that no to-device message from any of `senders` waits
    /// for `receiver`: room keys travel in to-device messages, so none went
    /// to it. Called after the senders sent and before the receiver syncs.
    async fn check_no_to_device_from(&self, _receiver: &TestAccount, _senders: &[&TestAccount]) {}
}

/// Turns every case of the Matrix conformance suite into a `#[test]`.
/// The argument is an expression that creates a [`MatrixHarness`].
#[macro_export]
macro_rules! matrix_conformance_tests {
    ($harness:expr) => {
        $crate::matrix_conformance_tests!(@cases $harness;
            login_gives_a_session,
            logged_in_devices_are_listed_until_they_log_out,
            another_device_is_logged_out_after_a_second_verification,
            other_devices_of_the_account_are_noticed,
            new_phones_of_the_peer_are_noticed,
            new_phones_from_before_a_rule_are_noticed,
            a_new_phone_asks_for_the_room_keys_it_missed,
            room_keys_go_only_to_those_they_were_for,
            waiting_syncs_can_be_given_up,
            what_was_not_stored_comes_again,
            unstored_changes_of_the_rooms_come_again,
            an_unstored_first_sync_comes_again,
            a_mended_device_goes_on,
            the_state_of_rooms_outlives_an_unstored_sync,
            syncs_can_be_given_out_once_more,
            cross_signing_is_set_up_once,
            devices_sign_with_their_own_keys,
            peers_see_the_master_key,
            an_account_whose_server_does_not_answer_is_unknown,
            encrypted_room_messages_both_ways,
            encrypted_to_device_messages_both_ways,
            to_device_to_unknown_devices_fails,
            to_device_messages_need_the_identitys_signature,
            only_listed_to_device_types_come_unencrypted,
            made_up_devices_are_told_from_real_ones,
            a_message_shown_again_has_the_same_room_key,
            a_device_knows_the_room_keys_it_has_made,
            strangers_are_known_by_their_device_key,
            new_members_are_known_from_their_first_message,
            own_messages_name_the_own_master_key,
            state_events_and_room_account_data,
            leaving_is_seen_by_members,
            the_end_of_an_invite_is_seen_by_the_invited,
            nobody_joins_a_room_that_everybody_left,
            leaving_and_a_new_invite_come_in_order,
            state_changes_left_out_of_the_timeline_come_as_state,
            a_state_that_is_there_already_makes_no_new_event,
            new_rooms_bring_their_state_without_the_members,
            a_room_joined_again_comes_as_it_is_now,
            messages_left_out_of_a_sync_can_be_fetched,
            the_whole_timeline_can_be_fetched,
            new_rooms_have_a_gap_back_to_their_beginning,
            gaps_keep_to_the_history_visibility,
            gaps_of_direct_chats_leave_third_accounts_out,
            two_gaps_can_be_taken_as_one,
            gaps_say_whether_they_go_to_the_beginning,
            refused_gaps_have_their_own_code,
            deleted_rooms_are_gone,
            deleted_messages_are_gone,
            who_may_delete_a_message,
            a_message_sent_again_is_the_same,
            a_message_can_relate_to_the_creation_of_its_room,
            a_device_knows_its_messages_again,
            nothing_goes_to_a_room_that_was_left,
            messages_need_a_key_rule,
            community_creators_never_get_room_keys,
            direct_chats_keep_third_accounts_out,
            direct_chats_need_the_registered_master_key,
            rooms_that_must_be_encrypted_never_send_in_the_clear,
            direct_chats_stay_direct_chats,
            unencrypted_rooms_send_nothing_once_encrypted,
            another_key_rule_starts_a_new_room_key,
            messages_the_server_could_read_are_refused,
            restricted_rooms_let_in_members_of_the_named_rooms,
            knocking_asks_to_join,
            knocks_are_seen_by_every_device_of_the_knocker,
            room_creators_are_known_before_joining,
            invites_and_knocks_come_with_some_of_the_state,
            kicks_and_bans,
            accounts_learn_of_their_own_bans,
            new_devices_learn_of_removals_and_bans,
            room_state_lists_every_state_event,
            devices_keep_the_state_events_of_their_rooms,
            everybody_reads_the_name_of_an_account,
            everybody_reads_the_picture_of_an_account,
            accounts_show_as_they_like_in_each_room,
            a_new_global_name_covers_the_ones_set_in_rooms,
            a_new_global_picture_covers_what_is_set_in_rooms,
            accounts_outside_a_room_set_nothing_there,
            profile_fields_are_public,
            profile_fields_have_limits,
            events_by_id,
            invites_hand_over_history_only_when_asked,
            history_invites_leave_out_older_messages,
            history_invites_page_back_through_gaps,
            members_who_joined_with_history_pass_it_on,
            history_invites_hand_over_messages_just_sent,
            history_invites_need_a_community_rule,
            history_invites_go_only_to_the_expected_identity,
            reported_messages_open_with_their_own_keys,
            reported_messages_need_a_session_known_from_there,
            private_keys_go_to_another_phone,
            private_keys_need_the_accounts_identity,
            backup_keys_need_the_current_key_backup,
            room_keys_go_to_the_key_backup_taken_last,
            room_keys_go_to_another_phone,
            the_room_keys_of_every_room_go_along,
            imported_room_keys_are_backed_up_but_not_handed_over,
            a_phone_has_its_keys_after_its_login,
            replaced_identities_do_not_come_back,
            backup_files_bring_no_other_identity,
            recovery_restores_cross_signing_on_a_new_device,
            recovery_keys_open_secret_storage,
            secret_storage_needs_the_app_parameters,
            a_recovery_secret_is_known_again,
            enabling_recovery_needs_the_private_keys,
            enabling_recovery_again_starts_over,
            changing_the_recovery_secret_moves_every_secret,
            interrupted_changes_can_be_run_again,
            key_backups_are_recovered,
            app_secrets_in_secret_storage,
            what_recovers_the_account_is_noted,
            recovery_refuses_keys_of_another_identity,
            the_master_key_comes_from_secret_storage,
            room_keys_come_back_from_the_key_backup,
            messages_open_once_their_key_has_come,
            key_backup_restores_need_the_current_key,
            restores_take_an_earlier_version_only_while_the_current_one_is_empty,
            restores_take_earlier_message_indexes,
            restored_room_keys_count_as_unseen,
            room_keys_come_back_with_the_stored_backup_key,
            stored_backup_keys_open_earlier_versions,
            the_last_of_several_stored_backup_keys_counts,
            new_key_backups_have_the_room_keys_first,
            new_key_backups_begin_new_sessions,
            stored_backup_keys_have_to_open,
            a_new_phone_gets_the_keys_from_the_old_one,
            different_emoji_give_nothing_away,
            verifications_can_be_ended_at_every_step,
            phones_that_cannot_give_the_keys_are_not_asked,
            requests_at_the_same_time_end_each_other,
            another_request_takes_the_place_of_the_first,
            a_phone_that_was_off_hears_of_the_request,
            a_request_does_not_wait_forever,
            a_pause_ends_a_verification,
            recovering_ends_a_verification,
            a_reset_ends_a_verification,
            an_app_that_stops_loses_its_verification,
            the_ids_of_rooms_prove_their_creation,
            false_creations_are_found_out,
            only_members_of_the_space_get_room_keys,
            history_goes_only_to_members_of_the_space,
            leaving_the_space_ends_the_room_keys,
            accounts_outside_the_community_are_reported,
            member_lists_can_be_completed,
            whole_member_lists_are_told,
            members_come_when_somebody_needs_them,
            a_whole_list_is_news,
            who_left_meanwhile_is_not_there,
            the_list_of_a_room_that_comes_as_new_again_does_too,
            new_devices_know_who_left_a_direct_chat,
            senders_in_a_gap_are_known_after_the_next_sync,
            state_events_say_what_they_replaced,
            cross_signing_resets_after_a_second_verification,
            first_cross_signing_keys_need_no_verification,
            outbound_room_keys_can_be_discarded,
            messages_go_by_the_new_identity_after_a_key_change,
            key_rotations_leave_only_what_is_new,
            prepared_rotations_change_nothing_in_use,
            paused_devices_hold_back_what_is_new,
            new_secrets_wait_for_the_reset_of_the_paused_device,
            key_rotations_can_be_given_up,
            unfinished_rotations_pass_their_key_backups_on,
            rotations_end_only_with_everything_new_in_place,
            rotations_end_only_once_this_devices_room_keys_are_backed_up,
            later_copies_replace_no_restored_room_keys,
            rotations_delete_only_restored_key_backups,
            transition_secrets_of_newer_apps_stay,
            an_old_default_key_put_back_gets_nothing_new,
            a_default_key_can_be_made_anew,
            push_registrations_belong_to_the_account,
            phones_that_change_hands_are_registered_once,
            push_ends_when_a_device_logs_out,
            push_rules_hold_for_the_whole_account,
            push_rules_that_are_switched_off_count_as_none,
            push_rules_need_a_name_of_the_app,
            push_rules_come_with_the_syncs,
            nudges_go_in_the_clear_into_direct_chats,
            nudges_go_nowhere_else,
            nudges_have_a_limit,
            ignore_lists_come_with_the_syncs,
            ignored_accounts_are_not_heard,
            invitations_of_ignored_accounts_do_not_show,
        );
    };
    (@cases $harness:expr; $($case:ident),* $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::block_on(async {
                    let harness = $harness;
                    $crate::matrix::conformance::$case(&harness).await;
                });
            }
        )*
    };
}

/// Syncs `account` until `find` picks an item, and returns it.
pub async fn sync_until<T>(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    what: &str,
    mut find: impl FnMut(&SyncItem) -> Option<T>,
) -> T {
    for _ in 0..harness.max_syncs() {
        let items = account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        if let Some(found) = items.iter().find_map(&mut find) {
            return found;
        }
    }
    panic!(
        "{} did not see {what} in {} syncs",
        account.user_id,
        harness.max_syncs()
    );
}

fn timeline_event(item: &SyncItem, event: &EventId) -> Option<RoomEvent> {
    match item {
        SyncItem::Timeline(found) if found.event_id == *event => Some(found.clone()),
        _ => None,
    }
}

fn membership_event(item: &SyncItem, room: &RoomId, user: &UserId, membership: &str) -> Option<()> {
    match item {
        SyncItem::Timeline(event)
            if event.room_id == *room
                && event.event_type == "m.room.member"
                && event.state_key.as_deref() == Some(user.as_str())
                && event.content["membership"] == membership =>
        {
            Some(())
        }
        _ => None,
    }
}

/// The member event of `user` in `room` with `membership`.
fn member_event(item: &SyncItem, room: &RoomId, user: &UserId, membership: &str) -> Option<RoomEvent> {
    match item {
        SyncItem::Timeline(event) if membership_event(item, room, user, membership).is_some() => Some(event.clone()),
        _ => None,
    }
}

fn invited(item: &SyncItem, room: &RoomId) -> Option<()> {
    match item {
        SyncItem::Invited { room_id, .. } if room_id == room => Some(()),
        _ => None,
    }
}

/// The server name of `user`, for `via`.
fn server_of(user: &UserId) -> String {
    let (_, server) = user.as_str().split_once(':').expect("a user ID has a server name");
    server.to_owned()
}

/// `creator` creates a room without encryption, with `initial_state`.
async fn plain_room(creator: &TestAccount, initial_state: Vec<StateEvent>) -> RoomId {
    let request = CreateRoom {
        encrypted: false,
        initial_state,
        ..CreateRoom::default()
    };
    creator.matrix.create_room(request).await.expect("create room")
}

/// `invitee` syncs until it sees its invite to `room`, then joins.
async fn join_after_invite(harness: &dyn MatrixHarness, invitee: &TestAccount, room: &RoomId) {
    sync_until(harness, invitee, "the invite", |item| invited(item, room)).await;
    invitee.matrix.join(room).await.expect("join");
}

/// `inviter` invites `invitee` to `room`, who sees the invite and joins.
async fn invite_and_join(harness: &dyn MatrixHarness, inviter: &TestAccount, invitee: &TestAccount, room: &RoomId) {
    inviter.matrix.invite(room, &invitee.user_id).await.expect("invite");
    sync_until(harness, invitee, "the invite", |item| invited(item, room)).await;
    invitee.matrix.join(room).await.expect("join");
}

/// Syncs `account` until `find` picks an item, and returns every item up to
/// that one.
async fn items_until(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    what: &str,
    find: impl Fn(&SyncItem) -> bool,
) -> Vec<SyncItem> {
    let mut items = Vec::new();
    sync_until(harness, account, what, |item| {
        items.push(item.clone());
        find(item).then_some(())
    })
    .await;
    items
}

/// The items of the first sync of `account` with an event of `room`.
async fn first_items_of(harness: &dyn MatrixHarness, account: &TestAccount, room: &RoomId) -> Vec<SyncItem> {
    let of_room = |item: &SyncItem| match item {
        SyncItem::State(event) | SyncItem::Timeline(event) => event.room_id == *room,
        _ => false,
    };
    for _ in 0..harness.max_syncs() {
        let items = account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        if items.iter().any(of_room) {
            return items;
        }
    }
    panic!("{} got nothing of {room}", account.user_id);
}

/// The state events of `room` that came as [`SyncItem::State`].
fn state_section<'a>(items: &'a [SyncItem], room: &RoomId) -> Vec<&'a RoomEvent> {
    let state = items.iter().filter_map(|item| match item {
        SyncItem::State(event) if event.room_id == *room => Some(event),
        _ => None,
    });
    state.collect()
}

/// Whose member event `event` is; `None` for other events.
fn member_of(event: &RoomEvent) -> Option<UserId> {
    let user = event
        .state_key
        .as_deref()
        .filter(|_| event.event_type == "m.room.member")?;
    Some(UserId::new(user))
}

fn to_device(item: &SyncItem, event_type: &str) -> Option<ToDeviceEvent> {
    match item {
        SyncItem::ToDevice(event) if event.event_type == event_type => Some(event.clone()),
        _ => None,
    }
}

fn alert(item: &SyncItem, wanted: &KeyRuleAlert) -> Option<()> {
    match item {
        SyncItem::KeyRuleAlert(found) if found == wanted => Some(()),
        _ => None,
    }
}

/// A new account with cross-signing set up.
async fn cross_signed_account(harness: &dyn MatrixHarness) -> TestAccount {
    let account = harness.new_account().await;
    account
        .crypto
        .bootstrap_cross_signing()
        .await
        .expect("set up cross-signing");
    account
}

/// The current master key of `peer` as `me` sees it.
async fn master_key_of(me: &TestAccount, peer: &TestAccount) -> MasterKey {
    me.crypto
        .peer_cross_signing(&peer.user_id)
        .await
        .expect("the peer's identity")
        .master_key
        .expect("the peer has cross-signing")
}

/// The device that `event`, a decrypted message, is from, and the master key
/// behind it.
fn sender_of(event: RoomEvent) -> (Option<DeviceId>, Option<MasterKey>) {
    match event.encryption {
        EventEncryption::Decrypted {
            sender_device,
            sender_master_key,
            ..
        } => (sender_device, sender_master_key),
        other => panic!("{} is not decrypted: {other:?}", event.event_id),
    }
}

/// The room key that `event`, a decrypted message, was encrypted with.
fn room_key_of(event: &RoomEvent) -> RoomKeyId {
    match &event.encryption {
        EventEncryption::Decrypted { room_key, .. } => room_key.clone(),
        other => panic!("{} is not decrypted: {other:?}", event.event_id),
    }
}

/// `creator` creates an encrypted room and invites `invitees`, who join;
/// `creator` has seen every join.
async fn encrypted_room(harness: &dyn MatrixHarness, creator: &TestAccount, invitees: &[&TestAccount]) -> RoomId {
    let request = CreateRoom {
        invite: invitees.iter().map(|a| a.user_id.clone()).collect(),
        ..CreateRoom::default()
    };
    let room = creator.matrix.create_room(request).await.expect("create room");
    for invitee in invitees {
        sync_until(harness, invitee, "the invite", |item| match item {
            SyncItem::Invited { room_id, .. } if *room_id == room => Some(()),
            _ => None,
        })
        .await;
        invitee.matrix.join(&room).await.expect("join");
        sync_until(harness, creator, "the join", |item| {
            membership_event(item, &room, &invitee.user_id, "join")
        })
        .await;
    }
    room
}

/// Sets `rule` for `room` on `account`, syncing first while the room or
/// its creation event is not known there yet.
async fn set_rule(harness: &dyn MatrixHarness, account: &TestAccount, room: &RoomId, rule: KeyRule) {
    for _ in 0..harness.max_syncs() {
        match account.matrix.set_key_rule(room, rule.clone()).await {
            Ok(()) => {
                assert_eq!(account.matrix.key_rule(room), Some(rule));
                return;
            }
            Err(err) if err.kind == ErrorKind::NotFound => {
                account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
            }
            Err(err) => panic!("{} cannot set the key rule: {err:?}", account.user_id),
        }
    }
    panic!(
        "{} does not know the room after {} syncs",
        account.user_id,
        harness.max_syncs()
    );
}

/// The rule for a room of a community in the cases that are not about its
/// space: the room is its own.
fn its_own_space(room: &RoomId) -> KeyRule {
    KeyRule::Community { space: room.clone() }
}

/// Registers `peer` with its current master key as the other side of the
/// direct chat `room` on `me`.
async fn register_peer(harness: &dyn MatrixHarness, me: &TestAccount, peer: &TestAccount, room: &RoomId) {
    let rule = KeyRule::Direct {
        peer: peer.user_id.clone(),
        master_key: master_key_of(me, peer).await,
    };
    set_rule(harness, me, room, rule).await;
}

/// Two accounts with cross-signing, `bob` invited by `alice` into a new
/// encrypted room and joined, each registered as the other's peer of a
/// direct chat there; `alice` has seen the join.
pub async fn shared_encrypted_room(harness: &dyn MatrixHarness) -> (TestAccount, TestAccount, RoomId) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &room).await;
    register_peer(harness, &bob, &alice, &room).await;
    (alice, bob, room)
}

/// Sends a text message from `from`, which must succeed.
async fn send_text(from: &TestAccount, room: &RoomId, body: &str) -> EventId {
    from.matrix
        .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": body }))
        .await
        .expect("send a message")
}

/// `from` tries to send a text message, which must fail.
async fn refused_text(from: &TestAccount, room: &RoomId) -> UsirError {
    from.matrix
        .send_message(
            room,
            "m.room.message",
            json!({ "msgtype": "m.text", "body": "must not go out" }),
        )
        .await
        .expect_err("a message that must not go out")
}

/// Syncs `reader` until it sees `event`, sent by `sender` in `room`, and
/// returns it. No other message of `sender` in `room` may come before it.
async fn sees_first(
    harness: &dyn MatrixHarness,
    reader: &TestAccount,
    sender: &TestAccount,
    room: &RoomId,
    event: &EventId,
) -> RoomEvent {
    let mut earlier = Vec::new();
    let found = sync_until(harness, reader, "the message", |item| {
        if let SyncItem::Timeline(found) = item
            && (&found.room_id, &found.sender) == (room, &sender.user_id)
            && found.state_key.is_none()
            && found.event_id != *event
        {
            earlier.push(found.event_id.clone());
        }
        timeline_event(item, event)
    })
    .await;
    assert!(earlier.is_empty(), "a refused message went out: {earlier:?}");
    found
}

/// Syncs `reader` until it sees `event` and returns it.
async fn sees(harness: &dyn MatrixHarness, reader: &TestAccount, event: &EventId) -> RoomEvent {
    sync_until(harness, reader, "the message", |item| timeline_event(item, event)).await
}

/// Syncs `reader` until it has seen all of `events`, which may come in one
/// sync, and returns them in that order.
async fn sees_all(harness: &dyn MatrixHarness, reader: &TestAccount, events: &[&EventId]) -> Vec<RoomEvent> {
    let mut found: Vec<RoomEvent> = Vec::new();
    for _ in 0..harness.max_syncs() {
        let items = reader.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        for item in items {
            if let SyncItem::Timeline(event) = item
                && events.contains(&&event.event_id)
            {
                found.push(event);
            }
        }
        if events.iter().all(|wanted| found.iter().any(|e| e.event_id == **wanted)) {
            return events
                .iter()
                .map(|wanted| found.iter().find(|e| e.event_id == **wanted).cloned().expect("found"))
                .collect();
        }
    }
    panic!(
        "{} did not see all the messages in {} syncs",
        reader.user_id,
        harness.max_syncs()
    );
}

/// `reader` sees `event` decrypted, with `body`.
async fn reads(harness: &dyn MatrixHarness, reader: &TestAccount, event: &EventId, body: &str) {
    let got = sees(harness, reader, event).await;
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{} cannot read the message: {:?}",
        reader.user_id,
        got.encryption
    );
    assert_eq!(got.content["body"], body);
}

/// `reader` sees each of `events` only as ciphertext.
async fn cannot_read(harness: &dyn MatrixHarness, reader: &TestAccount, events: &[&EventId]) {
    for got in sees_all(harness, reader, events).await {
        assert_eq!(
            got.encryption,
            EventEncryption::UnableToDecrypt,
            "{} has the room key",
            reader.user_id
        );
        assert_eq!(got.event_type, "m.room.encrypted");
    }
}

/// Logging in gives a session for the account, and syncing works.
pub async fn login_gives_a_session(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let session = alice.matrix.session().expect("session");
    assert_eq!(session.user_id, alice.user_id);
    assert!(!session.device_id.as_str().is_empty());
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
}

/// The account lists every device that is logged in to it, also one that has
/// set up no encryption, until that one logs out. After that the server does
/// not know the device any more.
pub async fn logged_in_devices_are_listed_until_they_log_out(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let phone = harness.new_device(&alice).await;
    let listed = async |account: &TestAccount| {
        let devices = account.matrix.logged_in_devices().await.expect("the devices");
        BTreeSet::from_iter(devices.into_iter().map(|device| device.device_id))
    };
    let both = BTreeSet::from([alice.device_id(), phone.device_id()]);
    assert_eq!(listed(&alice).await, both);
    assert_eq!(listed(&phone).await, both);

    phone.matrix.log_out().await.expect("log out");
    assert_eq!(listed(&alice).await, BTreeSet::from([alice.device_id()]));
    let over = phone.matrix.sync_once(harness.sync_timeout()).await;
    let over = over.expect_err("logged out");
    assert!(over.is_login_over(), "{over:?}");
    assert_eq!(over.params, None, "the device is gone as well");
    phone.matrix.log_out().await.expect("nothing left to do");
}

/// Setting up cross-signing signs this device; doing it again changes
/// nothing.
pub async fn cross_signing_is_set_up_once(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let before = alice.crypto.own_cross_signing().await.expect("status before");
    assert_eq!(before.master_key, None);
    assert!(!before.device_signed);

    alice.crypto.bootstrap_cross_signing().await.expect("set up");
    let after = alice.crypto.own_cross_signing().await.expect("status after");
    assert!(after.master_key.is_some());
    assert!(after.has_private_keys);
    assert!(after.device_signed);

    alice.crypto.bootstrap_cross_signing().await.expect("set up again");
    let again = alice.crypto.own_cross_signing().await.expect("status again");
    assert_eq!(again.master_key, after.master_key);
}

/// Two devices of an account, neither of them cross-signed, tell each other
/// apart by what each signs with its own key: the server shows the key, also
/// to a device that has not synced since the other one logged in. A device
/// that holds the master key signs with its own key all the same.
pub async fn devices_sign_with_their_own_keys(harness: &dyn MatrixHarness) {
    let old = harness.new_account().await;
    old.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let new = harness.new_device(&old).await;
    new.matrix.sync_once(harness.sync_timeout()).await.expect("sync");

    let mut keys = Vec::new();
    for (signer, other) in [(&old, &new), (&new, &old)] {
        let device_id = signer.device_id();
        let key = other.crypto.own_device_signing_key(&device_id).await;
        let key = key.expect("ask the server").expect("the device is there");
        let of_itself = signer.crypto.own_device_signing_key(&device_id).await;
        assert_eq!(of_itself.expect("ask the server"), Some(key));
        for text in ["{\"ctx\":\"usir:test:v1\"}", "", "两台手机"] {
            let signature = signer.crypto.sign_with_device_key(text).await.expect("sign");
            assert!(signed_by(&key, text, &signature), "{text:?}");
            assert!(!signed_by(&key, "another text", &signature));
        }
        keys.push(key);
    }
    assert_ne!(keys[0], keys[1]);

    old.crypto.bootstrap_cross_signing().await.expect("set up");
    let signature = old.crypto.sign_with_device_key("text").await.expect("sign");
    assert!(signed_by(&keys[0], "text", &signature), "not with the master key");
    let nobody = DeviceId::new("NOBODYSDEVICE");
    let unknown = old.crypto.own_device_signing_key(&nobody).await;
    assert_eq!(unknown.expect("ask the server"), None);
}

/// Whether `signature` is one of `text` with the Ed25519 key `key`.
fn signed_by(key: &[u8; 32], text: &str, signature: &[u8; 64]) -> bool {
    let key = VerifyingKey::from_bytes(key).expect("an Ed25519 key");
    key.verify_strict(text.as_bytes(), &Signature::from_bytes(signature))
        .is_ok()
}

/// Another account sees the current master key, unverified.
pub async fn peers_see_the_master_key(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let none = bob
        .crypto
        .peer_cross_signing(&alice.user_id)
        .await
        .expect("alice before");
    assert_eq!(none.master_key, None);

    alice.crypto.bootstrap_cross_signing().await.expect("set up");
    let own = alice.crypto.own_cross_signing().await.expect("own status");
    let seen = bob
        .crypto
        .peer_cross_signing(&alice.user_id)
        .await
        .expect("alice after");
    assert_eq!(seen.master_key, own.master_key);
    assert!(!seen.verified);
    let fetched = bob
        .crypto
        .fetch_peer_cross_signing(&alice.user_id)
        .await
        .expect("alice fetched");
    assert_eq!(fetched, seen);
    let carol = harness.new_account().await;
    let unset = bob
        .crypto
        .fetch_peer_cross_signing(&carol.user_id)
        .await
        .expect("carol fetched");
    assert_eq!(unset.master_key, None);
}

/// The server of an account does not answer the one that asks: nothing is
/// known of it then, which is no account without an identity and devices.
pub async fn an_account_whose_server_does_not_answer_is_unknown(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = UserId::new("@bob:nobody.invalid");
    let key = MasterKey::new("the key that Bob had");
    let unknown = |error: UsirError| {
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Unavailable, codes::OTHER_SERVER_UNREACHABLE)
        );
        assert!(error.is_retryable());
    };
    unknown(alice.crypto.fetch_peer_cross_signing(&bob).await.expect_err("fetched"));
    unknown(alice.crypto.peer_cross_signing(&bob).await.expect_err("an identity"));
    unknown(alice.matrix.devices(&bob).await.expect_err("devices"));
    let phone = [DeviceTarget {
        user_id: bob.clone(),
        device_id: DeviceId::new("PHONE"),
    }];
    let sent = alice
        .matrix
        .send_to_device("org.usir.test.note", &phone, &key, json!({}));
    unknown(sent.await.expect_err("sent to a phone"));

    let chat = encrypted_room(harness, &alice, &[]).await;
    let direct = KeyRule::Direct {
        peer: bob.clone(),
        master_key: key.clone(),
    };
    set_rule(harness, &alice, &chat, direct).await;
    let text = json!({ "msgtype": "m.text", "body": "hello" });
    let sent = alice.matrix.send_message(&chat, "m.room.message", text).await;
    unknown(sent.expect_err("sent to the room"));

    let community = encrypted_room(harness, &alice, &[]).await;
    set_rule(harness, &alice, &community, its_own_space(&community)).await;
    let since = Timestamp::UNIX_EPOCH;
    let invited = alice.matrix.invite_with_history(&community, &bob, since, Some(&key));
    unknown(invited.await.expect_err("invited"));

    // This server answers, and there is no such account on it.
    let server = alice.user_id.server_name().expect("a server");
    let nobody = UserId::new(format!("@nobody-of-that-name:{server}"));
    let fetched = alice.crypto.fetch_peer_cross_signing(&nobody).await;
    assert_eq!(fetched.expect("an answer").master_key, None);
    assert_eq!(alice.matrix.devices(&nobody).await.expect("an answer"), []);
}

/// G0 item 4, room part: an encrypted message each way, decrypted on the
/// other side and stored on the server only as ciphertext.
pub async fn encrypted_room_messages_both_ways(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let encryption = alice
        .matrix
        .state(&room, "m.room.encryption", "")
        .await
        .expect("state")
        .expect("encrypted");
    assert_eq!(encryption["algorithm"], "m.megolm.v1.aes-sha2");

    let mut bob_items = bob.matrix.subscribe();
    let body = json!({ "msgtype": "m.text", "body": "hello from alice" });
    let event = alice
        .matrix
        .send_message(&room, "m.room.message", body.clone())
        .await
        .expect("alice sends");
    harness
        .check_room_event_encrypted(&alice, &room, &event, "hello from alice")
        .await;
    let got = sync_until(harness, &bob, "alice's message", |item| timeline_event(item, &event)).await;
    assert_eq!(got.sender, alice.user_id);
    assert_eq!(got.event_type, "m.room.message");
    assert_eq!(got.content["body"], "hello from alice");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );

    // The sync also went to the subscription.
    let mut seen = false;
    while let Some(Some(item)) = bob_items.next().now_or_never() {
        seen |= timeline_event(&item, &event).is_some();
    }
    assert!(seen, "bob's subscription did not get alice's message");

    let reply = bob
        .matrix
        .send_message(
            &room,
            "m.room.message",
            json!({ "msgtype": "m.text", "body": "hello from bob" }),
        )
        .await
        .expect("bob sends");
    harness
        .check_room_event_encrypted(&bob, &room, &reply, "hello from bob")
        .await;
    let got = sync_until(harness, &alice, "bob's message", |item| timeline_event(item, &reply)).await;
    assert_eq!(got.content["body"], "hello from bob");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );
}

/// G0 item 4, to-device part: an encrypted to-device message each way,
/// without a shared room.
pub async fn encrypted_to_device_messages_both_ways(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    alice
        .crypto
        .bootstrap_cross_signing()
        .await
        .expect("alice sets up cross-signing");
    bob.crypto
        .bootstrap_cross_signing()
        .await
        .expect("bob sets up cross-signing");

    for (from, to, n) in [(&alice, &bob, 1), (&bob, &alice, 2)] {
        let devices = from.matrix.devices(&to.user_id).await.expect("devices");
        let device = devices
            .iter()
            .find(|d| d.device_id == to.device_id())
            .expect("the peer's device is listed");
        let key = master_key_of(from, to).await;
        assert_eq!(
            device.signed_by.as_ref(),
            Some(&key),
            "the peer's identity vouches for its device"
        );

        let target = DeviceTarget {
            user_id: to.user_id.clone(),
            device_id: to.device_id(),
        };
        let text = format!("to-device ping number {n}");
        let report = from
            .matrix
            .send_to_device("org.usir.test.ping", &[target], &key, json!({ "n": n, "text": text }))
            .await
            .expect("send to-device");
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        harness.check_to_device_encrypted(to, "org.usir.test.ping", &text).await;

        let got = sync_until(harness, to, "the to-device message", |item| {
            to_device(item, "org.usir.test.ping")
        })
        .await;
        assert_eq!(got.sender, from.user_id);
        assert_eq!(got.content["n"], n);
        assert_eq!(got.content["text"], text.as_str());
        assert_eq!(got.sender_device, Some(from.device_id()));
    }
}

/// A to-device message to a device that does not exist is reported, not
/// sent.
pub async fn to_device_to_unknown_devices_fails(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let key = master_key_of(&alice, &bob).await;
    let target = DeviceTarget {
        user_id: bob.user_id.clone(),
        device_id: DeviceId::new("NOSUCHDEVICE"),
    };
    let report = alice
        .matrix
        .send_to_device("org.usir.test.ping", std::slice::from_ref(&target), &key, json!({}))
        .await
        .expect("send to-device");
    assert_eq!(report.failed, [target]);
}

/// A to-device message goes only to devices that the identity with the
/// named master key signed: to nobody when the account has another one, not
/// to a device the identity did not sign, and to the account's own other
/// device with its own key. Devices of two accounts are never one target.
pub async fn to_device_messages_need_the_identitys_signature(harness: &dyn MatrixHarness) {
    let ping = "org.usir.test.ping";
    let alice = cross_signed_account(harness).await;
    let secret = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&secret).await.expect("enable recovery");
    let tablet = harness.new_device(&alice).await;
    tablet.crypto.recover(&secret).await.expect("the tablet is signed");
    let bob = cross_signed_account(harness).await;
    let unsigned = harness.new_device(&bob).await;
    let own_key = master_key_of(&bob, &alice).await;
    let bobs_key = master_key_of(&alice, &bob).await;
    let of = |account: &TestAccount| DeviceTarget {
        user_id: account.user_id.clone(),
        device_id: account.device_id(),
    };
    // What reaches nobody comes first, so that each device's first ping is
    // the one it may get.
    let refused = [
        ("another key", vec![of(&bob)], &own_key, vec![of(&bob)]),
        ("another key", vec![of(&tablet)], &bobs_key, vec![of(&tablet)]),
        ("not signed", vec![of(&unsigned)], &bobs_key, vec![of(&unsigned)]),
    ];
    for (why, targets, signed_by, failed) in refused {
        let report = alice
            .matrix
            .send_to_device(ping, &targets, signed_by, json!({ "why": why }))
            .await
            .expect("send to-device");
        assert_eq!(report.failed, failed, "{why}");
    }
    let mixed = [of(&bob), of(&tablet)];
    let err = alice
        .matrix
        .send_to_device(ping, &mixed, &bobs_key, json!({ "why": "two accounts" }))
        .await
        .expect_err("devices of two accounts");
    assert_eq!(err.kind, ErrorKind::InvalidInput);
    let report = alice
        .matrix
        .send_to_device(ping, &[], &bobs_key, json!({}))
        .await
        .expect("nobody to send to");
    assert_eq!(report.failed, []);

    let both = [of(&unsigned), of(&bob)];
    let report = alice
        .matrix
        .send_to_device(ping, &both, &bobs_key, json!({ "why": "bob's phone" }))
        .await
        .expect("send to bob's devices");
    assert_eq!(report.failed, [of(&unsigned)]);
    let report = alice
        .matrix
        .send_to_device(ping, &[of(&tablet)], &own_key, json!({ "why": "the own tablet" }))
        .await
        .expect("send to the own device");
    assert_eq!(report.failed, []);
    for (reader, why) in [(&bob, "bob's phone"), (&tablet, "the own tablet")] {
        let got = sync_until(harness, reader, why, |item| to_device(item, ping)).await;
        assert_eq!(got.content["why"], why);
        assert_eq!(got.sender_device, Some(alice.device_id()));
    }
}

/// Unencrypted to-device messages reach callers only for the types in
/// [`PLAIN_TO_DEVICE_TYPES`], as from the service account of a community's
/// server, and those types only unencrypted; the order of the messages
/// stays.
pub async fn only_listed_to_device_types_come_unencrypted(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let closed = PLAIN_TO_DEVICE_TYPES[0];
    harness
        .send_plain_to_device(&bob, &alice, "org.usir.test.ping", json!({ "n": 1 }))
        .await;
    harness
        .send_plain_to_device(&bob, &alice, closed, json!({ "v": 1, "n": 2 }))
        .await;
    let target = DeviceTarget {
        user_id: alice.user_id.clone(),
        device_id: alice.device_id(),
    };
    let key = master_key_of(&bob, &alice).await;
    for (event_type, n) in [(closed, 3), ("org.usir.test.ping", 4)] {
        let report = bob
            .matrix
            .send_to_device(
                event_type,
                std::slice::from_ref(&target),
                &key,
                json!({ "v": 1, "n": n }),
            )
            .await
            .expect("send encrypted");
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    let mut got = Vec::new();
    sync_until(harness, &alice, "the last message", |item| {
        let SyncItem::ToDevice(event) = item else {
            return None;
        };
        got.push(event.clone());
        (event.content["n"] == 4).then_some(())
    })
    .await;
    let summary: Vec<_> = got
        .iter()
        .map(|e| (e.event_type.as_str(), e.content["n"].as_i64(), e.encrypted()))
        .collect();
    assert_eq!(
        summary,
        [(closed, Some(2), false), ("org.usir.test.ping", Some(4), true)],
        "the unencrypted ping and the encrypted notice stay out"
    );
    assert_eq!((&got[0].sender, &got[0].sender_device), (&bob.user_id, &None));
    assert_eq!(got[1].sender_device, Some(bob.device_id()));
}

/// A dishonest homeserver can make up a device under the ID of a real one
/// and send from it in its owner's name. Only the keys behind a message
/// tell whose it is, never the device ID.
pub async fn made_up_devices_are_told_from_real_ones(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let bobs_key = master_key_of(&alice, &bob).await;
    let text = |body: &str| json!({ "msgtype": "m.text", "body": body });

    let real = send_text(&bob, &room, "from bob").await;
    let got = sees(harness, &alice, &real).await;
    assert_eq!(sender_of(got), (Some(bob.device_id()), Some(bobs_key.clone())));
    let forged = harness
        .forge_message(&bob, &alice, &room, text("in the name of bob"))
        .await;
    let got = sees(harness, &alice, &forged).await;
    assert_eq!(
        (&got.sender, &got.content["body"]),
        (&bob.user_id, &json!("in the name of bob"))
    );
    let (device, master_key) = sender_of(got);
    assert_eq!(device, Some(bob.device_id()), "it goes by the ID of bob's device");
    assert_eq!(master_key, None, "no identity vouches for it");

    let target = DeviceTarget {
        user_id: alice.user_id.clone(),
        device_id: alice.device_id(),
    };
    let ping = "org.usir.test.ping";
    let alices_key = master_key_of(&bob, &alice).await;
    let report = bob
        .matrix
        .send_to_device(ping, &[target], &alices_key, json!({ "n": 1 }))
        .await
        .expect("send to-device");
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    harness.forge_to_device(&bob, &alice, ping, json!({ "n": 2 })).await;
    let is_last = |item: &SyncItem| to_device(item, ping).is_some_and(|event| event.content["n"] == 2);
    let items = items_until(harness, &alice, "the forged to-device message", is_last).await;
    let got: Vec<ToDeviceEvent> = items.iter().filter_map(|item| to_device(item, ping)).collect();
    let devices = alice.matrix.devices(&bob.user_id).await.expect("bob's devices");
    let real_key = devices
        .iter()
        .find(|device| device.device_id == bob.device_id())
        .and_then(|device| device.key.clone())
        .expect("the key of bob's device");
    let [real, forged] = got.as_slice() else {
        panic!("two messages, not {got:?}");
    };
    for event in [real, forged] {
        assert_eq!(event.sender, bob.user_id);
        assert_eq!(event.sender_device, Some(bob.device_id()), "both go by the same ID");
    }
    assert_eq!(real.sender_key.as_ref(), Some(&real_key));
    assert_eq!(real.sender_master_key, Some(bobs_key));
    assert!(
        forged.sender_key.is_some() && forged.sender_key != real.sender_key,
        "{forged:?}"
    );
    assert_eq!(forged.sender_master_key, None);
}

/// A server can show an encrypted message once more as another event. This
/// device decrypts that as well, and only the room key and what the sender
/// wrote into the message tell that it is the same.
pub async fn a_message_shown_again_has_the_same_room_key(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let first = send_text(&bob, &room, "hello").await;
    let said = sees(harness, &alice, &first).await;
    let key = room_key_of(&said);
    assert_eq!(key.as_str(), harness.session_of(&alice, &room, &first).await);

    let again = harness.replay_message(&bob, &room, &first).await;
    assert_ne!(again, first);
    let copy = sees(harness, &alice, &again).await;
    let fetched = alice.matrix.event(&room, &again).await.expect("fetch the copy");
    for copy in [copy, fetched] {
        assert_eq!((&copy.sender, &copy.event_type), (&said.sender, &said.event_type));
        assert_eq!(copy.content, said.content);
        assert_eq!(copy.encryption, said.encryption, "nothing gives it away");
    }

    // Bob's next message has that key, too, and Alice's another one.
    let next = send_text(&bob, &room, "and more").await;
    assert_eq!(room_key_of(&sees(harness, &alice, &next).await), key);
    let answer = send_text(&alice, &room, "hello Bob").await;
    let answer = sees(harness, &bob, &answer).await;
    assert_ne!(room_key_of(&answer), key);

    // Of a message that cannot be read, the content names the key.
    let carol = harness.new_account().await;
    invite_and_join(harness, &bob, &carol, &room).await;
    let sealed = carol.matrix.event(&room, &first).await.expect("fetch the message");
    assert_eq!(sealed.encryption, EventEncryption::UnableToDecrypt);
    assert_eq!(sealed.content["session_id"], key.as_str());
}

/// A device names the keys that it has made for what it sends to a room, also
/// one that it no longer uses, and also once the app has started again: one of
/// them is that of a message whose answer never came. It names none of
/// others, none of another device of the account, and none of another room.
pub async fn a_device_knows_the_room_keys_it_has_made(harness: &dyn MatrixHarness) {
    async fn made(by: &TestAccount, room: &RoomId) -> BTreeSet<String> {
        let keys = by.matrix.own_room_keys(room).await.expect("the keys it has made");
        keys.iter().map(|key| key.as_str().to_owned()).collect()
    }

    let (alice, bob, room) = shared_encrypted_room(harness).await;
    assert_eq!(made(&alice, &room).await, BTreeSet::new(), "nothing sent yet");

    let first = send_text(&alice, &room, "first").await;
    alice
        .crypto
        .discard_outbound_room_keys()
        .await
        .expect("discard the room keys");
    let second = send_text(&alice, &room, "second").await;
    let answer = send_text(&bob, &room, "an answer").await;
    reads(harness, &alice, &answer, "an answer").await;
    reads(harness, &bob, &second, "second").await;
    let elsewhere = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &elsewhere).await;
    let third = send_text(&alice, &elsewhere, "third").await;

    let of_first = harness.session_of(&alice, &room, &first).await;
    let of_second = harness.session_of(&alice, &room, &second).await;
    let keys = BTreeSet::from([of_first, of_second]);
    assert_eq!(keys.len(), 2, "two keys in one room");
    assert_eq!(made(&alice, &room).await, keys);
    let of_third = harness.session_of(&alice, &elsewhere, &third).await;
    assert_eq!(made(&alice, &elsewhere).await, BTreeSet::from([of_third]));
    let of_answer = harness.session_of(&bob, &room, &answer).await;
    assert_eq!(made(&bob, &room).await, BTreeSet::from([of_answer]));

    let tablet = harness.new_device(&alice).await;
    tablet.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(made(&tablet, &room).await, BTreeSet::new(), "another device of Alice");

    let alice = harness.reopen(alice).await;
    assert_eq!(made(&alice, &room).await, keys, "after the app has started again");

    let carol = cross_signed_account(harness).await;
    let unknown = carol
        .matrix
        .own_room_keys(&room)
        .await
        .expect_err("a room that Carol is not in");
    assert_eq!(unknown.kind, ErrorKind::NotFound, "{unknown:?}");

    // Whoever passes a key on can say of it that any device has made it.
    invite_and_join(harness, &alice, &carol, &room).await;
    register_peer(harness, &carol, &alice, &room).await;
    let hers = send_text(&carol, &room, "of Carol").await;
    let hers = harness.session_of(&carol, &room, &hers).await;
    let her_device = backup_file::room_keys(&carol).await[0]["sender_key"].clone();
    let mut others = backup_file::room_keys(&bob).await;
    for key in &mut others {
        key["sender_key"] = her_device.clone();
    }
    let imported = carol.crypto.import_room_keys(others).await.expect("take the room keys");
    assert!(imported.taken > 0, "{imported:?}");
    assert_eq!(made(&carol, &room).await, BTreeSet::from([hers]), "only her own");
}

/// Who is behind the first message of an account that this device knows
/// nothing of shows once it asks for the account's identity: the key of the
/// sending device is among the devices that the identity vouches for. Later
/// messages say it at once.
pub async fn strangers_are_known_by_their_device_key(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let target = DeviceTarget {
        user_id: alice.user_id.clone(),
        device_id: alice.device_id(),
    };
    let ping = "org.usir.test.ping";
    let alices_key = master_key_of(&bob, &alice).await;
    let send = async |n: u32| {
        let report = bob
            .matrix
            .send_to_device(ping, std::slice::from_ref(&target), &alices_key, json!({ "n": n }))
            .await
            .expect("send to-device");
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        sync_until(harness, &alice, "the to-device message", |item| to_device(item, ping)).await
    };

    let first = send(1).await;
    assert_eq!(first.sender_master_key, None, "alice never asked who bob is");
    let bobs_key = master_key_of(&alice, &bob).await;
    let devices = alice.matrix.devices(&bob.user_id).await.expect("bob's devices");
    let sender = devices
        .iter()
        .find(|device| device.key.is_some() && device.key == first.sender_key)
        .expect("the device that sent it");
    assert_eq!(
        (&sender.device_id, &sender.signed_by),
        (&bob.device_id(), &Some(bobs_key.clone()))
    );

    let second = send(2).await;
    assert_eq!(second.sender_key, first.sender_key);
    assert_eq!(second.sender_master_key, Some(bobs_key));
}

/// The first message of a member that joined since the reading device's last
/// sync says who is behind it: the sync asks for the member's identity
/// before it gives out the message.
pub async fn new_members_are_known_from_their_first_message(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob]).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;

    // Bob sees the join and the message in one sync.
    invite_and_join(harness, &operator, &carol, &room).await;
    set_rule(harness, &carol, &room, its_own_space(&room)).await;
    let event = send_text(&carol, &room, "hello").await;
    let carols = carol.crypto.own_cross_signing().await.expect("carol's own");
    assert!(carols.master_key.is_some());
    let got = sees(harness, &bob, &event).await;
    let sent_by_carol = EventEncryption::Decrypted {
        sender_device: Some(carol.device_id()),
        sender_master_key: carols.master_key,
        room_key: room_key_of(&got),
    };
    assert_eq!(got.encryption, sent_by_carol);
    let again = bob.matrix.event(&room, &event).await.expect("fetch the message");
    assert_eq!(again.encryption, sent_by_carol);
}

/// A message of the account itself, also from another of its devices, names
/// its own master key.
pub async fn own_messages_name_the_own_master_key(harness: &dyn MatrixHarness) {
    let (alice, _bob, room) = shared_encrypted_room(harness).await;
    let own = alice.crypto.own_cross_signing().await.expect("own cross-signing");
    let own_key = own.master_key.expect("the own master key");
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let second = recovered_device(harness, &alice, &key).await;
    let expected = (Some(alice.device_id()), Some(own_key.clone()));

    // The first device hears of the second one in a sync.
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let event = send_text(&alice, &room, "from the first device").await;
    for device in [&alice, &second] {
        let got = sees(harness, device, &event).await;
        assert_eq!(sender_of(got), expected, "on {}", device.device_id());
    }

    let target = DeviceTarget {
        user_id: alice.user_id.clone(),
        device_id: alice.device_id(),
    };
    let ping = "org.usir.test.ping";
    let report = second
        .matrix
        .send_to_device(ping, &[target], &own_key, json!({}))
        .await
        .expect("send to-device");
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let got = sync_until(harness, &alice, "the to-device message", |item| to_device(item, ping)).await;
    assert_eq!(
        (&got.sender, &got.sender_device),
        (&alice.user_id, &Some(second.device_id()))
    );
    assert_eq!(got.sender_master_key, Some(own_key));
}

/// Custom state events and room account data, read back after a sync and by
/// another device of the account.
pub async fn state_events_and_room_account_data(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let request = CreateRoom {
        name: Some("conformance".into()),
        ..CreateRoom::default()
    };
    let room = alice.matrix.create_room(request).await.expect("create room");

    let event = alice
        .matrix
        .send_state(
            &room,
            StateEvent::with_key("org.usir.test.state", "k", json!({ "v": 1 })),
        )
        .await
        .expect("send state");
    let got = sync_until(harness, &alice, "the state event", |item| timeline_event(item, &event)).await;
    assert_eq!(got.state_key.as_deref(), Some("k"));
    assert_eq!(got.encryption, EventEncryption::Plain);
    assert_eq!(
        alice
            .matrix
            .state(&room, "org.usir.test.state", "k")
            .await
            .expect("state"),
        Some(json!({ "v": 1 }))
    );
    assert_eq!(
        alice
            .matrix
            .state(&room, "org.usir.test.state", "other")
            .await
            .expect("state"),
        None
    );
    let name = alice
        .matrix
        .state(&room, "m.room.name", "")
        .await
        .expect("name")
        .expect("has a name");
    assert_eq!(name["name"], "conformance");

    alice
        .matrix
        .set_room_account_data(&room, "org.usir.test.data", json!({ "x": 2 }))
        .await
        .expect("set data");
    sync_until(harness, &alice, "the account data", |item| match item {
        SyncItem::RoomAccountData {
            room_id,
            event_type,
            content,
        } if *room_id == room && event_type == "org.usir.test.data" => Some(content.clone()),
        _ => None,
    })
    .await;
    let data = alice
        .matrix
        .room_account_data(&room, "org.usir.test.data")
        .await
        .expect("read data");
    assert_eq!(data, Some(json!({ "x": 2 })));
    assert_eq!(
        alice
            .matrix
            .room_account_data(&room, "org.usir.test.none")
            .await
            .expect("read none"),
        None
    );

    // Another device gets both with the room itself.
    let phone = harness.new_device(&alice).await;
    let items = phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let creation = |item: &SyncItem| match item {
        SyncItem::State(event) | SyncItem::Timeline(event) => {
            event.room_id == room && event.event_type == "m.room.create"
        }
        _ => false,
    };
    assert!(items.iter().any(creation), "{items:?}");
    let kept = items.iter().filter_map(|item| match item {
        SyncItem::RoomAccountData {
            room_id,
            event_type,
            content,
        } if *room_id == room && event_type == "org.usir.test.data" => Some(content),
        _ => None,
    });
    assert_eq!(kept.collect::<Vec<_>>(), [&json!({ "x": 2 })]);
}

/// When a member leaves, the others see the leave event.
pub async fn leaving_is_seen_by_members(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    bob.matrix.leave(&room).await.expect("bob leaves");
    sync_until(harness, &alice, "bob's leave", |item| {
        membership_event(item, &room, &bob.user_id, "leave")
    })
    .await;
}

/// An invited account learns in a sync that its invite is over, whether the
/// other side took it back or another device of its own declined it: it sees
/// its own leave event, and the member list has it as gone.
pub async fn the_end_of_an_invite_is_seen_by_the_invited(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let other_device = harness.new_device(&bob).await;
    for taken_back in [true, false] {
        let room = plain_room(&alice, Vec::new()).await;
        alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
        for device in [&bob, &other_device] {
            sync_until(harness, device, "the invite", |item| invited(item, &room)).await;
        }
        let by = if taken_back {
            let taken = alice.matrix.kick(&room, &bob.user_id, None).await;
            taken.expect("take the invite back");
            &alice
        } else {
            other_device.matrix.leave(&room).await.expect("decline");
            &bob
        };
        let end = sync_until(harness, &bob, "the end of the invite", |item| {
            member_event(item, &room, &bob.user_id, "leave")
        })
        .await;
        assert_eq!(end.sender, by.user_id);
        let members = bob.matrix.members(&room).await.expect("members");
        let own = members.iter().find(|member| member.user_id == bob.user_id);
        assert_eq!(own.map(|member| member.membership), Some(Membership::Leave));
        let refused = bob.matrix.join(&room).await.expect_err("the invite is over");
        assert_eq!(refused.code, M_FORBIDDEN);
    }
}

/// An invite to a room that everybody has left leads nowhere, and the invited
/// can only decline it.
pub async fn nobody_joins_a_room_that_everybody_left(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
    sync_until(harness, &bob, "the invite", |item| invited(item, &room)).await;
    alice.matrix.leave(&room).await.expect("alice leaves");
    let refused = bob.matrix.join(&room).await.expect_err("nobody is in there");
    assert_eq!(refused.kind, ErrorKind::NotFound);
    bob.matrix.leave(&room).await.expect("decline");
}

/// An account that left a room and was invited again between two syncs sees
/// both, the end first, so the invite is what counts.
pub async fn leaving_and_a_new_invite_come_in_order(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    sync_until(harness, &bob, "the own join", |item| {
        membership_event(item, &room, &bob.user_id, "join")
    })
    .await;

    let kicked = alice.matrix.kick(&room, &bob.user_id, None).await;
    kicked.expect("kick bob");
    alice.matrix.invite(&room, &bob.user_id).await.expect("invite again");
    let items = items_until(harness, &bob, "the new invite", |item| invited(item, &room).is_some()).await;
    assert!(
        items
            .iter()
            .any(|item| membership_event(item, &room, &bob.user_id, "leave").is_some()),
        "the kick comes before the invite: {items:?}"
    );
    bob.matrix.join(&room).await.expect("the invite stands");
}

/// A sync gives only the latest few events of a room as its timeline
/// (Synapse: 10). What changed before those comes ahead of it as state: of
/// each type and state key the last event, unless the timeline has a later
/// one.
pub async fn state_changes_left_out_of_the_timeline_come_as_state(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let set = async |event_type: &str, content: Value| {
        let event = StateEvent::new(event_type, content);
        alice.matrix.send_state(&room, event).await.expect("send state")
    };
    let seen = set("m.room.topic", json!({ "topic": "before" })).await;
    sees(harness, &bob, &seen).await;

    // Bob is offline from here on.
    let topic = set("m.room.topic", json!({ "topic": "changed once" })).await;
    invite_and_join(harness, &alice, &carol, &room).await;
    let mut names = Vec::new();
    for n in 0..12 {
        names.push(set("m.room.name", json!({ "name": format!("name {n}") })).await);
    }

    let last = names.last().expect("names");
    let items = items_until(harness, &bob, "the last name", |item| {
        timeline_event(item, last).is_some()
    })
    .await;
    let state = state_section(&items, &room);
    let topics: Vec<&RoomEvent> = state
        .iter()
        .filter(|e| e.event_type == "m.room.topic")
        .copied()
        .collect();
    assert_eq!(topics.len(), 1, "{topics:?}");
    assert_eq!(
        (&topics[0].event_id, &topics[0].content),
        (&topic, &json!({ "topic": "changed once" }))
    );
    assert_eq!(topics[0].encryption, EventEncryption::Plain);
    let joins: Vec<_> = state
        .iter()
        .filter(|event| member_of(event).as_ref() == Some(&carol.user_id))
        .map(|event| event.content["membership"].as_str())
        .collect();
    assert_eq!(joins, [Some("join")], "carol's invite and join are one change");
    assert!(
        state.iter().all(|event| event.event_type != "m.room.name"),
        "the timeline has the latest name: {state:?}"
    );
    let first_event = items
        .iter()
        .position(|item| matches!(item, SyncItem::Timeline(event) if event.room_id == room));
    let last_state = items.iter().rposition(|item| matches!(item, SyncItem::State(_)));
    assert!(last_state < first_event, "state comes ahead of the timeline: {items:?}");
}

/// Whoever sets what they have set last gets the event that is there. Setting
/// it back to what it was before is a change.
pub async fn a_state_that_is_there_already_makes_no_new_event(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    let set = async |topic: &str| {
        let event = StateEvent::new("m.room.topic", json!({ "topic": topic }));
        alice.matrix.send_state(&room, event).await.expect("send state")
    };
    let one = set("one").await;
    assert_eq!(set("one").await, one);
    let two = set("two").await;
    let again = set("one").await;
    assert!(two != one && again != one, "{one}, {two}, {again}");
}

/// A room that is new to a device, after joining it or after logging in,
/// brings its whole state along, but of the member events only the
/// account's own. The member list has everyone.
pub async fn new_rooms_bring_their_state_without_the_members(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let custom = StateEvent::with_key("org.usir.test.state", "k", json!({ "v": 1 }));
    let room = plain_room(&alice, vec![custom]).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    for n in 0..12 {
        let topic = StateEvent::new("m.room.topic", json!({ "topic": format!("topic {n}") }));
        alice.matrix.send_state(&room, topic).await.expect("send state");
    }
    invite_and_join(harness, &alice, &carol, &room).await;
    let second = harness.new_device(&alice).await;

    // Carol's join is in the timeline she gets; alice joined long before.
    for (device, own_event_is_state) in [(&carol, false), (&second, true)] {
        let items = first_items_of(harness, device, &room).await;
        let state = state_section(&items, &room);
        for (event_type, state_key) in [("m.room.create", ""), ("org.usir.test.state", "k")] {
            let found = state
                .iter()
                .filter(|event| event.event_type == event_type && event.state_key.as_deref() == Some(state_key));
            assert_eq!(found.count(), 1, "{event_type} on {}: {state:?}", device.user_id);
        }
        let members: Vec<UserId> = state.iter().filter_map(|event| member_of(event)).collect();
        let expected = if own_event_is_state {
            vec![device.user_id.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(members, expected, "the member events among the state");

        let listed = device.matrix.members(&room).await.expect("members");
        let joined = |user: &UserId| {
            let mut found = listed.iter().filter(|member| member.user_id == *user);
            found.next().map(|member| member.membership) == Some(Membership::Join)
        };
        assert!([&alice, &bob, &carol].iter().all(|a| joined(&a.user_id)), "{listed:?}");
    }
}

/// The account leaves a room and is back in it before this device syncs. That
/// sync brings what changed while the account was out, and the member list
/// is as it is by then.
pub async fn a_room_joined_again_comes_as_it_is_now(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    alice.matrix.invite(&room, &carol.user_id).await.expect("invite");
    let set_name = async |name: &str| {
        let event = StateEvent::new("m.room.name", json!({ "name": name }));
        alice.matrix.send_state(&room, event).await.expect("send state")
    };
    let before = set_name("before").await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let is_name = |item: &SyncItem, name: &EventId| match item {
        SyncItem::State(event) | SyncItem::Timeline(event) => event.event_id == *name,
        _ => false,
    };
    items_until(harness, &bob, "the name", |item| is_name(item, &before)).await;
    let carols = async || {
        let members = bob.matrix.members(&room).await.expect("members");
        let mut carols = members.iter().filter(|member| member.user_id == carol.user_id);
        carols.next().map(|member| member.membership)
    };
    assert_eq!(carols().await, Some(Membership::Invite));

    bob.matrix.leave(&room).await.expect("leave");
    alice.matrix.kick(&room, &carol.user_id, None).await.expect("kick");
    let after = set_name("after").await;
    alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
    let via = [server_of(&alice.user_id)];
    bob.matrix.join_via(&room, &via).await.expect("join");
    let items = items_until(harness, &bob, "the room", |item| is_name(item, &after)).await;
    let mut names = items
        .iter()
        .filter(|item| is_name(item, &before) || is_name(item, &after));
    assert!(names.next_back().is_some_and(|last| is_name(last, &after)), "{items:?}");
    assert_ne!(carols().await, Some(Membership::Invite));
}

/// A room takes messages only once it has a key rule, encrypted or not: a
/// server that hides the encryption of a room must not get a message in the
/// clear because the rule was not set yet.
pub async fn messages_need_a_key_rule(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    assert_eq!(alice.matrix.key_rule(&room), None);
    assert_eq!(refused_text(&alice, &room).await.code, codes::KEY_RULE_MISSING);
    register_peer(harness, &alice, &bob, &room).await;
    let event = send_text(&alice, &room, "with a rule").await;
    reads(harness, &bob, &event, "with a rule").await;

    let open = plain_room(&alice, Vec::new()).await;
    assert_eq!(refused_text(&alice, &open).await.code, codes::KEY_RULE_MISSING);
    set_rule(harness, &alice, &open, KeyRule::Unencrypted).await;
    let event = send_text(&alice, &open, "in the clear").await;
    let got = sees_first(harness, &alice, &alice, &open, &event).await;
    assert_eq!(got.encryption, EventEncryption::Plain);
    assert_eq!(got.content["body"], "in the clear");
}

/// Adversarial test 1 (WP3 acceptance item 5): the creator of a community
/// room, the server's service account, never gets a room key, even with a
/// device of its own in the room. `operator` plays the service account
/// after the server's operator logged in as it.
pub async fn community_creators_never_get_room_keys(harness: &dyn MatrixHarness) {
    let operator = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob, &carol]).await;
    // Bob joined first and sees carol join; carol has bob's join in the
    // state of the room.
    sync_until(harness, &bob, "carol's join", |item| {
        membership_event(item, &room, &carol.user_id, "join")
    })
    .await;
    for member in [&bob, &carol] {
        set_rule(harness, member, &room, its_own_space(&room)).await;
    }

    let device_alert = KeyRuleAlert::CreatorDevice {
        room_id: room.clone(),
        user_id: operator.user_id.clone(),
        device_id: operator.device_id(),
    };
    sync_until(harness, &bob, "the alert about the creator's device", |item| {
        alert(item, &device_alert)
    })
    .await;

    let event = send_text(&bob, &room, "members only").await;
    harness.check_no_to_device_from(&operator, &[&bob]).await;
    reads(harness, &carol, &event, "members only").await;
    cannot_read(harness, &operator, &[&event]).await;

    let reply = send_text(&carol, &room, "members only, too").await;
    harness.check_no_to_device_from(&operator, &[&carol]).await;
    reads(harness, &bob, &reply, "members only, too").await;
    cannot_read(harness, &operator, &[&reply]).await;
}

/// Adversarial test 2 (WP3 acceptance item 5, with WP5): a third account in
/// the room of a direct chat gets no room key from either side, and its
/// events reach neither. `carol` gets in through an invite of `alice`'s
/// client, which a dishonest server can make up as well.
pub async fn direct_chats_keep_third_accounts_out(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let carol = cross_signed_account(harness).await;
    alice.matrix.invite(&room, &carol.user_id).await.expect("invite carol");
    for (side, membership) in [(&alice, Membership::Invite), (&bob, Membership::Invite)] {
        let wanted = KeyRuleAlert::ExtraMember {
            room_id: room.clone(),
            user_id: carol.user_id.clone(),
            membership,
        };
        sync_until(harness, side, "the alert about the invite", |item| alert(item, &wanted)).await;
    }
    sync_until(harness, &carol, "the invite", |item| match item {
        SyncItem::Invited { room_id, .. } if *room_id == room => Some(()),
        _ => None,
    })
    .await;
    carol.matrix.join(&room).await.expect("carol joins");
    // Bob's next sync has no place in its timeline for the join, a state
    // event of carol's.
    for side in [&alice, &bob] {
        let wanted = KeyRuleAlert::ExtraMember {
            room_id: room.clone(),
            user_id: carol.user_id.clone(),
            membership: Membership::Join,
        };
        let is_wanted = |item: &SyncItem| alert(item, &wanted).is_some();
        for item in items_until(harness, side, "the alert about the join", is_wanted).await {
            if let SyncItem::Timeline(event) | SyncItem::State(event) = item {
                assert_ne!(event.sender, carol.user_id, "{} got {event:?}", side.user_id);
            }
        }
        if side.user_id == alice.user_id {
            for n in 0..12 {
                send_text(&alice, &room, &format!("message {n}")).await;
            }
        }
    }

    let mut members = alice.matrix.members(&room).await.expect("members");
    for member in &mut members {
        member.display_name = None;
    }
    let mut expected: Vec<Member> = [&alice, &bob, &carol]
        .into_iter()
        .map(|a| Member {
            user_id: a.user_id.clone(),
            membership: Membership::Join,
            display_name: None,
        })
        .collect();
    expected.sort_by(|a, b| a.user_id.cmp(&b.user_id));
    assert_eq!(members, expected, "the member list is not narrowed");

    let from_alice = send_text(&alice, &room, "only for bob").await;
    let from_bob = send_text(&bob, &room, "only for alice").await;
    harness.check_no_to_device_from(&carol, &[&alice, &bob]).await;
    reads(harness, &bob, &from_alice, "only for bob").await;
    reads(harness, &alice, &from_bob, "only for alice").await;
    cannot_read(harness, &carol, &[&from_alice, &from_bob]).await;

    // Carol's own message, with a room key for alice, reaches neither.
    register_peer(harness, &carol, &alice, &room).await;
    let from_carol = send_text(&carol, &room, "let me in").await;
    let marker = send_text(&bob, &room, "after carol").await;
    for side in [&alice] {
        let mut saw_carol = false;
        sync_until(harness, side, "bob's later message", |item| {
            if let SyncItem::Timeline(event) = item {
                saw_carol |= event.event_id == from_carol || event.sender == carol.user_id;
            }
            timeline_event(item, &marker)
        })
        .await;
        assert!(!saw_carol, "{} got an event of the third account", side.user_id);
    }
    let hidden = alice
        .matrix
        .event(&room, &from_carol)
        .await
        .expect_err("fetching the third account's message");
    assert_eq!(hidden.kind, ErrorKind::NotFound);
    let mut saw_carol = false;
    sync_until(harness, &bob, "bob's own later message", |item| {
        if let SyncItem::Timeline(event) = item {
            saw_carol |= event.event_id == from_carol || event.sender == carol.user_id;
        }
        timeline_event(item, &marker)
    })
    .await;
    assert!(!saw_carol, "bob got an event of the third account");
}

/// A direct chat sends nothing while the registered master key of the peer
/// is not its current one, and says so in a sync, once more only when
/// somebody asks for that; with the current key it works again.
pub async fn direct_chats_need_the_registered_master_key(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let registered = MasterKey::new("bm90IHRoZSBrZXkgb2YgYm9i");
    let wrong = KeyRule::Direct {
        peer: bob.user_id.clone(),
        master_key: registered.clone(),
    };
    alice.matrix.set_key_rule(&room, wrong).await.expect("set the key rule");
    let err = alice
        .matrix
        .send_message(
            &room,
            "m.room.message",
            json!({ "msgtype": "m.text", "body": "to the wrong key" }),
        )
        .await
        .expect_err("a message to a peer without the registered key");
    assert_eq!(err.code, codes::PEER_KEY_CHANGED);
    let changed = KeyRuleAlert::PeerKeyChanged {
        room_id: room.clone(),
        peer: bob.user_id.clone(),
        registered,
        current: master_key_of(&alice, &bob).await,
    };
    sync_until(harness, &alice, "the alert about the master key", |item| {
        alert(item, &changed)
    })
    .await;
    let says_so = async || {
        let items = alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
        items.iter().any(|item| alert(item, &changed).is_some())
    };
    assert!(!says_so().await);
    alice.matrix.repeat_alerts();
    assert!(says_so().await);
    assert!(!says_so().await);

    register_peer(harness, &alice, &bob, &room).await;
    alice.matrix.repeat_alerts();
    assert!(!says_so().await, "it is not so any more");
    let event = send_text(&alice, &room, "to the right key").await;
    sees_first(harness, &bob, &alice, &room, &event).await;
}

/// The key rule decides whether messages are encrypted, not the server.
/// `bob` plays a server that hides the room's `m.room.encryption`: `alice`
/// sees a room without it, joins and sets her rule as for any other room of
/// a direct chat or a community. Her messages must not go out.
pub async fn rooms_that_must_be_encrypted_never_send_in_the_clear(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let room = plain_room(&bob, Vec::new()).await;
    invite_and_join(harness, &bob, &alice, &room).await;

    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    let err = refused_text(&alice, &room).await;
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Conflict, codes::ROOM_NOT_ENCRYPTED)
    );

    set_rule(harness, &alice, &room, KeyRule::Unencrypted).await;
    let event = send_text(&alice, &room, "in the clear on purpose").await;
    let got = sees_first(harness, &bob, &alice, &room, &event).await;
    assert_eq!(got.encryption, EventEncryption::Plain);

    register_peer(harness, &alice, &bob, &room).await;
    assert_eq!(refused_text(&alice, &room).await.code, codes::ROOM_NOT_ENCRYPTED);
}

/// A direct chat keeps its kind of rule: a server that names its room as
/// one of a community cannot widen who gets the keys, or have the messages
/// go out in the clear. A room of a community may still turn into a direct
/// chat, for the case that the community's rule was set there first.
pub async fn direct_chats_stay_direct_chats(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &bob, &[&alice]).await;
    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    register_peer(harness, &alice, &bob, &room).await;
    let direct = alice.matrix.key_rule(&room);
    assert!(matches!(direct, Some(KeyRule::Direct { .. })), "{direct:?}");

    for rule in [its_own_space(&room), KeyRule::Unencrypted] {
        let refused = alice
            .matrix
            .set_key_rule(&room, rule)
            .await
            .expect_err("a direct chat stays one");
        assert_eq!(refused.kind, ErrorKind::InvalidInput);
        assert_eq!(alice.matrix.key_rule(&room), direct);
    }
    register_peer(harness, &bob, &alice, &room).await;
    let event = send_text(&alice, &room, "still for bob only").await;
    reads(harness, &bob, &event, "still for bob only").await;
}

/// A community that anyone could join turns encryption on: nothing goes out
/// under the old rule any more, and under the community's rule messages are
/// encrypted. `operator` plays the server's service account.
pub async fn unencrypted_rooms_send_nothing_once_encrypted(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let room = plain_room(&operator, Vec::new()).await;
    for member in [&alice, &bob] {
        invite_and_join(harness, &operator, member, &room).await;
        set_rule(harness, member, &room, KeyRule::Unencrypted).await;
    }
    let event = send_text(&alice, &room, "open to everyone").await;
    let got = sees(harness, &bob, &event).await;
    assert_eq!(got.encryption, EventEncryption::Plain);

    let encryption = StateEvent::new("m.room.encryption", json!({ "algorithm": "m.megolm.v1.aes-sha2" }));
    let switched = operator
        .matrix
        .send_state(&room, encryption)
        .await
        .expect("turn encryption on");
    sees(harness, &alice, &switched).await;
    assert_eq!(refused_text(&alice, &room).await.code, codes::KEY_RULE_MISSING);

    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    let event = send_text(&alice, &room, "members only").await;
    let got = sees_first(harness, &bob, &alice, &room, &event).await;
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );
    assert_eq!(got.content["body"], "members only");
}

/// A rule that differs from the one before it starts a new room key, so
/// nobody reads on with the earlier one; the same rule again does not. In
/// between `alice` registers a key that is not `bob`'s, as if `bob` had
/// changed keys.
pub async fn another_key_rule_starts_a_new_room_key(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let first = send_text(&alice, &room, "first").await;
    register_peer(harness, &alice, &bob, &room).await;
    let second = send_text(&alice, &room, "the same rule").await;

    let other = KeyRule::Direct {
        peer: bob.user_id.clone(),
        master_key: MasterKey::new("bm90IHRoZSBrZXkgb2YgYm9i"),
    };
    set_rule(harness, &alice, &room, other).await;
    register_peer(harness, &alice, &bob, &room).await;
    let third = send_text(&alice, &room, "another rule").await;
    reads(harness, &bob, &third, "another rule").await;

    let second_session = harness.session_of(&alice, &room, &second).await;
    assert_eq!(harness.session_of(&alice, &room, &first).await, second_session);
    assert_ne!(harness.session_of(&alice, &room, &third).await, second_session);
}

/// Even in an encrypted room matrix-sdk sends some types in the clear, and
/// of every message the `m.relates_to`. So a reaction as Matrix has it does
/// not go out there at all, whatever its type; one of our own type that
/// keeps the emoji elsewhere does.
pub async fn messages_the_server_could_read_are_refused(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let message = send_text(&bob, &room, "react to this").await;
    sees(harness, &alice, &message).await;
    let readable = json!({
        "m.relates_to": { "rel_type": "m.annotation", "event_id": message, "key": "👍" },
    });
    for event_type in NEVER_ENCRYPTED_TYPES.iter().chain(&["org.usir.test.reaction"]) {
        let err = alice
            .matrix
            .send_message(&room, event_type, readable.clone())
            .await
            .expect_err("a reaction that the server could read");
        assert_eq!(err.kind, ErrorKind::InvalidInput, "{event_type}");
    }
    let hidden = json!({
        "m.relates_to": { "rel_type": "m.reference", "event_id": message },
        "key": "👍",
    });
    let event = alice
        .matrix
        .send_message(&room, "org.usir.test.reaction", hidden.clone())
        .await
        .expect("a reaction that the server cannot read");
    let got = sees_first(harness, &bob, &alice, &room, &event).await;
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );
    assert_eq!(got.content, hidden);
}

/// A restricted join rule lets in the members of the rooms it names, the
/// way the channels of a community let in the members of its space, and
/// refuses everyone else with its own code.
pub async fn restricted_rooms_let_in_members_of_the_named_rooms(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let space = plain_room(&alice, Vec::new()).await;
    let rule = StateEvent::new(
        "m.room.join_rules",
        json!({
            "join_rule": "restricted",
            "allow": [{ "type": "m.room_membership", "room_id": space }],
        }),
    );
    let channel = plain_room(&alice, vec![rule]).await;
    let via = [server_of(&alice.user_id)];

    let refused = bob
        .matrix
        .join_via(&channel, &via)
        .await
        .expect_err("bob is in none of the named rooms");
    assert_eq!(refused.code, codes::RESTRICTED_JOIN_DENIED);
    assert_eq!(refused.kind, ErrorKind::Forbidden);

    invite_and_join(harness, &alice, &bob, &space).await;
    bob.matrix
        .join_via(&channel, &via)
        .await
        .expect("bob joins as a member of the named room");
    sync_until(harness, &alice, "bob's join", |item| {
        membership_event(item, &channel, &bob.user_id, "join")
    })
    .await;
}

/// A knock carries its reason to the members; an invite answers it.
pub async fn knocking_asks_to_join(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let rule = StateEvent::new("m.room.join_rules", json!({ "join_rule": "knock" }));
    let room = plain_room(&alice, vec![rule]).await;
    let via = [server_of(&alice.user_id)];

    let refused = bob
        .matrix
        .join_via(&room, &via)
        .await
        .expect_err("a room that takes knocks needs an invite");
    assert_eq!(refused.code, M_FORBIDDEN);

    bob.matrix
        .knock(&room, &via, Some("the answer to the question"))
        .await
        .expect("knock");
    let knock = sync_until(harness, &alice, "bob's knock", |item| {
        member_event(item, &room, &bob.user_id, "knock")
    })
    .await;
    assert_eq!(knock.content["reason"], "the answer to the question");
    let members = alice.matrix.members(&room).await.expect("members");
    assert!(
        members
            .iter()
            .any(|m| m.user_id == bob.user_id && m.membership == Membership::Knock),
        "the knock is in the member list"
    );

    invite_and_join(harness, &alice, &bob, &room).await;
    sync_until(harness, &alice, "bob's join", |item| {
        membership_event(item, &room, &bob.user_id, "join")
    })
    .await;
}

/// Every device of an account learns that the account asked to join a room.
/// A knock taken back and made again between two syncs shows as the end of
/// the first and then the second; a refusal is only an end.
pub async fn knocks_are_seen_by_every_device_of_the_knocker(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let second = harness.new_device(&bob).await;
    let rule = StateEvent::new("m.room.join_rules", json!({ "join_rule": "knock" }));
    let room = plain_room(&alice, vec![rule]).await;
    let via = [server_of(&alice.user_id)];
    let knocked = |item: &SyncItem| matches!(item, SyncItem::Knocked { room_id } if *room_id == room);
    let own_end = |item: &SyncItem| membership_event(item, &room, &bob.user_id, "leave").is_some();

    bob.matrix.knock(&room, &via, None).await.expect("knock");
    for device in [&bob, &second] {
        let items = items_until(harness, device, "the knock", knocked).await;
        assert!(!items.iter().any(own_end), "nothing ended: {items:?}");
    }

    bob.matrix.leave(&room).await.expect("take the knock back");
    bob.matrix.knock(&room, &via, None).await.expect("knock again");
    for device in [&bob, &second] {
        let items = items_until(harness, device, "the second knock", knocked).await;
        assert_eq!(items.iter().filter(|item| own_end(item)).count(), 1, "{items:?}");
    }

    sync_until(harness, &alice, "bob's knock", |item| {
        membership_event(item, &room, &bob.user_id, "knock")
    })
    .await;
    alice.matrix.kick(&room, &bob.user_id, None).await.expect("refuse");
    for device in [&bob, &second] {
        let items = items_until(harness, device, "the refusal", own_end).await;
        assert!(!items.iter().any(knocked), "no knock is left: {items:?}");
    }
}

/// The creator of a room is known from the stripped state of an invite or
/// a knock before joining, stays known after a refused knock, and is not
/// known for a room the account has nothing to do with, or was in only
/// between two syncs.
pub async fn room_creators_are_known_before_joining(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let dave = harness.new_account().await;
    let rule = StateEvent::new("m.room.join_rules", json!({ "join_rule": "knock" }));
    let room = plain_room(&alice, vec![rule]).await;
    let creator = Some(alice.user_id.clone());
    assert_eq!(known_creator(harness, &alice, &room).await, creator, "from the state");

    alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
    sync_until(harness, &bob, "the invite", |item| match item {
        SyncItem::Invited { room_id, .. } if *room_id == room => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        bob.matrix.room_creator(&room).await.expect("creator"),
        creator,
        "from the invite"
    );

    carol
        .matrix
        .knock(&room, &[server_of(&alice.user_id)], None)
        .await
        .expect("knock");
    // The stripped state of a knock comes in a sync.
    assert_eq!(known_creator(harness, &carol, &room).await, creator, "from the knock");
    alice
        .matrix
        .kick(&room, &carol.user_id, Some("refused"))
        .await
        .expect("refuse the knock");
    // A server may or may not show the knocker its leave; either way the
    // creator stays known.
    for _ in 0..harness.max_syncs() {
        let items = carol.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        if items
            .iter()
            .any(|item| membership_event(item, &room, &carol.user_id, "leave").is_some())
        {
            break;
        }
    }
    assert_eq!(
        carol.matrix.room_creator(&room).await.expect("creator"),
        creator,
        "after the refusal"
    );

    assert_eq!(dave.matrix.room_creator(&room).await.expect("creator"), None);
    let unknown = RoomId::new(format!("!nosuchroom:{}", server_of(&dave.user_id)));
    assert_eq!(dave.matrix.room_creator(&unknown).await.expect("creator"), None);

    // Nothing comes along with a join: the account was in and out again before
    // a sync said a word of the room.
    let public = StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }));
    let open = plain_room(&alice, vec![public]).await;
    let via = [server_of(&alice.user_id)];
    dave.matrix.join_via(&open, &via).await.expect("join");
    dave.matrix.leave(&open).await.expect("leave");
    assert_eq!(dave.matrix.room_creator(&open).await.expect("creator"), None);
}

/// Whoever is invited to a room or knocked on it can read what came along:
/// what the room shows of itself, the account's own member event, and that
/// of who invited it. The other state, with the other members, waits until
/// the account is in, and a room that the account has nothing to do with
/// shows nothing. An invite by another member comes as a new one.
pub async fn invites_and_knocks_come_with_some_of_the_state(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let dave = harness.new_account().await;
    let erin = harness.new_account().await;
    let shown = [
        ("m.room.join_rules", json!({ "join_rule": "knock" })),
        ("m.room.name", json!({ "name": "读书会" })),
        ("m.room.topic", json!({ "topic": "每周一本" })),
        ("m.room.avatar", json!({ "url": "mxc://usir.test/book" })),
    ];
    const HIDDEN: &str = "org.usir.test.state";
    let state = shown
        .iter()
        .map(|(event_type, content)| StateEvent::new(*event_type, content.clone()));
    let hidden = StateEvent::new(HIDDEN, json!({ "v": 1 }));
    let room = plain_room(&alice, state.chain([hidden]).collect()).await;
    invite_and_join(harness, &alice, &erin, &room).await;

    alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
    let early = bob.matrix.state(&room, "m.room.name", "").await;
    early.expect_err("known before the sync");
    sync_until(harness, &bob, "the invite", |item| invited(item, &room)).await;
    let via = [server_of(&alice.user_id)];
    carol
        .matrix
        .knock(&room, &via, Some("the answer"))
        .await
        .expect("knock");
    sync_until(harness, &carol, "the knock", |item| match item {
        SyncItem::Knocked { room_id } if *room_id == room => Some(()),
        _ => None,
    })
    .await;

    for (account, membership, inviter) in [(&bob, "invite", Some(&alice)), (&carol, "knock", None)] {
        for (event_type, content) in &shown {
            let read = account.matrix.state(&room, event_type, "").await.expect("came along");
            assert_eq!(read.as_ref(), Some(content), "{membership}: {event_type}");
        }
        let own = account.matrix.state(&room, "m.room.member", account.user_id.as_str());
        let own = own.await.expect("own member event").expect("came along");
        assert_eq!(own["membership"], membership);
        for member in [&alice, &erin] {
            let read = account.matrix.state(&room, "m.room.member", member.user_id.as_str());
            let read = read
                .await
                .expect("no error")
                .map(|content| content["membership"].clone());
            let expected = inviter.filter(|inviter| inviter.user_id == member.user_id);
            assert_eq!(
                read,
                expected.map(|_| json!("join")),
                "{membership}: {}",
                member.user_id
            );
        }
        for event_type in [HIDDEN, "m.room.power_levels", "m.room.encryption"] {
            let read = account.matrix.state(&room, event_type, "").await.expect("not there");
            assert_eq!(read, None, "{membership}: {event_type}");
        }
        account.matrix.room_state(&room).await.expect_err("not in the room");
    }
    let unknown = dave.matrix.state(&room, "m.room.name", "").await;
    assert_refused(unknown, ErrorKind::NotFound, M_NOT_FOUND, "an unknown room");

    // Another member may invite the account once more.
    erin.matrix.invite(&room, &bob.user_id).await.expect("invite again");
    sync_until(harness, &bob, "the other member's invite", |item| match item {
        SyncItem::Invited { room_id, inviter } if *room_id == room => {
            inviter.as_ref().filter(|by| **by == erin.user_id).map(drop)
        }
        _ => None,
    })
    .await;
    let read = bob.matrix.state(&room, "m.room.member", erin.user_id.as_str()).await;
    let read = read.expect("no error").expect("came along");
    assert_eq!(read["membership"], "join");

    bob.matrix.join(&room).await.expect("join");
    sync_until(harness, &bob, "the join", |item| {
        membership_event(item, &room, &bob.user_id, "join")
    })
    .await;
    let read = bob.matrix.state(&room, HIDDEN, "").await.expect("in the room");
    assert_eq!(read, Some(json!({ "v": 1 })));
}

/// The creator of `room` on `account`, syncing until it is known, at most
/// as often as the harness allows.
async fn known_creator(harness: &dyn MatrixHarness, account: &TestAccount, room: &RoomId) -> Option<UserId> {
    for _ in 0..harness.max_syncs() {
        if let Some(creator) = account.matrix.room_creator(room).await.expect("creator") {
            return Some(creator);
        }
        account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    None
}

/// Kicks and bans need the power level for them; a ban keeps the account
/// out until it is lifted, also one that was never in the room.
pub async fn kicks_and_bans(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;

    let refused = bob
        .matrix
        .kick(&room, &alice.user_id, None)
        .await
        .expect_err("bob has no power to kick");
    assert_eq!(refused.code, M_FORBIDDEN);

    alice
        .matrix
        .kick(&room, &bob.user_id, Some("off topic"))
        .await
        .expect("kick bob");
    let kick = sync_until(harness, &bob, "the kick", |item| {
        member_event(item, &room, &bob.user_id, "leave")
    })
    .await;
    assert_eq!(kick.sender, alice.user_id);
    assert_eq!(kick.content["reason"], "off topic");
    let refused = bob
        .matrix
        .join(&room)
        .await
        .expect_err("the room needs an invite again");
    assert_eq!(refused.code, M_FORBIDDEN);

    alice
        .matrix
        .ban(&room, &carol.user_id, Some("spam"))
        .await
        .expect("ban carol, who was never in the room");
    sync_until(harness, &alice, "carol's ban", |item| {
        membership_event(item, &room, &carol.user_id, "ban")
    })
    .await;
    let members = alice.matrix.complete_members(&room).await.expect("members");
    assert!(
        members
            .iter()
            .any(|m| m.user_id == carol.user_id && m.membership == Membership::Ban),
        "the ban is in the whole list"
    );
    let refused = alice
        .matrix
        .invite(&room, &carol.user_id)
        .await
        .expect_err("a banned account cannot be invited");
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Forbidden, M_BAD_STATE)
    );

    alice
        .matrix
        .unban(&room, &carol.user_id, None)
        .await
        .expect("lift the ban");
    invite_and_join(harness, &alice, &carol, &room).await;
}

/// An account that was never in a room still learns that it was banned
/// there, and that the ban was lifted.
pub async fn accounts_learn_of_their_own_bans(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    alice
        .matrix
        .ban(&room, &bob.user_id, Some("spam"))
        .await
        .expect("ban bob");
    let ban = sync_until(harness, &bob, "the ban", |item| {
        member_event(item, &room, &bob.user_id, "ban")
    })
    .await;
    assert_eq!((&ban.sender, &ban.content["reason"]), (&alice.user_id, &json!("spam")));
    alice
        .matrix
        .unban(&room, &bob.user_id, None)
        .await
        .expect("lift the ban");
    sync_until(harness, &bob, "the end of the ban", |item| {
        membership_event(item, &room, &bob.user_id, "leave")
    })
    .await;
}

/// A new device learns with its first sync where the account was removed or
/// banned, although it never had the room. Of a room that the account left
/// itself it hears nothing.
pub async fn new_devices_learn_of_removals_and_bans(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let mut rooms = Vec::new();
    for _ in 0..3 {
        let room = plain_room(&alice, Vec::new()).await;
        invite_and_join(harness, &alice, &bob, &room).await;
        rooms.push(room);
    }
    let [removed, banned, left] = &rooms[..] else {
        panic!("three rooms");
    };
    let removal = alice.matrix.kick(removed, &bob.user_id, Some("off topic")).await;
    removal.expect("kick bob");
    let ban = alice.matrix.ban(banned, &bob.user_id, Some("spam")).await;
    ban.expect("ban bob");
    bob.matrix.leave(left).await.expect("leave");

    let phone = harness.new_device(&bob).await;
    let creator = async |room: &RoomId| phone.matrix.room_creator(room).await.expect("the creator");
    for room in &rooms {
        assert_eq!(creator(room).await, None, "before the first sync");
    }
    let items = phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    for (room, membership, reason) in [(removed, "leave", "off topic"), (banned, "ban", "spam")] {
        let own = |item: &SyncItem| member_event(item, room, &bob.user_id, membership);
        let end = items.iter().find_map(own).unwrap_or_else(|| panic!("the {membership}"));
        assert_eq!((&end.sender, &end.content["reason"]), (&alice.user_id, &json!(reason)));
        assert_eq!(creator(room).await.as_ref(), Some(&alice.user_id), "{membership}");
    }
    let of_left = |item: &SyncItem| match item {
        SyncItem::State(event) | SyncItem::Timeline(event) => event.room_id == *left,
        _ => false,
    };
    assert!(!items.iter().any(of_left), "{items:?}");
    assert_eq!(creator(left).await, None, "of the room that bob left");
}

/// The whole current state of a room comes in one call, with the sender
/// and event ID of every state event. Somebody who has left gets it as it was
/// then.
pub async fn room_state_lists_every_state_event(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let request = CreateRoom {
        name: Some("all of the state".to_owned()),
        initial_state: vec![StateEvent::with_key(
            "org.usir.test.state",
            "key",
            json!({ "value": 1 }),
        )],
        ..CreateRoom::default()
    };
    let room = alice.matrix.create_room(request).await.expect("create room");
    let state = alice.matrix.room_state(&room).await.expect("room state");
    let find = |event_type: &str, state_key: &str| {
        state
            .iter()
            .find(|e| e.event_type == event_type && e.state_key.as_deref() == Some(state_key))
            .unwrap_or_else(|| panic!("{event_type} with state key {state_key:?}"))
    };
    assert_eq!(find("m.room.create", "").sender, alice.user_id);
    assert_eq!(
        find("m.room.member", alice.user_id.as_str()).content["membership"],
        "join"
    );
    assert_eq!(find("m.room.name", "").content["name"], "all of the state");
    assert_eq!(
        find("m.room.encryption", "").content["algorithm"],
        "m.megolm.v1.aes-sha2"
    );
    assert_eq!(find("org.usir.test.state", "key").content, json!({ "value": 1 }));
    for event in &state {
        assert_eq!(event.room_id, room);
        assert_eq!(event.encryption, EventEncryption::Plain);
        assert!(!event.event_id.as_str().is_empty());
    }

    let bob = harness.new_account().await;
    invite_and_join(harness, &alice, &bob, &room).await;
    bob.matrix.leave(&room).await.expect("leave");
    let name = StateEvent::new("m.room.name", json!({ "name": "later" }));
    alice.matrix.send_state(&room, name).await.expect("rename");
    let state = bob.matrix.room_state(&room).await.expect("the state from then");
    let content = |event_type: &str, state_key: &str| {
        let is_it =
            |event: &&RoomEvent| event.event_type == event_type && event.state_key.as_deref() == Some(state_key);
        state.iter().find(is_it).map(|event| event.content.clone())
    };
    assert_eq!(content("m.room.name", ""), Some(json!({ "name": "all of the state" })));
    let own = content("m.room.member", bob.user_id.as_str()).expect("the own member event");
    assert_eq!(own["membership"], "leave");
}

/// A device has the state events of a room itself, as its last sync left
/// them: those that the server has then, with the member events of everybody.
/// It keeps them when the account goes, and until the sync after coming back.
pub async fn devices_keep_the_state_events_of_their_rooms(harness: &dyn MatrixHarness) {
    const CUSTOM: &str = "org.usir.test.state";
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let custom = |key: &str, value: u32| StateEvent::with_key(CUSTOM, key, json!({ "value": value }));
    let public = StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }));
    let room = plain_room(&alice, vec![custom("a", 1), custom("b", 1), public]).await;
    let of = async |device: &TestAccount, event_type: &str| {
        let events = device.matrix.state_events(&room, event_type).await;
        let mut events = events.expect("the state events of the room");
        events.sort_by(|a, b| a.state_key.cmp(&b.state_key));
        events
    };

    alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
    sync_until(harness, &bob, "the invite", |item| invited(item, &room)).await;
    assert_eq!(of(&bob, "m.room.member").await, [], "only invited");
    bob.matrix.join(&room).await.expect("join");
    assert_eq!(of(&bob, "m.room.member").await, [], "no sync since the join");
    sync_until(harness, &bob, "the join", |item| {
        membership_event(item, &room, &bob.user_id, "join")
    })
    .await;
    let values = |events: &[RoomEvent]| -> Vec<Value> { events.iter().map(|e| e.content["value"].clone()).collect() };
    let first = of(&bob, CUSTOM).await;
    assert_eq!(values(&first), [1, 1]);

    let changed = alice.matrix.send_state(&room, custom("a", 2)).await;
    changed.expect("send state");
    alice.matrix.invite(&room, &carol.user_id).await.expect("invite");
    assert_eq!(of(&bob, CUSTOM).await, first, "as of the last sync");
    sync_until(harness, &bob, "the invite of carol", |item| {
        membership_event(item, &room, &carol.user_id, "invite")
    })
    .await;
    assert_eq!(values(&of(&bob, CUSTOM).await), [2, 1]);
    let second = harness.new_device(&bob).await;
    first_items_of(harness, &second, &room).await;
    for device in [&bob, &second] {
        for (event_type, count) in [
            (CUSTOM, 2),
            ("m.room.member", 3),
            ("m.room.create", 1),
            ("org.usir.test.none", 0),
        ] {
            let mut there = device.matrix.room_state(&room).await.expect("room state");
            there.retain(|event| event.event_type == event_type);
            there.sort_by(|a, b| a.state_key.cmp(&b.state_key));
            for event in &mut there {
                event.replaces = None;
            }
            assert_eq!(there.len(), count, "{event_type}");
            assert_eq!(of(device, event_type).await, there);
        }
    }

    let sees_own = async |membership: &str| {
        let own = |item: &SyncItem| membership_event(item, &room, &bob.user_id, membership);
        sync_until(harness, &bob, "the own membership", own).await;
    };
    bob.matrix.leave(&room).await.expect("leave");
    sees_own("leave").await;
    let members = of(&bob, "m.room.member").await;
    let of_bob = |e: &&RoomEvent| e.state_key.as_deref() == Some(bob.user_id.as_str());
    let own = members.iter().find(of_bob).expect("the own event");
    assert_eq!((members.len(), &own.content["membership"]), (3, &json!("leave")));
    let changed = alice.matrix.send_state(&room, custom("a", 3)).await;
    changed.expect("send state");
    let via = [server_of(&alice.user_id)];
    bob.matrix.join_via(&room, &via).await.expect("join again");
    assert_eq!(of(&bob, "m.room.member").await, members);
    assert_eq!(values(&of(&bob, CUSTOM).await), [2, 1]);
    let creation = bob.matrix.room_creation(&room).await.expect("proven");
    assert_eq!(creation.expect("known").creator, alice.user_id);
    sees_own("join").await;
    assert_eq!(values(&of(&bob, CUSTOM).await), [3, 1]);

    let elsewhere = plain_room(&alice, Vec::new()).await;
    let unknown = bob.matrix.state_events(&elsewhere, CUSTOM).await;
    assert_eq!(unknown.unwrap_err().kind, ErrorKind::NotFound);
}

/// The member event of `user` in `room` as the server has it now.
async fn own_look(reader: &TestAccount, room: &RoomId, user: &UserId) -> RoomEvent {
    let state = reader.matrix.room_state(room).await.expect("room state");
    let of_user = |e: &RoomEvent| e.event_type == "m.room.member" && e.state_key.as_deref() == Some(user.as_str());
    state.into_iter().find(of_user).expect("a member event")
}

fn named(name: &str) -> RoomProfile {
    RoomProfile {
        displayname: Some(name.to_owned()),
        avatar_url: None,
    }
}

/// Takes `name` in the global profile of `account`.
async fn take_name(account: &TestAccount, name: &str) {
    let taken = account.matrix.set_global_name(Some(name)).await;
    taken.expect("take another name");
}

/// An account takes a name, which everybody reads in its profile, and puts it
/// down again. One that is too long is refused and changes nothing.
pub async fn everybody_reads_the_name_of_an_account(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let name = async || {
        let name = bob.matrix.profile_field(&alice.user_id, "displayname").await;
        name.expect("read the name")
    };

    let longest = "字".repeat(256);
    for taken in ["爱丽丝", &longest] {
        take_name(&alice, taken).await;
        assert_eq!(name().await, Some(json!(taken)));
    }
    let refused = alice.matrix.set_global_name(Some(&format!("{longest}字"))).await;
    assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput);
    assert_eq!(name().await, Some(json!(longest)));

    for none in [None, Some("")] {
        take_name(&alice, "爱丽丝").await;
        let put_down = alice.matrix.set_global_name(none).await;
        put_down.expect("put the name down");
        assert_eq!(name().await, None, "{none:?}");
    }
    let again = alice.matrix.set_global_name(None).await;
    again.expect("without a name already");
}

/// The same with a picture, wherever that is.
pub async fn everybody_reads_the_picture_of_an_account(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let picture = async || {
        let picture = bob.matrix.profile_field(&alice.user_id, "avatar_url").await;
        picture.expect("read the picture")
    };

    assert_eq!(picture().await, None);
    for taken in ["mxc://usir.test/worm", "mxc://usir.test/moon"] {
        let uri = MediaUri::parse(taken).expect("an address");
        let set = alice.matrix.set_global_avatar(Some(&uri)).await;
        set.expect("take another picture");
        assert_eq!(picture().await, Some(json!(taken)));
    }
    for _ in 0..2 {
        let put_down = alice.matrix.set_global_avatar(None).await;
        put_down.expect("put the picture down");
        assert_eq!(picture().await, None);
    }
}

/// An account shows in each room as it likes, also in one that it came into
/// by a restricted join rule. What it does not set there is what its global
/// profile says, and the same again makes no new event.
pub async fn accounts_show_as_they_like_in_each_room(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    take_name(&bob, "小鲍").await;
    let space = plain_room(&alice, Vec::new()).await;
    let rule = json!({
        "join_rule": "restricted",
        "allow": [{ "type": "m.room_membership", "room_id": space }],
    });
    let channel = plain_room(&alice, vec![StateEvent::new("m.room.join_rules", rule)]).await;
    invite_and_join(harness, &alice, &bob, &space).await;
    let via = [server_of(&alice.user_id)];
    bob.matrix.join_via(&channel, &via).await.expect("join by the rule");
    for room in [&space, &channel] {
        let shown = own_look(&alice, room, &bob.user_id).await;
        assert_eq!(shown.content["displayname"], "小鲍", "the name of the profile");
    }

    let another = RoomProfile {
        displayname: Some("书虫".to_owned()),
        avatar_url: Some("mxc://usir.test/worm".to_owned()),
    };
    let set = bob.matrix.set_own_room_profile(&channel, &another).await;
    set.expect("another name and picture in the channel");
    let shown = own_look(&alice, &channel, &bob.user_id).await;
    let content = json!({ "membership": "join", "displayname": "书虫", "avatar_url": "mxc://usir.test/worm" });
    assert_eq!(shown.content, content);
    assert_eq!(shown.sender, bob.user_id);
    let elsewhere = own_look(&alice, &space, &bob.user_id).await;
    assert_eq!(elsewhere.content["displayname"], "小鲍", "only there");
    sync_until(harness, &bob, "the new name", |item| {
        member_event(item, &channel, &bob.user_id, "join").filter(|event| event.event_id == shown.event_id)
    })
    .await;
    let own = bob.matrix.state(&channel, "m.room.member", bob.user_id.as_str()).await;
    assert_eq!(own.expect("own member event"), Some(content));

    let again = bob.matrix.set_own_room_profile(&channel, &another).await;
    again.expect("the same again");
    let unchanged = own_look(&alice, &channel, &bob.user_id).await;
    assert_eq!(unchanged.event_id, shown.event_id);

    let only_named = bob.matrix.set_own_room_profile(&channel, &named("书虫")).await;
    only_named.expect("without a picture");
    let shown = own_look(&alice, &channel, &bob.user_id).await;
    assert_eq!(shown.content, json!({ "membership": "join", "displayname": "书虫" }));
    let back = bob.matrix.set_own_room_profile(&channel, &RoomProfile::default()).await;
    back.expect("back to the profile");
    let shown = own_look(&alice, &channel, &bob.user_id).await;
    assert_eq!(shown.content, json!({ "membership": "join", "displayname": "小鲍" }));
}

/// When an account takes another name in its global profile, the server
/// writes that over the names set in single rooms, and the account can set
/// them again.
pub async fn a_new_global_name_covers_the_ones_set_in_rooms(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    take_name(&alice, "爱丽丝").await;
    let one = plain_room(&alice, Vec::new()).await;
    let other = plain_room(&alice, Vec::new()).await;
    sync_until(harness, &alice, "the rooms", |item| {
        membership_event(item, &other, &alice.user_id, "join")
    })
    .await;
    alice
        .matrix
        .set_own_room_profile(&one, &named("书虫"))
        .await
        .expect("set");
    sync_until(harness, &alice, "the name set in the room", |item| {
        member_event(item, &one, &alice.user_id, "join").filter(|event| event.content["displayname"] == "书虫")
    })
    .await;

    take_name(&alice, "爱丽丝二").await;
    let mut covered = BTreeSet::new();
    for _ in 0..harness.max_syncs() {
        let items = alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        let member = |room| {
            let new = |item| member_event(item, room, &alice.user_id, "join");
            items
                .iter()
                .filter_map(new)
                .any(|event| event.content["displayname"] == "爱丽丝二")
        };
        covered.extend([&one, &other].into_iter().filter(|room| member(room)).cloned());
        if covered.len() == 2 {
            break;
        }
    }
    assert_eq!(covered.len(), 2, "the server writes it in every room");

    alice
        .matrix
        .set_own_room_profile(&one, &named("书虫"))
        .await
        .expect("set again");
    for (room, name) in [(&one, "书虫"), (&other, "爱丽丝二")] {
        let shown = own_look(&alice, room, &alice.user_id).await;
        assert_eq!(shown.content["displayname"], name);
    }
}

/// The same with another picture, which covers the name set in a room, too:
/// the server writes the whole profile there.
pub async fn a_new_global_picture_covers_what_is_set_in_rooms(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    take_name(&alice, "爱丽丝").await;
    let room = plain_room(&alice, Vec::new()).await;
    let until_shown = async |name: &str, picture: Option<&str>| {
        let content = match picture {
            Some(picture) => json!({ "membership": "join", "displayname": name, "avatar_url": picture }),
            None => json!({ "membership": "join", "displayname": name }),
        };
        sync_until(harness, &alice, "how the account shows", |item| {
            member_event(item, &room, &alice.user_id, "join").filter(|event| event.content == content)
        })
        .await;
    };
    until_shown("爱丽丝", None).await;
    let there = RoomProfile {
        displayname: Some("书虫".to_owned()),
        avatar_url: Some("mxc://usir.test/worm".to_owned()),
    };
    let set = alice.matrix.set_own_room_profile(&room, &there).await;
    set.expect("another name and picture in the room");
    until_shown("书虫", Some("mxc://usir.test/worm")).await;

    let picture = MediaUri::parse("mxc://usir.test/moon").expect("an address");
    let set = alice.matrix.set_global_avatar(Some(&picture)).await;
    set.expect("take a picture");
    until_shown("爱丽丝", Some("mxc://usir.test/moon")).await;
    let set = alice.matrix.set_global_avatar(None).await;
    set.expect("put the picture down");
    until_shown("爱丽丝", None).await;
}

/// Setting a name in a room lets nobody in, though the member event with it
/// is the same as that of a join: not one who left, not one who is invited,
/// and not a stranger, also where anybody may join.
pub async fn accounts_outside_a_room_set_nothing_there(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let dave = harness.new_account().await;
    let open = StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }));
    let room = plain_room(&alice, vec![open]).await;
    let via = [server_of(&alice.user_id)];
    bob.matrix.join_via(&room, &via).await.expect("join");
    sync_until(harness, &bob, "the join", |item| {
        membership_event(item, &room, &bob.user_id, "join")
    })
    .await;
    // On this device the account is still in the room.
    alice.matrix.kick(&room, &bob.user_id, None).await.expect("kick");
    alice.matrix.invite(&room, &carol.user_id).await.expect("invite");
    sync_until(harness, &carol, "the invite", |item| invited(item, &room)).await;

    for (who, account) in [("removed", &bob), ("invited", &carol), ("a stranger", &dave)] {
        let refused = account.matrix.set_own_room_profile(&room, &named("书虫")).await;
        assert_eq!(refused.expect_err(who).kind, ErrorKind::Forbidden, "{who}");
    }
    let state = alice.matrix.room_state(&room).await.expect("room state");
    let joined = |event: &&RoomEvent| event.event_type == "m.room.member" && event.content["membership"] == "join";
    let inside: Vec<_> = state.iter().filter(joined).map(|event| &event.sender).collect();
    assert_eq!(inside, [&alice.user_id]);
}

/// An account writes its own profile fields and anyone reads them; a field
/// that is not set and an account that does not exist both read as `None`.
pub async fn profile_fields_are_public(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let field = "org.usir.test.profile";
    let read = |reader: &TestAccount, user: &UserId| {
        let matrix = reader.matrix.clone();
        let user = user.clone();
        async move { matrix.profile_field(&user, field).await.expect("read a profile field") }
    };
    assert_eq!(read(&bob, &alice.user_id).await, None, "not set yet");

    let value = json!({ "v": 1, "items": [1, 2, 3], "text": "公开的资料" });
    alice
        .matrix
        .set_profile_field(field, Some(value.clone()))
        .await
        .expect("write a profile field");
    assert_eq!(read(&bob, &alice.user_id).await, Some(value.clone()));
    assert_eq!(
        read(&alice, &alice.user_id).await,
        Some(value),
        "the account's own field"
    );
    assert_eq!(read(&alice, &bob.user_id).await, None, "only alice wrote it");

    alice
        .matrix
        .set_profile_field(field, Some(json!("second")))
        .await
        .expect("replace the field");
    assert_eq!(read(&bob, &alice.user_id).await, Some(json!("second")));

    let localpart = alice
        .user_id
        .as_str()
        .trim_start_matches('@')
        .split(':')
        .next()
        .unwrap_or("");
    let nobody = UserId::new(format!("@{localpart}-nobody:{}", server_of(&alice.user_id)));
    assert_eq!(read(&bob, &nobody).await, None, "no such account");

    alice
        .matrix
        .set_profile_field(field, None)
        .await
        .expect("delete the field");
    assert_eq!(read(&bob, &alice.user_id).await, None, "deleted");
    alice
        .matrix
        .set_profile_field(field, None)
        .await
        .expect("deleting a field that is not set");
}

/// Profile fields keep the server's limits: no `null`, names up to 255
/// bytes, 64 KiB for the whole profile; `displayname` and `avatar_url` are
/// not written as fields.
pub async fn profile_fields_have_limits(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let refusal = |result: usir_types::Result<()>, what: &str| {
        let error = result.expect_err(what);
        (error.kind, error.code)
    };
    let invalid = |code: &str| (ErrorKind::InvalidInput, code.to_owned());

    assert_eq!(
        refusal(
            alice
                .matrix
                .set_profile_field("org.usir.test.null", Some(Value::Null))
                .await,
            "a null value"
        ),
        invalid(M_INVALID_PARAM)
    );

    let longest = format!("org.usir.test.{}", "k".repeat(255 - "org.usir.test.".len()));
    assert_eq!(longest.len(), 255);
    alice
        .matrix
        .set_profile_field(&longest, Some(json!(1)))
        .await
        .expect("a name of 255 bytes");
    assert_eq!(
        alice
            .matrix
            .profile_field(&alice.user_id, &longest)
            .await
            .expect("read it"),
        Some(json!(1))
    );
    let too_long = format!("{longest}k");
    assert_eq!(
        refusal(
            alice.matrix.set_profile_field(&too_long, Some(json!(1))).await,
            "a name of 256 bytes"
        ),
        invalid(M_KEY_TOO_LARGE)
    );
    let error = alice
        .matrix
        .profile_field(&alice.user_id, &too_long)
        .await
        .expect_err("reading a name of 256 bytes");
    assert_eq!((error.kind, error.code), invalid(M_KEY_TOO_LARGE));

    let big = json!("x".repeat(64 * 1024));
    assert_eq!(
        refusal(
            alice.matrix.set_profile_field("org.usir.test.big", Some(big)).await,
            "a profile over 64 KiB"
        ),
        invalid(M_PROFILE_TOO_LARGE)
    );
    assert_eq!(
        alice
            .matrix
            .profile_field(&alice.user_id, "org.usir.test.big")
            .await
            .expect("read"),
        None,
        "a refused field is not written"
    );

    for field in ["displayname", "avatar_url", ""] {
        let error = alice
            .matrix
            .set_profile_field(field, Some(json!("value")))
            .await
            .expect_err("not a field to write");
        assert_eq!(error.kind, ErrorKind::InvalidInput, "{field:?}");
    }
}

/// One event by its ID: decrypted when this device has its key, and only
/// as the room's history visibility shows it.
pub async fn events_by_id(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let message = send_text(&alice, &room, "fetched by its ID").await;
    sees(harness, &bob, &message).await;
    let got = bob.matrix.event(&room, &message).await.expect("fetch the message");
    assert_eq!((&got.event_id, &got.sender), (&message, &alice.user_id));
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );
    assert_eq!(got.content["body"], "fetched by its ID");
    let missing = bob
        .matrix
        .event(&room, &EventId::new("$not-an-event-of-this-room"))
        .await
        .expect_err("an unknown event");
    assert_eq!(missing.kind, ErrorKind::NotFound);

    let carol = harness.new_account().await;
    let joined_only = StateEvent::new("m.room.history_visibility", json!({ "history_visibility": "joined" }));
    let plain = plain_room(&alice, vec![joined_only]).await;
    set_rule(harness, &alice, &plain, KeyRule::Unencrypted).await;
    let early = send_text(&alice, &plain, "early").await;
    invite_and_join(harness, &alice, &carol, &plain).await;
    let hidden = carol
        .matrix
        .event(&plain, &early)
        .await
        .expect_err("from before carol joined");
    assert_eq!((hidden.kind, hidden.code.as_str()), (ErrorKind::NotFound, M_NOT_FOUND));
    let late = send_text(&alice, &plain, "late").await;
    let got = carol
        .matrix
        .event(&plain, &late)
        .await
        .expect("from after carol joined");
    assert_eq!(got.encryption, EventEncryption::Plain);
    assert_eq!(got.content["body"], "late");
}

/// A history invite hands the invitee the keys of earlier messages, a
/// plain invite does not, and a creator of the room never gets them.
pub async fn invites_hand_over_history_only_when_asked(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let erin = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob]).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    let earlier = send_text(&bob, &room, "before the invites").await;
    let since = sees(harness, &bob, &earlier).await.origin_server_ts;

    bob.matrix
        .invite_with_history(&room, &dave.user_id, since, None)
        .await
        .expect("invite with history");
    join_after_invite(harness, &dave, &room).await;
    let got = dave.matrix.event(&room, &earlier).await.expect("dave fetches it");
    assert_eq!(
        sender_of(got.clone()),
        (None, None),
        "dave got the history, and only the inviter's word for who wrote it"
    );
    assert_eq!(got.content["body"], "before the invites");

    bob.matrix.invite(&room, &erin.user_id).await.expect("plain invite");
    join_after_invite(harness, &erin, &room).await;
    let got = erin.matrix.event(&room, &earlier).await.expect("erin fetches it");
    assert_eq!(
        got.encryption,
        EventEncryption::UnableToDecrypt,
        "a plain invite hands over nothing"
    );

    let refused = bob
        .matrix
        .invite_with_history(&room, &operator.user_id, since, None)
        .await
        .expect_err("never to a creator");
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
}

/// A history invite hands over only the sessions used at or after its
/// cutoff, so the bundle of an old room stays small (#214).
pub async fn history_invites_leave_out_older_messages(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob, &carol]).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    set_rule(harness, &carol, &room, its_own_space(&room)).await;
    let older = send_text(&carol, &room, "older").await;
    let newer = send_text(&bob, &room, "newer").await;
    let seen = sees_all(harness, &bob, &[&older, &newer]).await;
    assert!(
        seen[0].origin_server_ts < seen[1].origin_server_ts,
        "the messages have distinct times"
    );

    bob.matrix
        .invite_with_history(&room, &dave.user_id, seen[1].origin_server_ts, None)
        .await
        .expect("invite with history");
    join_after_invite(harness, &dave, &room).await;
    let got = dave.matrix.event(&room, &newer).await.expect("the newer message");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );
    let got = dave.matrix.event(&room, &older).await.expect("the older message");
    assert_eq!(
        got.encryption,
        EventEncryption::UnableToDecrypt,
        "carol's session was last used before the cutoff"
    );
}

/// A history invite also hands over the sessions of messages that the
/// inviter's syncs left out (#295): after more events than a sync gives
/// (Synapse: 10 a room), as when a phone was offline, its room keys still
/// arrive but the timeline is limited. The invite pages back through the
/// gap and keeps to the cutoff there too.
pub async fn history_invites_page_back_through_gaps(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let erin = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob, &carol, &erin]).await;
    for member in [&bob, &carol, &erin] {
        set_rule(harness, member, &room, its_own_space(&room)).await;
    }
    let before = send_text(&bob, &room, "before the gap").await;
    sees(harness, &bob, &before).await;

    // Bob is offline from here on.
    let older = send_text(&erin, &room, "older, in the gap").await;
    let older_ts = sees(harness, &carol, &older).await.origin_server_ts;
    let missed = send_text(&carol, &room, "missed").await;
    let since = sees(harness, &carol, &missed).await.origin_server_ts;
    assert!(older_ts < since, "the messages have distinct times");
    let mut last = None;
    for n in 0..15 {
        let topic = StateEvent::new("m.room.topic", json!({ "topic": format!("topic {n}") }));
        last = Some(operator.matrix.send_state(&room, topic).await.expect("set the topic"));
    }
    sees(harness, &bob, &last.expect("topics")).await;

    bob.matrix
        .invite_with_history(&room, &dave.user_id, since, None)
        .await
        .expect("invite with history");
    join_after_invite(harness, &dave, &room).await;
    let got = dave.matrix.event(&room, &missed).await.expect("the missed message");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "bob handed over the session of a message his sync left out: {:?}",
        got.encryption
    );
    assert_eq!(got.content["body"], "missed");
    let got = dave.matrix.event(&room, &older).await.expect("the older message");
    assert_eq!(
        got.encryption,
        EventEncryption::UnableToDecrypt,
        "erin's session was last used before the cutoff"
    );
}

/// A member who got the history in a key bundle hands it on in its own
/// history invites: the sessions it took count as used when it took them.
pub async fn members_who_joined_with_history_pass_it_on(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob]).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    let earlier = send_text(&bob, &room, "before carol").await;
    let since = sees(harness, &bob, &earlier).await.origin_server_ts;

    bob.matrix
        .invite_with_history(&room, &carol.user_id, since, None)
        .await
        .expect("bob invites carol");
    join_after_invite(harness, &carol, &room).await;
    set_rule(harness, &carol, &room, its_own_space(&room)).await;
    carol
        .matrix
        .invite_with_history(&room, &dave.user_id, since, None)
        .await
        .expect("carol invites dave");
    join_after_invite(harness, &dave, &room).await;
    let got = dave.matrix.event(&room, &earlier).await.expect("dave fetches it");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "carol handed on what she took: {:?}",
        got.encryption
    );
}

/// A history invite right after a message hands that message over too,
/// before the inviter's device saw it come back in a sync.
pub async fn history_invites_hand_over_messages_just_sent(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob]).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    let just_sent = send_text(&bob, &room, "just sent").await;
    bob.matrix
        .invite_with_history(&room, &dave.user_id, Timestamp::from_millis(0), None)
        .await
        .expect("invite with history");
    join_after_invite(harness, &dave, &room).await;
    let got = dave.matrix.event(&room, &just_sent).await.expect("dave fetches it");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );
}

/// History invites only in community rooms: not in a direct chat, not
/// without a key rule.
pub async fn history_invites_need_a_community_rule(harness: &dyn MatrixHarness) {
    let (alice, _bob, direct) = shared_encrypted_room(harness).await;
    let carol = cross_signed_account(harness).await;
    let since = Timestamp::from_millis(0);
    let refused = alice
        .matrix
        .invite_with_history(&direct, &carol.user_id, since, None)
        .await
        .expect_err("a direct chat");
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
    let other = encrypted_room(harness, &alice, &[]).await;
    let refused = alice
        .matrix
        .invite_with_history(&other, &carol.user_id, since, None)
        .await
        .expect_err("a room without a key rule");
    assert_eq!(refused.code, codes::KEY_RULE_MISSING);
}

/// An inviter who knows the invitee's master key hands the history only to
/// devices of that identity. When the server shows another one, or none,
/// nothing is handed over and no invite goes out.
pub async fn history_invites_go_only_to_the_expected_identity(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let erin = harness.new_account().await;
    let room = encrypted_room(harness, &operator, &[&bob]).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    let earlier = send_text(&bob, &room, "before the invite").await;
    let since = sees(harness, &bob, &earlier).await.origin_server_ts;

    let daves_key = master_key_of(&bob, &dave).await;
    let another = MasterKey::new("bm90IHRoZSBrZXkgb2YgZGF2ZQ");
    for (invitee, expected) in [(&dave, &another), (&erin, &another)] {
        let refused = bob
            .matrix
            .invite_with_history(&room, &invitee.user_id, since, Some(expected))
            .await
            .expect_err("not the identity the inviter knows");
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Conflict, codes::PEER_KEY_CHANGED)
        );
    }
    let state = bob.matrix.room_state(&room).await.expect("the state of the room");
    let members: Vec<UserId> = state.iter().filter_map(member_of).collect();
    assert!(
        [&dave, &erin].iter().all(|a| !members.contains(&a.user_id)),
        "nobody was invited: {members:?}"
    );

    bob.matrix
        .invite_with_history(&room, &dave.user_id, since, Some(&daves_key))
        .await
        .expect("invite with history");
    join_after_invite(harness, &dave, &room).await;
    fetches(&dave, &room, &earlier, "before the invite").await;
}

/// Says of a server's copy, as the app does before it reports a message,
/// whether it is one of `shown`: from the same sender, with the same type and
/// content.
fn is_one_of(shown: &[RoomEvent]) -> impl Fn(&RoomEvent) -> bool + Send + Sync {
    |copy| {
        shown.iter().any(|event| {
            (&event.event_id, &event.sender) == (&copy.event_id, &copy.sender)
                && (&event.event_type, &event.content) == (&copy.event_type, &copy.content)
        })
    }
}

/// The keys of reported messages (ADR 0003): one for each, in the order
/// given. Each opens its own message and none of the others, in the same
/// session as well, whichever device gives it. A device gives none when the
/// server's copy of one is another message than the user chose.
pub async fn reported_messages_open_with_their_own_keys(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let first = send_text(&alice, &room, "first").await;
    let second = send_text(&alice, &room, "second").await;
    let third = send_text(&alice, &room, "third").await;
    let shown = sees_all(harness, &bob, &[&first, &second, &third]).await;
    let sessions = session_count(harness, &bob, &room, &[&first, &second, &third]).await;
    assert_eq!(sessions, 1, "the three messages are in one session");

    let events = [second.clone(), first.clone()];
    let keys = bob
        .crypto
        .message_keys(&room, &events, &is_one_of(&shown))
        .await
        .expect("the keys of two messages");
    let of: Vec<&EventId> = keys.iter().map(|key| &key.event_id).collect();
    assert_eq!(of, [&second, &first], "in the order given");
    for key in &keys {
        for event in [&first, &second, &third] {
            assert_eq!(
                harness.opens(&bob, &room, event, &key.key).await,
                key.event_id == *event,
                "the key of {} on {event}",
                key.event_id
            );
        }
    }
    let own = alice.crypto.message_keys(&room, &events, &is_one_of(&shown)).await;
    assert_eq!(own.expect("the sender has its own keys"), keys);

    let mut others = shown.clone();
    for event in &mut others {
        if event.event_id == first {
            event.content["body"] = json!("another text");
        }
    }
    assert_refused(
        bob.crypto.message_keys(&room, &events, &is_one_of(&others)).await,
        ErrorKind::Conflict,
        codes::EVENT_NOT_AS_SHOWN,
        "another message than the one shown",
    );

    let state = alice
        .matrix
        .send_state(&room, StateEvent::new("org.usir.test.state", json!({ "v": 1 })))
        .await
        .expect("a state event");
    let refused = bob
        .crypto
        .message_keys(&room, &[first.clone(), state], &|_| true)
        .await
        .expect_err("a state event is not encrypted");
    assert_eq!(refused.kind, ErrorKind::InvalidInput);
    let refused = bob
        .crypto
        .message_keys(&room, &[EventId::new("$not-an-event-of-this-room")], &|_| true)
        .await
        .expect_err("an unknown event");
    assert_eq!(refused.kind, ErrorKind::NotFound);
}

/// A device that got a session after its first messages has no keys for
/// those, and gives none at all rather than fewer than asked for. With the
/// room keys of a device that has it from the start it does.
pub async fn reported_messages_need_a_session_known_from_there(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&bob]).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    // The alert about the creator's device also starts a new session; it
    // comes first, so both messages below are in one session.
    let device_alert = KeyRuleAlert::CreatorDevice {
        room_id: room.clone(),
        user_id: operator.user_id.clone(),
        device_id: operator.device_id(),
    };
    sync_until(harness, &bob, "the alert about the creator's device", |item| {
        alert(item, &device_alert)
    })
    .await;
    let before = send_text(&bob, &room, "before carol").await;
    sees(harness, &bob, &before).await;
    // Not bob: his own invite would start a new session, see below.
    invite_and_join(harness, &operator, &carol, &room).await;
    sync_until(harness, &bob, "carol's join", |item| {
        membership_event(item, &room, &carol.user_id, "join")
    })
    .await;
    let after = send_text(&bob, &room, "after carol").await;
    reads(harness, &carol, &after, "after carol").await;
    let sessions = session_count(harness, &bob, &room, &[&before, &after]).await;
    assert_eq!(sessions, 1, "carol's join started no new session");

    let both = [before.clone(), after.clone()];
    for events in [&both[..1], &both[..]] {
        let refused = carol
            .crypto
            .message_keys(&room, events, &|_| true)
            .await
            .expect_err("carol has the session only from the later message");
        assert_eq!(refused.code, codes::ROOM_KEY_INDEX_UNAVAILABLE);
    }
    let bobs = bob.crypto.message_keys(&room, &both, &|_| true).await;
    let bobs = bobs.expect("bob has the session from the start");
    let carols = carol.crypto.message_keys(&room, &both[1..], &|_| true).await;
    assert_eq!(carols.expect("the later message"), bobs[1..]);

    let room_keys = backup_file::room_keys(&bob).await;
    let imported = carol.crypto.import_room_keys(room_keys).await;
    assert_eq!(imported.expect("take the room keys").taken, 1, "from the start on");
    let carols = carol.crypto.message_keys(&room, &both, &|_| true).await;
    assert_eq!(carols.expect("both messages"), bobs);

    // After an invite of its own, the client loads the whole member list
    // again for its next message and starts a new session then.
    let dave = harness.new_account().await;
    bob.matrix.invite(&room, &dave.user_id).await.expect("bob invites dave");
    let later = send_text(&bob, &room, "after bob's invite").await;
    let sessions = session_count(harness, &bob, &room, &[&after, &later]).await;
    assert_eq!(sessions, 2, "bob's invite started a new session");
}

// -- secret storage and recovery -------------------------------------------------

const DEFAULT_KEY: &str = "m.secret_storage.default_key";
const CROSS_SIGNING_SECRETS: [&str; 3] = [
    "m.cross_signing.master",
    "m.cross_signing.self_signing",
    "m.cross_signing.user_signing",
];
const BACKUP_SECRET: &str = "m.megolm_backup.v1";
const RECORD_KEY: &str = "org.usir.record_key";
const BASE58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

fn passphrase(text: &str) -> RecoverySecret {
    RecoverySecret::Passphrase(RecoveryPassphrase::new(text.to_owned()).expect("a passphrase long enough"))
}

fn new_recovery_key(account: &TestAccount) -> RecoverySecret {
    RecoverySecret::Key(account.crypto.generate_recovery_key().expect("a new recovery key"))
}

fn assert_refused<T: std::fmt::Debug>(result: usir_types::Result<T>, kind: ErrorKind, code: &str, what: &str) {
    let error = result.expect_err(what);
    assert_eq!((error.kind, error.code.as_str()), (kind, code), "{what}: {error:?}");
}

fn description_type(key_id: &str) -> String {
    format!("m.secret_storage.key.{key_id}")
}

/// The ID of the default secret storage key of `account`.
async fn default_key_id(harness: &dyn MatrixHarness, account: &TestAccount) -> String {
    let content = harness.account_data(account, DEFAULT_KEY).await.expect("a default key");
    content["key"].as_str().expect("the ID of the default key").to_owned()
}

/// The IDs of the keys that secret `name` of `account` has copies under.
async fn copy_key_ids(harness: &dyn MatrixHarness, account: &TestAccount, name: &str) -> Vec<String> {
    harness
        .account_data(account, name)
        .await
        .and_then(|content| {
            content["encrypted"]
                .as_object()
                .map(|copies| copies.keys().cloned().collect())
        })
        .unwrap_or_default()
}

/// Puts the copies of the earlier `content` of secret `name` next to its
/// current ones, as a change that stopped half-way leaves them.
async fn add_copies(harness: &dyn MatrixHarness, account: &TestAccount, name: &str, content: &Value) {
    let mut current = harness.account_data(account, name).await.expect("the secret");
    let copies = current["encrypted"].as_object_mut().expect("its copies");
    for (key_id, copy) in content["encrypted"].as_object().expect("the earlier copies") {
        copies.insert(key_id.clone(), copy.clone());
    }
    harness.put_account_data(account, name, current).await;
}

/// The master key whose private keys the device of `account` holds.
async fn held_master_key(account: &TestAccount) -> Option<MasterKey> {
    account.crypto.held_master_key().await.expect("the held master key")
}

async fn recovery_state(account: &TestAccount) -> RecoveryState {
    account.crypto.recovery_state().await.expect("the recovery state")
}

/// By what the default key of the account is known.
async fn default_key(account: &TestAccount) -> Option<RecoveryKeyCheck> {
    let key = account.crypto.default_recovery_key().await;
    key.expect("what recovers the account")
}

/// Whether the account is recovered with a passphrase.
async fn takes_passphrase(account: &TestAccount) -> bool {
    default_key(account).await.is_some_and(|key| key.passphrase.is_some())
}

/// Whether `secret` opens the key that `check` is of, on the device of
/// `account`.
async fn opens(account: &TestAccount, secret: &RecoverySecret, check: &RecoveryKeyCheck) -> bool {
    account.crypto.opens(secret, check).await.expect("no request")
}

/// By what the device of `account` knows `secret` again.
async fn check_for(account: &TestAccount, secret: &RecoverySecret) -> RecoveryKeyCheck {
    let check = account.crypto.recovery_key_check(secret).await;
    check.expect("no request")
}

/// C7 recovery with a passphrase: secret storage set up on one device gives
/// a new device of the account the private cross-signing keys, with which
/// it signs itself.
pub async fn recovery_restores_cross_signing_on_a_new_device(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    assert_eq!(recovery_state(&alice).await, RecoveryState::Disabled);
    assert!(!takes_passphrase(&alice).await, "nothing recovers it yet");
    let secret = passphrase("correct horse battery staple");
    let key = alice.crypto.enable_recovery(&secret).await.expect("enable recovery");
    assert_eq!(
        recovery_state(&alice).await,
        RecoveryState::WithoutKeyBackup,
        "no key backup"
    );
    assert!(takes_passphrase(&alice).await);
    let master_key = alice.crypto.own_cross_signing().await.expect("own state").master_key;
    assert_eq!(held_master_key(&alice).await, master_key);

    let second = harness.new_device(&alice).await;
    assert!(takes_passphrase(&second).await);
    let before = second.crypto.own_cross_signing().await.expect("before recovery");
    assert_eq!(before.master_key, master_key);
    assert!(!before.has_private_keys);
    assert!(!before.device_signed);
    assert_eq!(held_master_key(&second).await, None);
    assert_refused(
        second.crypto.recover(&passphrase("wrong horse battery staple")).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "a wrong passphrase",
    );
    assert_refused(
        second.crypto.recover(&new_recovery_key(&second)).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "a recovery key for a passphrase",
    );
    let outcome = second.crypto.recover(&secret).await.expect("recover");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
    let after = second.crypto.own_cross_signing().await.expect("after recovery");
    assert_eq!(after.master_key, master_key);
    assert!(after.has_private_keys);
    assert!(after.device_signed);
    assert_eq!(held_master_key(&second).await, master_key);

    // So does the key that the passphrase was made into.
    let third = harness.new_device(&alice).await;
    let outcome = third.crypto.recover(&RecoverySecret::Key(key)).await;
    assert_eq!(
        outcome.expect("recover with the key"),
        RecoveryOutcome::WithoutKeyBackup
    );
    assert_eq!(held_master_key(&third).await, master_key);
}

/// A generated recovery key, in Matrix's format, opens secret storage with
/// or without its spaces; other text does not, and a refusal changes
/// nothing.
pub async fn recovery_keys_open_secret_storage(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let key = alice.crypto.generate_recovery_key().expect("a recovery key");
    let text = key.expose().to_owned();
    let groups: Vec<&str> = text.split(' ').collect();
    assert_eq!(groups.len(), 12, "twelve groups");
    assert!(
        groups
            .iter()
            .all(|group| group.len() == 4 && group.bytes().all(|b| BASE58.contains(&b))),
        "groups of four base58 characters"
    );
    let other = alice.crypto.generate_recovery_key().expect("another recovery key");
    assert_ne!(other.expose(), text, "recovery keys are random");
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let spread = format!(" {}\n", text.replace(' ', "  "));
    for (typed, is_one) in [
        (text.as_str(), true),
        (&compact, true),
        (&spread, true),
        (&compact[1..], false),
        ("correct horse battery staple", false),
        ("", false),
    ] {
        let read = alice.crypto.read_recovery_key(typed).expect("no request");
        assert_eq!(read, is_one.then(|| RecoveryKey::new(typed.to_owned())), "{typed:?}");
    }
    alice
        .crypto
        .enable_recovery(&RecoverySecret::Key(key))
        .await
        .expect("enable recovery");
    assert!(!takes_passphrase(&alice).await);

    let second = harness.new_device(&alice).await;
    assert_refused(
        second.crypto.recover(&RecoverySecret::Key(other)).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "another recovery key",
    );
    assert_refused(
        second
            .crypto
            .recover(&RecoverySecret::Key(RecoveryKey::new("not a recovery key".to_owned())))
            .await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_KEY_MALFORMED,
        "text that is no recovery key",
    );
    // One character typed wrong: almost always the parity byte catches it.
    let mut typo: Vec<char> = text.chars().collect();
    typo[10] = if typo[10] == 'z' { 'y' } else { 'z' };
    let typo = RecoveryKey::new(typo.into_iter().collect());
    let error = second
        .crypto
        .recover(&RecoverySecret::Key(typo))
        .await
        .expect_err("a typo");
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    assert!(
        [codes::RECOVERY_KEY_MALFORMED, codes::RECOVERY_SECRET_WRONG].contains(&error.code.as_str()),
        "{error:?}"
    );
    assert_refused(
        second.crypto.recover(&passphrase("a passphrase for a key")).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "a passphrase for a key without one",
    );
    let unchanged = second.crypto.own_cross_signing().await.expect("after the refusals");
    assert!(!unchanged.has_private_keys);
    assert!(!unchanged.device_signed);

    let outcome = second
        .crypto
        .recover(&RecoverySecret::Key(RecoveryKey::new(compact)))
        .await
        .expect("recover with the key typed without spaces");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
    let own = second.crypto.own_cross_signing().await.expect("after recovery");
    assert!(own.has_private_keys);
    assert!(own.device_signed);
}

/// What is kept of a secret storage key tells what opened it from everything
/// else, on every device and also when the account has another key by then. So
/// does what a device makes up for a secret that opened nothing.
pub async fn a_recovery_secret_is_known_again(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    assert_eq!(default_key(&alice).await, None, "there is none");
    let secret = passphrase("correct horse battery staple");
    let key = alice.crypto.enable_recovery(&secret).await.expect("enable recovery");
    let first = default_key(&alice).await.expect("the default key");
    let iterations = first.passphrase.as_ref().map(|how| how.iterations);
    assert_eq!(iterations, Some(500_000));
    // It takes no other description than the one that the server has.
    assert_eq!(check_for(&alice, &secret).await, first);
    let description = description_type(&default_key_id(harness, &alice).await);
    let description = harness
        .account_data(&alice, &description)
        .await
        .expect("its description");
    assert_eq!(
        [&json!(first.iv), &json!(first.mac)],
        ["iv", "mac"].map(|field| &description[field])
    );
    let new = new_recovery_key(&alice);
    let changed = alice.crypto.change_recovery_secret(&secret, &new).await;
    changed.expect("another recovery secret");
    let second = default_key(&alice).await.expect("the default key");
    assert_eq!(second.passphrase, None);

    let phone = harness.new_device(&alice).await;
    let [typed, wrong] = ["correct horse battery staple", "wrong horse battery staple"].map(passphrase);
    for (secret, opened) in [
        (&typed, [true, false]),
        (&RecoverySecret::Key(key), [true, false]),
        (&wrong, [false, false]),
        (&new, [false, true]),
        (&new_recovery_key(&alice), [false, false]),
    ] {
        for (check, opened) in [&first, &second].into_iter().zip(opened) {
            assert_eq!(opens(&phone, secret, check).await, opened, "{secret:?} {check:?}");
        }
    }

    // One that has opened nothing is known by a key of its own.
    let own = check_for(&phone, &wrong).await;
    assert!(own != first && own.passphrase.is_some());
    assert!(opens(&alice, &passphrase("wrong horse battery staple"), &own).await);
    assert!(!opens(&alice, &secret, &own).await);
    let own = check_for(&phone, &new).await;
    assert!(own.passphrase.is_none() && opens(&alice, &new, &own).await);
    assert!(!opens(&alice, &wrong, &own).await);

    // Nothing opens what the app would not open either.
    for iterations in [0, 1_000_001, u64::MAX] {
        let salt = "salt".to_owned();
        let check = RecoveryKeyCheck {
            passphrase: Some(KeyDerivation { salt, iterations }),
            ..first.clone()
        };
        assert!(!opens(&phone, &typed, &check).await, "{iterations}");
    }
    for field in ["", "AAAA", "no base64!"] {
        for (iv, mac) in [(field, first.mac.as_str()), (&first.iv, field)] {
            let check = RecoveryKeyCheck {
                iv: iv.to_owned(),
                mac: mac.to_owned(),
                passphrase: None,
            };
            assert!(!opens(&phone, &new, &check).await, "{check:?}");
        }
    }
    let no_key = RecoverySecret::Key(RecoveryKey::new("not a recovery key".to_owned()));
    let code = codes::RECOVERY_KEY_MALFORMED;
    let refused = phone.crypto.recovery_key_check(&no_key).await;
    assert_refused(
        refused,
        ErrorKind::InvalidInput,
        code,
        "what to know no recovery key by",
    );
    let refused = phone.crypto.opens(&no_key, &first).await;
    assert_refused(refused, ErrorKind::InvalidInput, code, "text that is no recovery key");
}

/// A server cannot make a device derive a key with parameters the app does
/// not open (C7 `identity.md`): a huge iteration count would stall it. Such
/// a description counts as no secret storage, is refused before anything
/// is derived from the secret, and enabling recovery replaces it. From 1 to
/// 1000000 iterations are opened.
pub async fn secret_storage_needs_the_app_parameters(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    let key_id = default_key_id(harness, &alice).await;
    let event_type = description_type(&key_id);
    let description = harness
        .account_data(&alice, &event_type)
        .await
        .expect("the key description");
    let second = harness.new_device(&alice).await;

    for iterations in [1, 1_000_000] {
        let mut changed = description.clone();
        changed["passphrase"] = json!({ "algorithm": "m.pbkdf2", "salt": "salt", "iterations": iterations });
        harness.put_account_data(&alice, &event_type, changed).await;
        assert_eq!(
            recovery_state(&second).await,
            RecoveryState::WithoutKeyBackup,
            "{iterations}"
        );
        assert!(takes_passphrase(&second).await, "{iterations}");
    }

    let mut tampered = Vec::new();
    for info in [
        json!({ "algorithm": "m.pbkdf2", "salt": "salt", "iterations": 4_000_000_000_u64 }),
        json!({ "algorithm": "m.pbkdf2", "salt": "salt", "iterations": 0 }),
        json!({ "algorithm": "m.pbkdf2", "salt": "salt", "iterations": 1_000_001 }),
        json!({ "algorithm": "m.pbkdf2", "salt": "salt", "iterations": 500_000.5 }),
        json!({ "algorithm": "m.pbkdf2", "salt": "salt", "iterations": 500_000, "bits": 128 }),
        json!({ "algorithm": "org.example.scrypt", "salt": "salt", "iterations": 500_000 }),
        json!({ "algorithm": "m.pbkdf2", "salt": "s".repeat(257), "iterations": 500_000 }),
    ] {
        let mut changed = description.clone();
        changed["passphrase"] = info;
        tampered.push(changed);
    }
    let mut without_check = description.clone();
    without_check.as_object_mut().expect("an object").remove("mac");
    tampered.push(without_check);
    let mut other_algorithm = description.clone();
    other_algorithm["algorithm"] = json!("org.example.secret_storage");
    tampered.push(other_algorithm);

    for changed in &tampered {
        harness.put_account_data(&alice, &event_type, changed.clone()).await;
        assert_eq!(recovery_state(&second).await, RecoveryState::Disabled, "{changed}");
        assert!(!takes_passphrase(&second).await, "{changed}");
        for secret in [key.clone(), passphrase("a passphrase to derive")] {
            assert_refused(
                second.crypto.recover(&secret).await,
                ErrorKind::Conflict,
                codes::RECOVERY_PARAMS_REJECTED,
                &changed.to_string(),
            );
        }
    }
    harness.put_account_data(&alice, &event_type, json!({})).await;
    assert_eq!(recovery_state(&second).await, RecoveryState::Disabled);
    assert_refused(
        second.crypto.recover(&key).await,
        ErrorKind::Conflict,
        codes::RECOVERY_DISABLED,
        "an emptied description",
    );
    harness.put_account_data(&alice, &event_type, description).await;
    assert_eq!(recovery_state(&second).await, RecoveryState::WithoutKeyBackup);

    harness.put_account_data(&alice, &event_type, tampered[1].clone()).await;
    alice.crypto.enable_recovery(&key).await.expect("enable recovery again");
    assert_ne!(default_key_id(harness, &alice).await, key_id, "a new key");
    assert_eq!(harness.account_data(&alice, &event_type).await, Some(json!({})));
    let outcome = second.crypto.recover(&key).await.expect("recover");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
}

/// Only a device that holds the account's current private cross-signing
/// keys sets up secret storage.
pub async fn enabling_recovery_needs_the_private_keys(harness: &dyn MatrixHarness) {
    let carol = harness.new_account().await;
    assert_refused(
        carol.crypto.enable_recovery(&new_recovery_key(&carol)).await,
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_KEYS_MISSING,
        "an account without cross-signing",
    );
    let alice = cross_signed_account(harness).await;
    let second = harness.new_device(&alice).await;
    assert_refused(
        second.crypto.enable_recovery(&new_recovery_key(&second)).await,
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_KEYS_MISSING,
        "a device without the private keys",
    );
    assert_eq!(recovery_state(&alice).await, RecoveryState::Disabled);
    assert_refused(
        second.crypto.recover(&new_recovery_key(&second)).await,
        ErrorKind::Conflict,
        codes::RECOVERY_DISABLED,
        "no secret storage",
    );
}

/// Enabling recovery again with the same secret keeps the key. With
/// another secret it starts over: the app's secrets stay under the earlier
/// key, which a change from it then moves.
pub async fn enabling_recovery_again_starts_over(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let first = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&first).await.expect("enable recovery");
    let first_id = default_key_id(harness, &alice).await;
    alice.crypto.enable_recovery(&first).await.expect("the same again");
    assert_eq!(
        default_key_id(harness, &alice).await,
        first_id,
        "the same secret keeps its key"
    );
    let record = SecretBytes::new(b"record key".to_vec());
    alice
        .crypto
        .set_secret(&first, RECORD_KEY, &record)
        .await
        .expect("store the record key");

    let second = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&second).await.expect("start over");
    let second_id = default_key_id(harness, &alice).await;
    assert_ne!(second_id, first_id);
    for name in CROSS_SIGNING_SECRETS {
        assert_eq!(
            copy_key_ids(harness, &alice, name).await,
            std::slice::from_ref(&second_id),
            "{name}"
        );
    }
    assert_eq!(
        copy_key_ids(harness, &alice, RECORD_KEY).await,
        std::slice::from_ref(&first_id)
    );
    assert_ne!(
        harness.account_data(&alice, &description_type(&first_id)).await,
        Some(json!({})),
        "the record key still needs the first key"
    );
    assert_eq!(alice.crypto.secret(&second, RECORD_KEY).await.expect("read"), None);

    alice
        .crypto
        .change_recovery_secret(&first, &second)
        .await
        .expect("move the rest");
    assert_eq!(default_key_id(harness, &alice).await, second_id);
    assert_eq!(
        copy_key_ids(harness, &alice, RECORD_KEY).await,
        std::slice::from_ref(&second_id)
    );
    assert_eq!(
        harness.account_data(&alice, &description_type(&first_id)).await,
        Some(json!({}))
    );
    let moved = alice
        .crypto
        .secret(&second, RECORD_KEY)
        .await
        .expect("read")
        .expect("the record key");
    assert_eq!(moved.expose(), record.expose());
}

/// Changing the secret re-encrypts every secret under a new key, which
/// becomes the default, and leaves nothing under the old one.
pub async fn changing_the_recovery_secret_moves_every_secret(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let old = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&old).await.expect("enable recovery");
    let record = SecretBytes::new(b"record key of alice".to_vec());
    alice
        .crypto
        .set_secret(&old, RECORD_KEY, &record)
        .await
        .expect("store the record key");
    let old_id = default_key_id(harness, &alice).await;

    let new = passphrase("a new passphrase for alice");
    assert_refused(
        alice
            .crypto
            .change_recovery_secret(&new_recovery_key(&alice), &new)
            .await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "a wrong current secret",
    );
    alice
        .crypto
        .change_recovery_secret(&old, &new)
        .await
        .expect("change the secret");
    let new_id = default_key_id(harness, &alice).await;
    assert_ne!(new_id, old_id);
    for name in CROSS_SIGNING_SECRETS.into_iter().chain([RECORD_KEY]) {
        assert_eq!(
            copy_key_ids(harness, &alice, name).await,
            std::slice::from_ref(&new_id),
            "{name}"
        );
    }
    assert_eq!(
        harness.account_data(&alice, &description_type(&old_id)).await,
        Some(json!({}))
    );
    assert_eq!(recovery_state(&alice).await, RecoveryState::WithoutKeyBackup);
    let read = alice
        .crypto
        .secret(&new, RECORD_KEY)
        .await
        .expect("read")
        .expect("the record key");
    assert_eq!(read.expose(), record.expose());
    assert_refused(
        alice.crypto.secret(&old, RECORD_KEY).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "the old secret",
    );
}

/// A change of the secret that stopped half-way finishes when it is run
/// again with the same secrets, on any device of the account.
pub async fn interrupted_changes_can_be_run_again(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let old = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&old).await.expect("enable recovery");
    let record = SecretBytes::new(b"record key".to_vec());
    alice
        .crypto
        .set_secret(&old, RECORD_KEY, &record)
        .await
        .expect("store the record key");
    let names: Vec<&str> = CROSS_SIGNING_SECRETS.into_iter().chain([RECORD_KEY]).collect();
    let old_id = default_key_id(harness, &alice).await;
    let old_description = harness
        .account_data(&alice, &description_type(&old_id))
        .await
        .expect("the old description");
    let mut old_copies = Vec::new();
    for name in &names {
        old_copies.push(harness.account_data(&alice, name).await.expect("a secret"));
    }
    let new = new_recovery_key(&alice);
    alice
        .crypto
        .change_recovery_secret(&old, &new)
        .await
        .expect("change the secret");
    let new_id = default_key_id(harness, &alice).await;

    // Stopped after the new key became the default, before the old copies
    // and the old description went.
    harness
        .put_account_data(&alice, &description_type(&old_id), old_description.clone())
        .await;
    for (name, copies) in names.iter().zip(&old_copies) {
        add_copies(harness, &alice, name, copies).await;
    }
    alice
        .crypto
        .change_recovery_secret(&old, &new)
        .await
        .expect("run the change again");
    assert_eq!(default_key_id(harness, &alice).await, new_id);
    for name in &names {
        assert_eq!(
            copy_key_ids(harness, &alice, name).await,
            std::slice::from_ref(&new_id),
            "{name}"
        );
    }
    assert_eq!(
        harness.account_data(&alice, &description_type(&old_id)).await,
        Some(json!({}))
    );

    // Stopped before the new key became the default, as a key rotation
    // between its steps 2 and 4 (C7 `identity.md`): the new secret already
    // opens everything, from the key that the copies name.
    harness
        .put_account_data(&alice, DEFAULT_KEY, json!({ "key": old_id }))
        .await;
    harness
        .put_account_data(&alice, &description_type(&old_id), old_description)
        .await;
    for (name, copies) in names.iter().zip(&old_copies) {
        add_copies(harness, &alice, name, copies).await;
    }
    let second = harness.new_device(&alice).await;
    let outcome = second.crypto.recover(&new).await.expect("recover from the new key");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
    let read = second
        .crypto
        .secret(&new, RECORD_KEY)
        .await
        .expect("read")
        .expect("the record key");
    assert_eq!(read.expose(), record.expose());
    let third = harness.new_device(&alice).await;
    let outcome = third.crypto.recover(&old).await.expect("recover from the old key");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);

    // Run again on a device that took the private keys from secret storage.
    second
        .crypto
        .change_recovery_secret(&old, &new)
        .await
        .expect("run the change again on another device");
    assert_eq!(
        default_key_id(harness, &alice).await,
        new_id,
        "the new key of the first run"
    );
    for name in &names {
        assert_eq!(
            copy_key_ids(harness, &alice, name).await,
            std::slice::from_ref(&new_id),
            "{name}"
        );
    }
    assert_eq!(
        harness.account_data(&alice, &description_type(&old_id)).await,
        Some(json!({}))
    );
    assert_refused(
        third.crypto.secret(&old, RECORD_KEY).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "the old secret after the change",
    );
}

/// A new key backup version: its key goes into secret storage, from which a
/// new device restores it along with the cross-signing keys. Without it
/// there, or without a key backup, a recovery leaves the backup out; without
/// a cross-signing key, secret storage is incomplete and recovery fails. A
/// device whose key backup was replaced hears of that.
pub async fn key_backups_are_recovered(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let key = new_recovery_key(&alice);
    assert_refused(
        alice.crypto.reset_key_backup(&key).await,
        ErrorKind::Conflict,
        codes::RECOVERY_DISABLED,
        "a key backup without secret storage",
    );
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    assert_eq!(recovery_state(&alice).await, RecoveryState::WithoutKeyBackup);
    alice.crypto.reset_key_backup(&key).await.expect("a new key backup");
    assert_eq!(recovery_state(&alice).await, RecoveryState::Enabled);
    let key_id = default_key_id(harness, &alice).await;
    assert_eq!(copy_key_ids(harness, &alice, BACKUP_SECRET).await, [key_id]);

    let second = harness.new_device(&alice).await;
    assert_eq!(
        second.crypto.recover(&key).await.expect("recover"),
        RecoveryOutcome::Complete
    );

    harness
        .put_account_data(&alice, BACKUP_SECRET, json!({ "encrypted": {} }))
        .await;
    assert_eq!(recovery_state(&alice).await, RecoveryState::WithoutKeyBackup);
    let third = harness.new_device(&alice).await;
    assert_eq!(recovery_state(&third).await, RecoveryState::WithoutKeyBackup);
    assert_eq!(
        third
            .crypto
            .recover(&key)
            .await
            .expect("recover without the backup key"),
        RecoveryOutcome::WithoutKeyBackup
    );
    // The second device has the backup key and stores it again.
    second
        .crypto
        .enable_recovery(&key)
        .await
        .expect("enable on the second device");
    assert_eq!(recovery_state(&alice).await, RecoveryState::Enabled);

    // Its key stays in secret storage.
    let current = harness.key_backup(&alice, None).await.expect("the key backup");
    harness.delete_key_backup(&alice, &current.version).await;
    assert_eq!(recovery_state(&alice).await, RecoveryState::WithoutKeyBackup);
    alice.crypto.reset_key_backup(&key).await.expect("another key backup");
    assert_eq!(recovery_state(&alice).await, RecoveryState::Enabled);
    // The second device backs up nowhere now, and a new one says nothing of
    // the kind before it has the keys.
    assert_eq!(recovery_state(&second).await, RecoveryState::WithoutKeyBackup);
    let next = harness.new_device(&alice).await;
    assert_eq!(recovery_state(&next).await, RecoveryState::Enabled);
    let recovered = second.crypto.recover(&key).await.expect("the key of the new backup");
    assert_eq!(recovered, RecoveryOutcome::Complete);
    assert_eq!(recovery_state(&second).await, RecoveryState::Enabled);

    harness
        .put_account_data(&alice, CROSS_SIGNING_SECRETS[2], json!({ "encrypted": {} }))
        .await;
    assert_eq!(recovery_state(&alice).await, RecoveryState::Incomplete);
    let fourth = harness.new_device(&alice).await;
    assert_refused(
        fourth.crypto.recover(&key).await,
        ErrorKind::Conflict,
        codes::RECOVERY_INCOMPLETE,
        "without the user-signing key",
    );
}

/// The app's own secrets, such as the record key of C7: stored under the
/// default key, listed for changes of the key, names and values checked.
pub async fn app_secrets_in_secret_storage(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let key = new_recovery_key(&alice);
    assert_refused(
        alice.crypto.secret(&key, RECORD_KEY).await,
        ErrorKind::Conflict,
        codes::RECOVERY_DISABLED,
        "before secret storage",
    );
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    assert_eq!(alice.crypto.secret(&key, RECORD_KEY).await.expect("read"), None);
    let first = SecretBytes::new(b"first value".to_vec());
    alice.crypto.set_secret(&key, RECORD_KEY, &first).await.expect("store");
    let replaced = SecretBytes::new("第二个值".as_bytes().to_vec());
    alice
        .crypto
        .set_secret(&key, RECORD_KEY, &replaced)
        .await
        .expect("replace");
    let other = harness.new_device(&alice).await;
    let read = other
        .crypto
        .secret(&key, RECORD_KEY)
        .await
        .expect("read on another device")
        .expect("the stored value");
    assert_eq!(read.expose(), replaced.expose());
    let key_id = default_key_id(harness, &alice).await;
    assert_eq!(
        copy_key_ids(harness, &alice, RECORD_KEY).await,
        std::slice::from_ref(&key_id)
    );

    // A copy that nobody can read is not the same as none. It is replaced as
    // any other one is.
    for (part, spoiled) in [("mac", json!("A".repeat(43))), ("iv", json!(1))] {
        let mut content = harness.account_data(&alice, RECORD_KEY).await.expect("the copy");
        content["encrypted"][&key_id][part] = spoiled;
        harness.put_account_data(&alice, RECORD_KEY, content).await;
        assert_refused(
            alice.crypto.secret(&key, RECORD_KEY).await,
            ErrorKind::Conflict,
            codes::RECOVERY_INCOMPLETE,
            part,
        );
        alice.crypto.set_secret(&key, RECORD_KEY, &replaced).await.expect(part);
        let read = other.crypto.secret(&key, RECORD_KEY).await.expect(part);
        assert_eq!(read.expect(part).expose(), replaced.expose());
    }

    let largest = SecretBytes::new(vec![b'x'; 64 * 1024]);
    alice
        .crypto
        .set_secret(&key, "org.usir.test.largest", &largest)
        .await
        .expect("64 KiB");
    assert_eq!(
        harness.account_data(&alice, "org.usir.secret_names").await,
        Some(json!({ "names": [RECORD_KEY, "org.usir.test.largest"] }))
    );

    for (name, value, what) in [
        ("m.cross_signing.master", b"x".to_vec(), "a Matrix secret"),
        ("org.usir.Record", b"x".to_vec(), "upper case"),
        ("org.usir.secret_names", b"x".to_vec(), "the list of names"),
        ("org.usir.recovery", b"x".to_vec(), "what recovers the account"),
        (RECORD_KEY, vec![0xff, 0xfe], "not UTF-8"),
        (RECORD_KEY, vec![b'x'; 64 * 1024 + 1], "more than 64 KiB"),
    ] {
        assert_refused(
            alice.crypto.set_secret(&key, name, &SecretBytes::new(value)).await,
            ErrorKind::InvalidInput,
            INVALID_INPUT,
            what,
        );
    }
    assert_refused(
        alice.crypto.secret(&key, BACKUP_SECRET).await,
        ErrorKind::InvalidInput,
        INVALID_INPUT,
        "reading a Matrix secret",
    );
    assert_refused(
        alice.crypto.secret(&new_recovery_key(&alice), RECORD_KEY).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "another key",
    );
}

/// What a device notes of the account's secret storage is there for the next
/// one, as `contracts/formats/recovery-note.schema.json` writes it. It changes
/// nothing else, and what nobody can read counts as nothing.
pub async fn what_recovers_the_account_is_noted(harness: &dyn MatrixHarness) {
    const NOTE: &str = "org.usir.recovery";
    let alice = cross_signed_account(harness).await;
    assert_eq!(alice.crypto.recovery_note().await.expect("no note yet"), None);
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    assert_eq!(alice.crypto.recovery_note().await.expect("still none"), None);
    let own = alice.crypto.own_cross_signing().await.expect("the identity");
    let master_key = own.master_key.expect("a master key");
    let key_id = default_key_id(harness, &alice).await;

    let other = harness.new_device(&alice).await;
    for (key_id, noted) in [
        (Some(key_id.clone()), json!({ "master_key": master_key, "key": key_id })),
        (None, json!({ "master_key": master_key })),
    ] {
        let note = RecoveryNote {
            master_key: master_key.clone(),
            key_id,
        };
        alice.crypto.set_recovery_note(&note).await.expect("note it");
        assert_eq!(harness.account_data(&alice, NOTE).await, Some(noted));
        assert_eq!(other.crypto.recovery_note().await.expect("read it"), Some(note));
        assert_eq!(recovery_state(&alice).await, RecoveryState::WithoutKeyBackup);
    }

    // A later version may write more.
    let more = json!({ "master_key": master_key, "key": key_id, "more": [1] });
    harness.put_account_data(&alice, NOTE, more).await;
    let note = other.crypto.recovery_note().await.expect("read more");
    assert_eq!(note.expect("what it knows").key_id, Some(key_id.clone()));
    for unreadable in [
        json!({}),
        json!({ "key": key_id }),
        json!({ "master_key": 1, "key": key_id }),
        json!({ "master_key": master_key, "key": [key_id] }),
    ] {
        harness.put_account_data(&alice, NOTE, unreadable.clone()).await;
        let note = other.crypto.recovery_note().await.expect("not an error");
        assert_eq!(note, None, "{unreadable}");
    }
}

/// Secret storage with the keys of another identity (the server copied
/// another account's, or kept those of an earlier identity) changes nothing
/// on the device; enabling recovery replaces it.
pub async fn recovery_refuses_keys_of_another_identity(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let bob = cross_signed_account(harness).await;
    harness.add_key_backup(&bob).await;
    let key_id = default_key_id(harness, &alice).await;
    let copied = [
        DEFAULT_KEY.to_owned(),
        description_type(&key_id),
        BACKUP_SECRET.to_owned(),
    ]
    .into_iter()
    .chain(CROSS_SIGNING_SECRETS.map(str::to_owned));
    for event_type in copied {
        let content = harness
            .account_data(&alice, &event_type)
            .await
            .expect("alice's secret storage");
        harness.put_account_data(&bob, &event_type, content).await;
    }
    // The state comes from what is stored where, without decrypting it. The
    // first device knows that it does not back up there.
    assert_eq!(recovery_state(&bob).await, RecoveryState::WithoutKeyBackup);
    let second = harness.new_device(&bob).await;
    assert_eq!(recovery_state(&second).await, RecoveryState::Enabled);

    assert_refused(
        second.crypto.recover(&key).await,
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_MISMATCH,
        "alice's keys for bob",
    );
    let own = second.crypto.own_cross_signing().await.expect("after the refusal");
    assert!(!own.has_private_keys);
    assert!(!own.device_signed);

    // Bob's device does not hold the key of that backup, so its copy would
    // stay, and alice's key with it.
    harness.put_account_data(&bob, BACKUP_SECRET, json!({})).await;
    let bobs_key = new_recovery_key(&bob);
    bob.crypto
        .enable_recovery(&bobs_key)
        .await
        .expect("enable recovery for bob");
    assert_eq!(
        harness.account_data(&bob, &description_type(&key_id)).await,
        Some(json!({}))
    );
    assert_eq!(
        second.crypto.recover(&bobs_key).await.expect("recover"),
        RecoveryOutcome::WithoutKeyBackup
    );
}

/// The secret text of a private master key: the unpadded base64 of its
/// 32-byte seed.
fn assert_master_key_secret(secret: &SecretBytes) {
    let text = std::str::from_utf8(secret.expose()).expect("text");
    let seed = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(text)
        .expect("unpadded standard base64");
    assert_eq!(seed.len(), 32, "a 32-byte seed");
}

/// The private master key, for the signature of an identity declaration
/// (C7 `identity.md`), comes from secret storage as Matrix stores it, on any
/// device of the account; `None` without a copy under the key.
pub async fn the_master_key_comes_from_secret_storage(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let key = new_recovery_key(&alice);
    assert_refused(
        alice.crypto.cross_signing_master_secret(&key).await,
        ErrorKind::Conflict,
        codes::RECOVERY_DISABLED,
        "without secret storage",
    );
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    let master = alice
        .crypto
        .cross_signing_master_secret(&key)
        .await
        .expect("read")
        .expect("the master key");
    assert_master_key_secret(&master);

    let second = harness.new_device(&alice).await;
    let again = second
        .crypto
        .cross_signing_master_secret(&key)
        .await
        .expect("read")
        .expect("the master key");
    assert_eq!(again.expose(), master.expose());
    assert_refused(
        second
            .crypto
            .cross_signing_master_secret(&new_recovery_key(&alice))
            .await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "a secret that opens no key",
    );

    harness
        .put_account_data(&alice, CROSS_SIGNING_SECRETS[0], json!({ "encrypted": {} }))
        .await;
    assert_eq!(
        alice.crypto.cross_signing_master_secret(&key).await.expect("read"),
        None
    );
}

// -- the key backup ---------------------------------------------------------------

/// Syncs `uploader` until the server's current key backup version holds
/// `count` room keys: a device uploads the room keys it holds to the
/// version whose key it holds after a sync, the real client in the
/// background.
async fn backed_up(harness: &dyn MatrixHarness, uploader: &TestAccount, count: u64) -> KeyBackupVersion {
    for _ in 0..harness.max_syncs() {
        uploader.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        if let Some(current) = harness.key_backup(uploader, None).await
            && current.count >= count
        {
            return current;
        }
    }
    panic!(
        "the key backup of {} does not hold {count} room keys after {} syncs",
        uploader.user_id,
        harness.max_syncs()
    );
}

/// How many Megolm sessions encrypted `events` of `room`, which `account`
/// can fetch.
async fn session_count(harness: &dyn MatrixHarness, account: &TestAccount, room: &RoomId, events: &[&EventId]) -> u64 {
    let mut sessions = BTreeSet::new();
    for event in events {
        sessions.insert(harness.session_of(account, room, event).await);
    }
    u64::try_from(sessions.len()).expect("a count")
}

/// A new device of `account` that synced once and recovered the keys of
/// secret storage with `secret`, the key of the current key backup
/// version among them.
async fn recovered_device(harness: &dyn MatrixHarness, account: &TestAccount, secret: &RecoverySecret) -> TestAccount {
    let device = harness.new_device(account).await;
    device.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(
        device.crypto.recover(secret).await.expect("recover"),
        RecoveryOutcome::Complete
    );
    device
}

/// Syncs `account` until it sees `device`, a new one of its own account or of
/// another one, cross-signed: its next message, also one in a session that it
/// has used before, then gives that device the room key from there on.
async fn sees_signed(harness: &dyn MatrixHarness, account: &TestAccount, device: &TestAccount) {
    let device_id = device.device_id();
    for _ in 0..harness.max_syncs() {
        account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        let devices = account.matrix.devices(&device.user_id).await.expect("devices");
        if devices
            .iter()
            .any(|d| d.device_id == device_id && d.signed_by.is_some())
        {
            return;
        }
    }
    panic!("the new device does not get cross-signed");
}

/// `reader` fetches `event` of `room` and reads it, with `body`.
async fn fetches(reader: &TestAccount, room: &RoomId, event: &EventId, body: &str) {
    let got = reader.matrix.event(room, event).await.expect("fetch the message");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{} cannot read {body:?}: {:?}",
        reader.user_id,
        got.encryption
    );
    assert_eq!(got.content["body"], body);
}

/// `reader` fetches `event` of `room` only as ciphertext.
async fn fetches_ciphertext(reader: &TestAccount, room: &RoomId, event: &EventId) {
    let got = reader.matrix.event(room, event).await.expect("fetch the message");
    assert_eq!(
        got.encryption,
        EventEncryption::UnableToDecrypt,
        "{} has the room key",
        reader.user_id
    );
}

/// A device that recovered the key of the key backup reads earlier
/// messages only once it restores their room keys from there: the
/// sessions of the rooms it knows from its syncs, also of a room it saw
/// the account leave, but not of a room the account left before the
/// device logged in. Before its first sync it knows no rooms, and the
/// restore refuses instead of answering 0. Run again, the restore imports
/// nothing.
pub async fn room_keys_come_back_from_the_key_backup(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let from_alice = send_text(&alice, &room, "from alice").await;
    let from_bob = send_text(&bob, &room, "from bob").await;
    sees_all(harness, &alice, &[&from_alice, &from_bob]).await;
    let sessions = session_count(harness, &alice, &room, &[&from_alice, &from_bob]).await;
    assert_eq!(sessions, 2, "a session of each sender");
    // A room that the account leaves before its next device logs in.
    let left = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &left).await;
    send_text(&alice, &left, "in a room left before").await;
    alice.matrix.leave(&left).await.expect("leave");
    // A room that the account leaves once its next device knows it.
    let left_later = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &left_later).await;
    let in_left_later = send_text(&alice, &left_later, "in a room left later").await;
    backed_up(harness, &alice, sessions + 2).await;

    let second = harness.new_device(&alice).await;
    assert_eq!(
        second.crypto.recover(&key).await.expect("recover"),
        RecoveryOutcome::Complete
    );
    assert_refused(
        second.crypto.restore_room_keys_from_backup().await,
        ErrorKind::Conflict,
        codes::NOT_SYNCED,
        "a restore before the first sync",
    );
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    alice.matrix.leave(&left_later).await.expect("leave");
    sync_until(harness, &second, "the leave", |item| {
        membership_event(item, &left_later, &alice.user_id, "leave")
    })
    .await;
    fetches_ciphertext(&second, &room, &from_alice).await;
    fetches_ciphertext(&second, &room, &from_bob).await;
    fetches_ciphertext(&second, &left_later, &in_left_later).await;
    assert_eq!(
        second.crypto.restore_room_keys_from_backup().await.expect("restore"),
        sessions + 1,
        "the rooms this device knows, also the one it saw the account leave"
    );
    fetches(&second, &room, &from_alice, "from alice").await;
    fetches(&second, &room, &from_bob, "from bob").await;
    fetches(&second, &left_later, &in_left_later, "in a room left later").await;
    // A backup is no proof of who wrote what: whoever holds its key could
    // have put a session there.
    let restored = second.matrix.event(&room, &from_bob).await.expect("fetch the message");
    assert_eq!(sender_of(restored), (None, None));
    assert_eq!(
        second
            .crypto
            .restore_room_keys_from_backup()
            .await
            .expect("restore again"),
        0
    );
}

/// A message that a device cannot read opens once its key has come, here from
/// the key backup: the device hears of the key, and the message it has is
/// enough, also when the server has deleted it meanwhile. Without the key, and
/// when it has been read before, it stays as it is.
pub async fn messages_open_once_their_key_has_come(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let secret = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&secret).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&secret).await.expect("a key backup");
    let sent = send_text(&bob, &room, "from bob").await;
    let regretted = send_text(&bob, &room, "said too much").await;
    let read = sees(harness, &alice, &sent).await;
    assert_eq!(alice.matrix.look_again(&read).await, Ok(read.clone()));
    backed_up(harness, &alice, 1).await;

    let second = recovered_device(harness, &alice, &secret).await;
    let mut keys = second.matrix.room_keys();
    let sealed = second.matrix.event(&room, &sent).await.expect("fetch the message");
    assert_eq!(sealed.encryption, EventEncryption::UnableToDecrypt);
    assert_eq!(second.matrix.look_again(&sealed).await, Ok(sealed.clone()));
    let taken_back = second.matrix.event(&room, &regretted).await.expect("fetch the other");
    bob.matrix.redact(&room, &regretted).await.expect("delete it");

    let restored = second.crypto.restore_room_keys_from_backup().await;
    restored.expect("restore the room keys");
    let mut come = Vec::new();
    while let Some(Some(some)) = keys.next().now_or_never() {
        come.extend(some);
    }
    let room_key = room_key_of(&read);
    assert!(come.contains(&(room.clone(), room_key.clone())), "{come:?}");
    let opened = second.matrix.look_again(&sealed).await.expect("look again");
    assert_eq!(opened.content, read.content);
    // A backup says nothing about who wrote what.
    let from_a_backup = EventEncryption::Decrypted {
        sender_device: None,
        sender_master_key: None,
        room_key,
    };
    assert_eq!(opened.encryption, from_a_backup);
    assert_eq!(second.matrix.event(&room, &sent).await, Ok(opened.clone()));
    assert_eq!(second.matrix.look_again(&opened).await, Ok(opened));
    let opened = second.matrix.look_again(&taken_back).await.expect("look again");
    assert_eq!(opened.content["body"], "said too much");
    let gone = second.matrix.event(&room, &regretted).await;
    assert_refused(gone, ErrorKind::NotFound, codes::MESSAGE_DELETED, "a deleted message");

    let elsewhere = RoomEvent {
        room_id: RoomId::new("!elsewhere:hs1.usir.test"),
        ..sealed
    };
    assert_refused(
        second.matrix.look_again(&elsewhere).await,
        ErrorKind::NotFound,
        M_NOT_FOUND,
        "a room that this device does not know",
    );
}

/// Restoring room keys needs on this device the key of a version that the
/// server still has (an earlier one while the current one holds no room
/// keys, see `restores_take_an_earlier_version_only_while_the_current_one_is_empty`):
/// without a key backup it fails with `M_NOT_FOUND`, without such a key with
/// `USIR_MATRIX_BACKUP_KEY_MISSING`. With the key it still needs a completed
/// sync (`USIR_MATRIX_NOT_SYNCED`).
pub async fn key_backup_restores_need_the_current_key(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    assert_refused(
        alice.crypto.restore_room_keys_from_backup().await,
        ErrorKind::NotFound,
        M_NOT_FOUND,
        "a restore without a key backup",
    );
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let first = harness.key_backup(&alice, None).await.expect("the first version");
    assert_refused(
        alice.crypto.restore_room_keys_from_backup().await,
        ErrorKind::Conflict,
        codes::NOT_SYNCED,
        "a restore before the first sync, with the key",
    );
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(
        alice.crypto.restore_room_keys_from_backup().await.expect("restore"),
        0,
        "this device has every room key"
    );

    let second = harness.new_device(&alice).await;
    assert_refused(
        second.crypto.restore_room_keys_from_backup().await,
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "a restore without the backup key",
    );
    assert_eq!(
        second.crypto.recover(&key).await.expect("recover"),
        RecoveryOutcome::Complete
    );
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    alice
        .crypto
        .reset_key_backup(&key)
        .await
        .expect("another version on the first device");
    let current = harness.key_backup(&alice, None).await.expect("the second version");
    assert_ne!(current.version, first.version);
    assert_eq!(
        second
            .crypto
            .restore_room_keys_from_backup()
            .await
            .expect("a restore with the key of an earlier version, the current one empty"),
        0
    );
    harness.delete_key_backup(&alice, &first.version).await;
    assert_refused(
        second.crypto.restore_room_keys_from_backup().await,
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "a restore with the key of a version the server no longer has",
    );
}

/// A restore with the key of an earlier key backup version reads that
/// version only while the current one holds no room keys, as after a reset
/// whose answer was lost. Once another device has started the current
/// version and uploaded to it, the restore refuses with
/// `USIR_MATRIX_BACKUP_KEY_MISSING` and imports nothing, instead of reading
/// the earlier version and passing over what only the current one holds. A
/// recovery then brings the key of the current version from secret storage,
/// and the restore reads it. A device that holds that key reads it in turn
/// once a newer version with nothing in it is current.
pub async fn restores_take_an_earlier_version_only_while_the_current_one_is_empty(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let from_alice = send_text(&alice, &room, "from alice").await;
    let from_bob = send_text(&bob, &room, "from bob").await;
    sees_all(harness, &alice, &[&from_alice, &from_bob]).await;
    let sessions = session_count(harness, &alice, &room, &[&from_alice, &from_bob]).await;
    let first = backed_up(harness, &alice, sessions).await;

    // The second device holds the key of the first version; the first
    // device starts another one and uploads its room keys there.
    let second = recovered_device(harness, &alice, &key).await;
    alice
        .crypto
        .reset_key_backup(&key)
        .await
        .expect("a new version on the first device");
    let current = backed_up(harness, &alice, sessions).await;
    assert_ne!(current.version, first.version);
    assert_refused(
        second.crypto.restore_room_keys_from_backup().await,
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "a restore with the key of an earlier version while the current one holds room keys",
    );
    fetches_ciphertext(&second, &room, &from_alice).await;
    assert_eq!(
        second
            .crypto
            .recover(&key)
            .await
            .expect("recover the key of the current version"),
        RecoveryOutcome::Complete
    );
    assert_eq!(
        second
            .crypto
            .restore_room_keys_from_backup()
            .await
            .expect("restore from the current version"),
        sessions
    );
    fetches(&second, &room, &from_alice, "from alice").await;
    fetches(&second, &room, &from_bob, "from bob").await;

    // A reset whose answer was lost leaves a newer version with nothing in
    // it: a device that holds the key of the version before reads that one.
    let third = recovered_device(harness, &alice, &key).await;
    let lost = harness.add_key_backup(&alice).await;
    assert_eq!(
        harness.key_backup(&alice, None).await.map(|v| (v.version, v.count)),
        Some((lost, 0))
    );
    fetches_ciphertext(&third, &room, &from_alice).await;
    assert_eq!(
        third
            .crypto
            .restore_room_keys_from_backup()
            .await
            .expect("restore from the version before the empty one"),
        sessions
    );
    fetches(&third, &room, &from_alice, "from alice").await;
    fetches(&third, &room, &from_bob, "from bob").await;
}

/// A restore also takes, and counts, a session that this device holds only
/// from a later message index: a device that got a session's key after its
/// first message reads that message once it restores.
pub async fn restores_take_earlier_message_indexes(harness: &dyn MatrixHarness) {
    let (alice, _bob, room) = shared_encrypted_room(harness).await;
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let first = send_text(&alice, &room, "before the second device").await;
    backed_up(harness, &alice, 1).await;

    let second = harness.new_device(&alice).await;
    assert_eq!(
        second.crypto.recover(&key).await.expect("recover"),
        RecoveryOutcome::Complete
    );
    sees_signed(harness, &alice, &second).await;
    let later = send_text(&alice, &room, "after the second device").await;
    assert_eq!(
        session_count(harness, &alice, &room, &[&first, &later]).await,
        1,
        "one session for both messages"
    );
    // The first device syncs no more (see the module's notes).
    sees(harness, &second, &later).await;
    fetches(&second, &room, &later, "after the second device").await;
    fetches_ciphertext(&second, &room, &first).await;
    assert_eq!(
        second.crypto.restore_room_keys_from_backup().await.expect("restore"),
        1,
        "the session from its first message"
    );
    fetches(&second, &room, &first, "before the second device").await;
    assert_eq!(
        second
            .crypto
            .restore_room_keys_from_backup()
            .await
            .expect("restore again"),
        0
    );
}

/// Room keys restored from the key backup do not count as seen used (ADR
/// 0009): a history invite from the restoring device hands over the
/// session of a message it sent after the cutoff, but not one the backup
/// brought back whose messages it saw only before the cutoff.
pub async fn restored_room_keys_count_as_unseen(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&alice, &bob]).await;
    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let earlier = send_text(&bob, &room, "before the cutoff").await;
    sees(harness, &alice, &earlier).await;
    let topic = StateEvent::new("m.room.topic", json!({ "topic": "the cutoff" }));
    let topic = operator.matrix.send_state(&room, topic).await.expect("set the topic");
    let since = sees(harness, &alice, &topic).await.origin_server_ts;
    backed_up(harness, &alice, 1).await;

    let second = recovered_device(harness, &alice, &key).await;
    assert_eq!(second.crypto.restore_room_keys_from_backup().await.expect("restore"), 1);
    fetches(&second, &room, &earlier, "before the cutoff").await;
    set_rule(harness, &second, &room, its_own_space(&room)).await;
    let later = send_text(&second, &room, "after the cutoff").await;
    second
        .matrix
        .invite_with_history(&room, &dave.user_id, since, None)
        .await
        .expect("invite with history");
    join_after_invite(harness, &dave, &room).await;
    fetches(&dave, &room, &later, "after the cutoff").await;
    fetches_ciphertext(&dave, &room, &earlier).await;
}
