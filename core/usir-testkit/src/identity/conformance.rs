// SPDX-License-Identifier: AGPL-3.0-only

//! The identity conformance suite: [`FakeIdentity`](super::FakeIdentity)
//! and the real provider in `usir-security` must behave the same.
//!
//! Run it with
//! [`identity_conformance_tests!`](crate::identity_conformance_tests) and an
//! [`IdentityHarness`]. Both sides run it on [`FakeMatrix`] servers, in
//! memory: the harness makes the providers of the devices and stands for
//! what their servers show. A new case is an `async fn` here plus its name
//! in the macro; each starts from a harness of its own.
//!
//! Declarations are named by what they say ([`FakeDeclaration`]), by whoever
//! holds the keys they are signed with, and the harness makes them. The fake
//! server's master keys are names; [`IdentityHarness::master_key`] gives the
//! ones the providers see for them.
//!
//! A rotation is made with the harness ([`Setup::rotate`]) until the
//! interface has it, so a phone restored in the middle of one, and what
//! rotations leave in secret storage, are cases of the fake alone
//! (`tests.rs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use serde_json::{Value, json};
use usir_types::crypto::{
    CrossSigningReset, KeyRotationPrepared, OwnCrossSigning, PeerCrossSigning, RecoveryKey, RecoveryKeyCheck,
    RecoveryNote, RecoveryPassphrase, RecoverySecret, RecoveryState,
};
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    AccountKind, ChainComparison, ChainEnd, ContactAction, DeclarationStatus, IdentityCheck, IdentityEvent,
    IdentityProvider, IdentityPublicKey, IdentityVerdict, KeyIdentityCheck, KnownAccounts, MAX_ROTATIONS,
    MasterKeyBinding, MnemonicLanguage, OwnDeclaration, OwnKeyIdentity, ROTATION_NOTICE, ReauthPurpose, RecordOutcome,
    RecordedIdentity, Registration, RotationNotice, ScannedIdentity, ShownIdentity, Unsealed, codes,
};
use usir_types::matrix::{ToDeviceEvent, codes as matrix_codes};
use usir_types::secret_store::codes as store_codes;
use usir_types::{
    CryptoGateway, ErrorKind, MasterKey, MatrixGateway, Result, RoomId, SecretBytes, Timestamp, UserId, UsirError,
    canonical_json,
};

use super::{
    FakeDeclaration, MAX_DEPTH, MAX_SAFE_INTEGER, RECORD_KEY_SECRET, b64url, record_key_secret, root_id_of, word_list,
};
use crate::clock::ManualClock;
use crate::matrix::{FakeMatrix, FakeMatrixClient};

/// The server of the accounts in the cases.
pub const SERVER: &str = "hs1.usir.test";
/// Another server, for the cases with the same root ID on two.
pub const OTHER_SERVER: &str = "hs2.usir.test";
/// The time a harness's clock starts at, in milliseconds: midnight UTC.
pub const START: i64 = 1_797_465_600_000;
/// The purpose of the sealed records in the cases.
pub const CTX: &str = "usir:dm-peer:v1";
const MINUTE: Duration = Duration::from_secs(60);

/// What a conformance run needs from the implementation under test: the
/// providers of devices whose servers all show the same profiles, and the
/// controls of what the servers show and of what the interface cannot do.
#[async_trait]
pub trait IdentityHarness: Send + Sync {
    /// The provider of one device.
    type Provider: IdentityProvider;

    /// The clock of every provider, which starts at [`START`].
    fn clock(&self) -> &ManualClock;

    /// A new provider for the device with the session of `matrix` and
    /// `crypto`. It takes its random bytes from a
    /// [`SeededRng`](crate::platform::SeededRng) of `seed`, so two with the
    /// same seed make the same keys.
    fn provider(&self, matrix: Arc<dyn MatrixGateway>, crypto: Arc<dyn CryptoGateway>, seed: u64) -> Self::Provider;

    /// The master key that providers see where the fake server has `key`.
    fn master_key(&self, key: &MasterKey) -> MasterKey;

    /// The declaration in the profile of `user`.
    fn declaration(&self, user: &UserId) -> Option<FakeDeclaration>;

    /// Puts `declaration` into the profile of `user`, or removes it, as a
    /// dishonest server could. It is signed with the keys it names: whoever
    /// puts it there holds them, except for a master key that did not sign
    /// it. Of the [`FakeDeclaration::Invalid`] ones the cases use
    /// `bad_signature`.
    fn set_declaration(&self, user: &UserId, declaration: Option<FakeDeclaration>);

    /// Whether the server of `user` keeps what is written to its profile; it
    /// does by default. One that does not answers the write all the same.
    fn keep_declarations(&self, user: &UserId, keep: bool);

    /// What tells a contact that `user` replaced its key, and that this is its
    /// declaration now: `declaration`, signed as in
    /// [`Self::set_declaration`].
    fn notice(&self, user: &UserId, declaration: &FakeDeclaration) -> Value;

    /// `message` comes to the device of `provider`, encrypted, from another
    /// device.
    async fn receive(&self, provider: &Self::Provider, message: &ToDeviceEvent);

    /// Whether the profiles of the accounts on `server_name` can be fetched;
    /// they can by default.
    fn set_reachable(&self, server_name: &str, reachable: bool);

    /// The key identity of `provider`, whose account is on `server`, gets a
    /// new key at the end of its chain, as after steps 1 to 4 of a rotation
    /// (`identity.md`, "更换密钥的做法"): cross-signing is as it was, and
    /// nothing from before is under the new seed's key.
    async fn rotate_key(&self, server: &FakeMatrix, provider: &Self::Provider) -> OwnKeyIdentity;

    /// After `provider`'s device reset cross-signing and made the master key
    /// `made`: its new private keys go into secret storage under the key that
    /// the current seed opens.
    async fn store_cross_signing_keys(&self, provider: &Self::Provider, made: &MasterKey);

    /// `to` gets the key identity of `from` with its whole chain, the
    /// declaration `from` signed last and the latest that it has had, as from
    /// a backup.
    async fn copy_key_identity(&self, from: &Self::Provider, to: &Self::Provider);

    /// What `provider`'s device stores as its key identity cannot be read
    /// from now on; with `newer`, because a later version of the app wrote
    /// it.
    async fn make_key_identity_unreadable(&self, provider: &Self::Provider, newer: bool);

    /// Nobody can read the seed of `provider`'s key identity any more, as
    /// when the phone's hardware has lost the key to it.
    fn lose_seed(&self, provider: &Self::Provider);

    /// The phone of `provider` is locked from now on, or unlocked.
    fn set_phone_locked(&self, provider: &Self::Provider, locked: bool);

    /// The English mnemonic of the current key of `provider`'s key identity.
    async fn mnemonic(&self, provider: &Self::Provider) -> String;

    /// The keys of the chain of `provider`'s key identity, root key first.
    async fn chain(&self, provider: &Self::Provider) -> Vec<IdentityPublicKey>;

    /// The end of the chain that `provider` accepts for the root ID of
    /// `user`.
    async fn remembered(&self, provider: &Self::Provider, user: &UserId) -> Option<ChainEnd>;

    /// Whether the key identity's seed on `provider`'s device opens the
    /// account's secret storage; it does by default.
    fn set_storage_opens(&self, provider: &Self::Provider, opens: bool);

    /// Another device of the logged-in key identity of `provider` replaced
    /// the record key in secret storage with a new one.
    async fn reset_record_key(&self, provider: &Self::Provider);

    /// `server` shows no record key in the secret storage of the logged-in
    /// key identity of `provider`.
    async fn hide_record_key(&self, server: &FakeMatrix, provider: &Self::Provider);

    /// A newer version of the app on another device of the logged-in key
    /// identity of `provider` wrote the secret `org.usir.identity_chain` in a
    /// later version of its format.
    async fn write_newer_chain(&self, provider: &Self::Provider);

    /// Whether what [`Self::write_newer_chain`] wrote is still there.
    async fn newer_chain_is_there(&self, provider: &Self::Provider) -> bool;

    /// Whether `object` is a key-login signature (`usir:key-login:v1`) that
    /// `key` made.
    fn key_login_is_signed_by(&self, key: &IdentityPublicKey, object: &Value) -> bool;

    /// Whether `object` is a signature of a second verification
    /// (`usir:key-reauth:v1`) that `key` made.
    fn key_reauth_is_signed_by(&self, key: &IdentityPublicKey, object: &Value) -> bool;
}

/// Turns every case of the identity conformance suite into a `#[test]`. The
/// argument is an expression that creates an [`IdentityHarness`].
#[macro_export]
macro_rules! identity_conformance_tests {
    ($harness:expr) => {
        $crate::identity_conformance_tests!(@cases $harness;
            a_new_key_identity_derives_its_account_and_restores_from_its_mnemonic,
            chinese_mnemonics_read_with_and_without_spaces,
            wrong_mnemonics_fail_with_their_codes,
            the_key_identity_of_the_logged_in_account_is_not_forgotten,
            a_key_identity_that_cannot_be_read_goes_only_when_the_user_agrees,
            a_locked_phone_waits_only_with_what_needs_the_seed,
            a_locked_phone_takes_no_key_identity,
            a_lost_seed_comes_back_with_its_mnemonic,
            what_is_stored_does_not_matter_to_another_account,
            key_logins_are_signed_for_the_accounts_server_with_the_current_key,
            second_verifications_are_signed_apart_from_logins,
            a_declaration_needs_a_login_and_cross_signing,
            only_a_device_holding_the_cross_signing_keys_publishes,
            a_declaration_is_published_only_in_the_key_identitys_session,
            a_declarations_ts_follows_only_the_key_identitys_own,
            a_declaration_is_later_than_all_that_the_phone_has_had,
            another_key_has_times_of_its_own,
            a_declaration_the_server_does_not_keep_is_an_error,
            the_own_declaration_is_checked_against_the_chain_and_cross_signing,
            a_master_key_that_somebody_else_holds_is_not_declared_again,
            contacts_are_checked_against_what_is_remembered,
            an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked,
            a_new_master_key_needs_a_confirmation_and_an_old_one_warns,
            the_same_declaration_reads_the_same_each_time,
            a_confirmation_is_of_what_the_user_saw,
            declarations_fail_with_the_reason_codes,
            a_missing_declaration_warns_only_when_the_root_id_is_known,
            account_ids_say_what_kind_of_account_to_check,
            another_master_key_than_the_accepted_one_asks,
            a_master_key_used_again_is_not_verified_in_person,
            what_was_verified_in_person_is_said_after_it_changed,
            a_scan_that_does_not_fit_asks_until_the_user_decides,
            what_was_scanned_is_accepted_once_the_account_shows_it,
            a_scan_that_did_not_fit_makes_up_for_nothing_else,
            a_scan_ends_a_replacement_that_was_only_seen,
            an_unbound_key_identity_is_not_verified_when_a_later_scan_does_not_fit,
            peer_records_are_compared_in_full,
            a_restored_phone_recognises_an_old_declaration_from_the_record,
            the_root_id_on_another_account_is_only_recognised,
            a_rotation_on_one_account_counts_against_the_others,
            user_signatures_count_while_their_identity_is_held,
            no_user_signature_counts_halfway_through_a_rotation,
            a_retired_key_on_another_account_warns_whoever_saw_the_rotation,
            a_profile_that_cannot_be_fetched_is_not_a_missing_declaration,
            an_account_whose_server_is_silent_is_not_one_without_an_identity,
            verifying_in_person_is_the_way_past_a_wrong_memory,
            a_rotation_is_declared_only_after_cross_signing_is_reset,
            a_chain_secret_of_a_newer_app_is_left_alone,
            the_fork_is_not_accepted_in_person,
            an_unbound_scan_keeps_the_key_scanned,
            a_first_sight_of_the_fork_halfway,
            the_key_scanned_from_an_unbound_key_identity_waits_for_its_first_declaration,
            sealed_envelopes_are_read_within_the_limits_of_canonical_json,
            confirmations_are_events,
            the_seed_opens_secret_storage,
            the_record_key_of_a_regular_account_needs_what_the_user_types,
            the_record_key_of_a_key_identity_comes_from_secret_storage,
            the_record_key_from_before_a_rotation_counts_as_none,
            the_record_key_from_before_a_reset_counts_as_none,
            a_record_key_of_a_newer_app_is_left_alone,
            another_record_key_is_an_event,
            a_phone_knows_the_number_of_its_record_key,
            sealed_records_open_only_for_the_same_account_room_and_purpose,
            a_new_key_has_a_notice_once_it_is_declared,
            a_contact_is_looked_at_again_when_its_notice_comes,
            a_notice_finds_out_a_server_that_hides_the_new_key,
            a_notice_counts_only_from_the_account_that_it_is_of,
            another_replacement_of_the_same_key_is_a_warning_at_once,
        );
    };
    (@cases $harness:expr; $($case:ident),* $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::block_on(async {
                    let harness = $harness;
                    $crate::identity::conformance::$case(&harness).await;
                });
            }
        )*
    };
}

/// The servers and accounts of a case.
pub struct Setup<'a, H> {
    /// The harness of the case.
    pub harness: &'a H,
    /// The server [`SERVER`].
    pub server: FakeMatrix,
}

/// One device: its Matrix client and its identity provider.
pub struct Phone<'a, H: IdentityHarness> {
    harness: &'a H,
    /// Its client of the fake server.
    pub client: FakeMatrixClient,
    /// The provider under test.
    pub identity: H::Provider,
    /// The mnemonic of the key identity made on this phone, if any.
    pub mnemonic: Option<String>,
}

/// The localpart of a regular account: `u` and 16 characters.
pub fn regular(name: &str) -> String {
    format!("u{name:a<16}")
}

impl<'a, H: IdentityHarness> Setup<'a, H> {
    /// A new server without accounts.
    pub fn new(harness: &'a H) -> Self {
        Self {
            harness,
            server: FakeMatrix::new(SERVER),
        }
    }

    /// The phone of `client`, whose provider draws from `seed`.
    pub fn phone_of(&self, client: FakeMatrixClient, seed: u64) -> Phone<'a, H> {
        let crypto = Arc::new(client.clone());
        self.phone_with(client, crypto, seed)
    }

    fn phone_with(&self, client: FakeMatrixClient, crypto: Arc<dyn CryptoGateway>, seed: u64) -> Phone<'a, H> {
        Phone {
            harness: self.harness,
            identity: self.harness.provider(Arc::new(client.clone()), crypto, seed),
            client,
            mnemonic: None,
        }
    }

    /// A phone that is not logged in.
    pub fn phone(&self, seed: u64) -> Phone<'a, H> {
        self.phone_of(self.server.client(), seed)
    }

    /// A new key identity, logged in with cross-signing and a published
    /// declaration.
    pub async fn key_account(&self, seed: u64) -> Phone<'a, H> {
        self.key_account_on(&self.server, SERVER, seed).await
    }

    /// The same on `server`, called `server_name`. Phones with the same
    /// `seed` make the same keys.
    pub async fn key_account_on(&self, server: &FakeMatrix, server_name: &str, seed: u64) -> Phone<'a, H> {
        self.new_key_account(self.phone_of(server.client(), seed), server, server_name)
            .await
    }

    /// The same on this server, which shows what it wants of other accounts'
    /// cross-signing, to be told with the second answer.
    pub async fn misled_key_account(&self, seed: u64) -> (Phone<'a, H>, Arc<Seen>) {
        let client = self.server.client();
        let seen = Seen::new(&client, None);
        let phone = self.phone_with(client, seen.clone(), seed);
        (self.new_key_account(phone, &self.server, SERVER).await, seen)
    }

    async fn new_key_account(&self, mut phone: Phone<'a, H>, server: &FakeMatrix, server_name: &str) -> Phone<'a, H> {
        let new = phone
            .identity
            .create_key_identity(server_name, MnemonicLanguage::English)
            .await
            .unwrap();
        phone.mnemonic = Some(new.mnemonic.expose().to_owned());
        phone.log_in(server, &new.identity.user_id).await;
        phone.client.bootstrap_cross_signing().await.unwrap();
        phone.identity.publish_declaration().await.unwrap();
        phone
    }

    /// A regular account, logged in with cross-signing.
    pub async fn regular_account(&self, name: &str, seed: u64) -> Phone<'a, H> {
        let client = self.server.logged_in_client(&regular(name)).await;
        client.bootstrap_cross_signing().await.unwrap();
        self.phone_of(client, seed)
    }

    /// A regular account on this server whose crypto gateway also shows the
    /// accounts of `other`, as federation would.
    pub async fn federated_account(&self, name: &str, seed: u64, other: &FakeMatrix) -> Phone<'a, H> {
        let observer = other.logged_in_client(&regular("observer")).await;
        self.account_seeing(name, seed, Some(observer)).await.0
    }

    /// A regular account whose server shows what it wants of other accounts'
    /// cross-signing, to be told with the second answer.
    pub async fn misled_account(&self, name: &str, seed: u64) -> (Phone<'a, H>, Arc<Seen>) {
        self.account_seeing(name, seed, None).await
    }

    async fn account_seeing(
        &self,
        name: &str,
        seed: u64,
        other: Option<FakeMatrixClient>,
    ) -> (Phone<'a, H>, Arc<Seen>) {
        let home = self.server.logged_in_client(&regular(name)).await;
        home.bootstrap_cross_signing().await.unwrap();
        let seen = Seen::new(&home, other);
        (self.phone_with(home, seen.clone(), seed), seen)
    }

    /// The account of `phone` resets its cross-signing on a new phone,
    /// which holds the new keys: the key identity is restored there from its
    /// mnemonic and declares the new master key. The old phone is no longer
    /// signed.
    pub async fn reset_on_new_device(&self, phone: &Phone<'_, H>, seed: u64) -> Phone<'a, H> {
        let client = self.server.replace_identity(&phone.user_id()).unwrap();
        let mut new = self.phone_of(client, seed);
        let mnemonic = phone.mnemonic.clone().expect("a key identity made on this phone");
        new.identity.restore_key_identity(&mnemonic, SERVER).await.unwrap();
        new.identity.publish_declaration().await.unwrap();
        new.mnemonic = Some(mnemonic);
        new
    }

    /// The phone resets its account's cross-signing itself, after a second
    /// verification: it holds the new keys, and the account's other phones
    /// are no longer signed. Returns the master key it made.
    pub async fn reset_cross_signing(&self, phone: &Phone<'_, H>) -> MasterKey {
        let made = phone.client.start_cross_signing_reset().await.unwrap();
        let CrossSigningReset::NeedsReauth { uia_session } = phone.client.submit_cross_signing_reset().await.unwrap()
        else {
            panic!("the account has cross-signing");
        };
        let credential = self.server.reauth_credential(&phone.user_id(), &uia_session).unwrap();
        phone.client.finish_cross_signing_reset(&credential).await.unwrap();
        self.harness.master_key(&made)
    }

    /// Step 5 of a rotation up to the declaration, as the app does it on the
    /// phone that rotated, or on one restored halfway: it resets
    /// cross-signing, puts the new keys under the current seed's key and
    /// declares its chain with the new master key.
    pub async fn go_on_with_rotation(&self, phone: &Phone<'_, H>) {
        let made = self.reset_cross_signing(phone).await;
        self.harness.store_cross_signing_keys(&phone.identity, &made).await;
        phone.identity.publish_declaration().await.unwrap();
    }

    /// The key identity of `phone` rotates its key as the app does: one
    /// longer chain, declared with a new master key.
    pub async fn rotate(&self, phone: &Phone<'_, H>) {
        self.harness.rotate_key(&self.server, &phone.identity).await;
        self.go_on_with_rotation(phone).await;
    }

    /// The key identity of `phone` on a new phone that holds no
    /// cross-signing keys, restored from a backup. For an account whose
    /// phone the server replaced: the fake server never lists that one again.
    pub async fn on_a_new_phone(&self, phone: &Phone<'_, H>, seed: u64) -> Phone<'a, H> {
        let new = self.phone(seed);
        new.log_in(&self.server, &phone.user_id()).await;
        self.harness.copy_key_identity(&phone.identity, &new.identity).await;
        new
    }

    /// `to`, another phone of the account of `from`, takes the private
    /// cross-signing keys that `from` holds, as a phone does that is restored
    /// from the mnemonic: out of secret storage, which the seed opens.
    pub async fn recover_from(&self, from: &Phone<'_, H>, to: &Phone<'_, H>) {
        let secret = from.identity.recovery_secret().await.unwrap();
        from.client.enable_recovery(&secret).await.unwrap();
        to.client.recover(&secret).await.unwrap();
    }

    /// The server gives the account `user` a master key it controls, as it
    /// can: no device of the account holds it or is signed by it.
    pub async fn server_master_key(&self, user: &UserId) -> MasterKey {
        let impostor = self.server.replace_identity(user).unwrap();
        self.harness
            .master_key(&impostor.own_cross_signing().await.unwrap().master_key.unwrap())
    }

    /// A master key that no account has.
    pub fn master_key(&self, name: &str) -> MasterKey {
        self.harness.master_key(&made_up(name))
    }

    /// A key that is in no chain of the test: the root key of a stranger.
    pub async fn stranger_key(&self, seed: u64) -> IdentityPublicKey {
        let stranger = self.phone(seed);
        let new = stranger
            .identity
            .create_key_identity(SERVER, MnemonicLanguage::English)
            .await
            .unwrap();
        new.identity.root_key
    }
}

impl<H: IdentityHarness> Phone<'_, H> {
    /// Logs in to the account `user` of `server` on this phone.
    pub async fn log_in(&self, server: &FakeMatrix, user: &UserId) {
        let login = server.login_token(user.localpart().unwrap());
        self.client
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .unwrap();
    }

    /// The account it is logged in to.
    pub fn user_id(&self) -> UserId {
        self.client.session().unwrap().user_id
    }

    /// The account's master key.
    pub async fn master_key(&self) -> MasterKey {
        self.harness
            .master_key(&self.client.own_cross_signing().await.unwrap().master_key.unwrap())
    }

    /// The keys of its key identity's chain, root key first.
    pub async fn chain(&self) -> Vec<IdentityPublicKey> {
        self.harness.chain(&self.identity).await
    }

    /// The end of the chain it accepts for the root ID of `user`.
    pub async fn remembered(&self, user: &UserId) -> Option<ChainEnd> {
        self.harness.remembered(&self.identity, user).await
    }

    /// What the user QR code on this phone carries, scanned in person: the
    /// account's master key and, for a key identity, its current key.
    pub async fn scan(&self) -> ScannedIdentity {
        ScannedIdentity {
            master_key: self.master_key().await,
            current_key: self
                .identity
                .own_key_identity()
                .await
                .unwrap()
                .map(|own| own.current_key),
        }
    }

    /// Checks `user`.
    pub async fn check(&self, user: &UserId) -> IdentityCheck {
        self.identity.check_contact(user).await.unwrap()
    }

    /// Confirms what `check` showed the user.
    pub async fn confirm(&self, check: &IdentityCheck) -> IdentityCheck {
        let shown = check.shown().expect("a master key to confirm");
        self.identity.confirm_contact(&check.user_id, &shown).await.unwrap()
    }
}

/// The fake server's name for a master key that no account has.
fn made_up(name: &str) -> MasterKey {
    MasterKey::new(format!("fakemasterkey-{name}"))
}

/// The cross-signing that an account sees: also that of the accounts on the
/// other server, and what its own server makes up.
pub struct Seen {
    home: FakeMatrixClient,
    other: Option<FakeMatrixClient>,
    /// The master keys that the server shows instead of the real ones.
    made_up: Mutex<HashMap<UserId, Option<MasterKey>>>,
    /// Every account is signed with the user-signing key of the own one.
    signed: Mutex<bool>,
}

impl Seen {
    fn new(home: &FakeMatrixClient, other: Option<FakeMatrixClient>) -> Arc<Self> {
        Arc::new(Self {
            home: home.clone(),
            other,
            made_up: Mutex::default(),
            signed: Mutex::default(),
        })
    }

    /// From now on the server shows for every account a signature that was
    /// made with the user-signing key of the own account: by the user on
    /// another device, or by whoever else holds that key.
    pub fn sign_everyone(&self) {
        *self.signed.lock().unwrap() = true;
    }

    /// The server shows the master key called `name` for `user` from now on
    /// ([`Setup::master_key`]), or with `None` that it has no cross-signing.
    pub fn show(&self, user: &UserId, name: Option<&str>) {
        self.made_up.lock().unwrap().insert(user.clone(), name.map(made_up));
    }

