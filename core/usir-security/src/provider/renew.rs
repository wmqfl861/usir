// SPDX-License-Identifier: AGPL-3.0-only

//! What makes an account anew for the present key of its key identity: the
//! encryption identity, the key backup and the record key (steps 4 to 5.6 of
//! `identity.md`, "更换密钥的做法"). It is the same
//!
//! - after the user has replaced the key on this device (`provider/replace.rs`);
//! - on a phone that got the account back with the present key, when secret
//!   storage does not show an identity that goes with it: the phone that
//!   replaced the key stopped half-way, or the server does not give it back;
//! - and when somebody with a replaced key holds the private keys of the
//!   present identity.
//!
//! Nothing from before gets where the present key opens it, and a key from
//! before opens nothing of what is new. Every step can be done again, and this
//! device goes on by itself ([`DeviceIdentity::set_up_with`]).

use serde::{Deserialize, Serialize};
use usir_types::archive::Mutation;
use usir_types::crypto::{
    CrossSigningReset, KeyRotationChain, OldKeyBackups, ReauthCredential, RecoveryOutcome, RecoverySecret,
};
use usir_types::identity::{IdentityEvent, IdentityProvider as _, OwnDeclaration, ReauthPurpose, codes};
use usir_types::matrix::codes as matrix_codes;
use usir_types::server_api::{ReauthProof, ReauthScope, ReauthSigner};
use usir_types::{DeviceId, ErrorKind, MasterKey, Result, ServerApi, UsirError};

use super::replace::{ReplacementStage, Stages, superseded};
use super::{DeviceIdentity, MODULE, Opener, SetUp, is_not_readable, master_key_bytes};
use crate::b64;
use crate::own::{self, Own};
use crate::signing::PublicKey;
use crate::stored_key::why_refused;

/// The record of what is left to do for a key ([`Renewal`]).
pub(super) const RENEWAL_RECORD: &str = "renewal/left";
/// The record of what the user has to hear about it ([`News`]).
pub(super) const NEWS_RECORD: &str = "renewal/news";

/// How often one run makes something anew that was taken away from under it: by
/// another phone of the account that does the same, or by the server.
const ROUNDS: usize = 3;

/// What is left to do until everything goes with a key, or what was begun for
/// one that is about to replace the present key. A backup does not take it
/// along, and it may get lost: then this device does more than it has to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Renewal {
    /// The key, in base64url.
    key: String,
    /// The login that does it. A later one on this phone has nothing of what
    /// that one held or made, until it takes it from the server.
    #[serde(default)]
    device: String,
    why: Why,
    /// The master key of the new identity. Written before the server hears of
    /// it, so that this device knows later that the identity is its own.
    master_key: Option<MasterKey>,
    /// The new key backup is there.
    has_key_backup: bool,
    /// The contacts can see the new identity, and the user has heard of it if
    /// they have to.
    is_out: bool,
    /// The transition secret was there. When it is gone, everything was fetched
    /// that it leads to.
    saw_transition: bool,
    /// Some of the earlier messages cannot be had from the server any more.
    pub(super) lost: bool,
}

/// Why this device makes the account anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Why {
    /// The user has replaced the key on this device.
    Replaced,
    /// The server does not give back what goes with the present key.
    Rebuilt,
    /// Somebody with a replaced key holds the private keys of the identity.
    Shared,
    /// It does not: the server took the key, and then another one that this
    /// device does not have.
    Superseded,
}

impl Renewal {
    fn new(key: &PublicKey, device: &DeviceId, why: Why) -> Self {
        Self {
            key: b64::encode(key),
            device: device.to_string(),
            why,
            master_key: None,
            has_key_backup: false,
            is_out: false,
            saw_transition: false,
            lost: false,
        }
    }

    /// For the key `key`, with which the user replaces the present one on
    /// `device`, which is this one.
    pub(super) fn of_a_new_key(key: &PublicKey, device: &DeviceId) -> Self {
        Self::new(key, device, Why::Replaced)
    }

    /// Whether `device` has done what is done.
    fn is_of(&self, device: &DeviceId) -> bool {
        self.device == device.as_str()
    }

    /// `device` does the rest. It has all that the last key backup had, or a
    /// way there.
    pub(super) fn goes_on_with(&mut self, device: &DeviceId) {
        if !self.is_of(device) {
            self.device = device.to_string();
            self.has_key_backup = false;
        }
    }

    /// The account has another key by now, which this device does not have.
    pub(super) fn is_replaced_again(&mut self) {
        self.why = Why::Superseded;
    }
}