    /// The server shows the real master key of `user` again.
    pub fn show_the_real_one(&self, user: &UserId) {
        self.made_up.lock().unwrap().remove(user);
    }
}

#[async_trait]
impl CryptoGateway for Seen {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        self.home.bootstrap_cross_signing().await
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        self.home.own_cross_signing().await
    }

    async fn held_master_key(&self) -> Result<Option<MasterKey>> {
        self.home.held_master_key().await
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        self.fetch_peer_cross_signing(user).await
    }

    async fn fetch_peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        if let Some(master_key) = self.made_up.lock().unwrap().get(user).cloned() {
            return Ok(PeerCrossSigning {
                master_key,
                verified: false,
            });
        }
        let peer = match &self.other {
            Some(other) if user.server_name() == Some(OTHER_SERVER) => other.fetch_peer_cross_signing(user).await?,
            _ => self.home.fetch_peer_cross_signing(user).await?,
        };
        let signed = *self.signed.lock().unwrap() && !self.home.paused_for_key_rotation()?;
        Ok(PeerCrossSigning {
            verified: peer.verified || signed,
            ..peer
        })
    }

    fn read_recovery_key(&self, text: &str) -> Result<Option<RecoveryKey>> {
        self.home.read_recovery_key(text)
    }

    async fn recovery_state(&self) -> Result<RecoveryState> {
        self.home.recovery_state().await
    }

    async fn default_recovery_key(&self) -> Result<Option<RecoveryKeyCheck>> {
        self.home.default_recovery_key().await
    }

    async fn default_recovery_key_id(&self) -> Result<Option<String>> {
        self.home.default_recovery_key_id().await
    }

    async fn recovery_note(&self) -> Result<Option<RecoveryNote>> {
        self.home.recovery_note().await
    }

    async fn set_recovery_note(&self, note: &RecoveryNote) -> Result<()> {
        self.home.set_recovery_note(note).await
    }

    async fn opens(&self, secret: &RecoverySecret, check: &RecoveryKeyCheck) -> Result<bool> {
        self.home.opens(secret, check).await
    }

    async fn recovery_key_check(&self, secret: &RecoverySecret) -> Result<RecoveryKeyCheck> {
        self.home.recovery_key_check(secret).await
    }

    async fn enable_recovery(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        self.home.enable_recovery(secret).await
    }

    async fn secret(&self, recovery: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        self.home.secret(recovery, name).await
    }

    async fn set_secret(&self, recovery: &RecoverySecret, name: &str, value: &SecretBytes) -> Result<()> {
        self.home.set_secret(recovery, name, value).await
    }

    async fn cross_signing_master_secret(&self, recovery: &RecoverySecret) -> Result<Option<SecretBytes>> {
        self.home.cross_signing_master_secret(recovery).await
    }

    async fn prepare_key_rotation(
        &self,
        current: &RecoverySecret,
        new: &RecoverySecret,
        chain: &canonical_json::Value,
    ) -> Result<KeyRotationPrepared> {
        self.home.prepare_key_rotation(current, new, chain).await
    }

    async fn set_default_recovery_key(&self, new: &RecoverySecret) -> Result<()> {
        self.home.set_default_recovery_key(new).await
    }

    async fn store_cross_signing_keys(&self, recovery: &RecoverySecret, master_key: &MasterKey) -> Result<()> {
        self.home.store_cross_signing_keys(recovery, master_key).await
    }
}

/// The key identity part of a check of one.
pub fn key_part(check: &IdentityCheck) -> &KeyIdentityCheck {
    check.key_identity.as_ref().expect("a key identity")
}

/// How the valid declaration of a check compares.
pub fn valid(check: &IdentityCheck) -> (ChainComparison, MasterKeyBinding) {
    match &key_part(check).declaration {
        DeclarationStatus::Valid { chain, master_key, .. } => (*chain, *master_key),
        other => panic!("not valid: {other:?}"),
    }
}

/// Why the declaration of a check fails.
pub fn reason(check: &IdentityCheck) -> String {
    match &key_part(check).declaration {
        DeclarationStatus::Invalid { reason } => reason.clone(),
        other => panic!("not invalid: {other:?}"),
    }
}

/// The chain end remembered, as a check of a key identity says.
pub fn remembered(check: &IdentityCheck) -> Option<ChainEnd> {
    key_part(check).remembered.clone()
}

/// A chain of `length` rotations that ends with `key`.
pub fn end(length: u32, key: &IdentityPublicKey) -> ChainEnd {
    ChainEnd {
        length,
        key: key.clone(),
    }
}

/// A declaration made by whoever holds the keys of `chain` and the private
/// key of `master_key`.
pub fn declared(
    user: &UserId,
    chain: &[IdentityPublicKey],
    master_key: &MasterKey,
    ts: i64,
) -> Option<FakeDeclaration> {
    Some(FakeDeclaration::Signed {
        user_id: user.clone(),
        chain: chain.to_vec(),
        master_key: master_key.clone(),
        master_signed: true,
        ts,
    })
}

/// A declaration made by whoever holds the keys of `chain` but not the
/// private key of `master_key`: its `master_sig` does not check out.
pub fn forged(user: &UserId, chain: &[IdentityPublicKey], master_key: &MasterKey, ts: i64) -> Option<FakeDeclaration> {
    Some(FakeDeclaration::Signed {
        user_id: user.clone(),
        chain: chain.to_vec(),
        master_key: master_key.clone(),
        master_signed: false,
        ts,
    })
}

/// When a declaration was made.
pub fn declared_ts(declaration: Option<FakeDeclaration>) -> i64 {
    match declaration {
        Some(FakeDeclaration::Signed { ts, .. }) => ts,
        other => panic!("no signed declaration: {other:?}"),
    }
}

/// The event of a confirmation.
pub fn confirmation(
    user: &UserId,
    master_key: &MasterKey,
    chain_end: Option<ChainEnd>,
    declaration_ts: Option<i64>,
    in_person: bool,
) -> IdentityEvent {
    IdentityEvent::ContactConfirmed {
        user_id: user.clone(),
        master_key: master_key.clone(),
        chain_end,
        declaration_ts,
        in_person,
    }
}

/// `content` as the notice of `sender` that its key was replaced.
pub fn notice_of(sender: &UserId, content: Value) -> ToDeviceEvent {
    ToDeviceEvent {
        sender: sender.clone(),
        sender_device: None,
        sender_key: None,
        sender_master_key: None,
        event_type: ROTATION_NOTICE.to_owned(),
        content,
    }
}

/// The kind and the code of an error.
pub fn code(error: UsirError) -> (ErrorKind, String) {
    (error.kind, error.code)
}

/// What opens the secret storage of a regular account: a recovery password.
pub fn passphrase(text: &str) -> RecoverySecret {
    RecoverySecret::Passphrase(RecoveryPassphrase::new(text.to_owned()).unwrap())
}

/// The events sent so far.
pub fn drain(events: &mut BoxStream<'static, IdentityEvent>) -> Vec<IdentityEvent> {
    let mut received = Vec::new();
    while let Some(Some(event)) = events.next().now_or_never() {
        received.push(event);
    }
    received
}

/// A new key identity derives its account ID on the server's name, and its
/// mnemonic restores it.
pub async fn a_new_key_identity_derives_its_account_and_restores_from_its_mnemonic<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(1);
    assert_eq!(phone.identity.own_key_identity().await.unwrap(), None);
    let new = phone
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    let identity = new.identity.clone();
    assert_eq!(identity.root_key, identity.current_key);
    assert_eq!(identity.rotations, 0);
    assert!(root_id_of(&identity.user_id).is_some());
    assert_eq!(identity.user_id.server_name(), Some(SERVER));
    assert_eq!(new.mnemonic.expose().split(' ').count(), 12);
    assert_eq!(phone.identity.own_key_identity().await.unwrap(), Some(identity.clone()));

    let again = phone
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap_err();
    assert_eq!(code(again), (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.into()));
    // The same mnemonic again is no conflict.
    let same = phone
        .identity
        .restore_key_identity(new.mnemonic.expose(), SERVER)
        .await
        .unwrap();
    assert_eq!(same, identity);
    // Another one is, and changes nothing.
    let other = setup.phone(4).identity;
    let other = other
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    let refused = phone
        .identity
        .restore_key_identity(other.mnemonic.expose(), SERVER)
        .await
        .unwrap_err();
    assert_eq!(code(refused), (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.into()));
    assert_eq!(phone.identity.own_key_identity().await.unwrap(), Some(identity.clone()));

    let fresh = setup.phone(2);
    let spaced = format!("  {}\n", new.mnemonic.expose().replace(' ', "\t "));
    assert_eq!(
        fresh.identity.restore_key_identity(&spaced, SERVER).await.unwrap(),
        identity
    );

    // The same key on another server: another account, the same root ID.
    fresh.identity.forget_key_identity().await.unwrap();
    assert_eq!(fresh.identity.own_key_identity().await.unwrap(), None);
    let elsewhere = fresh
        .identity
        .restore_key_identity(new.mnemonic.expose(), OTHER_SERVER)
        .await
        .unwrap();
    assert_eq!(elsewhere.root_key, identity.root_key);
    assert_ne!(elsewhere.user_id, identity.user_id);
    assert_eq!(root_id_of(&elsewhere.user_id), root_id_of(&identity.user_id));

    // Server names in lower case, as signatures name them.
    for server_name in ["HS1.usir.test", "", "hs1 usir"] {
        let other = setup.phone(3);
        let error = other
            .identity
            .create_key_identity(server_name, MnemonicLanguage::English)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput, "{server_name:?}");
        let error = other
            .identity
            .restore_key_identity(new.mnemonic.expose(), server_name)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput, "{server_name:?}");
    }
}

/// Chinese mnemonics read with and without spaces.
pub async fn chinese_mnemonics_read_with_and_without_spaces<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(4);
    let new = phone
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::ChineseSimplified)
        .await
        .unwrap();
    assert_eq!(new.mnemonic.language(), MnemonicLanguage::ChineseSimplified);
    let words = new.mnemonic.expose();
    assert!(!words.is_ascii());
    for text in [words.to_owned(), words.replace(' ', "")] {
        let fresh = setup.phone(5);
        let restored = fresh.identity.restore_key_identity(&text, SERVER).await.unwrap();
        assert_eq!(restored, new.identity);
    }
}

/// Each kind of wrong mnemonic has its own code.
pub async fn wrong_mnemonics_fail_with_their_codes<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(6);
    let new = phone
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    let words: Vec<&str> = new.mnemonic.expose().split(' ').collect();
    let fresh = setup.phone(7);
    let restore = |text: String| {
        let identity = &fresh.identity;
        async move { code(identity.restore_key_identity(&text, SERVER).await.unwrap_err()) }
    };
    assert_eq!(
        restore(words[..11].join(" ")).await,
        (ErrorKind::InvalidInput, codes::MNEMONIC_WORD_COUNT.into())
    );
    let mut unknown = words.clone();
    unknown[3] = "usir";
    assert_eq!(
        restore(unknown.join(" ")).await,
        (ErrorKind::InvalidInput, codes::MNEMONIC_UNKNOWN_WORD.into())
    );
    let mut mixed = words.clone();
    mixed[0] = "的";
    assert_eq!(
        restore(mixed.join(" ")).await,
        (ErrorKind::InvalidInput, codes::MNEMONIC_UNKNOWN_WORD.into())
    );
    // The last bit of the last word is a checksum bit.
    let mut changed = words.clone();
    let list = word_list(MnemonicLanguage::English);
    let last = list.iter().position(|w| *w == words[11]).unwrap();
    changed[11] = list[last ^ 1];
    assert_eq!(
        restore(changed.join(" ")).await,
        (ErrorKind::InvalidInput, codes::MNEMONIC_CHECKSUM.into())
    );
    assert_eq!(fresh.identity.own_key_identity().await.unwrap(), None);
}

/// The key identity of the logged-in account is not removed.
pub async fn the_key_identity_of_the_logged_in_account_is_not_forgotten<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(10).await;
    let in_use = alice.identity.forget_key_identity().await.unwrap_err();
    assert_eq!(code(in_use), (ErrorKind::Conflict, codes::KEY_IDENTITY_IN_USE.into()));
    assert!(alice.identity.own_key_identity().await.unwrap().is_some());

    // Logged in to another account, it can go.
    let carol = setup.regular_account("carol", 11).await;
    carol
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    carol.identity.forget_key_identity().await.unwrap();
    assert_eq!(carol.identity.own_key_identity().await.unwrap(), None);
    // Nothing to forget is no error.
    carol.identity.forget_key_identity().await.unwrap();
}

/// A key identity that is stored but cannot be read is neither used nor taken
/// for none: everything that needs it says so, and nothing is written over
/// it. Once the user agrees it goes, unless a later version of the app wrote
/// it, and the mnemonic brings the key identity back.
pub async fn a_key_identity_that_cannot_be_read_goes_only_when_the_user_agrees<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let bob = setup.regular_account("bob", 340).await.user_id();
    let room = RoomId::new("!dm:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    for (seed, newer, kind, expected) in [
        (341, false, ErrorKind::Internal, codes::KEY_IDENTITY_UNREADABLE),
        (342, true, ErrorKind::Unsupported, codes::KEY_IDENTITY_NEWER),
    ] {
        let alice = setup.key_account(seed).await;
        let mnemonic = alice.mnemonic.clone().unwrap();
        let identity = &alice.identity;
        identity.set_up_record_key(None).await.unwrap();
        let before = identity.own_key_identity().await.unwrap();
        let sealed = identity.seal(CTX, &room, &record).await.unwrap();
        alice.check(&bob).await;

        // One that can be read is not for this.
        let refused = identity.discard_unreadable_key_identity().await.unwrap_err();
        let readable = (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.to_owned());
        assert_eq!(code(refused), readable);
        assert_eq!(identity.own_key_identity().await.unwrap(), before);

        setup.harness.make_key_identity_unreadable(identity, newer).await;
        let expected = (kind, expected.to_owned());
        let answers = [
            identity.own_key_identity().await.map(drop),
            identity.recovery_secret().await.map(drop),
            identity
                .create_key_identity(SERVER, MnemonicLanguage::English)
                .await
                .map(drop),
            identity.restore_key_identity(&mnemonic, SERVER).await.map(drop),
            identity.forget_key_identity().await,
            identity.sign_key_login(&[1; 32]).await.map(drop),
            identity
                .sign_key_reauth(&[1; 32], ReauthPurpose::MatrixUia)
                .await
                .map(drop),
            identity.publish_declaration().await,
            identity.check_own_declaration().await.map(drop),
            identity.set_up_record_key(None).await,
            identity.seal(CTX, &room, &record).await.map(drop),
            identity.unseal(CTX, &room, &sealed).await.map(drop),
            // Whose signatures count depends on the current key.
            identity.check_contact(&bob).await.map(drop),
            identity.last_check(&bob).await.map(drop),
        ];
        for (n, answer) in answers.into_iter().enumerate() {
            assert_eq!(code(answer.unwrap_err()), expected, "answer {n}");
        }

        if newer {
            let refused = identity.discard_unreadable_key_identity().await.unwrap_err();
            assert_eq!(code(refused), expected);
            assert_eq!(code(identity.own_key_identity().await.unwrap_err()), expected);
            continue;
        }
        identity.discard_unreadable_key_identity().await.unwrap();
        assert_eq!(identity.own_key_identity().await.unwrap(), None);
        // Nothing is stored any more, and that is fine as well.
        identity.discard_unreadable_key_identity().await.unwrap();
        let restored = identity.restore_key_identity(&mnemonic, SERVER).await.unwrap();
        assert_eq!(Some(restored), before);
        let published = identity.check_own_declaration().await.unwrap();
        assert_eq!(published, OwnDeclaration::Published);
        let opened = identity.unseal(CTX, &room, &sealed).await.unwrap();
        assert_eq!(opened, Unsealed::Record(record.clone()));
    }
}

/// What needs the seed of the key identity `identity`, which is logged in and
/// has a record key.
async fn with_the_seed(identity: &impl IdentityProvider) -> [Result<()>; 4] {
    [
        identity.recovery_secret().await.map(drop),
        identity.sign_key_login(&[1; 32]).await.map(drop),
        identity
            .sign_key_reauth(&[1; 32], ReauthPurpose::MatrixUia)
            .await
            .map(drop),
        identity.set_up_record_key(None).await,
    ]
}

/// A record that a key identity's device has sealed.
struct SealedBefore {
    room: RoomId,
    record: Value,
    sealed: Value,
}

impl SealedBefore {
    /// Seals one on `phone`, whose account gets a record key.
    async fn on(phone: &Phone<'_, impl IdentityHarness>) -> Self {
        phone.identity.set_up_record_key(None).await.unwrap();
        let room = RoomId::new("!dm:hs1.usir.test");
        let record = json!({ "v": 1, "room_id": room.as_str() });
        let sealed = phone.identity.seal(CTX, &room, &record).await.unwrap();
        Self { room, record, sealed }
    }

    async fn is_read_on(&self, phone: &Phone<'_, impl IdentityHarness>) {
        let opened = phone.identity.unseal(CTX, &self.room, &self.sealed).await.unwrap();
        assert_eq!(opened, Unsealed::Record(self.record.clone()));
    }

    /// `phone`, whose declaration is published, does all that comes with
    /// messages from `contact` and needs no seed.
    async fn comes_in_on(&self, phone: &Phone<'_, impl IdentityHarness>, contact: &UserId, own: &OwnKeyIdentity) {
        let identity = &phone.identity;
        assert_eq!(identity.own_key_identity().await.unwrap().as_ref(), Some(own));
        let found = identity.check_own_declaration().await.unwrap();
        assert_eq!(found, OwnDeclaration::Published);
        // The server can have lost it, and this device has the one it signed.
        phone.harness.set_declaration(&own.user_id, None);
        let found = identity.check_own_declaration().await.unwrap();
        assert_eq!(found, OwnDeclaration::Outdated);
        identity.publish_declaration().await.unwrap();
        let check = phone.check(contact).await;
        assert_eq!(check.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(identity.last_check(contact).await.unwrap(), Some(check));
        self.is_read_on(phone).await;
        let again = Self {
            sealed: identity.seal(CTX, &self.room, &self.record).await.unwrap(),
            room: self.room.clone(),
            record: self.record.clone(),
        };
        again.is_read_on(phone).await;
    }
}

fn is_locked() -> (ErrorKind, String) {
    (ErrorKind::Unavailable, store_codes::LOCKED.to_owned())
}

/// While the phone is locked nobody can read the seed. What comes in then is
/// taken all the same: whose phone this is, how its own declaration and its
/// contacts stand, and the records that are sealed. What needs the seed
/// changes nothing, says why, and works once the phone is unlocked.
pub async fn a_locked_phone_waits_only_with_what_needs_the_seed<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let bob = setup.regular_account("bob", 350).await.user_id();
    for (seed, rotated) in [(351, false), (352, true)] {
        let alice = setup.key_account(seed).await;
        if rotated {
            setup.rotate(&alice).await;
        }
        let identity = &alice.identity;
        let before = SealedBefore::on(&alice).await;
        let own = identity.own_key_identity().await.unwrap().unwrap();
        let recovery = identity.recovery_secret().await.unwrap();
        let mnemonic = harness.mnemonic(identity).await;

        harness.set_phone_locked(identity, true);
        before.comes_in_on(&alice, &bob, &own).await;
        // Whoever has what opens secret storage needs no seed either.
        identity.receive_record_key(&recovery).await.unwrap();
        let other = identity.create_key_identity(SERVER, MnemonicLanguage::English).await;
        let exists = (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.to_owned());
        assert_eq!(code(other.unwrap_err()), exists);
        for answer in with_the_seed(identity).await.into_iter().chain([
            identity.restore_key_identity(&mnemonic, SERVER).await.map(drop),
            // Nobody can tell whether the seed is lost.
            identity.discard_unreadable_key_identity().await,
        ]) {
            assert_eq!(code(answer.unwrap_err()), is_locked());
        }

        // Only the seed can tell whether a master key is made after the
        // rotation, and signs the declaration that names it.
        let declared = harness.declaration(&own.user_id);
        setup.reset_cross_signing(&alice).await;
        let found = identity.check_own_declaration().await.map_err(code);
        assert_eq!(
            found,
            if rotated {
                Err(is_locked())
            } else {
                Ok(OwnDeclaration::Outdated)
            }
        );
        assert_eq!(code(identity.publish_declaration().await.unwrap_err()), is_locked());
        assert_eq!(harness.declaration(&own.user_id), declared);

        harness.set_phone_locked(identity, false);
        let found = identity.check_own_declaration().await.unwrap();
        if rotated {
            assert_eq!(found, OwnDeclaration::NotReset);
            setup.go_on_with_rotation(&alice).await;
        } else {
            assert_eq!(found, OwnDeclaration::Outdated);
            identity.publish_declaration().await.unwrap();
        }
        for answer in with_the_seed(identity).await {
            answer.unwrap();
        }
        let restored = identity.restore_key_identity(&mnemonic, SERVER).await.unwrap();
        assert_eq!(restored, own);
    }

    // A phone that never read the record key gets it after that.
    let carol = setup.key_account(353).await;
    let before = SealedBefore::on(&carol).await;
    let phone = setup.on_a_new_phone(&carol, 354).await;
    setup.recover_from(&carol, &phone).await;
    harness.set_phone_locked(&phone.identity, true);
    let opened = phone.identity.unseal(CTX, &before.room, &before.sealed).await;
    assert_eq!(code(opened.unwrap_err()), is_locked());
    harness.set_phone_locked(&phone.identity, false);
    before.is_read_on(&phone).await;
}

/// A key identity comes to a phone only while that is unlocked, and nothing
/// of it stays otherwise. It can go at any time.
pub async fn a_locked_phone_takes_no_key_identity<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(355).identity;
    let created = phone.create_key_identity(SERVER, MnemonicLanguage::English).await;
    let mnemonic = created.unwrap().mnemonic.expose().to_owned();
    harness.set_phone_locked(&phone, true);
    phone.forget_key_identity().await.unwrap();
    assert_eq!(phone.own_key_identity().await.unwrap(), None);

    let created = phone.create_key_identity(SERVER, MnemonicLanguage::English).await;
    assert_eq!(code(created.unwrap_err()), is_locked());
    let restored = phone.restore_key_identity(&mnemonic, SERVER).await;
    assert_eq!(code(restored.unwrap_err()), is_locked());
    assert_eq!(phone.own_key_identity().await.unwrap(), None);
    let missing = phone.recovery_secret().await.unwrap_err();
    assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));
    phone.discard_unreadable_key_identity().await.unwrap();

    harness.set_phone_locked(&phone, false);
    assert_eq!(phone.own_key_identity().await.unwrap(), None);
    phone.restore_key_identity(&mnemonic, SERVER).await.unwrap();
    phone.recovery_secret().await.unwrap();
}

/// Nobody can read the seed any more. The account goes on with all that needs
/// none, and the words of its current key bring the seed back, whether or not
/// that key replaced another. Nobody else's do. Or the user has what is left
/// removed.
pub async fn a_lost_seed_comes_back_with_its_mnemonic<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let bob = setup.regular_account("bob", 360).await.user_id();
    let stranger = setup.phone(361).identity;
    let created = stranger.create_key_identity(SERVER, MnemonicLanguage::English).await;
    let strangers = created.unwrap().mnemonic.expose().to_owned();
    let unreadable = (ErrorKind::Internal, codes::KEY_IDENTITY_UNREADABLE.to_owned());
    let exists = (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.to_owned());
    for (seed, rotated) in [(362, false), (363, true)] {
        let alice = setup.key_account(seed).await;
        if rotated {
            setup.rotate(&alice).await;
        }
        let identity = &alice.identity;
        let before = SealedBefore::on(&alice).await;
        let own = identity.own_key_identity().await.unwrap().unwrap();
        let mnemonic = harness.mnemonic(identity).await;

        harness.lose_seed(identity);
        before.comes_in_on(&alice, &bob, &own).await;
        for answer in with_the_seed(identity).await {
            assert_eq!(code(answer.unwrap_err()), unreadable);
        }
        for answer in [
            identity
                .create_key_identity(SERVER, MnemonicLanguage::English)
                .await
                .map(drop),
            identity.restore_key_identity(&strangers, SERVER).await.map(drop),
            // The same key has another account there.
            identity.restore_key_identity(&mnemonic, OTHER_SERVER).await.map(drop),
        ] {
            assert_eq!(code(answer.unwrap_err()), exists);
        }

        let restored = identity.restore_key_identity(&mnemonic, SERVER).await.unwrap();
        assert_eq!(restored, own);
        for answer in with_the_seed(identity).await {
            answer.unwrap();
        }
        before.comes_in_on(&alice, &bob, &own).await;

        harness.lose_seed(identity);
        identity.discard_unreadable_key_identity().await.unwrap();
        assert_eq!(identity.own_key_identity().await.unwrap(), None);
    }
}

/// A phone logged in to a regular account may hold a key identity as well:
/// one that cannot be read does not get in the way of the account.
pub async fn what_is_stored_does_not_matter_to_another_account<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let carol = setup.regular_account("carol", 343).await.user_id();
    let bob = setup.regular_account("bob", 344).await;
    let secret = passphrase("the recovery password of bob");
    bob.client.enable_recovery(&secret).await.unwrap();
    bob.identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    setup.harness.make_key_identity_unreadable(&bob.identity, false).await;
    let error = bob.identity.own_key_identity().await.unwrap_err();
    assert_eq!(error.code, codes::KEY_IDENTITY_UNREADABLE);

    let check = bob.check(&carol).await;
    assert_eq!(check.verdict(), IdentityVerdict::NoObjection);
    bob.identity.set_up_record_key(Some(&secret)).await.unwrap();
    let room = RoomId::new("!dm:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    let sealed = bob.identity.seal(CTX, &room, &record).await.unwrap();
    assert_eq!(
        bob.identity.unseal(CTX, &room, &sealed).await.unwrap(),
        Unsealed::Record(record)
    );

    // Nor does the one of another key identity's account.
    let (dana, erin) = (setup.key_account(345).await, setup.key_account(346).await);
    let phone = setup.phone(347);
    phone.log_in(&setup.server, &erin.user_id()).await;
    setup.harness.copy_key_identity(&dana.identity, &phone.identity).await;
    let error = phone.identity.set_up_record_key(None).await.unwrap_err();
    assert_eq!(
        code(error),
        (ErrorKind::InvalidInput, client_codes::INVALID_INPUT.into())
    );
}

/// Key logins are signed for the server in the account ID, with the current
/// key.
pub async fn key_logins_are_signed_for_the_accounts_server_with_the_current_key<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(12);
    let missing = phone.identity.sign_key_login(&[7; 32]).await.unwrap_err();
    assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));

    // For the server in the account ID, whichever server the app talks to.
    let new = phone
        .identity
        .create_key_identity(OTHER_SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    let login = phone.identity.sign_key_login(&[7; 32]).await.unwrap();
    let mut fields: Vec<&str> = login.as_object().unwrap().keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["challenge", "ctx", "server_name", "sig", "ts", "v"]);
    assert_eq!(login["v"], 1);
    assert_eq!(login["ctx"], "usir:key-login:v1");
    assert_eq!(login["server_name"], OTHER_SERVER);
    assert_eq!(login["challenge"], b64url(&[7; 32]));
    assert_eq!(login["ts"], START);
    assert_eq!(login["sig"].as_str().unwrap().len(), 86);
    assert!(setup.harness.key_login_is_signed_by(&new.identity.current_key, &login));
    let mut other_server = login.clone();
    other_server["server_name"] = json!(SERVER);
    assert!(
        !setup
            .harness
            .key_login_is_signed_by(&new.identity.current_key, &other_server)
    );

    let rotated = setup.harness.rotate_key(&setup.server, &phone.identity).await;
    assert_eq!(rotated.rotations, 1);
    assert_eq!(rotated.root_key, new.identity.root_key);
    assert_eq!(rotated.user_id, new.identity.user_id);
    assert_ne!(rotated.current_key, new.identity.current_key);
    let after = phone.identity.sign_key_login(&[7; 32]).await.unwrap();
    assert!(setup.harness.key_login_is_signed_by(&rotated.current_key, &after));
    assert!(!setup.harness.key_login_is_signed_by(&new.identity.root_key, &after));
}

/// A signature of a second verification is none of a login, nor the other
/// way round.
pub async fn second_verifications_are_signed_apart_from_logins<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(13);
    let missing = phone
        .identity
        .sign_key_reauth(&[9; 32], ReauthPurpose::MatrixUia)
        .await
        .unwrap_err();
    assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));

    let new = phone
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    let key = new.identity.current_key;
    for purpose in ReauthPurpose::ALL {
        let reauth = phone.identity.sign_key_reauth(&[9; 32], purpose).await.unwrap();
        let mut fields: Vec<&str> = reauth.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["ctx", "purpose", "reauth_id", "server_name", "sig", "ts", "v"]);
        assert_eq!(reauth["ctx"], "usir:key-reauth:v1");
        assert_eq!(reauth["server_name"], SERVER);
        assert_eq!(reauth["reauth_id"], b64url(&[9; 32]));
        assert_eq!(reauth["purpose"], purpose.as_str());
        assert!(setup.harness.key_reauth_is_signed_by(&key, &reauth));
        // Never taken for a login, nor a login for a second verification.
        assert!(!setup.harness.key_login_is_signed_by(&key, &reauth));
    }
    let login = phone.identity.sign_key_login(&[9; 32]).await.unwrap();
    assert!(!setup.harness.key_reauth_is_signed_by(&key, &login));

    let mut other_purpose = phone
        .identity
        .sign_key_reauth(&[9; 32], ReauthPurpose::MatrixUia)
        .await
        .unwrap();
    other_purpose["purpose"] = json!(ReauthPurpose::Deactivate.as_str());
    assert!(!setup.harness.key_reauth_is_signed_by(&key, &other_purpose));
}

/// What publishing a declaration needs, and when it signs a new one.
pub async fn a_declaration_needs_a_login_and_cross_signing<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(14);
    for error in [
        phone.identity.publish_declaration().await.unwrap_err(),
        phone.identity.check_own_declaration().await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));
    }

    let new = phone
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    let user = new.identity.user_id.clone();
    let logged_out = phone.identity.publish_declaration().await.unwrap_err();
    assert_eq!(
        code(logged_out),
        (ErrorKind::Unauthorized, client_codes::NO_SESSION.into())
    );

    phone.log_in(&setup.server, &user).await;
    let early = phone.identity.publish_declaration().await.unwrap_err();
    assert_eq!(code(early), (ErrorKind::Conflict, codes::NO_CROSS_SIGNING.into()));
    assert_eq!(
        phone.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::NoCrossSigning
    );
    assert_eq!(setup.harness.declaration(&user), None);

    phone.client.bootstrap_cross_signing().await.unwrap();
    assert_eq!(
        phone.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Outdated
    );
    phone.identity.publish_declaration().await.unwrap();
    let master_key = phone.master_key().await;
    let chain = [new.identity.root_key.clone()];
    assert_eq!(
        setup.harness.declaration(&user),
        declared(&user, &chain, &master_key, START)
    );
    assert_eq!(
        phone.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Published
    );

    // While the last one still fits, it is written again as it is. With
    // another master key it is a new one, later than the one before even
    // when the clock says otherwise.
    let first = setup.harness.declaration(&user);
    setup.harness.set_declaration(&user, None);
    phone.identity.publish_declaration().await.unwrap();
    assert_eq!(setup.harness.declaration(&user), first);
    setup.harness.clock().set(Timestamp::from_millis(START - 60_000));
    for later in [START + 1, START + 2] {
        setup.reset_cross_signing(&phone).await;
        assert_eq!(
            phone.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );
        phone.identity.publish_declaration().await.unwrap();
        assert_eq!(declared_ts(setup.harness.declaration(&user)), later);
    }
}

/// A phone never declares a master key that it does not hold.
pub async fn only_a_device_holding_the_cross_signing_keys_publishes<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(20).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 21).await;
    assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);
    let before = setup.harness.declaration(&alice_id);

    // The server replaces Alice's cross-signing identity with its own.
    // Her phone no longer holds the keys of the master key and is not
    // signed by it: it does not declare it, not even after a rotation.
    setup.server.replace_identity(&alice_id).unwrap();
    let own = alice.client.own_cross_signing().await.unwrap();
    assert!(!own.has_private_keys && !own.device_signed);
    setup.harness.clock().advance(MINUTE);
    let refused = alice.identity.publish_declaration().await.unwrap_err();
    assert_eq!(
        code(refused),
        (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into())
    );
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    let refused = alice.identity.publish_declaration().await.unwrap_err();
    assert_eq!(
        code(refused),
        (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into())
    );
    assert_eq!(setup.harness.declaration(&alice_id), before);
    // Her phone warns her about her own account.
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::NotHeld
    );

    // Contacts and first contacts see the replacement.
    let bob_sees = bob.check(&alice_id).await;
    assert_eq!(reason(&bob_sees), "master_key_mismatch");
    assert_eq!(bob_sees.action(Registration::None), ContactAction::Refuse);
    let carol = setup.regular_account("carol", 22).await;
    let carol_sees = carol.check(&alice_id).await;
    assert_eq!(reason(&carol_sees), "master_key_mismatch");
    assert_eq!(carol_sees.verdict(), IdentityVerdict::Warning);
}

/// A phone logged in to another account publishes nothing.
pub async fn a_declaration_is_published_only_in_the_key_identitys_session<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let phone = setup.phone(25);
    let new = phone
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    // Logged in to another account than the key identity's.
    let other = UserId::new(format!("@{}:{SERVER}", regular("dave")));
    phone.log_in(&setup.server, &other).await;
    phone.client.bootstrap_cross_signing().await.unwrap();
    assert_eq!(phone.user_id(), other);
    for error in [
        phone.identity.publish_declaration().await.unwrap_err(),
        phone.identity.check_own_declaration().await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::Conflict, codes::OTHER_ACCOUNT.into()));
    }
    assert_eq!(setup.harness.declaration(&other), None);
    assert_eq!(setup.harness.declaration(&new.identity.user_id), None);
}

/// The `ts` of a new declaration follows only what the current key signed.
pub async fn a_declarations_ts_follows_only_the_key_identitys_own<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(30).await;
    let alice_id = alice.user_id();
    // A new phone whose clock is behind publishes later than the
    // declaration of its chain in the profile.
    setup.harness.clock().set(Timestamp::from_millis(START - 60_000));
    let second = setup.reset_on_new_device(&alice, 31).await;
    assert_eq!(declared_ts(setup.harness.declaration(&alice_id)), START + 1);
    // Nor does one of another chain count: contacts do not compare them.
    setup.rotate(&second).await;
    let rotated = setup.harness.declaration(&alice_id);
    let day_before = START - 24 * 60 * 60 * 1000;
    assert_eq!(declared_ts(rotated.clone()), day_before);

    // Whoever holds the retired root key shows a declaration of the
    // shorter chain with the largest ts there is, for a master key they
    // cannot sign with. It does not move the next one: only the current
    // key signs a declaration of the chain.
    let master_key = second.master_key().await;
    let chain = second.chain().await;
    let shorter = forged(&alice_id, &chain[..1], &master_key, MAX_SAFE_INTEGER - 1);
    setup.harness.set_declaration(&alice_id, shorter.clone());
    assert_eq!(
        second.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Outdated
    );
    second.identity.publish_declaration().await.unwrap();
    assert_eq!(setup.harness.declaration(&alice_id), rotated);
    setup.harness.set_declaration(&alice_id, shorter);
    setup.go_on_with_rotation(&second).await;
    assert_eq!(declared_ts(setup.harness.declaration(&alice_id)), day_before + 1);
    assert_eq!(
        second.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Published
    );
}

/// The server is back at an earlier identity of the account, with its
/// declaration: the operator had to restore a backup, for example. The phone
/// logs in anew and goes by what it finds there. What it declares after that
/// is later than all that it has had, or contacts take it for an old one.
pub async fn a_declaration_is_later_than_all_that_the_phone_has_had<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let mut phone = setup.key_account(36).await;
    let alice_id = phone.user_id();
    let mut earlier = Vec::new();
    for _ in 0..3 {
        let shown = setup.server.shown_identity(&alice_id).unwrap();
        let keys = phone.client.export_private_keys().await.unwrap();
        earlier.push((shown, keys, setup.harness.declaration(&alice_id)));
        setup.go_on_with_rotation(&phone).await;
    }
    assert_eq!(declared_ts(setup.harness.declaration(&alice_id)), START + 3);

    for ((shown, keys, declaration), seed) in earlier.into_iter().zip(37..) {
        setup.server.show_identity(&alice_id, &shown).unwrap();
        setup.harness.set_declaration(&alice_id, declaration);
        phone = setup.on_a_new_phone(&phone, seed).await;
        phone.client.import_private_keys(&keys).await.unwrap();
        assert_eq!(
            phone.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
    }
    setup.go_on_with_rotation(&phone).await;
    assert_eq!(declared_ts(setup.harness.declaration(&alice_id)), START + 4);
}

/// No declaration can follow one with the largest `ts` there is, as somebody
/// makes it who has the words as well. So the user replaces the key: times
/// count among the declarations of one chain only.
pub async fn another_key_has_times_of_its_own<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    for (seed, has_another_since) in [(38, false), (40, true)] {
        let alice = setup.key_account(seed).await;
        let alice_id = alice.user_id();
        let chain = alice.chain().await;
        let last = declared(&alice_id, &chain, &alice.master_key().await, MAX_SAFE_INTEGER);
        setup.harness.set_declaration(&alice_id, last.clone());
        // A phone with nothing but the words goes by what it finds there.
        let phone = setup.phone(seed + 1);
        phone.log_in(&setup.server, &alice_id).await;
        let words = alice.mnemonic.as_deref().unwrap();
        phone.identity.restore_key_identity(words, SERVER).await.unwrap();
        setup.recover_from(&alice, &phone).await;
        let goes_by_it = async || {
            let found = phone.identity.check_own_declaration().await.unwrap();
            assert_eq!(found, OwnDeclaration::Published);
        };
        goes_by_it().await;
        let made = setup.reset_cross_signing(&phone).await;
        setup.harness.store_cross_signing_keys(&phone.identity, &made).await;
        phone.identity.publish_declaration().await.unwrap_err();
        assert_eq!(setup.harness.declaration(&alice_id), last);
        if has_another_since {
            // Signed by another phone of hers, which was shown nothing of it.
            let master_key = phone.master_key().await;
            let others = declared(&alice_id, &chain, &master_key, START + 1);
            setup.harness.set_declaration(&alice_id, others);
            goes_by_it().await;
        }

        setup.rotate(&phone).await;
        assert_eq!(declared_ts(setup.harness.declaration(&alice_id)), START);
    }
}

/// A declaration that the profile does not show afterwards is an error.
pub async fn a_declaration_the_server_does_not_keep_is_an_error<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(35).await;
    let alice_id = alice.user_id();
    setup.harness.set_declaration(&alice_id, None);
    setup.harness.keep_declarations(&alice_id, false);
    setup.harness.clock().advance(MINUTE);
    let dropped = alice.identity.publish_declaration().await.unwrap_err();
    assert_eq!(
        code(dropped),
        (ErrorKind::Unavailable, codes::DECLARATION_NOT_KEPT.into())
    );
    // A rotation then leaves the declaration outdated, and the phone
    // that reset cross-signing for it says so.
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    let made = setup.reset_cross_signing(&alice).await;
    setup.harness.store_cross_signing_keys(&alice.identity, &made).await;
    let dropped = alice.identity.publish_declaration().await.unwrap_err();
    assert_eq!(
        code(dropped),
        (ErrorKind::Unavailable, codes::DECLARATION_NOT_KEPT.into())
    );
    assert_eq!(setup.harness.declaration(&alice_id), None);
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Outdated
    );

    // Tried again, it is the same declaration, dated to the day: the new
    // key has signed no other.
    setup.harness.keep_declarations(&alice_id, true);
    alice.identity.publish_declaration().await.unwrap();
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Published
    );
    assert_eq!(declared_ts(setup.harness.declaration(&alice_id)), START);
}

/// What a phone finds about its own declaration.
pub async fn the_own_declaration_is_checked_against_the_chain_and_cross_signing<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(40).await;
    let alice_id = alice.user_id();
    let master_key = alice.master_key().await;
    let k0 = alice.chain().await[0].clone();
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Published
    );

    // Gone, failing, or binding another master key: publish again.
    let other_key = setup.master_key("other");
    for shown in [
        None,
        Some(FakeDeclaration::Invalid {
            reason: "bad_signature".into(),
        }),
        declared(&alice_id, std::slice::from_ref(&k0), &other_key, START + 1),
    ] {
        setup.harness.set_declaration(&alice_id, shown);
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );
    }
    alice.identity.publish_declaration().await.unwrap();
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Published
    );

    // A rotation this phone did not make, whatever master key it is for:
    // someone holds the current key. Without the master key's signature it
    // is only one that fails.
    let x = setup.stranger_key(41).await;
    let other_rotation = [k0, x];
    for bound in [&master_key, &other_key] {
        setup
            .harness
            .set_declaration(&alice_id, declared(&alice_id, &other_rotation, bound, START + 10));
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Leaked
        );
    }
    setup
        .harness
        .set_declaration(&alice_id, forged(&alice_id, &other_rotation, &master_key, START + 10));
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Outdated
    );

    // After a rotation, the master key declared with the shorter chain is
    // not declared again, nor put under the new seed's key: cross-signing
    // is reset first, and the new keys go there.
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    for _ in 0..2 {
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotReset
        );
        let refused = alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(
            code(refused),
            (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
        );
    }
    // What someone else signed is said first, also while this phone cannot
    // publish, and after the reset, until it publishes: whoever holds the
    // old seed has the old master key too, and signs another rotation of the
    // old key with both.
    let before = setup.harness.declaration(&alice_id);
    let fork = declared(&alice_id, &other_rotation, &master_key, START + 10);
    setup.harness.set_declaration(&alice_id, fork);
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Foreign { names_master_key: true }
    );
    let made = setup.reset_cross_signing(&alice).await;
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Foreign {
            names_master_key: false
        }
    );
    setup.harness.set_declaration(&alice_id, before);
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::NotReset
    );
    setup.harness.store_cross_signing_keys(&alice.identity, &made).await;
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Outdated
    );
    alice.identity.publish_declaration().await.unwrap();
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Published
    );

    // A chain that forks off at the retired root key, for the new master
    // key: someone holds both.
    let new_master_key = alice.master_key().await;
    setup.harness.set_declaration(
        &alice_id,
        declared(&alice_id, &other_rotation, &new_master_key, START + 20),
    );
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Foreign { names_master_key: true }
    );

    // It is said first, too, when the server replaced the account's
    // cross-signing identity.
    setup.server_master_key(&alice_id).await;
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Foreign {
            names_master_key: false
        }
    );
    setup.harness.set_declaration(&alice_id, None);
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::NotHeld
    );
}

/// Whoever holds a retired key holds the private key of the present master key
/// too. Once this phone has seen that, by checking or by publishing, it
/// declares that master key no more, whatever the profile shows by then: until
/// cross-signing is reset.
pub async fn a_master_key_that_somebody_else_holds_is_not_declared_again<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let shared = OwnDeclaration::Foreign { names_master_key: true };
    for (seed, checks) in [(46, true), (48, false)] {
        let alice = setup.key_account(seed).await;
        let alice_id = alice.user_id();
        setup.rotate(&alice).await;
        let ours = setup.harness.declaration(&alice_id);
        let (master_key, x) = (alice.master_key().await, setup.stranger_key(seed + 1).await);
        let mut chain = alice.chain().await;
        let theirs = declared(&alice_id, &[chain[0].clone(), x.clone()], &master_key, START + 10);
        chain.push(x);
        let of_the_current_key = declared(&alice_id, &chain, &master_key, START + 11);
        setup.harness.set_declaration(&alice_id, theirs.clone());
        if checks {
            assert_eq!(alice.identity.check_own_declaration().await.unwrap(), shared);
        }
        // What the current key has signed is said first.
        let shows = [
            (theirs, shared),
            (ours, shared),
            (of_the_current_key, OwnDeclaration::Leaked),
            (None, shared),
        ];
        for (shown, found) in shows.into_iter().skip(usize::from(checks)) {
            setup.harness.set_declaration(&alice_id, shown.clone());
            let refused = alice.identity.publish_declaration().await.unwrap_err();
            assert_eq!(
                code(refused),
                (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
            );
            assert_eq!(setup.harness.declaration(&alice_id), shown);
            assert_eq!(alice.identity.check_own_declaration().await.unwrap(), found);
        }
        setup.go_on_with_rotation(&alice).await;
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
    }
}

/// A check compares a contact's chain and master key with what is
/// remembered, which only a confirmation moves.
pub async fn contacts_are_checked_against_what_is_remembered<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(50).await;
    let alice_id = alice.user_id();
    let master_key = alice.master_key().await;
    let k0 = alice.chain().await[0].clone();
    let bob = setup.regular_account("bob", 51).await;
    let mut events = bob.identity.subscribe();

    let first = bob.check(&alice_id).await;
    assert_eq!(first.kind, AccountKind::Key);
    assert_eq!(first.master_key, Some(master_key.clone()));
    assert!(!first.verified);
    assert_eq!(
        key_part(&first).declaration,
        DeclarationStatus::Valid {
            chain: ChainComparison::New,
            presented: end(0, &k0),
            ts: START,
            master_key: MasterKeyBinding::New,
        }
    );
    assert_eq!(remembered(&first), Some(end(0, &k0)));
    assert_eq!(key_part(&first).accounts, KnownAccounts::This { others: vec![] });
    assert_eq!(first.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(first.action(Registration::None), ContactAction::Proceed);
    assert_eq!(first.action(Registration::Key(&master_key)), ContactAction::Proceed);
    let registered_before = setup.master_key("registered");
    assert_eq!(first.action(Registration::Key(&registered_before)), ContactAction::Ask);

    let second = bob.check(&alice_id).await;
    assert_eq!(valid(&second), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(bob.identity.last_check(&alice_id).await.unwrap(), Some(second));

    // Alice rotates, with a new master key. Bob is asked, nothing is
    // remembered before he confirms, and the same declaration reads the
    // same each time.
    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let rotation_key = alice.master_key().await;
    let k1 = alice.chain().await[1].clone();
    let rotated = bob.check(&alice_id).await;
    assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
    assert_eq!(rotated.action(Registration::Key(&master_key)), ContactAction::Ask);
    assert_eq!(remembered(&rotated), Some(end(0, &k0)));
    assert_eq!(bob.check(&alice_id).await, rotated);
    assert_eq!(bob.remembered(&alice_id).await, Some(end(0, &k0)));

    let confirmed = bob.confirm(&rotated).await;
    assert_eq!(valid(&confirmed), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&confirmed), Some(end(1, &k1)));
    assert_eq!(
        confirmed.action(Registration::Key(&rotation_key)),
        ContactAction::Proceed
    );
    assert_eq!(bob.check(&alice_id).await, confirmed);

    // Whoever holds the retired root key and the server show the chain
    // from before the rotation, for a master key the server controls.
    let server_key = setup.server_master_key(&alice_id).await;
    setup.harness.set_declaration(
        &alice_id,
        declared(&alice_id, std::slice::from_ref(&k0), &server_key, START + 120_000),
    );
    let shorter = bob.check(&alice_id).await;
    assert_eq!(valid(&shorter), (ChainComparison::Shorter, MasterKeyBinding::Changed));
    assert_eq!(shorter.verdict(), IdentityVerdict::Warning);
    assert_eq!(shorter.action(Registration::Key(&rotation_key)), ContactAction::Refuse);

    // A chain that leaves the accepted one after the root.
    let x = setup.stranger_key(52).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &[k0, x], &server_key, START + 180_000));
    let forked = bob.check(&alice_id).await;
    assert_eq!(valid(&forked), (ChainComparison::Forked, MasterKeyBinding::Changed));
    assert_eq!(forked.verdict(), IdentityVerdict::Warning);
    assert_eq!(bob.remembered(&alice_id).await, Some(end(1, &k1)));

    assert_eq!(
        drain(&mut events),
        [
            IdentityEvent::ContactChanged(rotated),
            confirmation(&alice_id, &rotation_key, Some(end(1, &k1)), Some(START), false),
            IdentityEvent::ContactChanged(shorter),
            IdentityEvent::ContactChanged(forked),
        ]
    );
}