/// What the user has to hear about what this device did by itself, until they
/// have read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct News {
    /// The account has a new encryption identity.
    pub(super) rebuilt: bool,
    /// Some of the earlier messages cannot be had from the server any more.
    pub(super) lost: bool,
    /// A later version of the app wrote the transition secret. This one looks
    /// again at every start, and that goes away when it can read it.
    pub(super) needs_update: bool,
    /// Everything goes with the new key with which the user has replaced the
    /// last one on this device.
    pub(super) replaced: bool,
}

impl DeviceIdentity {
    /// Does what this device can do for the encryption of the logged-in account
    /// without the user, as [`Self::set_up`], and goes on with replacing the
    /// key of a key identity where that stopped. `server` is that of the
    /// account, logged in as this device, and `stages` hears how far a
    /// replacement is.
    ///
    /// When secret storage does not show an identity that goes with the present
    /// key, which has replaced another one, this device makes everything anew.
    /// The user hears of that afterwards ([`Concern::IdentityRebuilt`]). So the
    /// answer is [`SetUp::NotReset`] only when the server takes away again what
    /// it was given, or somebody else has the present key too
    /// ([`Concern::KeyLeaked`]).
    ///
    /// Call it as [`Self::set_up`]. Until a replacement is done nothing that
    /// this device sends in encrypted rooms goes out, so call it again soon
    /// after an error meanwhile.
    ///
    /// [`Concern::IdentityRebuilt`]: super::Concern::IdentityRebuilt
    /// [`Concern::KeyLeaked`]: super::Concern::KeyLeaked
    pub async fn set_up_with(&self, server: &dyn ServerApi, stages: Stages<'_>) -> Result<SetUp> {
        let _one = self.setting_up.lock().await;
        self.go_on_with(Opener::default(), server, stages).await
    }

    /// [`Self::set_up_with`] once it is its turn. `opener` is for the new key
    /// when that has just been submitted, and otherwise nobody has used it.
    pub(super) async fn go_on_with(&self, opener: Opener, server: &dyn ServerApi, stages: Stages<'_>) -> Result<SetUp> {
        let Some(public) = self.public().await? else {
            return self.set_up_once(&opener).await;
        };
        if public.next.is_some_and(|next| next.submitted) {
            stages(ReplacementStage::Submit);
            self.submit(&opener, server).await?;
        } else if !public.unfinished && self.crypto.paused_for_key_rotation()? {
            // It stopped before the server could hear of the new key.
            self.crypto.resume_after_key_rotation().await?;
        }

        let left = self.left_to_renew().await?;
        let was_left = left.is_some();
        if let Some(renewal) = left {
            self.renew(renewal, &opener, server, stages).await?;
        }
        let set_up = self.set_up_once(&opener).await?;
        if set_up != SetUp::NotReset || was_left {
            return Ok(set_up);
        }
        let Some(renewal) = self.to_renew().await? else {
            return Ok(set_up);
        };
        self.renew(renewal, &opener, server, stages).await?;
        self.set_up_once(&opener).await
    }

    /// What this device has not finished for the present key.
    async fn left_to_renew(&self) -> Result<Option<Renewal>> {
        let Some(public) = self.public().await? else {
            return Ok(None);
        };
        let key = public.own.chain.current_key();
        match self.kept_renewal(&key).await? {
            Some(renewal) if renewal.why == Why::Superseded => Err(superseded()),
            // The archive has lost it. Contacts have not seen anything new yet.
            None if public.unfinished => Ok(Some(Renewal::of_a_new_key(&key, &self.this_device()?.device_id))),
            kept => Ok(kept),
        }
    }

    /// What there is to do when secret storage does not go with the present
    /// key, although nobody has replaced it on this device. `None` when
    /// somebody else has that key as well: they could open what is new, and the
    /// user has to replace it.
    async fn to_renew(&self) -> Result<Option<Renewal>> {
        let key = self.own_session().await?.chain.current_key();
        let notes = self.notes().await?;
        if notes.is_leaked(&key) {
            return Ok(None);
        }
        let held = self.crypto.held_master_key().await?;
        let held = held.as_ref().and_then(master_key_bytes);
        let why = match held.is_some_and(|master_key| notes.is_shared(&master_key)) {
            true => Why::Shared,
            false => Why::Rebuilt,
        };
        Ok(Some(Renewal::new(&key, &self.this_device()?.device_id, why)))
    }