/// Two different rotations of one key are a fork, whichever came first.
pub async fn an_unconfirmed_extension_moves_nothing_and_a_second_one_is_forked<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(55).await;
    let alice_id = alice.user_id();
    let master_key = alice.master_key().await;
    let k0 = alice.chain().await[0].clone();
    let bob = setup.regular_account("bob", 56).await;
    bob.check(&alice_id).await;

    // Alice's root key leaked. Whoever holds it shows Bob a rotation for
    // her real master key, which they cannot sign with: it fails.
    let x = setup.stranger_key(57).await;
    let other_rotation = [k0.clone(), x];
    setup.harness.clock().advance(MINUTE);
    setup
        .harness
        .set_declaration(&alice_id, forged(&alice_id, &other_rotation, &master_key, START + 1));
    let failed = bob.check(&alice_id).await;
    assert_eq!(reason(&failed), "bad_master_sig");
    assert_eq!(failed.verdict(), IdentityVerdict::Warning);
    assert_eq!(remembered(&failed), Some(end(0, &k0)));

    // With the server, for a master key it controls, it is a rotation Bob
    // is asked about.
    let server_key = setup.server_master_key(&alice_id).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 1));
    let asked = bob.check(&alice_id).await;
    assert_eq!(valid(&asked), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(asked.verdict(), IdentityVerdict::Changed);
    assert_eq!(remembered(&asked), Some(end(0, &k0)));

    // Bob does not confirm. Alice rotates: her own declaration goes
    // another way, so the root key signed two rotations and neither is
    // taken.
    let alice = setup.on_a_new_phone(&alice, 58).await;
    setup.rotate(&alice).await;
    let genuine = setup.harness.declaration(&alice_id);
    let real = bob.check(&alice_id).await;
    assert_eq!(valid(&real).0, ChainComparison::Forked);
    assert_eq!(real.action(Registration::Key(&master_key)), ContactAction::Refuse);
    let refused = bob
        .identity
        .confirm_contact(&alice_id, &real.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));
    assert_eq!(bob.remembered(&alice_id).await, Some(end(0, &k0)));

    // Only verifying in person ends it, and only on the declaration that
    // ends with the key on Alice's phone: not on one without her master
    // key's signature, nor on one with it from whoever got hold of that
    // too.
    let scanned = alice.scan().await;
    for shown in [
        forged(&alice_id, &other_rotation, &scanned.master_key, START + 2),
        declared(&alice_id, &other_rotation, &scanned.master_key, START + 2),
    ] {
        setup.harness.set_declaration(&alice_id, shown);
        let mismatch = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap_err();
        assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
    }
    assert_eq!(bob.remembered(&alice_id).await, Some(end(0, &k0)));
    setup.harness.set_declaration(&alice_id, genuine);
    let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
    assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
    assert!(verified.verified_in_person);
    assert_eq!(remembered(&verified), Some(end(1, &alice.chain().await[1])));

    // The other rotation, shown again for another master key the server
    // controls, is forked.
    let server_key = setup.server_master_key(&alice_id).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 3));
    assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::Forked);
}

/// A newer declaration of another master key asks, an older one warns.
pub async fn a_new_master_key_needs_a_confirmation_and_an_old_one_warns<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(60).await;
    let alice_id = alice.user_id();
    let k0 = alice.chain().await[0].clone();
    let bob = setup.regular_account("bob", 61).await;
    let mut events = bob.identity.subscribe();
    let first = bob.check(&alice_id).await;

    // Alice resets her encryption identity on a new phone, which
    // declares the new master key, later than before.
    setup.harness.clock().advance(MINUTE);
    let alice = setup.reset_on_new_device(&alice, 62).await;
    let reset_key = alice.master_key().await;
    let changed = bob.check(&alice_id).await;
    assert_eq!(valid(&changed), (ChainComparison::Same, MasterKeyBinding::Changed));
    assert_eq!(changed.verdict(), IdentityVerdict::Changed);
    assert_ne!(changed.master_key, first.master_key);
    assert_eq!(bob.check(&alice_id).await, changed);
    let confirmed = bob.confirm(&changed).await;
    assert_eq!(valid(&confirmed), (ChainComparison::Same, MasterKeyBinding::Accepted));

    // A rotation comes with a reset of cross-signing: one change to
    // confirm.
    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let chain = alice.chain().await;
    let rotation_key = alice.master_key().await;
    let rotation_ts = declared_ts(setup.harness.declaration(&alice_id));
    let rotated = bob.check(&alice_id).await;
    assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
    let confirmed_rotation = bob.confirm(&rotated).await;
    assert_eq!(confirmed_rotation.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&confirmed_rotation), Some(end(1, &chain[1])));

    // The server gives the account a master key it controls and shows a
    // declaration of the chain for it that is not newer than the
    // confirmed one, as if it were one Alice made with a master key she
    // used before (the fake cannot bring an old master key back).
    let server_key = setup.server_master_key(&alice_id).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &chain, &server_key, rotation_ts));
    let replayed = bob.check(&alice_id).await;
    assert_eq!(valid(&replayed), (ChainComparison::Same, MasterKeyBinding::Replayed));
    assert_eq!(replayed.verdict(), IdentityVerdict::Warning);
    let refused = bob
        .identity
        .confirm_contact(&alice_id, &replayed.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));

    assert_eq!(
        drain(&mut events),
        [
            IdentityEvent::ContactChanged(changed),
            confirmation(&alice_id, &reset_key, Some(end(0, &k0)), Some(START + 1), false),
            IdentityEvent::ContactChanged(rotated),
            confirmation(
                &alice_id,
                &rotation_key,
                Some(end(1, &chain[1])),
                Some(rotation_ts),
                false
            ),
            IdentityEvent::ContactChanged(replayed),
        ]
    );
}

/// A second look at the same declaration says the same.
pub async fn the_same_declaration_reads_the_same_each_time<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(65).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 66).await;
    bob.check(&alice_id).await;

    // A rotation with a reset, declared by a phone whose clock is behind:
    // its ts is not later than the accepted one.
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    let new_key = setup.server_master_key(&alice_id).await;
    setup.harness.set_declaration(
        &alice_id,
        declared(&alice_id, &alice.chain().await, &new_key, START - 1),
    );
    let first = bob.check(&alice_id).await;
    assert_eq!(valid(&first), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(bob.check(&alice_id).await, first);
    let confirmed = bob.confirm(&first).await;
    assert_eq!(valid(&confirmed), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(bob.check(&alice_id).await, confirmed);
}

/// A confirmation counts only for what the last check found.
pub async fn a_confirmation_is_of_what_the_user_saw<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(70).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 71).await;
    let unchecked = ShownIdentity {
        master_key: alice.master_key().await,
        declaration: None,
    };
    let unchecked = bob.identity.confirm_contact(&alice_id, &unchecked).await.unwrap_err();
    assert_eq!(unchecked.kind, ErrorKind::NotFound);
    bob.check(&alice_id).await;

    // Bob is shown a new master key.
    setup.harness.clock().advance(MINUTE);
    let alice = setup.reset_on_new_device(&alice, 72).await;
    let shown = bob.check(&alice_id).await;
    assert_eq!(shown.verdict(), IdentityVerdict::Changed);
    // Before he taps, a check in the background finds another one.
    setup.harness.clock().advance(MINUTE);
    setup.reset_on_new_device(&alice, 73).await;
    let background = bob.check(&alice_id).await;
    assert_ne!(background.master_key, shown.master_key);

    let stale = bob
        .identity
        .confirm_contact(&alice_id, &shown.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(code(stale), (ErrorKind::Conflict, codes::CHECK_CHANGED.into()));
    assert_eq!(
        bob.identity.last_check(&alice_id).await.unwrap(),
        Some(background.clone())
    );
    // He is shown the new one and confirms it.
    let confirmed = bob.confirm(&background).await;
    assert_eq!(confirmed.master_key, background.master_key);
    assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);

    // Without a master key there is nothing to confirm.
    let dave = setup.server.logged_in_client(&regular("dave")).await;
    let dave_id = dave.session().unwrap().user_id;
    let unset = bob.check(&dave_id).await;
    assert_eq!(unset.master_key, None);
    assert_eq!(unset.shown(), None);
    let guess = ShownIdentity {
        master_key: setup.master_key("guess"),
        declaration: None,
    };
    let nothing = bob.identity.confirm_contact(&dave_id, &guess).await.unwrap_err();
    assert_eq!(code(nothing), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));
}

/// A declaration that fails says why, with the first reason in the order of
/// `identity.md`.
pub async fn declarations_fail_with_the_reason_codes<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(75).await;
    let mallory = setup.key_account(76).await;
    let bob = setup.regular_account("bob", 77).await;
    let alice_id = alice.user_id();
    let mallory_id = mallory.user_id();
    let mallory_key = mallory.master_key().await;
    let alice_key = alice.master_key().await;
    assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::New);

    // Mallory's profile shows Alice's declaration.
    setup
        .harness
        .set_declaration(&mallory_id, setup.harness.declaration(&alice_id));
    assert_eq!(reason(&bob.check(&mallory_id).await), "user_id_mismatch");
    // A declaration naming Mallory with Alice's chain.
    let alice_chain = alice.chain().await;
    setup
        .harness
        .set_declaration(&mallory_id, declared(&mallory_id, &alice_chain, &mallory_key, START));
    assert_eq!(reason(&bob.check(&mallory_id).await), "root_key_mismatch");

    // Mallory's own declaration, made wrong.
    let root = mallory.chain().await[0].clone();
    let other = alice_chain[0].clone();
    let too_long = vec![root.clone(); MAX_ROTATIONS as usize + 2];
    let repeating = [root.clone(), other, root.clone()];
    let cases = [
        (declared(&mallory_id, &[], &mallory_key, START), "malformed"),
        (
            declared(&mallory_id, std::slice::from_ref(&root), &mallory_key, -1),
            "malformed",
        ),
        (
            declared(
                &mallory_id,
                std::slice::from_ref(&root),
                &mallory_key,
                MAX_SAFE_INTEGER + 1,
            ),
            "malformed",
        ),
        (declared(&mallory_id, &too_long, &mallory_key, START), "chain_too_long"),
        (
            declared(&mallory_id, &repeating, &mallory_key, START),
            "chain_repeats_key",
        ),
        (
            forged(&mallory_id, &repeating, &mallory_key, START),
            "chain_repeats_key",
        ),
        (
            forged(&mallory_id, std::slice::from_ref(&root), &mallory_key, START),
            "bad_master_sig",
        ),
        // The master key's signature is checked with the master key the
        // declaration binds, before that is compared with the account's.
        (
            forged(&mallory_id, std::slice::from_ref(&root), &alice_key, START),
            "bad_master_sig",
        ),
        (
            declared(&mallory_id, std::slice::from_ref(&root), &alice_key, START),
            "master_key_mismatch",
        ),
    ];
    for (declaration, expected) in cases {
        setup.harness.set_declaration(&mallory_id, declaration);
        assert_eq!(reason(&bob.check(&mallory_id).await), expected);
    }
    setup.harness.set_declaration(
        &mallory_id,
        Some(FakeDeclaration::Invalid {
            reason: "bad_signature".into(),
        }),
    );
    let bad = bob.check(&mallory_id).await;
    assert_eq!(reason(&bad), "bad_signature");
    assert_eq!(bad.verdict(), IdentityVerdict::Warning);
    assert_eq!(remembered(&bad), None);

    // The server replaces Alice's cross-signing identity.
    setup.server.replace_identity(&alice_id).unwrap();
    let replaced = bob.check(&alice_id).await;
    assert_eq!(reason(&replaced), "master_key_mismatch");
    assert_eq!(replaced.verdict(), IdentityVerdict::Warning);
    assert_eq!(remembered(&replaced), Some(end(0, &alice_chain[0])));
}

/// A missing declaration warns when the root ID is known; else the key
/// identity is unbound, which only verifying in person lets through.
pub async fn a_missing_declaration_warns_only_when_the_root_id_is_known<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(80).await;
    let alice_id = alice.user_id();
    let scanned = alice.scan().await;
    let bob = setup.regular_account("bob", 81).await;
    let carol = setup.regular_account("carol", 82).await;
    bob.check(&alice_id).await;
    setup.harness.set_declaration(&alice_id, None);

    let removed = bob.check(&alice_id).await;
    assert_eq!(key_part(&removed).declaration, DeclarationStatus::Missing);
    assert_eq!(removed.verdict(), IdentityVerdict::Warning);
    assert_eq!(removed.action(Registration::None), ContactAction::Refuse);
    // Alice's phone publishes it again on its own; verifying in person
    // does not stand in for it.
    let refused = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap_err();
    assert_eq!(code(refused), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));

    // Nothing binds the master key for whoever has not seen the root ID:
    // shown apart, nothing to confirm, and no direct chat or invitation
    // until the user verified the master key in person.
    let unseen = carol.check(&alice_id).await;
    assert_eq!(unseen.verdict(), IdentityVerdict::Unbound);
    assert_eq!(key_part(&unseen).accounts, KnownAccounts::None);
    assert_eq!(remembered(&unseen), None);
    assert!(!unseen.verified);
    assert_eq!(
        unseen.action(Registration::Key(&scanned.master_key)),
        ContactAction::Refuse
    );
    let unconfirmable = carol
        .identity
        .confirm_contact(&alice_id, &unseen.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(
        code(unconfirmable),
        (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into())
    );
    // A key identity's QR code carries its current key.
    let without_key = ScannedIdentity {
        current_key: None,
        ..scanned.clone()
    };
    let error = carol
        .identity
        .verify_in_person(&alice_id, &without_key)
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    let other_key = setup.master_key("scanned");
    let wrong = ScannedIdentity {
        master_key: other_key.clone(),
        ..scanned.clone()
    };
    let wrong = carol.identity.verify_in_person(&alice_id, &wrong).await.unwrap_err();
    assert_eq!(code(wrong), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
    let verified = carol.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
    assert_eq!(verified.verdict(), IdentityVerdict::Unbound);
    assert!(verified.verified && verified.verified_in_person);
    assert_eq!(remembered(&verified), None);
    assert_eq!(verified.action(Registration::None), ContactAction::Proceed);
    assert_eq!(verified.action(Registration::Key(&other_key)), ContactAction::Ask);
    assert_eq!(carol.check(&alice_id).await, verified);
    // Only for that master key.
    setup.server.replace_identity(&alice_id).unwrap();
    let replaced = carol.check(&alice_id).await;
    assert!(!replaced.verified);
    assert_eq!(
        replaced.action(Registration::Key(replaced.master_key.as_ref().unwrap())),
        ContactAction::Refuse
    );

    // So is a new key identity before it set up cross-signing, and there
    // is no master key to verify.
    let dave = setup.phone(83);
    let new = dave
        .identity
        .create_key_identity(SERVER, MnemonicLanguage::English)
        .await
        .unwrap();
    dave.log_in(&setup.server, &new.identity.user_id).await;
    let early = carol.check(&new.identity.user_id).await;
    assert_eq!(early.master_key, None);
    assert_eq!(early.verdict(), IdentityVerdict::Unbound);
    assert_eq!(early.action(Registration::None), ContactAction::Refuse);
    assert_eq!(early.shown(), None);
    let guess = ScannedIdentity {
        master_key: other_key,
        current_key: Some(new.identity.current_key.clone()),
    };
    let nothing = carol
        .identity
        .verify_in_person(&new.identity.user_id, &guess)
        .await
        .unwrap_err();
    assert_eq!(code(nothing), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));

    // Only a key identity's QR code carries a current key.
    let erin = setup.regular_account("erin", 84).await;
    let regular_scan = ScannedIdentity {
        current_key: scanned.current_key.clone(),
        ..erin.scan().await
    };
    let error = carol
        .identity
        .verify_in_person(&erin.user_id(), &regular_scan)
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidInput);
}

/// The account ID says what kind of account a check looks at.
pub async fn account_ids_say_what_kind_of_account_to_check<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let bob = setup.regular_account("bob", 85).await;
    let carol = setup.regular_account("carol", 86).await;
    let regular_check = bob.check(&carol.user_id()).await;
    assert_eq!(regular_check.kind, AccountKind::Regular);
    assert_eq!(regular_check.key_identity, None);
    assert!(regular_check.master_key.is_some());
    assert_eq!(regular_check.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(
        regular_check.action(Registration::Key(regular_check.master_key.as_ref().unwrap())),
        ContactAction::Proceed
    );
    let registered_before = setup.master_key("registered");
    assert_eq!(
        regular_check.action(Registration::Key(&registered_before)),
        ContactAction::Ask
    );

    // Neither form (`not_a_usir_account_id`): only its server vouches
    // for it.
    let a = |n: usize| "a".repeat(n);
    for id in [
        format!("@k{}:{SERVER}", a(31)),
        format!("@k{}1:{SERVER}", a(31)),
        format!("@K{}:{SERVER}", a(32)),
        format!("@k{}:{SERVER}", "A".repeat(32)),
        format!("@u{}:{SERVER}", a(15)),
        format!("@k{}", a(32)),
        format!("@bob:{SERVER}"),
    ] {
        let check = bob.check(&UserId::new(id.clone())).await;
        assert_eq!(check.kind, AccountKind::Other, "{id}");
        assert_eq!(check.key_identity, None, "{id}");
    }
    // The form of a key identity is only a claim: the check says what
    // the account is.
    let unknown = bob.check(&UserId::new(format!("@k{}:{SERVER}", a(32)))).await;
    assert_eq!(unknown.kind, AccountKind::Key);
    assert_eq!(unknown.verdict(), IdentityVerdict::Unbound);
}

/// Only a key identity declares its master key. Of any other account the one
/// that the user confirmed or verified in person is remembered, and another
/// one asks, until the user accepts that one or the account uses the accepted
/// one again. One that was only seen asks nobody: a direct chat compares it
/// with the one it registered.
pub async fn another_master_key_than_the_accepted_one_asks<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let (bob, server) = setup.misled_account("bob", 310).await;
    let [second, third] = ["second", "third"].map(|name| setup.master_key(name));
    for (localpart, kind, in_person) in [
        (regular("carol"), AccountKind::Regular, false),
        (regular("dave"), AccountKind::Regular, true),
        ("carol".to_owned(), AccountKind::Other, false),
        ("dave".to_owned(), AccountKind::Other, true),
    ] {
        let user = UserId::new(format!("@{localpart}:{SERVER}"));
        let accept = async |master_key: &MasterKey| {
            let accepted = if in_person {
                let scanned = ScannedIdentity {
                    master_key: master_key.clone(),
                    current_key: None,
                };
                bob.identity.verify_in_person(&user, &scanned).await.unwrap()
            } else {
                bob.confirm(&bob.check(&user).await).await
            };
            assert_eq!(accepted.master_key.as_ref(), Some(master_key));
            assert_eq!(accepted.accepted.as_ref(), Some(master_key));
            assert_eq!(accepted.verdict(), IdentityVerdict::NoObjection);
            assert_eq!(accepted.action(Registration::None), ContactAction::Proceed);
            assert_eq!(accepted.verified_in_person, in_person);
            assert_eq!(accepted.accepted_in_person, in_person);
            assert_eq!(bob.check(&user).await, accepted);
            // Confirming what was accepted takes nothing from it.
            assert_eq!(bob.confirm(&accepted).await, accepted);
        };

        // Only seen, one after the other.
        for name in ["first", "second"] {
            server.show(&user, Some(name));
            let seen = bob.check(&user).await;
            assert_eq!((seen.kind, &seen.accepted), (kind, &None));
            assert!(!seen.accepted_in_person);
            assert_eq!(seen.master_key, Some(setup.master_key(name)));
            assert_eq!(seen.verdict(), IdentityVerdict::NoObjection);
            assert_eq!(seen.action(Registration::None), ContactAction::Proceed);
        }
        accept(&second).await;

        // The server puts in another one. Everything asks, also what never
        // registered the account, and it is said once.
        let mut events = bob.identity.subscribe();
        server.show(&user, Some("third"));
        let replaced = bob.check(&user).await;
        assert_eq!(replaced.master_key.as_ref(), Some(&third));
        assert_eq!(replaced.accepted.as_ref(), Some(&second));
        assert_eq!(replaced.accepted_in_person, in_person);
        assert_eq!(replaced.verdict(), IdentityVerdict::Changed);
        assert!(!replaced.verified && !replaced.verified_in_person);
        for registered in [
            Registration::None,
            Registration::Key(&second),
            Registration::Key(&third),
            Registration::Lost,
        ] {
            assert_eq!(replaced.action(registered), ContactAction::Ask, "{registered:?}");
        }
        assert_eq!(bob.check(&user).await, replaced);
        assert_eq!(bob.identity.last_check(&user).await.unwrap(), Some(replaced.clone()));
        assert_eq!(drain(&mut events), [IdentityEvent::ContactChanged(replaced)]);

        // Without any there is nothing to accept.
        server.show(&user, None);
        let gone = bob.check(&user).await;
        assert_eq!((&gone.accepted, gone.shown()), (&Some(second.clone()), None));
        assert_eq!(gone.verdict(), IdentityVerdict::Changed);
        assert_eq!(gone.action(Registration::None), ContactAction::Refuse);

        // The accepted one again: nothing to ask.
        server.show(&user, Some("second"));
        let back = bob.check(&user).await;
        assert_eq!(back.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(back.action(Registration::Key(&second)), ContactAction::Proceed);
        assert!(!back.verified && !back.verified_in_person);

        // The user accepts the other one: from now on the first one asks.
        server.show(&user, Some("third"));
        accept(&third).await;
        server.show(&user, Some("second"));
        let earlier = bob.check(&user).await;
        assert_eq!(earlier.accepted.as_ref(), Some(&third));
        assert_eq!(earlier.verdict(), IdentityVerdict::Changed);

        // Confirming another one than the one verified in person is less.
        let confirmed = bob.confirm(&earlier).await;
        assert_eq!(confirmed.accepted.as_ref(), Some(&second));
        assert!(!confirmed.accepted_in_person);
    }
}

/// A verification in person ends when the account shows another master key,
/// also when it uses the verified one again: of a key identity without a
/// declaration, nothing else lets the user go on.
pub async fn a_master_key_used_again_is_not_verified_in_person<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(312).await;
    let alice_id = alice.user_id();
    setup.harness.set_declaration(&alice_id, None);
    let (bob, server) = setup.misled_account("bob", 313).await;
    let scanned = alice.scan().await;
    for _ in 0..2 {
        assert_eq!(
            bob.check(&alice_id).await.action(Registration::None),
            ContactAction::Refuse
        );
        let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
        assert!(verified.verified && verified.verified_in_person);
        assert_eq!(verified.action(Registration::None), ContactAction::Proceed);
        // What counts for a key identity is its declaration.
        assert_eq!(verified.accepted, None);

        server.show(&alice_id, Some("other"));
        let other = bob.check(&alice_id).await;
        assert!(!other.verified && !other.verified_in_person);
        assert_eq!(other.verdict(), IdentityVerdict::Unbound);
        assert_eq!(other.action(Registration::None), ContactAction::Refuse);
        server.show_the_real_one(&alice_id);
    }
}

/// When a key identity that the user verified in person shows another master
/// key, a longer chain or another account, the check says that there was a
/// verification in person, until the user accepts the other one.
pub async fn what_was_verified_in_person_is_said_after_it_changed<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    let alice = setup.key_account(314).await;
    let moved_id = setup.key_account_on(&hs2, OTHER_SERVER, 314).await.user_id();
    let bob = setup.federated_account("bob", 315, &hs2).await;
    let alice_id = alice.user_id();
    let in_person = |check: &IdentityCheck| (check.verified_in_person, check.accepted_in_person);

    // Verified before there was a declaration, and after.
    let declaration = setup.harness.declaration(&alice_id);
    setup.harness.set_declaration(&alice_id, None);
    assert_eq!(in_person(&bob.check(&alice_id).await), (false, false));
    let scanned = alice.scan().await;
    let unbound = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
    assert_eq!(in_person(&unbound), (true, true));
    setup.harness.set_declaration(&alice_id, declaration);
    let declared = bob.check(&alice_id).await;
    assert_eq!(in_person(&declared), (true, true));
    // Confirming the same identity takes nothing from it.
    assert_eq!(bob.confirm(&declared).await, declared);

    // The same root ID on another account, which the user only confirms.
    let elsewhere = bob.check(&moved_id).await;
    assert_eq!(elsewhere.verdict(), IdentityVerdict::Changed);
    assert_eq!(in_person(&elsewhere), (false, true));
    assert_eq!(in_person(&bob.confirm(&elsewhere).await), (false, false));
    assert_eq!(in_person(&bob.check(&alice_id).await), (true, true));

    // Another master key with the same chain.
    setup.harness.clock().advance(MINUTE);
    let alice = setup.reset_on_new_device(&alice, 316).await;
    let reset = bob.check(&alice_id).await;
    assert_eq!(valid(&reset), (ChainComparison::Same, MasterKeyBinding::Changed));
    assert_eq!(in_person(&reset), (false, true));
    assert_eq!(in_person(&bob.confirm(&reset).await), (false, false));

    // A longer chain.
    let scanned = alice.scan().await;
    let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
    assert_eq!(in_person(&verified), (true, true));
    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let rotated = bob.check(&alice_id).await;
    assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(in_person(&rotated), (false, true));
    assert_eq!(in_person(&bob.confirm(&rotated).await), (false, false));

    // An account that is seen for the first time goes by its root ID.
    for (seed, confirmed) in [(317, false), (318, true)] {
        let carol = setup.key_account(seed).await;
        let moved_id = setup.key_account_on(&hs2, OTHER_SERVER, seed).await.user_id();
        let scanned = carol.scan().await;
        let met = bob.identity.verify_in_person(&carol.user_id(), &scanned).await.unwrap();
        assert_eq!(in_person(&met), (true, true));
        if confirmed {
            setup.harness.clock().advance(MINUTE);
            setup.rotate(&carol).await;
            let rotated = bob.check(&carol.user_id()).await;
            bob.confirm(&rotated).await;
        }
        let elsewhere = bob.check(&moved_id).await;
        assert_eq!(in_person(&elsewhere), (false, !confirmed));
    }
}

/// The master key called `name`, in the code of an account that is no key
/// identity.
fn code_with<H: IdentityHarness>(setup: &Setup<'_, H>, name: &str) -> ScannedIdentity {
    ScannedIdentity {
        master_key: setup.master_key(name),
        current_key: None,
    }
}

/// Scans a code of `user` in person that is not what the account shows. The
/// last check as it reads now.
pub async fn does_not_fit<H: IdentityHarness>(
    phone: &Phone<'_, H>,
    user: &UserId,
    scanned: &ScannedIdentity,
) -> IdentityCheck {
    let mismatch = phone.identity.verify_in_person(user, scanned).await.unwrap_err();
    assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
    phone.identity.last_check(user).await.unwrap().unwrap()
}

/// When a code scanned in person does not fit, some server shows an identity
/// that is not the contact's, or the code was an old one. Whoever the account
/// was to the user before, everything asks from then on, and says so once,
/// until the user goes on with what the account shows or a scan fits.
pub async fn a_scan_that_does_not_fit_asks_until_the_user_decides<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let (bob, server) = setup.misled_account("bob", 330).await;
    let [shown, scanned] = ["shown", "scanned"].map(|name| code_with(&setup, name));
    // Only seen, confirmed, and verified in person.
    for (localpart, accepted) in [
        (regular("carol"), None),
        ("carol".to_owned(), Some(false)),
        (regular("dave"), Some(true)),
    ] {
        let user = UserId::new(format!("@{localpart}:{SERVER}"));
        server.show(&user, Some("shown"));
        let seen = bob.check(&user).await;
        match accepted {
            None => assert_eq!(seen.accepted, None),
            Some(false) => drop(bob.confirm(&seen).await),
            Some(true) => drop(bob.identity.verify_in_person(&user, &shown).await.unwrap()),
        }
        let mut events = bob.identity.subscribe();

        let asks = does_not_fit(&bob, &user, &scanned).await;
        assert!(asks.not_as_scanned);
        assert_eq!(asks.master_key.as_ref(), Some(&shown.master_key));
        assert_eq!(asks.accepted, accepted.map(|_| shown.master_key.clone()));
        assert_eq!(asks.accepted_in_person, accepted == Some(true));
        assert!(!asks.verified && !asks.verified_in_person);
        assert_eq!(asks.verdict(), IdentityVerdict::Changed);
        for registered in [
            Registration::None,
            Registration::Key(&shown.master_key),
            Registration::Key(&scanned.master_key),
            Registration::Lost,
        ] {
            assert_eq!(asks.action(registered), ContactAction::Ask, "{registered:?}");
        }
        assert_eq!(drain(&mut events), [IdentityEvent::ContactChanged(asks.clone())]);

        // However often anybody looks, and scans once more.
        assert_eq!(bob.check(&user).await, asks);
        assert_eq!(does_not_fit(&bob, &user, &scanned).await, asks);
        assert_eq!(drain(&mut events), []);
        // Whatever else the servers show.
        server.show(&user, Some("another"));
        let another = bob.check(&user).await;
        assert!(another.not_as_scanned);
        assert_eq!(another.action(Registration::None), ContactAction::Ask);
        server.show(&user, None);
        let without = bob.check(&user).await;
        assert!(without.not_as_scanned);
        assert_eq!(without.action(Registration::None), ContactAction::Refuse);
        server.show(&user, Some("shown"));
        let again = bob.check(&user).await;
        assert!(again.not_as_scanned);
        assert_eq!(again.verdict(), IdentityVerdict::Changed);
        drain(&mut events);

        // The user goes on with that. It is not verified in person any more,
        // also when it was before.
        let confirmed = bob.confirm(&again).await;
        assert!(!confirmed.not_as_scanned && !confirmed.verified && !confirmed.verified_in_person);
        assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(bob.check(&user).await, confirmed);
        let said = confirmation(&user, &shown.master_key, None, None, false);
        assert_eq!(drain(&mut events), [said]);

        // Or a scan fits.
        assert!(does_not_fit(&bob, &user, &scanned).await.not_as_scanned);
        let verified = bob.identity.verify_in_person(&user, &shown).await.unwrap();
        assert!(!verified.not_as_scanned && verified.verified_in_person);
        assert_eq!(verified.action(Registration::None), ContactAction::Proceed);
        assert_eq!(bob.check(&user).await, verified);

        // Not the next one, with nothing else in between. To go on in spite
        // of it is not to have verified the contact, also when it was before.
        let asks = does_not_fit(&bob, &user, &scanned).await;
        assert!(!bob.confirm(&asks).await.verified_in_person);
        assert!(!bob.check(&user).await.verified_in_person);
    }
}

/// The servers come to show what the user scanned: they were late, or have
/// given up. That is what the user accepted then, and another one asks again,
/// so nobody makes the user forget the scan by showing it once. But the user
/// was told that it did not fit, so nobody calls it verified in person.
pub async fn what_was_scanned_is_accepted_once_the_account_shows_it<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let (bob, server) = setup.misled_account("bob", 331).await;
    let carol = UserId::new(format!("@{}:{SERVER}", regular("carol")));
    let scanned = code_with(&setup, "scanned");
    server.show(&carol, Some("shown"));
    let mut events = bob.identity.subscribe();
    let asks = does_not_fit(&bob, &carol, &scanned).await;

    server.show(&carol, Some("scanned"));
    let fits = bob.check(&carol).await;
    assert!(!fits.not_as_scanned && !fits.verified && !fits.verified_in_person);
    assert_eq!(fits.accepted.as_ref(), Some(&scanned.master_key));
    assert!(fits.accepted_in_person);
    assert_eq!(fits.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(fits.action(Registration::None), ContactAction::Proceed);
    assert_eq!(bob.check(&carol).await, fits);

    server.show(&carol, Some("shown"));
    let back = bob.check(&carol).await;
    assert!(!back.not_as_scanned && back.accepted_in_person);
    assert_eq!(back.accepted.as_ref(), Some(&scanned.master_key));
    assert_eq!(back.verdict(), IdentityVerdict::Changed);
    assert_eq!(
        drain(&mut events),
        [asks, fits, back].map(IdentityEvent::ContactChanged)
    );

    // A key identity that the user never saw, and one that they confirmed:
    // the servers put in another master key.
    for (seed, confirmed) in [(332, false), (333, true)] {
        let alice = setup.key_account(seed).await;
        let alice_id = alice.user_id();
        let scanned = alice.scan().await;
        let genuine = setup.harness.declaration(&alice_id);
        if confirmed {
            bob.confirm(&bob.check(&alice_id).await).await;
        } else {
            setup.harness.set_declaration(&alice_id, None);
        }
        server.show(&alice_id, Some("shown"));
        let asks = does_not_fit(&bob, &alice_id, &scanned).await;
        assert!(asks.not_as_scanned);
        assert_eq!(asks.action(Registration::None), ContactAction::Refuse);

        server.show_the_real_one(&alice_id);
        setup.harness.set_declaration(&alice_id, genuine);
        let fits = bob.check(&alice_id).await;
        assert!(!fits.not_as_scanned && !fits.verified_in_person && fits.accepted_in_person);
        assert_eq!(fits.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(remembered(&fits), Some(end(0, &alice.chain().await[0])));
        // That is not how it was remembered: what comes later asks.
        setup.harness.clock().advance(MINUTE);
        let alice = setup.reset_on_new_device(&alice, seed + 10).await;
        let reset = bob.check(&alice_id).await;
        assert_eq!(valid(&reset), (ChainComparison::Same, MasterKeyBinding::Changed));
        assert!(!reset.not_as_scanned && reset.accepted_in_person);
        let verified = bob.identity.verify_in_person(&alice_id, &alice.scan().await).await;
        assert!(verified.unwrap().verified_in_person);
    }
}

/// The code can be from a phone that the contact does not use any more, and
/// whoever has that phone can bring its identity back with the server. So
/// what was accepted is not given up for a scan that did not fit, and the
/// scan is not forgotten either.
pub async fn a_scan_that_did_not_fit_makes_up_for_nothing_else<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let (bob, server) = setup.misled_account("bob", 336).await;
    let carol = UserId::new(format!("@{}:{SERVER}", regular("carol")));
    server.show(&carol, Some("present"));
    bob.confirm(&bob.check(&carol).await).await;
    does_not_fit(&bob, &carol, &code_with(&setup, "former")).await;
    for _ in 0..2 {
        server.show(&carol, Some("former"));
        let former = bob.check(&carol).await;
        assert!(!former.not_as_scanned);
        assert_eq!(former.accepted, Some(setup.master_key("present")));
        assert_eq!(former.verdict(), IdentityVerdict::Changed);
        server.show(&carol, Some("present"));
        let present = bob.check(&carol).await;
        assert!(present.not_as_scanned);
        assert_eq!(present.verdict(), IdentityVerdict::Changed);
    }

    // A key identity that has replaced its key.
    let alice = setup.key_account(337).await;
    let alice_id = alice.user_id();
    let chain = alice.chain().await;
    let former = declared(&alice_id, &chain, &setup.master_key("former"), START);
    let from_the_old_phone = ScannedIdentity {
        master_key: setup.master_key("former"),
        current_key: Some(chain[0].clone()),
    };
    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let genuine = setup.harness.declaration(&alice_id);
    bob.confirm(&bob.check(&alice_id).await).await;
    let asks = does_not_fit(&bob, &alice_id, &from_the_old_phone).await;
    assert!(asks.not_as_scanned);
    assert_eq!(valid(&asks), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(asks.verdict(), IdentityVerdict::Changed);
    for _ in 0..2 {
        server.show(&alice_id, Some("former"));
        setup.harness.set_declaration(&alice_id, former.clone());
        let former = bob.check(&alice_id).await;
        assert!(!former.not_as_scanned);
        assert_eq!(valid(&former).0, ChainComparison::Shorter);
        assert_eq!(former.verdict(), IdentityVerdict::Warning);
        server.show_the_real_one(&alice_id);
        setup.harness.set_declaration(&alice_id, genuine.clone());
        assert_eq!(bob.check(&alice_id).await, asks);
    }
    assert_eq!(bob.confirm(&asks).await.verdict(), IdentityVerdict::NoObjection);

    // The master key alone does not make it fit: another key is the current
    // one on the phone.
    let real = alice.scan().await;
    let other_key = ScannedIdentity {
        current_key: Some(chain[0].clone()),
        ..real.clone()
    };
    assert!(does_not_fit(&bob, &alice_id, &other_key).await.not_as_scanned);
    // Without a declaration there is nothing to say about that, and the
    // warning is about the declaration.
    setup.harness.set_declaration(&alice_id, None);
    for scanned in [&other_key, &real] {
        let withheld = does_not_fit(&bob, &alice_id, scanned).await;
        assert!(!withheld.not_as_scanned);
        assert_eq!(withheld.verdict(), IdentityVerdict::Warning);
    }
    // With it there is.
    setup.harness.set_declaration(&alice_id, genuine);
    let declared = bob.check(&alice_id).await;
    assert!(!declared.not_as_scanned && declared.accepted_in_person);
    assert_eq!(declared.verdict(), IdentityVerdict::NoObjection);
}

/// Only a verification in person lets the user go on with an unbound key
/// identity, and of two the later one counts.
pub async fn an_unbound_key_identity_is_not_verified_when_a_later_scan_does_not_fit<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(338).await;
    let alice_id = alice.user_id();
    setup.harness.set_declaration(&alice_id, None);
    let bob = setup.regular_account("bob", 339).await;
    let scanned = alice.scan().await;
    let other = ScannedIdentity {
        master_key: setup.master_key("other"),
        current_key: Some(setup.stranger_key(340).await),
    };
    for _ in 0..2 {
        let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
        assert_eq!(verified.verdict(), IdentityVerdict::Unbound);
        assert_eq!(verified.action(Registration::None), ContactAction::Proceed);

        let mut events = bob.identity.subscribe();
        let refused = does_not_fit(&bob, &alice_id, &other).await;
        assert!(refused.not_as_scanned && !refused.verified_in_person);
        assert_eq!(refused.verdict(), IdentityVerdict::Unbound);
        assert_eq!(refused.action(Registration::None), ContactAction::Refuse);
        assert_eq!(drain(&mut events), [IdentityEvent::ContactChanged(refused.clone())]);
        assert_eq!(bob.check(&alice_id).await, refused);
        let shown = refused.shown().unwrap();
        let unconfirmable = bob.identity.confirm_contact(&alice_id, &shown).await.unwrap_err();
        assert_eq!(
            code(unconfirmable),
            (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into())
        );
    }
}

/// A peer record gives way to what the user confirmed, and a first sight
/// gives way to it.
pub async fn peer_records_are_compared_in_full<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(90).await;
    let alice_id = alice.user_id();
    let old_master_key = alice.master_key().await;
    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let master_key = alice.master_key().await;
    let chain = alice.chain().await;
    let genuine = setup.harness.declaration(&alice_id);
    let record = RecordedIdentity {
        master_key: master_key.clone(),
        chain_end: end(1, &chain[1]),
        declaration_ts: declared_ts(genuine.clone()),
        updated_ts: START + 60_000,
    };
    // A rotation shown by whoever holds the retired root key: for the
    // comparisons here, any valid declaration of another chain.
    let x = setup.stranger_key(91).await;
    let other_chain = declared(&alice_id, &[chain[0].clone(), x.clone()], &master_key, START + 5);

    // The record first: the forged rotation is forked.
    let bob = setup.regular_account("bob", 92).await;
    assert_eq!(
        bob.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
        RecordOutcome::Added
    );
    assert_eq!(bob.remembered(&alice_id).await, Some(end(1, &chain[1])));
    setup.harness.set_declaration(&alice_id, other_chain.clone());
    assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::Forked);
    setup.harness.set_declaration(&alice_id, genuine.clone());
    let checked = bob.check(&alice_id).await;
    assert_eq!(valid(&checked), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(checked.verdict(), IdentityVerdict::NoObjection);

    // A check first: what was seen first gives way to the record, and
    // the last check reads again.
    let carol = setup.regular_account("carol", 93).await;
    setup.harness.set_declaration(&alice_id, other_chain.clone());
    assert_eq!(valid(&carol.check(&alice_id).await).0, ChainComparison::New);
    let mut events = carol.identity.subscribe();
    assert_eq!(
        carol.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
        RecordOutcome::Replaced
    );
    assert_eq!(carol.remembered(&alice_id).await, Some(end(1, &chain[1])));
    let reread = carol.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(valid(&reread).0, ChainComparison::Forked);
    assert_eq!(drain(&mut events), [IdentityEvent::ContactChanged(reread)]);
    setup.harness.set_declaration(&alice_id, genuine.clone());
    assert_eq!(carol.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);

    // What the user confirmed on this phone stays, against a record that
    // disagrees and one that ends earlier: they are out of date.
    let dave = setup.regular_account("dave", 94).await;
    let seen = dave.check(&alice_id).await;
    dave.confirm(&seen).await;
    let other_end = RecordedIdentity {
        chain_end: end(1, &x),
        updated_ts: START + 90_000,
        ..record.clone()
    };
    assert_eq!(
        dave.identity.remember_peer_record(&alice_id, &other_end).await.unwrap(),
        RecordOutcome::Kept
    );
    let shorter = RecordedIdentity {
        chain_end: end(0, &chain[0]),
        ..record.clone()
    };
    assert_eq!(
        dave.identity.remember_peer_record(&alice_id, &shorter).await.unwrap(),
        RecordOutcome::Kept
    );
    assert_eq!(
        dave.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
        RecordOutcome::Agreed
    );
    assert_eq!(dave.remembered(&alice_id).await, Some(end(1, &chain[1])));

    // Between two records that disagree, the later one counts.
    let erin = setup.regular_account("erin", 95).await;
    let older = RecordedIdentity {
        chain_end: end(1, &x),
        declaration_ts: START + 5,
        updated_ts: START + 10,
        ..record.clone()
    };
    assert_eq!(
        erin.identity.remember_peer_record(&alice_id, &older).await.unwrap(),
        RecordOutcome::Added
    );
    assert_eq!(
        erin.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
        RecordOutcome::Replaced
    );
    assert_eq!(
        erin.identity.remember_peer_record(&alice_id, &older).await.unwrap(),
        RecordOutcome::Kept
    );
    assert_eq!(erin.remembered(&alice_id).await, Some(end(1, &chain[1])));

    // A record with another master key, registered before a reset, asks.
    let frank = setup.regular_account("frank", 96).await;
    let before_reset = RecordedIdentity {
        master_key: setup.master_key("before"),
        declaration_ts: START - 1,
        ..record.clone()
    };
    frank
        .identity
        .remember_peer_record(&alice_id, &before_reset)
        .await
        .unwrap();
    let asked = frank.check(&alice_id).await;
    assert_eq!(valid(&asked), (ChainComparison::Same, MasterKeyBinding::Changed));
    assert_eq!(asked.verdict(), IdentityVerdict::Changed);

    // A check, then a record from before the rotation: the record's end
    // is accepted and the rotation is one to confirm, as when the record
    // is read first.
    let before_rotation = RecordedIdentity {
        master_key: old_master_key,
        chain_end: end(0, &chain[0]),
        declaration_ts: START,
        updated_ts: START + 30_000,
    };
    let george = setup.regular_account("george", 97).await;
    assert_eq!(valid(&george.check(&alice_id).await).0, ChainComparison::New);
    assert_eq!(
        george
            .identity
            .remember_peer_record(&alice_id, &before_rotation)
            .await
            .unwrap(),
        RecordOutcome::Replaced
    );
    assert_eq!(george.remembered(&alice_id).await, Some(end(0, &chain[0])));
    let reread = george.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(valid(&reread), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(reread.verdict(), IdentityVerdict::Changed);
    assert_eq!(george.check(&alice_id).await, reread);
    let henry = setup.regular_account("henry", 98).await;
    assert_eq!(
        henry
            .identity
            .remember_peer_record(&alice_id, &before_rotation)
            .await
            .unwrap(),
        RecordOutcome::Added
    );
    assert_eq!(
        valid(&henry.check(&alice_id).await),
        (ChainComparison::Extended, MasterKeyBinding::Changed)
    );

    // Only key identities, no chain longer than there can be, and only a
    // key at its end.
    let regular_id = bob.user_id();
    let too_long = RecordedIdentity {
        chain_end: end(MAX_ROTATIONS + 1, &chain[1]),
        ..record.clone()
    };
    let far_too_long = RecordedIdentity {
        chain_end: end(u32::MAX, &chain[1]),
        ..record.clone()
    };
    let no_key = RecordedIdentity {
        chain_end: end(1, &IdentityPublicKey::new("a".repeat(43))),
        ..record.clone()
    };
    let short_key = RecordedIdentity {
        chain_end: end(1, &IdentityPublicKey::new("a".repeat(40))),
        ..record.clone()
    };
    for (user, record) in [
        (&regular_id, &record),
        (&alice_id, &too_long),
        (&alice_id, &far_too_long),
        (&alice_id, &no_key),
        (&alice_id, &short_key),
    ] {
        let error = frank.identity.remember_peer_record(user, record).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
    }
}

/// With the record's `ts`, a restored phone tells an old declaration shown
/// again.
pub async fn a_restored_phone_recognises_an_old_declaration_from_the_record<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(100).await;
    let alice_id = alice.user_id();
    let k0 = alice.chain().await[0].clone();
    setup.harness.clock().advance(MINUTE);
    let alice = setup.reset_on_new_device(&alice, 101).await;
    // Bob confirmed the new master key before; his peer record keeps it
    // with the declaration's ts. His phone, restored from the server
    // only, reads the record.
    let bob = setup.regular_account("bob", 102).await;
    let record = RecordedIdentity {
        master_key: alice.master_key().await,
        chain_end: end(0, &k0),
        declaration_ts: declared_ts(setup.harness.declaration(&alice_id)),
        updated_ts: START + 60_000,
    };
    assert_eq!(
        bob.identity.remember_peer_record(&alice_id, &record).await.unwrap(),
        RecordOutcome::Added
    );
    assert_eq!(
        valid(&bob.check(&alice_id).await),
        (ChainComparison::Same, MasterKeyBinding::Accepted)
    );

    // The server gives the account a master key it controls and shows a
    // declaration for it from before the recorded one, standing for the
    // one Alice made before her reset.
    let server_key = setup.server_master_key(&alice_id).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &[k0], &server_key, START));
    let replayed = bob.check(&alice_id).await;
    assert_eq!(valid(&replayed), (ChainComparison::Same, MasterKeyBinding::Replayed));
    assert_eq!(replayed.verdict(), IdentityVerdict::Warning);
}