    /// Whether this device still makes everything anew because the user has
    /// replaced the key of `own` on it.
    pub(super) async fn replaced_and_goes_on(&self, own: &Own) -> Result<bool> {
        let renewal = self.kept_renewal(&own.chain.current_key()).await?;
        Ok(renewal.is_some_and(|renewal| matches!(renewal.why, Why::Replaced | Why::Superseded)))
    }

    /// Steps 4 to 5.6 for the present key, whose secret storage `opener` opens.
    async fn renew(
        &self,
        mut renewal: Renewal,
        opener: &Opener,
        server: &dyn ServerApi,
        stages: Stages<'_>,
    ) -> Result<()> {
        let recovery = self.opened_with(opener).await?;
        let mut rounds = 1..ROUNDS;
        loop {
            match self.renew_once(&mut renewal, &recovery, opener, server, stages).await {
                Err(error) if renewal.is_undone(&error) && rounds.next().is_some() => {}
                renewed => return renewed,
            }
        }
    }

    async fn renew_once(
        &self,
        renewal: &mut Renewal,
        recovery: &RecoverySecret,
        opener: &Opener,
        server: &dyn ServerApi,
        stages: Stages<'_>,
    ) -> Result<()> {
        stages(ReplacementStage::Identity);
        self.make_default_key(recovery).await?;

        let taken = match &renewal.master_key {
            Some(master_key) if self.has_taken(master_key).await? => Some(master_key.clone()),
            _ => None,
        };
        let this = self.this_device()?.device_id;
        let is_here = renewal.is_of(&this);
        let is_made = is_here && taken.is_some() && renewal.has_key_backup;
        if !is_made && self.takes_over(recovery).await? {
            return self.go_on_as_another(renewal, opener).await;
        }
        // Another key backup is about to take the place of the last one.
        if !is_here {
            // Whoever has fetched what the transition secret leads to has put
            // it there, and this login has none of it.
            renewal.saw_transition = self.fetch_last_room_keys().await?;
        } else if taken.is_none() && renewal.why != Why::Replaced {
            // No transition secret leads there.
            self.fetch_last_room_keys().await?;
        }
        renewal.goes_on_with(&this);
        let master_key = match taken {
            Some(master_key) => master_key,
            None => self.replace_cross_signing(renewal, server).await?,
        };
        self.crypto.store_cross_signing_keys(recovery, &master_key).await?;
        if !renewal.has_key_backup {
            self.crypto.reset_key_backup(recovery).await?;
            renewal.has_key_backup = true;
            self.keep_renewal(renewal).await?;
        }
        // The sessions until now also went into the old key backup.
        self.crypto.discard_outbound_room_keys().await?;

        self.publish_unless_suspended(opener).await?;
        self.crypto.resume_after_key_rotation().await?;
        self.finish_replacing().await?;
        if !renewal.is_out {
            renewal.is_out = true;
            let is_rebuilt = renewal.why == Why::Rebuilt;
            let kept = set_renewal(Some(renewal));
            self.tell(|news| news.rebuilt |= is_rebuilt, Some(kept)).await?;
        }

        self.put_record_key_under(recovery).await?;
        stages(ReplacementStage::Messages);
        // Where a phone with the 12 words looks for the chain once the
        // transition secret is gone.
        self.store_chain(&*self.own_session().await?, recovery).await?;
        if !renewal.saw_transition {
            let transition = self.crypto.key_rotation_chain(recovery).await?;
            renewal.saw_transition = matches!(transition, KeyRotationChain::Chain(_));
            if renewal.saw_transition {
                self.keep_renewal(renewal).await?;
            }
        }
        let backups = self.crypto.finish_key_rotation(recovery).await?;
        // A new phone knows already that messages may be missing.
        let is_expected = renewal.why == Why::Replaced && !renewal.saw_transition;
        let is_missing = is_expected && backups == OldKeyBackups::Missing;
        let lost = renewal.lost || is_missing && !self.is_another_phone_there().await?;
        let is_replaced = renewal.why == Why::Replaced;
        let finished = |news: &mut News| {
            news.finished(&backups, lost);
            news.replaced |= is_replaced;
        };
        self.tell(finished, Some(set_renewal(None))).await?;
        self.note_new_storage().await?;
        // Unless it went when the server took the new key.
        let _ = self.delete_replaced_seed().await;
        Ok(())
    }