/// A root ID known from another account is recognised, and asks.
pub async fn the_root_id_on_another_account_is_only_recognised<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    let alice = setup.key_account(110).await;
    let alice_id = alice.user_id();
    let k0 = alice.chain().await[0].clone();
    let bob = setup.federated_account("bob", 111, &hs2).await;
    bob.check(&alice_id).await;

    // Alice opens an account on another server with the same key.
    // Afterwards another phone of her old account declares it once more.
    setup.harness.clock().advance(MINUTE);
    let moved = setup.key_account_on(&hs2, OTHER_SERVER, 110).await;
    let moved_id = moved.user_id();
    assert_eq!(root_id_of(&moved_id), root_id_of(&alice_id));
    setup.harness.set_declaration(
        &alice_id,
        declared(
            &alice_id,
            std::slice::from_ref(&k0),
            &alice.master_key().await,
            START + 1,
        ),
    );
    let mut events = bob.identity.subscribe();

    // Bob's phone checks the old account again first, then recognises
    // the root ID and asks. The old account's later declaration does not
    // matter: master keys and their ts are remembered per account.
    let recognised = bob.check(&moved_id).await;
    assert_eq!(valid(&recognised), (ChainComparison::Same, MasterKeyBinding::New));
    assert_eq!(
        key_part(&recognised).accounts,
        KnownAccounts::Others {
            accounts: vec![alice_id.clone()],
            rechecked: true,
        }
    );
    assert_eq!(recognised.verdict(), IdentityVerdict::Changed);
    let rechecked = bob.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(
        key_part(&rechecked).declaration,
        DeclarationStatus::Valid {
            chain: ChainComparison::Same,
            presented: end(0, &k0),
            ts: START + 1,
            master_key: MasterKeyBinding::Accepted,
        }
    );

    let confirmed = bob.confirm(&recognised).await;
    assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(
        key_part(&confirmed).accounts,
        KnownAccounts::This {
            others: vec![alice_id.clone()],
        }
    );
    // The old account is unchanged, and also one the root ID is known
    // from.
    let old = bob.check(&alice_id).await;
    assert_eq!(valid(&old), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(old.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(
        key_part(&old).accounts,
        KnownAccounts::This {
            others: vec![moved_id.clone()],
        }
    );

    assert_eq!(
        drain(&mut events),
        [
            IdentityEvent::ContactChanged(rechecked),
            confirmation(
                &moved_id,
                &moved.master_key().await,
                Some(end(0, &k0)),
                Some(START),
                false
            ),
            IdentityEvent::ContactChanged(old),
        ]
    );

    // When the old account's server cannot be reached, Carol's phone
    // says that it could not check it again.
    let carol = setup.federated_account("carol", 112, &hs2).await;
    carol.check(&alice_id).await;
    setup.harness.set_reachable(SERVER, false);
    let unsure = carol.check(&moved_id).await;
    assert_eq!(
        key_part(&unsure).accounts,
        KnownAccounts::Others {
            accounts: vec![alice_id.clone()],
            rechecked: false,
        }
    );
    assert_eq!(unsure.verdict(), IdentityVerdict::Changed);

    // Nor when the old account's check is a warning: the server withholds
    // its declaration from Dave's phone.
    setup.harness.set_reachable(SERVER, true);
    let dave = setup.federated_account("dave", 113, &hs2).await;
    dave.check(&alice_id).await;
    setup.harness.set_declaration(&alice_id, None);
    let withheld = dave.check(&moved_id).await;
    assert_eq!(
        key_part(&withheld).accounts,
        KnownAccounts::Others {
            accounts: vec![alice_id.clone()],
            rechecked: false,
        }
    );
    assert_eq!(withheld.verdict(), IdentityVerdict::Changed);
    let old_for_dave = dave.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(old_for_dave.verdict(), IdentityVerdict::Warning);
}

/// A rotation that one account of a root ID shows counts against the others,
/// whichever is checked first: one that still shows the old chain is a
/// warning, so it does not count as checked again for a third account.
pub async fn a_rotation_on_one_account_counts_against_the_others<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    let alice = setup.key_account(115).await;
    let alice_id = alice.user_id();
    let moved_id = setup.key_account_on(&hs2, OTHER_SERVER, 115).await.user_id();
    let bob = setup.federated_account("bob", 116, &hs2).await;
    let carol = setup.federated_account("carol", 117, &hs2).await;
    let known = [
        (&bob, vec![alice_id.clone(), moved_id.clone()]),
        (&carol, vec![moved_id.clone(), alice_id.clone()]),
    ];
    for (contact, accounts) in &known {
        contact.check(&accounts[0]).await;
        contact.confirm(&contact.check(&accounts[1]).await).await;
    }

    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let third_id = UserId::new(alice_id.as_str().replace(SERVER, "hs3.usir.test"));
    for (contact, accounts) in known {
        let third = contact.check(&third_id).await;
        assert_eq!(
            key_part(&third).accounts,
            KnownAccounts::Others {
                accounts,
                rechecked: false,
            }
        );
        let rotated = contact.identity.last_check(&alice_id).await.unwrap().unwrap();
        assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
        let left = contact.identity.last_check(&moved_id).await.unwrap().unwrap();
        assert_eq!(valid(&left).0, ChainComparison::Shorter);
    }
}

/// A user signature counts while this device holds the private keys of the
/// identity that made it. When the account shows another identity, whoever
/// has the keys of that one signs users too: the user on a new phone, or
/// the server with an identity of its own.
pub async fn user_signatures_count_while_their_identity_is_held<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let carol = setup.regular_account("carol", 330).await.user_id();
    let dave = setup.regular_account("dave", 331).await;
    let (bob, server) = setup.misled_account("bob", 332).await;
    let scanned = dave.scan().await;
    bob.identity.verify_in_person(&dave.user_id(), &scanned).await.unwrap();
    assert!(!bob.check(&carol).await.verified);
    server.sign_everyone();
    let signed = bob.check(&carol).await;
    assert!(signed.verified && !signed.verified_in_person);
    assert_eq!(signed.action(Registration::Lost), ContactAction::Proceed);
    assert_eq!(bob.identity.last_check(&carol).await.unwrap(), Some(signed));

    // Another identity: neither what was found before nor what is there
    // now counts. What the user saw in person does.
    setup.server_master_key(&bob.user_id()).await;
    for check in [
        bob.identity.last_check(&carol).await.unwrap().unwrap(),
        bob.check(&carol).await,
    ] {
        assert!(!check.verified);
        assert_eq!(check.action(Registration::Lost), ContactAction::Ask);
    }
    assert!(bob.check(&dave.user_id()).await.verified);

    // The user resets the account's cross-signing on this phone: what the
    // new identity signed counts, not what was found before.
    setup.reset_cross_signing(&bob).await;
    let before = bob.identity.last_check(&carol).await.unwrap().unwrap();
    assert!(!before.verified);
    assert!(bob.check(&carol).await.verified);
}

/// Once a key identity rotated its key, whoever holds the old seed signs
/// users too, until cross-signing is reset: no user signature counts, found
/// before or after. What the user saw in person does.
pub async fn no_user_signature_counts_halfway_through_a_rotation<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let bob = setup.regular_account("bob", 333).await.user_id();
    let carol = setup.regular_account("carol", 334).await;
    let (alice, server) = setup.misled_key_account(335).await;
    server.sign_everyone();
    let scanned = carol.scan().await;
    alice
        .identity
        .verify_in_person(&carol.user_id(), &scanned)
        .await
        .unwrap();
    let signed = alice.check(&bob).await;
    assert!(signed.verified && !signed.verified_in_person);
    assert_eq!(signed.action(Registration::Lost), ContactAction::Proceed);

    alice.client.pause_for_key_rotation().await.unwrap();
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    for check in [
        alice.identity.last_check(&bob).await.unwrap().unwrap(),
        alice.check(&bob).await,
    ] {
        assert!(!check.verified);
        assert_eq!(check.action(Registration::Lost), ContactAction::Ask);
    }
    assert!(alice.check(&carol.user_id()).await.verified);

    setup.go_on_with_rotation(&alice).await;
    alice.client.resume_after_key_rotation().await.unwrap();
    assert!(!alice.identity.last_check(&bob).await.unwrap().unwrap().verified);
    assert!(alice.check(&bob).await.verified);
}

/// A retired key registered on another server warns whoever saw the
/// rotation.
pub async fn a_retired_key_on_another_account_warns_whoever_saw_the_rotation<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    let alice = setup.key_account(120).await;
    let alice_id = alice.user_id();
    let k0 = alice.chain().await[0].clone();
    let bob = setup.federated_account("bob", 121, &hs2).await;
    let carol = setup.federated_account("carol", 122, &hs2).await;
    let dave = setup.federated_account("dave", 123, &hs2).await;
    for contact in [&bob, &carol, &dave] {
        contact.check(&alice_id).await;
    }

    // Alice rotates because her root key leaked. Bob confirms the
    // rotation; Carol and Dave have not looked since.
    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let rotated = bob.check(&alice_id).await;
    bob.confirm(&rotated).await;

    // Whoever holds the root key registers it on another server.
    let mallory = setup.key_account_on(&hs2, OTHER_SERVER, 120).await;
    let mallory_id = mallory.user_id();
    let bob_sees = bob.check(&mallory_id).await;
    assert_eq!(valid(&bob_sees).0, ChainComparison::Shorter);
    assert_eq!(bob_sees.verdict(), IdentityVerdict::Warning);
    // Carol's phone checks Alice's account again first and sees the
    // rotation there, so the retired key is shorter for her too.
    let carol_sees = carol.check(&mallory_id).await;
    assert_eq!(valid(&carol_sees).0, ChainComparison::Shorter);
    assert_eq!(carol_sees.verdict(), IdentityVerdict::Warning);
    let alice_for_carol = carol.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(alice_for_carol.verdict(), IdentityVerdict::Changed);

    // There they rotate to a key of their own (put into the profile: the
    // fake's phones with the same seed draw the same next key). For Dave,
    // who has not confirmed Alice's rotation, one look at that account
    // makes the two rotations a dispute: Alice's own account is refused
    // until he verifies her in person.
    let x = setup.stranger_key(125).await;
    let retired = k0.clone();
    setup.harness.set_declaration(
        &mallory_id,
        declared(&mallory_id, &[k0, x], &mallory.master_key().await, START + 5),
    );
    let dave_sees = dave.check(&mallory_id).await;
    assert_eq!(valid(&dave_sees).0, ChainComparison::Forked);
    let alice_for_dave = dave.check(&alice_id).await;
    assert_eq!(valid(&alice_for_dave).0, ChainComparison::Forked);
    assert_eq!(alice_for_dave.action(Registration::None), ContactAction::Refuse);
    let refused = dave
        .identity
        .confirm_contact(&alice_id, &alice_for_dave.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));
    let verified = dave
        .identity
        .verify_in_person(&alice_id, &alice.scan().await)
        .await
        .unwrap();
    assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(dave.check(&mallory_id).await.verdict(), IdentityVerdict::Warning);
    // Bob, who confirmed, sees only that account forked.
    assert_eq!(valid(&bob.check(&mallory_id).await).0, ChainComparison::Forked);
    assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);

    // Alice's server joins in and shows the retired key there too, with a
    // master key it controls. That is a warning, so her account does not
    // count as checked again.
    let server_key = setup.server_master_key(&alice_id).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &[retired], &server_key, START + 9));
    let bob_sees = bob.check(&mallory_id).await;
    assert_eq!(
        key_part(&bob_sees).accounts,
        KnownAccounts::Others {
            accounts: vec![alice_id.clone()],
            rechecked: false,
        }
    );
    let alice_for_bob = bob.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(valid(&alice_for_bob).0, ChainComparison::Shorter);
}

/// A profile that cannot be fetched is an error, and changes nothing.
pub async fn a_profile_that_cannot_be_fetched_is_not_a_missing_declaration<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(130).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 131).await;
    let carol = setup.regular_account("carol", 132).await;
    let first = bob.check(&alice_id).await;
    let mut events = bob.identity.subscribe();

    setup.harness.set_reachable(SERVER, false);
    let error = bob.identity.check_contact(&alice_id).await.unwrap_err();
    assert_eq!(code(error), (ErrorKind::Network, client_codes::NETWORK.into()));
    let last = bob.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(last.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&last), remembered(&first));
    // Alice's phone can neither check nor publish its declaration.
    for error in [
        alice.identity.check_own_declaration().await.unwrap_err(),
        alice.identity.publish_declaration().await.unwrap_err(),
    ] {
        assert_eq!(error.kind, ErrorKind::Network);
    }
    // Regular accounts have no declaration to fetch.
    assert_eq!(bob.check(&carol.user_id()).await.kind, AccountKind::Regular);

    setup.harness.set_reachable(SERVER, true);
    assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);
    assert!(drain(&mut events).is_empty());
}

/// Nobody can say whether an account has an identity whose server does not
/// answer.
pub async fn an_account_whose_server_is_silent_is_not_one_without_an_identity<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let bob = setup.regular_account("bob", 135).await;
    let carol = setup.regular_account("carol", 136).await.user_id();
    let dave = setup.server.logged_in_client(&regular("dave")).await;
    let dave = dave.session().unwrap().user_id;
    let first = bob.check(&carol).await;
    let mut events = bob.identity.subscribe();

    for user in [&carol, &dave] {
        setup.server.set_server_answers(user, false);
        let error = bob.identity.check_contact(user).await.unwrap_err();
        let silent = (ErrorKind::Unavailable, matrix_codes::OTHER_SERVER_UNREACHABLE.into());
        assert_eq!(code(error), silent);
    }
    assert_eq!(bob.identity.last_check(&carol).await, Ok(Some(first.clone())));
    assert_eq!(bob.identity.last_check(&dave).await, Ok(None));

    for user in [&carol, &dave] {
        setup.server.set_server_answers(user, true);
    }
    assert_eq!(bob.check(&carol).await, first);
    assert_eq!(bob.check(&dave).await.master_key, None);
    assert!(drain(&mut events).is_empty());
}

/// Verifying in person ends a warning, on the declaration of the key
/// scanned.
pub async fn verifying_in_person_is_the_way_past_a_wrong_memory<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(140).await;
    let alice_id = alice.user_id();
    let k0 = alice.chain().await[0].clone();
    // Bob first sees a rotation shown by whoever holds Alice's root key,
    // with the server, for a master key it controls: at a first sight
    // nothing can tell.
    let server_key = setup.server_master_key(&alice_id).await;
    let x = setup.stranger_key(141).await;
    let other_rotation = [k0.clone(), x];
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 1));
    let bob = setup.regular_account("bob", 142).await;
    assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::New);

    // Alice's phone holds the account's master key no longer, but says first
    // that her key has leaked. She rotates, with a new master key: her
    // declaration is forked, and cannot be confirmed.
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Leaked
    );
    let alice = setup.on_a_new_phone(&alice, 143).await;
    setup.rotate(&alice).await;
    let genuine = setup.harness.declaration(&alice_id);
    let real = bob.check(&alice_id).await;
    assert_eq!(valid(&real).0, ChainComparison::Forked);
    let refused = bob
        .identity
        .confirm_contact(&alice_id, &real.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(code(refused), (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into()));

    // Scanning another master key, or without a valid declaration, ends
    // nothing.
    let scanned = alice.scan().await;
    let other_key = ScannedIdentity {
        master_key: setup.master_key("scanned"),
        ..scanned.clone()
    };
    let mismatch = bob.identity.verify_in_person(&alice_id, &other_key).await.unwrap_err();
    assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
    setup.harness.set_declaration(&alice_id, None);
    let missing = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap_err();
    assert_eq!(code(missing), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
    assert_eq!(bob.remembered(&alice_id).await, Some(end(1, &other_rotation[1])));
    // But it was a check of the account, and the last one now.
    let last = bob.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(key_part(&last).declaration, DeclarationStatus::Missing);

    // On Alice's own declaration, what is remembered starts again from
    // what was verified.
    setup.harness.set_declaration(&alice_id, genuine);
    let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
    assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(remembered(&verified), Some(end(1, &alice.chain().await[1])));
    // The other rotation, shown again for another master key the server
    // controls, warns now.
    let server_key = setup.server_master_key(&alice_id).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &server_key, START + 2));
    assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::Warning);
}

/// Whoever holds all keys of a key identity shows a replacement, once. From
/// then on its own declaration is shorter than what was seen, which is a
/// warning, until the user scans where the chain ends on the contact's phone.
pub async fn a_scan_ends_a_replacement_that_was_only_seen<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(340).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 341).await;
    let before = bob.check(&alice_id).await;
    let genuine = setup.harness.declaration(&alice_id);
    let longer = [alice.chain().await[0].clone(), setup.stranger_key(342).await];
    let replaced = declared(&alice_id, &longer, &alice.master_key().await, START + 1);

    setup.harness.set_declaration(&alice_id, replaced.clone());
    assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::Extended);
    setup.harness.set_declaration(&alice_id, genuine);
    let shorter = bob.check(&alice_id).await;
    assert_eq!(valid(&shorter).0, ChainComparison::Shorter);
    assert_eq!(shorter.verdict(), IdentityVerdict::Warning);
    assert_eq!(remembered(&shorter), remembered(&before));

    let scanned = alice.scan().await;
    let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
    assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(verified.action(Registration::None), ContactAction::Proceed);
    assert_eq!(bob.check(&alice_id).await, verified);
    // Shown again it is as new as it was at first.
    setup.harness.set_declaration(&alice_id, replaced);
    assert_eq!(valid(&bob.check(&alice_id).await).0, ChainComparison::Extended);
}

/// A longer chain is never declared with the master key from before it.
pub async fn a_rotation_is_declared_only_after_cross_signing_is_reset<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(165).await;
    let alice_id = alice.user_id();
    let master_key = alice.master_key().await;
    let k0 = alice.chain().await[0].clone();
    let bob = setup.regular_account("bob", 166).await;
    let carol = setup.regular_account("carol", 167).await;
    bob.check(&alice_id).await;
    carol.check(&alice_id).await;
    let before = setup.harness.declaration(&alice_id);

    // Halfway through a rotation: the key is rotated, cross-signing is
    // not reset yet, and contacts still see the shorter chain.
    setup.harness.clock().advance(MINUTE);
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::NotReset
    );
    let refused = alice.identity.publish_declaration().await.unwrap_err();
    assert_eq!(
        code(refused),
        (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
    );
    assert_eq!(setup.harness.declaration(&alice_id), before);
    assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::NoObjection);

    // Whoever holds the retired root key and, from the same leak, the
    // master key's private key can sign a longer chain for it then: never
    // one Alice's app declares, so it warns Carol and cannot be
    // confirmed.
    let x = setup.stranger_key(168).await;
    let other_rotation = [k0.clone(), x];
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &master_key, START + 1));
    let not_reset = carol.check(&alice_id).await;
    assert_eq!(
        valid(&not_reset),
        (ChainComparison::Extended, MasterKeyBinding::Accepted)
    );
    assert_eq!(not_reset.verdict(), IdentityVerdict::Warning);
    assert_eq!(not_reset.action(Registration::Key(&master_key)), ContactAction::Refuse);
    let unconfirmable = carol
        .identity
        .confirm_contact(&alice_id, &not_reset.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(
        code(unconfirmable),
        (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into())
    );

    // Alice's app resets cross-signing and declares the longer chain with
    // the new master key: one change Bob is asked about. The old master
    // key binds nothing any more.
    setup.go_on_with_rotation(&alice).await;
    let k1 = alice.chain().await[1].clone();
    // The declaration it signed is good as long as nothing changed: whatever
    // the server hides, the app does not take it for a reset that is
    // missing.
    let declared_now = setup.harness.declaration(&alice_id);
    setup.harness.set_declaration(&alice_id, None);
    setup.harness.set_storage_opens(&alice.identity, false);
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Outdated
    );
    alice.identity.publish_declaration().await.unwrap();
    assert_eq!(setup.harness.declaration(&alice_id), declared_now);
    let rotated = bob.check(&alice_id).await;
    assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
    let confirmed = bob.confirm(&rotated).await;
    assert_eq!(remembered(&confirmed), Some(end(1, &k1)));
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &other_rotation, &master_key, START + 2));
    assert_eq!(reason(&bob.check(&alice_id).await), "master_key_mismatch");
}

/// A chain in secret storage that a newer version of the app wrote is not
/// written over: the phone publishes all the same, and the user is asked to
/// update.
pub async fn a_chain_secret_of_a_newer_app_is_left_alone<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(169).await;
    let alice_id = alice.user_id();
    setup.rotate(&alice).await;
    setup.harness.write_newer_chain(&alice.identity).await;
    let mut events = alice.identity.subscribe();

    // The declaration it signed last is written again without a look at
    // secret storage; a new one is signed after another reset.
    setup.harness.set_declaration(&alice_id, None);
    alice.identity.publish_declaration().await.unwrap();
    assert_eq!(drain(&mut events), []);
    setup.go_on_with_rotation(&alice).await;
    assert_eq!(drain(&mut events), [IdentityEvent::UpdateNeeded]);
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::Published
    );
    assert!(setup.harness.newer_chain_is_there(&alice.identity).await);
}

/// Probe f1 of the review of WP4's follow-up, kept as a regression test: the
/// replay of important 1 of the #294 re-review, halfway through a rotation
/// (the server accepted it, cross-signing is not reset yet). Neither the
/// fork of whoever holds the old root key nor the one also signed with the
/// old master key is accepted in person; after the rotation Bob, who saw the
/// fork, needs to meet Alice.
pub async fn the_fork_is_not_accepted_in_person<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(190).await;
    let alice_id = alice.user_id();
    let old_master_key = alice.master_key().await;
    let k0 = alice.chain().await[0].clone();
    let bob = setup.regular_account("bob", 191).await;
    assert_eq!(remembered(&bob.check(&alice_id).await), Some(end(0, &k0)));

    // Halfway: Alice's phone does not declare the longer chain with the
    // old master key, and the profile keeps the shorter one.
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    let k1 = alice.chain().await[1].clone();
    let before = setup.harness.declaration(&alice_id);
    assert_eq!(
        alice.identity.check_own_declaration().await.unwrap(),
        OwnDeclaration::NotReset
    );
    let refused = alice.identity.publish_declaration().await.unwrap_err();
    assert_eq!(
        code(refused),
        (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
    );
    assert_eq!(setup.harness.declaration(&alice_id), before);
    let halfway = alice.scan().await;
    assert_eq!(halfway.current_key.as_ref(), Some(&k1));

    // Whoever holds only the old root key shows a fork for the old
    // master key: its master_sig does not check out.
    let x = setup.stranger_key(192).await;
    let fork = [k0.clone(), x];
    setup
        .harness
        .set_declaration(&alice_id, forged(&alice_id, &fork, &old_master_key, START + 1));
    let unsigned = bob.check(&alice_id).await;
    assert_eq!(reason(&unsigned), "bad_master_sig");
    assert_eq!(unsigned.verdict(), IdentityVerdict::Warning);
    assert_eq!(
        unsigned.action(Registration::Key(&old_master_key)),
        ContactAction::Refuse
    );
    let mismatch = bob.identity.verify_in_person(&alice_id, &halfway).await.unwrap_err();
    assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));

    // Whoever also holds the old master key signs the fork with it: a
    // longer chain with the same master key warns and cannot be
    // confirmed, and the scan of Alice's phone does not take it either.
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &fork, &old_master_key, START + 1));
    let signed = bob.check(&alice_id).await;
    assert_eq!(valid(&signed), (ChainComparison::Extended, MasterKeyBinding::Accepted));
    assert_eq!(signed.verdict(), IdentityVerdict::Warning);
    let unconfirmable = bob
        .identity
        .confirm_contact(&alice_id, &signed.shown().unwrap())
        .await
        .unwrap_err();
    assert_eq!(
        code(unconfirmable),
        (ErrorKind::Conflict, codes::NOT_CONFIRMABLE.into())
    );
    let mismatch = bob.identity.verify_in_person(&alice_id, &halfway).await.unwrap_err();
    assert_eq!(code(mismatch), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
    assert_eq!(bob.remembered(&alice_id).await, Some(end(0, &k0)));

    // Alice finishes the rotation. Bob, who saw the fork, finds her chain
    // forked from it: a warning by design, which verifying in person
    // ends.
    setup.go_on_with_rotation(&alice).await;
    let after = bob.check(&alice_id).await;
    assert_eq!(valid(&after).0, ChainComparison::Forked);
    assert_eq!(after.verdict(), IdentityVerdict::Warning);
    assert_eq!(after.action(Registration::None), ContactAction::Refuse);
    let verified = bob
        .identity
        .verify_in_person(&alice_id, &alice.scan().await)
        .await
        .unwrap();
    assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&verified), Some(end(1, &k1)));
}

/// Probe f2 of the review of WP4's follow-up: an unbound key identity
/// scanned in person keeps the current key scanned for the declarations seen
/// later. Scanned halfway through Alice's rotation (the app shows no QR code
/// then any more, the review's suggestion 1, but the core stays safe if one
/// was scanned), a fork signed with the old master key is forked, not a
/// first sight; Alice's own chain then asks once, for her new master key.
pub async fn an_unbound_scan_keeps_the_key_scanned<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(195).await;
    let alice_id = alice.user_id();
    let old_master_key = alice.master_key().await;
    let k0 = alice.chain().await[0].clone();
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    let k1 = alice.chain().await[1].clone();
    // The server withholds Alice's declaration from Dave, who never saw
    // her: unbound until he scans her phone.
    setup.harness.set_declaration(&alice_id, None);
    let dave = setup.regular_account("dave", 196).await;
    let unbound = dave.check(&alice_id).await;
    assert_eq!(unbound.verdict(), IdentityVerdict::Unbound);
    assert_eq!(unbound.action(Registration::None), ContactAction::Refuse);
    let scanned = dave
        .identity
        .verify_in_person(&alice_id, &alice.scan().await)
        .await
        .unwrap();
    assert_eq!(scanned.verdict(), IdentityVerdict::Unbound);
    assert_eq!(scanned.action(Registration::None), ContactAction::Proceed);

    // A fork signed with the old master key, without the key scanned.
    let x = setup.stranger_key(197).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &[k0, x], &old_master_key, START + 1));
    let forked = dave.check(&alice_id).await;
    assert_eq!(valid(&forked).0, ChainComparison::Forked);
    assert_eq!(forked.verdict(), IdentityVerdict::Warning);
    assert_eq!(forked.action(Registration::None), ContactAction::Refuse);
    assert_eq!(remembered(&forked), None);

    // Alice finishes the rotation: her chain ends with the key scanned,
    // her master key is a new one. One question, then k1.
    setup.go_on_with_rotation(&alice).await;
    let rotated = dave.check(&alice_id).await;
    assert_eq!(valid(&rotated), (ChainComparison::Same, MasterKeyBinding::Changed));
    assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
    assert_eq!(rotated.action(Registration::None), ContactAction::Ask);
    let confirmed = dave.confirm(&rotated).await;
    assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&confirmed), Some(end(1, &k1)));
}