    /// Whether another phone with the present key has made everything anew
    /// already, or this one did in an earlier run. It has the identity and the
    /// key backup then: whatever is where the present key opens it was made
    /// after that took the place of the last one.
    async fn takes_over(&self, recovery: &RecoverySecret) -> Result<bool> {
        if self.recover(recovery).await? != Some(RecoveryOutcome::Complete) {
            return Ok(false);
        }
        let held = self.crypto.held_master_key().await?;
        let notes = self.notes().await?;
        let is_shared = |master_key: PublicKey| notes.is_shared(&master_key);
        Ok(!held.as_ref().and_then(master_key_bytes).is_some_and(is_shared))
    }

    /// What is left for this device after [`Self::takes_over`], besides what
    /// every phone does that the user has logged in on.
    async fn go_on_as_another(&self, renewal: &Renewal, opener: &Opener) -> Result<()> {
        self.crypto.discard_outbound_room_keys().await?;
        if self.check_own(opener).await? != OwnDeclaration::Published {
            self.publish_unless_suspended(opener).await?;
        }
        self.crypto.resume_after_key_rotation().await?;
        self.finish_replacing().await?;
        // It may be the one that this phone has made: the answer to the last of
        // it got lost, or the user has logged in again since.
        let is_own = renewal.master_key.is_some() && self.crypto.held_master_key().await? == renewal.master_key;
        let is_rebuilt = is_own && !renewal.is_out && renewal.why == Why::Rebuilt;
        let finished = |news: &mut News| {
            news.rebuilt |= is_rebuilt;
            news.lost |= renewal.lost;
            news.replaced |= renewal.why == Why::Replaced;
        };
        self.tell(finished, Some(set_renewal(None))).await?;
        let _ = self.delete_replaced_seed().await;
        Ok(())
    }

    /// Whether the account has another phone that goes with the present
    /// identity. It is there since the key was replaced, which logged out all
    /// others, and does the same as this one.
    async fn is_another_phone_there(&self) -> Result<bool> {
        let this = self.this_device()?;
        let held = self.crypto.held_master_key().await?;
        let devices = self.matrix.devices(&this.user_id).await?;
        let mut others = devices.iter().filter(|device| device.device_id != this.device_id);
        Ok(others.any(|device| held.is_some() && device.signed_by == held))
    }

    /// Step 4: makes the key that `recovery` opens the default one of secret
    /// storage.
    async fn make_default_key(&self, recovery: &RecoverySecret) -> Result<()> {
        // One that does not show may do so the next moment.
        for _ in 0..2 {
            match self.crypto.set_default_recovery_key(recovery).await {
                Err(error) if is_not_readable(&error) => {}
                set => return set,
            }
        }
        self.crypto.create_default_recovery_key(recovery).await.map(drop)
    }

    /// Gives the account a new cross-signing identity and answers its master
    /// key. When the server wants to know that the account is the user's, the
    /// present key signs.
    async fn replace_cross_signing(&self, renewal: &mut Renewal, server: &dyn ServerApi) -> Result<MasterKey> {
        let master_key = self.crypto.start_cross_signing_reset().await?;
        renewal.master_key = Some(master_key.clone());
        renewal.has_key_backup = false;
        self.keep_renewal(renewal).await?;
        if let CrossSigningReset::NeedsReauth { uia_session } = self.crypto.submit_cross_signing_reset().await? {
            let credential = self.credential_for(uia_session, server).await?;
            self.crypto.finish_cross_signing_reset(&credential).await?;
        }
        Ok(master_key)
    }

    /// The credential for the Matrix UIA session `session`, for which the
    /// present key signs.
    async fn credential_for(&self, session: String, server: &dyn ServerApi) -> Result<ReauthCredential> {
        let user = self.session_user()?;
        let scope = ReauthScope::MatrixUia { session };
        let started = server.start_signed_reauth(&scope, &user, ReauthSigner::Key).await?;
        let now = self.clock.now();
        let proof = ReauthProof::Key {
            reauth_id: started.reauth_id,
            signature: self
                .sign_key_reauth(&started.reauth_id, ReauthPurpose::MatrixUia)
                .await?,
        };
        let verified = server.verify_reauth(&proof).await;
        Ok(verified.map_err(|error| why_refused(error, server, now))?.credential)
    }

    /// Finishes what another phone of the account has left that replaced the
    /// key `recovery` is for and stopped before the end: the transition secret
    /// is still there, and with it the way to the key backups from before.
    pub(super) async fn finish_rotation_of_another(&self, recovery: &RecoverySecret) -> Result<()> {
        if self.crypto.key_rotation_chain(recovery).await? == KeyRotationChain::Missing {
            return self.tell(|news| news.needs_update = false, None).await;
        }
        let backups = self.crypto.finish_key_rotation(recovery).await?;
        self.tell(|news| news.finished(&backups, false), None).await
    }