/// Probe f3 of the review of WP4's follow-up: a first contact that comes
/// halfway through a rotation, without a scan, takes a fork signed with the
/// old master key as its first sight. That is the residual risk of a first
/// contact; once Alice finishes, her own declaration is forked, and
/// verifying in person ends it.
pub async fn a_first_sight_of_the_fork_halfway<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(200).await;
    let alice_id = alice.user_id();
    let old_master_key = alice.master_key().await;
    let k0 = alice.chain().await[0].clone();
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    let k1 = alice.chain().await[1].clone();
    let x = setup.stranger_key(201).await;
    setup.harness.set_declaration(
        &alice_id,
        declared(&alice_id, &[k0, x.clone()], &old_master_key, START + 1),
    );
    let erin = setup.regular_account("erin", 202).await;
    let first = erin.check(&alice_id).await;
    assert_eq!(valid(&first), (ChainComparison::New, MasterKeyBinding::New));
    assert_eq!(first.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&first), Some(end(1, &x)));

    setup.go_on_with_rotation(&alice).await;
    let own = erin.check(&alice_id).await;
    assert_eq!(valid(&own).0, ChainComparison::Forked);
    assert_eq!(own.verdict(), IdentityVerdict::Warning);
    assert_eq!(own.action(Registration::None), ContactAction::Refuse);
    let verified = erin
        .identity
        .verify_in_person(&alice_id, &alice.scan().await)
        .await
        .unwrap();
    assert_eq!(valid(&verified), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&verified), Some(end(1, &k1)));
}

/// The first declaration of a key identity that was unbound when it was
/// verified in person is compared with the key scanned.
pub async fn the_key_scanned_from_an_unbound_key_identity_waits_for_its_first_declaration<H: IdentityHarness>(
    harness: &H,
) {
    let setup = Setup::new(harness);
    // The server withholds Alice's declaration: whoever has not seen her
    // root ID cannot tell, and verifies her in person.
    let alice = setup.key_account(170).await;
    let alice_id = alice.user_id();
    let k0 = alice.chain().await[0].clone();
    let genuine = setup.harness.declaration(&alice_id);
    setup.harness.set_declaration(&alice_id, None);
    let scanned = alice.scan().await;
    let bob = setup.regular_account("bob", 171).await;
    let carol = setup.regular_account("carol", 172).await;
    let dave = setup.regular_account("dave", 173).await;
    for contact in [&bob, &carol, &dave] {
        assert_eq!(contact.check(&alice_id).await.verdict(), IdentityVerdict::Unbound);
        let verified = contact.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
        assert_eq!(verified.verdict(), IdentityVerdict::Unbound);
        assert_eq!(verified.action(Registration::None), ContactAction::Proceed);
        assert_eq!(remembered(&verified), None);
    }

    // The first declaration Bob sees ends with the key scanned: what is
    // remembered starts from it.
    setup.harness.set_declaration(&alice_id, genuine);
    let bound = bob.check(&alice_id).await;
    assert_eq!(valid(&bound), (ChainComparison::Same, MasterKeyBinding::Accepted));
    assert_eq!(bound.verdict(), IdentityVerdict::NoObjection);
    assert!(bound.verified_in_person);
    assert_eq!(remembered(&bound), Some(end(0, &k0)));

    // Carol is first shown a longer chain for the master key scanned, by
    // whoever holds the root key and that master key's private key: never
    // one Alice's app declares.
    let x = setup.stranger_key(174).await;
    setup.harness.set_declaration(
        &alice_id,
        declared(&alice_id, &[k0.clone(), x], &scanned.master_key, START + 1),
    );
    let not_reset = carol.check(&alice_id).await;
    assert_eq!(
        valid(&not_reset),
        (ChainComparison::Extended, MasterKeyBinding::Accepted)
    );
    assert_eq!(not_reset.verdict(), IdentityVerdict::Warning);
    assert_eq!(not_reset.action(Registration::None), ContactAction::Refuse);
    assert_eq!(remembered(&not_reset), Some(end(0, &k0)));

    // Alice rotates before Dave sees a declaration: he is asked about the
    // rotation, as if he had seen the chain that ends with the key
    // scanned.
    setup.rotate(&alice).await;
    let k1 = alice.chain().await[1].clone();
    let extended = dave.check(&alice_id).await;
    assert_eq!(valid(&extended), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(extended.verdict(), IdentityVerdict::Changed);
    assert_eq!(remembered(&extended), Some(end(0, &k0)));
    let confirmed = dave.confirm(&extended).await;
    assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
    assert_eq!(remembered(&confirmed), Some(end(1, &k1)));

    // Erin scans Alice's phone after the rotation, while the server
    // withholds the declaration. The server and whoever holds the retired
    // root key then show another rotation: the key scanned is not in it.
    let erin = setup.regular_account("erin", 176).await;
    setup.harness.set_declaration(&alice_id, None);
    erin.identity
        .verify_in_person(&alice_id, &alice.scan().await)
        .await
        .unwrap();
    let server_key = setup.server_master_key(&alice_id).await;
    let y = setup.stranger_key(177).await;
    setup
        .harness
        .set_declaration(&alice_id, declared(&alice_id, &[k0, y], &server_key, START + 2));
    let forked = erin.check(&alice_id).await;
    assert_eq!(valid(&forked).0, ChainComparison::Forked);
    assert_eq!(forked.verdict(), IdentityVerdict::Warning);
    assert_eq!(remembered(&forked), None);
}

/// A sealed record outside the limits of canonical JSON is unreadable, not
/// one of a newer format.
pub async fn sealed_envelopes_are_read_within_the_limits_of_canonical_json<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.regular_account("alice", 156).await;
    let recovery = passphrase("correct horse battery staple");
    alice.client.enable_recovery(&recovery).await.unwrap();
    alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
    let room = RoomId::new("!room:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
    let with = |field: &str, value: Value| {
        let mut changed = sealed.clone();
        changed[field] = value;
        changed
    };
    // A larger version within the limits is a newer format. As a float,
    // or beyond the limits, as parsed account data can hold it, it is
    // malformed: unreadable, and it may be rewritten.
    let newer = with("v", json!(2));
    assert_eq!(
        alice.identity.unseal(CTX, &room, &newer).await.unwrap(),
        Unsealed::NewerFormat
    );
    for v in [
        json!(2.0),
        json!(1.0),
        json!(MAX_SAFE_INTEGER + 1),
        json!(9_223_372_036_854_775_808_u64),
    ] {
        assert_eq!(
            alice.identity.unseal(CTX, &room, &with("v", v.clone())).await.unwrap(),
            Unsealed::Unreadable,
            "{v}"
        );
    }
    // A newer format keeps to the limits too.
    let newer_format = json!({ "v": 2, "format": "usir-sealed-v2" });
    assert_eq!(
        alice.identity.unseal(CTX, &room, &newer_format).await.unwrap(),
        Unsealed::NewerFormat
    );
    for beyond in [json!(1.5), json!(MAX_SAFE_INTEGER + 1), nested(MAX_DEPTH)] {
        let mut changed = newer_format.clone();
        changed["box"] = beyond;
        assert_eq!(
            alice.identity.unseal(CTX, &room, &changed).await.unwrap(),
            Unsealed::Unreadable,
            "{changed}"
        );
    }
    assert_eq!(
        alice.identity.unseal(CTX, &room, &sealed).await.unwrap(),
        Unsealed::Record(record)
    );
}

/// Confirmations and verifications in person are events, also of regular
/// accounts.
pub async fn confirmations_are_events<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(160).await;
    let alice_id = alice.user_id();
    let k0 = alice.chain().await[0].clone();
    let bob = setup.regular_account("bob", 161).await;
    let carol = setup.regular_account("carol", 162).await;
    let carol_id = carol.user_id();
    let carol_key = carol.master_key().await;
    let mut events = bob.identity.subscribe();

    let check = bob.check(&alice_id).await;
    bob.confirm(&check).await;
    let regular_check = bob.check(&carol_id).await;
    bob.confirm(&regular_check).await;
    let wrong = ScannedIdentity {
        master_key: setup.master_key("scanned"),
        current_key: None,
    };
    let wrong = bob.identity.verify_in_person(&carol_id, &wrong).await.unwrap_err();
    assert_eq!(code(wrong), (ErrorKind::Conflict, codes::IN_PERSON_MISMATCH.into()));
    let mismatch = bob.identity.last_check(&carol_id).await.unwrap().unwrap();
    let verified = bob
        .identity
        .verify_in_person(&carol_id, &carol.scan().await)
        .await
        .unwrap();
    assert!(verified.verified && verified.verified_in_person);

    assert_eq!(
        drain(&mut events),
        [
            confirmation(
                &alice_id,
                &alice.master_key().await,
                Some(end(0, &k0)),
                Some(START),
                false
            ),
            confirmation(&carol_id, &carol_key, None, None, false),
            IdentityEvent::ContactChanged(mismatch),
            confirmation(&carol_id, &carol_key, None, None, true),
        ]
    );
}

/// The seed opens the key identity's secret storage: the same on every phone
/// with it, and another one after a rotation.
pub async fn the_seed_opens_secret_storage<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let missing = setup.phone(290).identity.recovery_secret().await.unwrap_err();
    assert_eq!(code(missing), (ErrorKind::NotFound, codes::NO_KEY_IDENTITY.into()));
    let alice = setup.key_account(291).await;
    let secret = alice.identity.recovery_secret().await.unwrap();
    let restored = setup.phone(292);
    restored
        .identity
        .restore_key_identity(alice.mnemonic.as_deref().unwrap(), SERVER)
        .await
        .unwrap();
    assert_eq!(restored.identity.recovery_secret().await.unwrap(), secret);
    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    assert_ne!(alice.identity.recovery_secret().await.unwrap(), secret);
}

/// A regular account's phone gets the record key only from what the user
/// types: where secret storage is set up, and where it is recovered. It
/// takes it once it holds the private keys of the account's identity, and one
/// that got those without it waits for nothing.
pub async fn the_record_key_of_a_regular_account_needs_what_the_user_types<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.regular_account("alice", 300).await;
    let room = RoomId::new("!room:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    let recovery = passphrase("the recovery password of Alice");

    // Only where secret storage is set up is a record key made.
    let none = alice.identity.seal(CTX, &room, &record).await.unwrap_err();
    assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    let nothing_typed = alice.identity.set_up_record_key(None).await.unwrap_err();
    assert_eq!(nothing_typed.kind, ErrorKind::InvalidInput);
    for error in [
        alice.identity.set_up_record_key(Some(&recovery)).await.unwrap_err(),
        alice.identity.receive_record_key(&recovery).await.unwrap_err(),
    ] {
        assert_eq!(
            code(error),
            (ErrorKind::Conflict, matrix_codes::RECOVERY_DISABLED.into())
        );
    }
    alice.client.enable_recovery(&recovery).await.unwrap();
    for error in [
        alice.identity.seal(CTX, &room, &record).await.unwrap_err(),
        alice.identity.receive_record_key(&recovery).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    }
    alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
    let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();

    // Another phone of the account waits for it, and takes it with the
    // recovery password.
    let second = setup.server.logged_in_client(&regular("alice")).await;
    let second = setup.phone_of(second, 301);
    for error in [
        second.identity.seal(CTX, &room, &record).await.unwrap_err(),
        second.identity.unseal(CTX, &room, &sealed).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
    }
    let wrong = passphrase("not the recovery password");
    for error in [
        second.identity.receive_record_key(&wrong).await.unwrap_err(),
        second.identity.set_up_record_key(Some(&wrong)).await.unwrap_err(),
    ] {
        assert_eq!(
            code(error),
            (ErrorKind::InvalidInput, matrix_codes::RECOVERY_SECRET_WRONG.into())
        );
    }
    for error in [
        second.identity.receive_record_key(&recovery).await.unwrap_err(),
        second.identity.set_up_record_key(Some(&recovery)).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into()));
    }
    second.client.recover(&recovery).await.unwrap();
    for error in [
        second.identity.seal(CTX, &room, &record).await.unwrap_err(),
        second.identity.unseal(CTX, &room, &sealed).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    }
    second.identity.receive_record_key(&recovery).await.unwrap();
    let opened = Unsealed::Record(record.clone());
    assert_eq!(second.identity.unseal(CTX, &room, &sealed).await.unwrap(), opened);

    // Setting it up again, on either phone, keeps it.
    for phone in [&alice, &second] {
        phone.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        let again = phone.identity.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(again["kid"], sealed["kid"]);
    }

    // The record key in secret storage is another one now. A phone cannot
    // tell before the user types the password again: a record of a key it
    // does not have may be newer, and is never rewritten.
    let secret = record_key_secret(&[7; 32], &alice.master_key().await);
    alice
        .client
        .set_secret(&recovery, RECORD_KEY_SECRET, &secret)
        .await
        .unwrap();
    second.identity.receive_record_key(&recovery).await.unwrap();
    let newer = second.identity.seal(CTX, &room, &record).await.unwrap();
    assert_ne!(newer["kid"], sealed["kid"]);
    assert_eq!(
        alice.identity.unseal(CTX, &room, &newer).await.unwrap(),
        Unsealed::OtherRecordKey
    );
    assert_eq!(alice.identity.unseal(CTX, &room, &sealed).await.unwrap(), opened);
    alice.identity.receive_record_key(&recovery).await.unwrap();
    assert_eq!(alice.identity.unseal(CTX, &room, &newer).await.unwrap(), opened);
    assert_eq!(
        alice.identity.unseal(CTX, &room, &sealed).await.unwrap(),
        Unsealed::OtherRecordKey
    );

    let logged_out = setup.phone(302);
    for error in [
        logged_out.identity.seal(CTX, &room, &record).await.unwrap_err(),
        logged_out
            .identity
            .set_up_record_key(Some(&recovery))
            .await
            .unwrap_err(),
        logged_out.identity.receive_record_key(&recovery).await.unwrap_err(),
    ] {
        assert_eq!(error.kind, ErrorKind::Unauthorized);
    }
}

/// A key identity's phone takes the record key from secret storage itself,
/// once it holds the private keys of the account's identity, and goes by
/// what is there now as long as its seed opens it.
pub async fn the_record_key_of_a_key_identity_comes_from_secret_storage<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(310).await;
    let room = RoomId::new("!room:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    let opened = Unsealed::Record(record.clone());

    // Neither an account without secret storage nor one that has not made
    // it yet has a record key.
    let early = setup.phone(315);
    let new = early.identity.create_key_identity(SERVER, MnemonicLanguage::English);
    early.log_in(&setup.server, &new.await.unwrap().identity.user_id).await;
    for phone in [&early, &alice] {
        let none = phone.identity.seal(CTX, &room, &record).await.unwrap_err();
        assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    }
    alice.identity.set_up_record_key(None).await.unwrap();
    let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
    alice.identity.set_up_record_key(None).await.unwrap();
    let again = alice.identity.seal(CTX, &room, &record).await.unwrap();
    assert_eq!(again["kid"], sealed["kid"]);
    let second = setup.on_a_new_phone(&alice, 311).await;
    let early = second.identity.unseal(CTX, &room, &sealed).await.unwrap_err();
    assert_eq!(code(early), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
    let early = second.identity.set_up_record_key(None).await.unwrap_err();
    assert_eq!(code(early), (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into()));
    setup.recover_from(&alice, &second).await;
    assert_eq!(second.identity.unseal(CTX, &room, &sealed).await.unwrap(), opened);

    // The account's record key replaced on another phone. A phone whose seed
    // does not open the new secret storage still uses the key it kept, and
    // never rewrites a record of the new key with it; the key ID is looked at
    // before the nonce.
    setup.harness.reset_record_key(&alice.identity).await;
    setup.harness.set_storage_opens(&second.identity, false);
    let third = setup.on_a_new_phone(&alice, 312).await;
    setup.recover_from(&alice, &third).await;
    let resealed = third.identity.seal(CTX, &room, &record).await.unwrap();
    assert_ne!(resealed["kid"], sealed["kid"]);
    let mut bad_nonce = resealed.clone();
    bad_nonce["nonce"] = json!(b64url(&[0; 23]));
    for sealed in [&resealed, &bad_nonce] {
        assert_eq!(
            second.identity.unseal(CTX, &room, sealed).await.unwrap(),
            Unsealed::OtherRecordKey
        );
    }
    // But a nonce that is no string is malformed (step 3), before the key ID
    // is looked at: unreadable, and it may be rewritten.
    let mut nonce_not_a_string = resealed.clone();
    nonce_not_a_string["nonce"] = json!([0, 1, 2]);
    assert_eq!(
        second.identity.unseal(CTX, &room, &nonce_not_a_string).await.unwrap(),
        Unsealed::Unreadable
    );
    assert_eq!(second.identity.unseal(CTX, &room, &sealed).await.unwrap(), opened);
    let stale = second.identity.seal(CTX, &room, &record).await.unwrap();
    assert_eq!(stale["kid"], sealed["kid"]);

    // A phone that read secret storage before the change reads it again when
    // a record names another key. With the key that is there now, the records
    // of the earlier key are left over: nobody can read them any more, and
    // they may be rewritten.
    assert_eq!(alice.identity.unseal(CTX, &room, &resealed).await.unwrap(), opened);
    for sealed in [&sealed, &stale, &bad_nonce] {
        assert_eq!(
            alice.identity.unseal(CTX, &room, sealed).await.unwrap(),
            Unsealed::Unreadable
        );
    }
    // Once its seed opens the secret storage again, a phone moves on.
    setup.harness.set_storage_opens(&second.identity, true);
    assert_eq!(second.identity.unseal(CTX, &room, &resealed).await.unwrap(), opened);
    assert_eq!(
        second.identity.unseal(CTX, &room, &stale).await.unwrap(),
        Unsealed::Unreadable
    );

    // Another account's record, moved here: nobody can read it either.
    let bob = setup.key_account(313).await;
    bob.identity.set_up_record_key(None).await.unwrap();
    assert_eq!(
        bob.identity.unseal(CTX, &room, &resealed).await.unwrap(),
        Unsealed::Unreadable
    );

    // A new phone that has not received the record key and whose seed does
    // not open the secret storage waits, and makes none.
    let fourth = setup.on_a_new_phone(&alice, 314).await;
    setup.recover_from(&alice, &fourth).await;
    setup.harness.set_storage_opens(&fourth.identity, false);
    for error in [
        fourth.identity.seal(CTX, &room, &record).await.unwrap_err(),
        fourth.identity.unseal(CTX, &room, &resealed).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
    }
    let closed = fourth.identity.set_up_record_key(None).await.unwrap_err();
    assert_eq!(
        code(closed),
        (ErrorKind::InvalidInput, matrix_codes::RECOVERY_SECRET_WRONG.into())
    );
}

/// The record key from before a rotation counts as none, in secret storage
/// and on the phone that kept it: it seals and opens nothing any more, and
/// never goes back into secret storage (important 2 of the review of the
/// rotation's design).
pub async fn the_record_key_from_before_a_rotation_counts_as_none<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(260).await;
    let room = RoomId::new("!dm:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    alice.identity.set_up_record_key(None).await.unwrap();
    let old = alice.identity.seal(CTX, &room, &record).await.unwrap();

    setup.harness.rotate_key(&setup.server, &alice.identity).await;
    for error in [
        alice.identity.seal(CTX, &room, &record).await.unwrap_err(),
        alice.identity.unseal(CTX, &room, &old).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    }
    // Nor is it used where it cannot be seen that there is none.
    setup.harness.set_storage_opens(&alice.identity, false);
    let error = alice.identity.seal(CTX, &room, &record).await.unwrap_err();
    assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
    setup.harness.set_storage_opens(&alice.identity, true);
    // The new one comes after the reset: the devices signed with the old
    // keys would get it.
    let early = alice.identity.set_up_record_key(None).await.unwrap_err();
    assert_eq!(
        code(early),
        (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
    );
    setup.go_on_with_rotation(&alice).await;
    alice.identity.set_up_record_key(None).await.unwrap();
    let new = alice.identity.seal(CTX, &room, &record).await.unwrap();
    assert_ne!(new["kid"], old["kid"]);
    assert_eq!(
        alice.identity.unseal(CTX, &room, &old).await.unwrap(),
        Unsealed::Unreadable
    );

    // The server hides the new one. Set up again, the phone writes back the
    // one it kept, which is of this key.
    setup.harness.hide_record_key(&setup.server, &alice.identity).await;
    let second = setup.on_a_new_phone(&alice, 261).await;
    setup.recover_from(&alice, &second).await;
    let hidden = second.identity.unseal(CTX, &room, &new).await.unwrap_err();
    assert_eq!(code(hidden), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    alice.identity.set_up_record_key(None).await.unwrap();
    for phone in [&alice, &second] {
        assert_eq!(
            phone.identity.unseal(CTX, &room, &new).await.unwrap(),
            Unsealed::Record(record.clone())
        );
    }

    // The next rotation, whose record key another phone makes. A phone left
    // on the key from before makes none, although another one gave it the
    // new private keys: its seed opens only what is left from before.
    let left = setup.on_a_new_phone(&alice, 263).await;
    setup.rotate(&alice).await;
    let third = setup.on_a_new_phone(&alice, 262).await;
    for phone in [&third, &left] {
        setup.recover_from(&alice, phone).await;
    }
    for made in [false, true] {
        if made {
            third.identity.set_up_record_key(None).await.unwrap();
        }
        assert!(left.identity.set_up_record_key(None).await.is_err());
        assert!(left.identity.seal(CTX, &room, &record).await.is_err());
    }
    let closed = left.identity.set_up_record_key(None).await.unwrap_err();
    assert_eq!(
        code(closed),
        (ErrorKind::InvalidInput, matrix_codes::RECOVERY_SECRET_WRONG.into())
    );
    for error in [
        left.identity.seal(CTX, &room, &record).await.unwrap_err(),
        left.identity.unseal(CTX, &room, &new).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
    }
    // One whose seed does not open the secret storage waits for the new
    // record key, and does not use the one it kept from before.
    setup.harness.set_storage_opens(&alice.identity, false);
    for error in [
        alice.identity.seal(CTX, &room, &record).await.unwrap_err(),
        alice.identity.unseal(CTX, &room, &new).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
    }
}

/// A record key goes with the master key that the account had when it was
/// made. Once the account has reset its cryptographic identity, the one from
/// before counts as none wherever it is: on the phones that kept it, and in
/// secret storage, which the same password may still open and where the
/// server may show it again. Whoever took a phone away has it as well
/// (general 1 of the review of #521).
pub async fn the_record_key_from_before_a_reset_counts_as_none<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let room = RoomId::new("!room:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    let opened = Unsealed::Record(record.clone());

    // A regular account with a second phone, which is then lost.
    let alice = setup.regular_account("alice", 320).await;
    let password = passphrase("the recovery password of Alice");
    alice.client.enable_recovery(&password).await.unwrap();
    alice.identity.set_up_record_key(Some(&password)).await.unwrap();
    let old = alice.identity.seal(CTX, &room, &record).await.unwrap();
    let secret = alice
        .client
        .secret(&password, RECORD_KEY_SECRET)
        .await
        .unwrap()
        .unwrap();
    let lost = setup.server.logged_in_client(&regular("alice")).await;
    let lost = setup.phone_of(lost, 321);
    lost.client.recover(&password).await.unwrap();
    lost.identity.receive_record_key(&password).await.unwrap();
    assert_eq!(lost.identity.unseal(CTX, &room, &old).await.unwrap(), opened);

    // Reset, and secret storage goes on with the same password: the app does
    // not offer that, but the key of it that whoever took the phone knows
    // may be the server's to show again.
    setup.reset_cross_signing(&alice).await;
    alice.client.enable_recovery(&password).await.unwrap();
    for (phone, expected) in [
        (&alice, codes::NO_RECORD_KEY),
        // It would have to get the new identity first.
        (&lost, codes::RECORD_KEY_PENDING),
    ] {
        for error in [
            phone.identity.seal(CTX, &room, &record).await.unwrap_err(),
            phone.identity.unseal(CTX, &room, &old).await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::NotFound, expected.into()));
        }
    }
    let none = alice.identity.receive_record_key(&password).await.unwrap_err();
    assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    alice.identity.set_up_record_key(Some(&password)).await.unwrap();
    let new = alice.identity.seal(CTX, &room, &record).await.unwrap();
    assert_ne!(new["kid"], old["kid"]);
    for error in [
        lost.identity.receive_record_key(&password).await.unwrap_err(),
        lost.identity.set_up_record_key(Some(&password)).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into()));
    }

    // The old one shown again changes nothing, and setting it up again
    // writes back the one that goes with the account's identity.
    alice
        .client
        .set_secret(&password, RECORD_KEY_SECRET, &secret)
        .await
        .unwrap();
    let none = alice.identity.receive_record_key(&password).await.unwrap_err();
    assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    assert_eq!(alice.identity.unseal(CTX, &room, &new).await.unwrap(), opened);
    alice.identity.set_up_record_key(Some(&password)).await.unwrap();
    let again = alice.identity.seal(CTX, &room, &record).await.unwrap();
    assert_eq!(again["kid"], new["kid"]);

    // Reset with another password, as the app asks for. The one from before
    // opens only what is left from before: nothing is stored with it, and no
    // phone seals with a key that no other can have. The phone found again
    // goes on once it has recovered.
    let shown = setup.server.account_data(&alice.user_id(), RECORD_KEY_SECRET);
    setup.reset_cross_signing(&alice).await;
    let before = password;
    let password = passphrase("another recovery password of Alice");
    alice.client.enable_recovery(&password).await.unwrap();
    let none = alice.identity.receive_record_key(&password).await.unwrap_err();
    assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    let closed = alice.identity.set_up_record_key(Some(&before)).await.unwrap_err();
    assert_eq!(
        code(closed),
        (ErrorKind::InvalidInput, matrix_codes::RECOVERY_SECRET_WRONG.into())
    );
    let none = alice.identity.seal(CTX, &room, &record).await.unwrap_err();
    assert_eq!(code(none), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
    alice.identity.set_up_record_key(Some(&password)).await.unwrap();
    let newest = alice.identity.seal(CTX, &room, &record).await.unwrap();
    assert!(newest["kid"] != old["kid"] && newest["kid"] != new["kid"]);
    lost.client.recover(&password).await.unwrap();
    lost.identity.receive_record_key(&password).await.unwrap();
    assert_eq!(lost.identity.unseal(CTX, &room, &newest).await.unwrap(), opened);

    // The one from before typed once more, while the server shows again what
    // it opens: the record key kept here stays.
    setup
        .server
        .set_account_data(&alice.user_id(), RECORD_KEY_SECRET, shown)
        .unwrap();
    let closed = alice.identity.set_up_record_key(Some(&before)).await.unwrap_err();
    assert_eq!(
        code(closed),
        (ErrorKind::InvalidInput, matrix_codes::RECOVERY_SECRET_WRONG.into())
    );
    let kept = alice.identity.seal(CTX, &room, &record).await.unwrap();
    assert_eq!(kept["kid"], newest["kid"]);

    // A key identity that resets it without rotating its key, and once more
    // after a rotation: when a declaration of whoever holds a retired key
    // names the account's master key (`foreign`).
    let bob = setup.key_account(322).await;
    let mut old = Vec::new();
    for rotated in [false, true] {
        if rotated {
            setup.rotate(&bob).await;
        }
        bob.identity.set_up_record_key(None).await.unwrap();
        old.push(bob.identity.seal(CTX, &room, &record).await.unwrap());
        let made = setup.reset_cross_signing(&bob).await;
        if rotated {
            let early = bob.identity.set_up_record_key(None).await.unwrap_err();
            assert_eq!(
                code(early),
                (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET.into())
            );
        }
        setup.harness.store_cross_signing_keys(&bob.identity, &made).await;
        for error in [
            bob.identity.seal(CTX, &room, &record).await.unwrap_err(),
            bob.identity.unseal(CTX, &room, &old[0]).await.unwrap_err(),
        ] {
            assert_eq!(code(error), (ErrorKind::NotFound, codes::NO_RECORD_KEY.into()));
        }
        bob.identity.set_up_record_key(None).await.unwrap();
        let new = bob.identity.seal(CTX, &room, &record).await.unwrap();
        assert!(old.iter().all(|old| old["kid"] != new["kid"]));
        assert_eq!(bob.identity.unseal(CTX, &room, &new).await.unwrap(), opened);
        for old in &old {
            assert_eq!(
                bob.identity.unseal(CTX, &room, old).await.unwrap(),
                Unsealed::Unreadable
            );
        }
        old.push(new);
    }
}