    async fn finish_replacing(&self) -> Result<()> {
        let _own = self.own.lock().await;
        own::finish_replacing(&*self.secrets).await
    }

    async fn delete_replaced_seed(&self) -> Result<()> {
        let _own = self.own.lock().await;
        own::delete_replaced_seed(&*self.secrets).await
    }

    // -----------------------------------------------------------------------
    // What this device keeps of it

    /// What this phone keeps for the key `key`, maybe from an earlier login
    /// ([`Renewal::device`]).
    pub(super) async fn kept_renewal(&self, key: &PublicKey) -> Result<Option<Renewal>> {
        let kept = self.archive.record(MODULE, RENEWAL_RECORD).await?;
        let kept = kept.and_then(|kept| serde_json::from_slice::<Renewal>(&kept).ok());
        Ok(kept.filter(|kept| kept.key == b64::encode(key)))
    }

    pub(super) async fn keep_renewal(&self, renewal: &Renewal) -> Result<()> {
        self.archive.commit(vec![set_renewal(Some(renewal))]).await.map(drop)
    }

    pub(super) async fn forget_renewal(&self) -> Result<()> {
        self.archive.commit(vec![set_renewal(None)]).await.map(drop)
    }

    /// What the user has to hear about.
    pub(super) async fn news(&self) -> Result<News> {
        Ok(self.stored(NEWS_RECORD).await?.unwrap_or_default())
    }

    /// Changes that with `change`, in the same moment as `also`.
    pub(super) async fn tell(&self, change: impl FnOnce(&mut News) + Send, also: Option<Mutation>) -> Result<()> {
        let _one = self.noting.lock().await;
        let before = self.news().await?;
        let mut news = before;
        change(&mut news);
        let mut mutations = Vec::from_iter(also);
        if news != before {
            mutations.push(set_record(NEWS_RECORD, (news != News::default()).then_some(&news)));
        }
        if !mutations.is_empty() {
            self.archive.commit(mutations).await?;
        }
        if news.needs_update && !before.needs_update {
            self.send(IdentityEvent::UpdateNeeded);
        }
        Ok(())
    }
}

/// Keeps `renewal`, or that nothing is left to do.
fn set_renewal(renewal: Option<&Renewal>) -> Mutation {
    set_record(RENEWAL_RECORD, renewal)
}

fn set_record(key: &str, value: Option<&impl Serialize>) -> Mutation {
    Mutation::SetRecord {
        module: MODULE.to_owned(),
        key: key.to_owned(),
        value: value.map(|value| serde_json::to_vec(value).expect("what is kept is JSON")),
    }
}

impl Renewal {
    /// Whether `error` says that something which this device has made is not
    /// there any more, or that it cannot be sure of it: what has to be made
    /// again then is what this forgets.
    fn is_undone(&mut self, error: &UsirError) -> bool {
        match error.code.as_str() {
            // The client counts only a reset of this very replacement.
            matrix_codes::KEY_ROTATION_UNDER_WAY => self.master_key = None,
            matrix_codes::BACKUP_KEY_MISSING | matrix_codes::RECOVERY_INCOMPLETE => self.has_key_backup = false,
            _ if error.kind == ErrorKind::NotFound => self.has_key_backup = false,
            matrix_codes::CROSS_SIGNING_KEYS_MISSING
            | codes::CROSS_SIGNING_NOT_RESET
            | codes::CROSS_SIGNING_NOT_HELD
            | codes::NO_CROSS_SIGNING => {}
            _ => return is_not_readable(error),
        }
        true
    }
}

impl News {
    /// After [`CryptoGateway::finish_key_rotation`] has answered `backups`.
    /// `lost` says that messages were lost before.
    ///
    /// [`CryptoGateway::finish_key_rotation`]: usir_types::CryptoGateway::finish_key_rotation
    fn finished(&mut self, backups: &OldKeyBackups, lost: bool) {
        self.needs_update = *backups == OldKeyBackups::Newer;
        self.lost |= lost
            || match backups {
                OldKeyBackups::Restored { left, .. } => !left.is_empty(),
                OldKeyBackups::Malformed => true,
                // What was there an updated app can still fetch.
                OldKeyBackups::Missing | OldKeyBackups::Newer => false,
            };
    }
}