/// A record key that a newer version of the app wrote into secret storage
/// asks for an update once, and stays there.
pub async fn a_record_key_of_a_newer_app_is_left_alone<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.regular_account("alice", 330).await;
    let mut events = alice.identity.subscribe();
    let password = passphrase("the recovery password of Alice");
    alice.client.enable_recovery(&password).await.unwrap();
    let newer = SecretBytes::new(br#"{"v":2}"#.to_vec());
    alice
        .client
        .set_secret(&password, RECORD_KEY_SECRET, &newer)
        .await
        .unwrap();
    for error in [
        alice.identity.receive_record_key(&password).await.unwrap_err(),
        alice.identity.set_up_record_key(Some(&password)).await.unwrap_err(),
    ] {
        assert_eq!(code(error), (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into()));
    }
    assert_eq!(drain(&mut events), [IdentityEvent::UpdateNeeded]);
    let kept = alice.client.secret(&password, RECORD_KEY_SECRET).await.unwrap();
    assert_eq!(kept, Some(newer));
}

/// Whenever a phone seals with another record key than before, or with its
/// first, it says so: the modules write their records again.
pub async fn another_record_key_is_an_event<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let changed = [IdentityEvent::RecordKeyChanged];
    let room = RoomId::new("!room:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });

    let alice = setup.key_account(340).await;
    let mut events = alice.identity.subscribe();
    alice.identity.set_up_record_key(None).await.unwrap();
    assert_eq!(drain(&mut events), changed);
    let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
    alice.identity.unseal(CTX, &room, &sealed).await.unwrap();
    alice.identity.set_up_record_key(None).await.unwrap();
    assert_eq!(drain(&mut events), []);
    // Another phone made a new one: this one finds out from a record.
    setup.harness.reset_record_key(&alice.identity).await;
    let second = setup.on_a_new_phone(&alice, 341).await;
    setup.recover_from(&alice, &second).await;
    let mut seconds = second.identity.subscribe();
    let sealed = second.identity.seal(CTX, &room, &record).await.unwrap();
    assert_eq!(drain(&mut seconds), changed);
    alice.identity.unseal(CTX, &room, &sealed).await.unwrap();
    assert_eq!(drain(&mut events), changed);
    setup.rotate(&alice).await;
    assert_eq!(drain(&mut events), [IdentityEvent::RotationDeclared]);
    alice.identity.set_up_record_key(None).await.unwrap();
    assert_eq!(drain(&mut events), changed);

    let bob = setup.regular_account("bob", 342).await;
    let password = passphrase("the recovery password of Bob");
    bob.client.enable_recovery(&password).await.unwrap();
    let mut events = bob.identity.subscribe();
    bob.identity.set_up_record_key(Some(&password)).await.unwrap();
    assert_eq!(drain(&mut events), changed);
    let other = setup.server.logged_in_client(&regular("bob")).await;
    let other = setup.phone_of(other, 343);
    other.client.recover(&password).await.unwrap();
    let mut others = other.identity.subscribe();
    for expected in [&changed[..], &[]] {
        other.identity.receive_record_key(&password).await.unwrap();
        assert_eq!(drain(&mut others), expected);
    }
}

/// Whoever was not there to hear of another record key compares the number of
/// the one that the phone keeps with what their records name.
pub async fn a_phone_knows_the_number_of_its_record_key<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let room = RoomId::new("!room:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    let number = async |phone: &Phone<'_, H>| phone.identity.record_key_id().await.unwrap();
    let sealed_with = async |phone: &Phone<'_, H>| {
        let sealed = phone.identity.seal(CTX, &room, &record).await.unwrap();
        sealed["kid"].as_str().map(str::to_owned)
    };

    let alice = setup.key_account(345).await;
    assert_eq!(number(&alice).await, None);
    alice.identity.set_up_record_key(None).await.unwrap();
    let first = sealed_with(&alice).await;
    assert!(first.is_some() && number(&alice).await == first);
    // Another phone made a new one: this one goes by what it has until it
    // reads that.
    setup.harness.reset_record_key(&alice.identity).await;
    assert_eq!(number(&alice).await, first);
    // One from before a rotation counts as none.
    setup.rotate(&alice).await;
    assert_eq!(number(&alice).await, None);
    alice.identity.set_up_record_key(None).await.unwrap();
    let second = sealed_with(&alice).await;
    assert!(second != first && number(&alice).await == second);

    let bob = setup.regular_account("bob", 346).await;
    let password = passphrase("the recovery password of Bob");
    bob.client.enable_recovery(&password).await.unwrap();
    assert_eq!(number(&bob).await, None);
    bob.identity.set_up_record_key(Some(&password)).await.unwrap();
    assert!(number(&bob).await.is_some());
    assert_eq!(number(&bob).await, sealed_with(&bob).await);
}

/// A sealed record opens only for the account, the room and the purpose it
/// was sealed for, and only a record in the limits of canonical JSON is
/// sealed.
pub async fn sealed_records_open_only_for_the_same_account_room_and_purpose<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(150).await;
    let bob = setup.regular_account("bob", 151).await;
    let room = RoomId::new("!room:hs1.usir.test");
    let other_room = RoomId::new("!other:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str(), "peer": bob.user_id().as_str() });
    alice.identity.set_up_record_key(None).await.unwrap();

    let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
    let mut fields: Vec<&str> = sealed.as_object().unwrap().keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["ciphertext", "format", "kid", "nonce", "v"]);
    assert_eq!(sealed["v"], 1);
    assert_eq!(sealed["format"], "usir-sealed-v1");
    assert_eq!(sealed["kid"].as_str().unwrap().len(), 11);
    assert_eq!(sealed["nonce"].as_str().unwrap().len(), 32);
    assert!(!sealed.to_string().contains(bob.user_id().as_str()));
    assert_eq!(
        alice.identity.unseal(CTX, &room, &sealed).await.unwrap(),
        Unsealed::Record(record.clone())
    );
    // Never the same twice.
    assert_ne!(alice.identity.seal(CTX, &room, &record).await.unwrap(), sealed);

    // Changed, moved, sealed for another purpose or not a sealed record:
    // unreadable, and may be rewritten.
    let mut changed = sealed.clone();
    let ciphertext = changed["ciphertext"].as_str().unwrap().to_owned();
    let flipped = if ciphertext.starts_with('A') { "B" } else { "A" };
    changed["ciphertext"] = json!(format!("{flipped}{}", &ciphertext[1..]));
    let mut no_kid = sealed.clone();
    no_kid.as_object_mut().unwrap().remove("kid");
    let mut short_kid = sealed.clone();
    short_kid["kid"] = json!(b64url(&[1; 7]));
    let mut other_format = sealed.clone();
    other_format["format"] = json!("other-sealed-v1");
    let mut not_this_family = sealed.clone();
    not_this_family["format"] = json!("usir-sealed-x1");
    let mut extra_field = sealed.clone();
    extra_field["key_id"] = json!("x");
    let text = json!("text");
    for (ctx, room, sealed) in [
        (CTX, &other_room, &sealed),
        ("usir:other:v1", &room, &sealed),
        (CTX, &room, &changed),
        (CTX, &room, &no_kid),
        (CTX, &room, &short_kid),
        (CTX, &room, &other_format),
        (CTX, &room, &not_this_family),
        (CTX, &room, &extra_field),
        (CTX, &room, &text),
    ] {
        assert_eq!(
            alice.identity.unseal(ctx, room, sealed).await.unwrap(),
            Unsealed::Unreadable,
            "{sealed}"
        );
    }
    // A newer format, from a newer app on another phone: never rewritten.
    let mut newer = sealed.clone();
    newer["v"] = json!(2);
    let mut newer_format = sealed.clone();
    newer_format["format"] = json!("usir-sealed-v2");
    for sealed in [&newer, &newer_format] {
        assert_eq!(
            alice.identity.unseal(CTX, &room, sealed).await.unwrap(),
            Unsealed::NewerFormat
        );
    }

    for bad in [
        json!({ "v": 1 }),
        json!({ "v": 1, "room_id": other_room.as_str() }),
        json!({ "v": 1.5, "room_id": room.as_str() }),
        json!({ "v": 1, "room_id": room.as_str(), "n": MAX_SAFE_INTEGER + 1 }),
        json!({ "v": 1, "room_id": room.as_str(), "deep": nested(MAX_DEPTH) }),
        json!([1, 2]),
    ] {
        let error = alice.identity.seal(CTX, &room, &bad).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput, "{bad}");
    }
}

/// `levels` arrays, one inside the other.
fn nested(levels: usize) -> Value {
    (1..levels).fold(json!([]), |inner, _| json!([inner]))
}

/// There is a notice for the contacts exactly while the profile shows the
/// declaration of a key that replaced another one: they look there as soon as
/// they hear. Each replacement is said once.
pub async fn a_new_key_has_a_notice_once_it_is_declared<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(170).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 171).await;
    let mut events = alice.identity.subscribe();
    let notice = async || alice.identity.rotation_notice().await.unwrap();

    alice.identity.check_own_declaration().await.unwrap();
    assert_eq!(notice().await, None, "the first key");
    assert_eq!(bob.identity.rotation_notice().await.unwrap(), None, "no key");
    for rotations in 1..=2 {
        setup.harness.clock().advance(MINUTE);
        setup.harness.rotate_key(&setup.server, &alice.identity).await;
        assert_eq!(notice().await, None, "the new identity is still to come");
        let made = setup.reset_cross_signing(&alice).await;
        setup.harness.store_cross_signing_keys(&alice.identity, &made).await;
        setup.harness.keep_declarations(&alice_id, false);
        alice.identity.publish_declaration().await.unwrap_err();
        assert_eq!(notice().await, None, "the profile shows an earlier one");
        assert_eq!(drain(&mut events), []);

        setup.harness.keep_declarations(&alice_id, true);
        alice.identity.publish_declaration().await.unwrap();
        assert_eq!(drain(&mut events), [IdentityEvent::RotationDeclared]);
        let shown = setup.harness.declaration(&alice_id).unwrap();
        let content = setup.harness.notice(&alice_id, &shown);
        let expected = Some(RotationNotice { rotations, content });
        assert_eq!(notice().await, expected);
        alice.identity.check_own_declaration().await.unwrap();
        alice.identity.publish_declaration().await.unwrap();
        setup.harness.set_phone_locked(&alice.identity, true);
        assert_eq!(notice().await, expected, "also on a locked phone");
        setup.harness.set_phone_locked(&alice.identity, false);
        assert_eq!(drain(&mut events), []);
    }

    let published = setup.harness.declaration(&alice_id);
    let k0 = alice.chain().await[0].clone();
    let x = setup.stranger_key(172).await;
    let other = declared(&alice_id, &[k0, x], &setup.master_key("x"), START + 1);
    for instead in [None, other] {
        setup.harness.set_declaration(&alice_id, instead);
        alice.identity.check_own_declaration().await.unwrap();
        assert_eq!(notice().await, None, "the profile does not show it");
        setup.harness.set_declaration(&alice_id, published.clone());
        alice.identity.check_own_declaration().await.unwrap();
        assert!(notice().await.is_some());
        assert_eq!(drain(&mut events), [IdentityEvent::RotationDeclared]);
    }
}

/// From the notice on, the last check of a contact reads as that of one who
/// is making a new identity, and the next one finds what the user is asked.
/// The same notice says nothing the second time.
pub async fn a_contact_is_looked_at_again_when_its_notice_comes<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(173).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 174).await;
    let before = bob.check(&alice_id).await;
    setup.harness.clock().advance(MINUTE);
    setup.rotate(&alice).await;
    let notice = alice.identity.rotation_notice().await.unwrap().unwrap();
    let notice = notice_of(&alice_id, notice.content);
    let mut events = bob.identity.subscribe();
    let last = async || bob.identity.last_check(&alice_id).await.unwrap().unwrap();

    setup.harness.receive(&bob.identity, &notice).await;
    let updating = last().await;
    assert_eq!(reason(&updating), "master_key_mismatch");
    assert_eq!(updating.master_key, before.master_key);
    assert_eq!(remembered(&updating), remembered(&before));
    let look_again = IdentityEvent::DevicesChanged {
        user_id: alice_id.clone(),
    };
    assert_eq!(
        drain(&mut events),
        [IdentityEvent::ContactChanged(updating.clone()), look_again]
    );
    setup.harness.receive(&bob.identity, &notice).await;
    assert_eq!(last().await, updating);
    assert_eq!(drain(&mut events), []);

    let rotated = bob.check(&alice_id).await;
    assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
    assert_eq!(rotated.verdict(), IdentityVerdict::Changed);
    setup.harness.receive(&bob.identity, &notice).await;
    assert_eq!(last().await, rotated);
    let confirmed = bob.confirm(&rotated).await;
    assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
    drain(&mut events);
    setup.harness.receive(&bob.identity, &notice).await;
    assert_eq!(last().await, confirmed);
    assert_eq!(drain(&mut events), []);
}

/// The server of a contact's contact shows the former identity as if nothing
/// had happened. Nobody can tell until the notice comes.
pub async fn a_notice_finds_out_a_server_that_hides_the_new_key<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(175).await;
    let alice_id = alice.user_id();
    let (bob, bobs_server) = setup.misled_account("bob", 176).await;
    let former = declared(&alice_id, &alice.chain().await, &setup.master_key("a"), START);
    bobs_server.show(&alice_id, Some("a"));
    setup.harness.set_declaration(&alice_id, former.clone());
    bob.check(&alice_id).await;
    let before = bob.check(&alice_id).await;
    assert_eq!(before.verdict(), IdentityVerdict::NoObjection);

    setup.rotate(&alice).await;
    let notice = alice.identity.rotation_notice().await.unwrap().unwrap();
    setup.harness.set_declaration(&alice_id, former);
    assert_eq!(bob.check(&alice_id).await, before);
    let notice = notice_of(&alice_id, notice.content);
    setup.harness.receive(&bob.identity, &notice).await;
    for _ in 0..2 {
        let hidden = bob.check(&alice_id).await;
        assert_eq!(valid(&hidden), (ChainComparison::Shorter, MasterKeyBinding::Accepted));
        assert_eq!(hidden.verdict(), IdentityVerdict::Warning);
        setup.harness.receive(&bob.identity, &notice).await;
    }
}

/// A notice of somebody else, one that does not check out and one of an
/// account that is not known change nothing. What a later version adds does
/// not matter.
pub async fn a_notice_counts_only_from_the_account_that_it_is_of<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    let alice = setup.key_account(177).await;
    let alice_id = alice.user_id();
    let moved_id = setup.key_account_on(&hs2, OTHER_SERVER, 177).await.user_id();
    let mallory = setup.key_account(178).await;
    let bob = setup.regular_account("bob", 179).await;
    bob.check(&alice_id).await;
    let known = bob.identity.last_check(&alice_id).await.unwrap();
    let mut events = bob.identity.subscribe();

    setup.rotate(&alice).await;
    setup.rotate(&mallory).await;
    let (chain, master_key) = (alice.chain().await, alice.master_key().await);
    let shown = setup.harness.declaration(&alice_id).unwrap();
    let notice = setup.harness.notice(&alice_id, &shown);
    let with = |field: &str, value: Value| {
        let mut changed = notice.clone();
        changed[field] = value;
        changed
    };
    // Whoever has the key that was replaced takes the account ID on another
    // server and says there that it was replaced by theirs.
    let x = setup.stranger_key(180).await;
    let elsewhere = declared(&moved_id, &[chain[0].clone(), x], &setup.master_key("x"), START + 1);
    let elsewhere = setup.harness.notice(&moved_id, &elsewhere.unwrap());
    let mallorys = mallory.identity.rotation_notice().await.unwrap().unwrap().content;
    let forged = forged(&alice_id, &chain, &master_key, START + 1);
    let invalid = FakeDeclaration::Invalid {
        reason: "bad_signature".to_owned(),
    };
    let mut no_version = notice.clone();
    no_version.as_object_mut().unwrap().remove("v");
    let mallory_id = mallory.user_id();
    let nothing = [
        // Accounts that Bob's phone does not know.
        (&moved_id, elsewhere.clone()),
        (&mallory_id, mallorys.clone()),
        // Not of whoever sent it.
        (&mallory_id, notice.clone()),
        (&moved_id, notice.clone()),
        (&alice_id, elsewhere.clone()),
        (&alice_id, with("user_id", json!(moved_id))),
        (&alice_id, with("declaration", elsewhere["declaration"].clone())),
        (&alice_id, with("declaration", mallorys["declaration"].clone())),
        // Not signed with both keys.
        (&alice_id, setup.harness.notice(&alice_id, &forged.unwrap())),
        (&alice_id, setup.harness.notice(&alice_id, &invalid)),
        // No notice.
        (&alice_id, with("declaration", Value::Null)),
        (&alice_id, with("v", json!(0))),
        (&alice_id, with("v", json!("1"))),
        (&alice_id, no_version),
        (&alice_id, json!([])),
        (&alice_id, Value::Null),
    ];
    for (sender, content) in nothing {
        let message = notice_of(sender, content);
        setup.harness.receive(&bob.identity, &message).await;
        for (user, last) in [(&alice_id, &known), (&moved_id, &None), (&mallory_id, &None)] {
            assert_eq!(bob.identity.last_check(user).await.unwrap(), *last, "{message:?}");
        }
        assert_eq!(drain(&mut events), []);
    }
    let other_type = ToDeviceEvent {
        event_type: "org.usir.identity.other".to_owned(),
        ..notice_of(&alice_id, notice.clone())
    };
    setup.harness.receive(&bob.identity, &other_type).await;
    assert_eq!(drain(&mut events), []);
    assert_eq!(bob.remembered(&alice_id).await, Some(end(0, &chain[0])));
    assert_eq!(bob.remembered(&mallory_id).await, None);

    let mut later = with("v", json!(2));
    later["reason"] = json!("the phone was lost");
    setup.harness.receive(&bob.identity, &notice_of(&alice_id, later)).await;
    assert_eq!(drain(&mut events).len(), 2);
    // None of the others was noted for this check to find.
    let rotated = bob.check(&alice_id).await;
    assert_eq!(valid(&rotated), (ChainComparison::Extended, MasterKeyBinding::Changed));
}

/// Two replacements that one key signed: somebody else holds it too. That is
/// a warning from the moment the second one is heard of, whatever the profile
/// shows, until the user has met the contact.
pub async fn another_replacement_of_the_same_key_is_a_warning_at_once<H: IdentityHarness>(harness: &H) {
    let setup = Setup::new(harness);
    let alice = setup.key_account(181).await;
    let alice_id = alice.user_id();
    let bob = setup.regular_account("bob", 182).await;
    bob.check(&alice_id).await;
    setup.rotate(&alice).await;
    assert_eq!(bob.check(&alice_id).await.verdict(), IdentityVerdict::Changed);

    let k0 = alice.chain().await[0].clone();
    let x = setup.stranger_key(183).await;
    let other = declared(&alice_id, &[k0, x], &setup.master_key("x"), START + 1);
    let other = notice_of(&alice_id, setup.harness.notice(&alice_id, &other.unwrap()));
    let mut events = bob.identity.subscribe();
    setup.harness.receive(&bob.identity, &other).await;
    let last = bob.identity.last_check(&alice_id).await.unwrap().unwrap();
    assert_eq!(valid(&last).0, ChainComparison::Forked);
    assert_eq!(last.verdict(), IdentityVerdict::Warning);
    let look_again = IdentityEvent::DevicesChanged {
        user_id: alice_id.clone(),
    };
    assert_eq!(
        drain(&mut events),
        [IdentityEvent::ContactChanged(last.clone()), look_again]
    );
    assert_eq!(bob.check(&alice_id).await, last);

    let scanned = alice.scan().await;
    let verified = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap();
    assert_eq!(verified.verdict(), IdentityVerdict::NoObjection);
    drain(&mut events);
    setup.harness.receive(&bob.identity, &other).await;
    assert_eq!(bob.check(&alice_id).await, verified);
    assert_eq!(drain(&mut events), []);
}
