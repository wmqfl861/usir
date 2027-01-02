// SPDX-License-Identifier: AGPL-3.0-only

//! What this device keeps of the checks of its own declaration
//! (`standing.rs`), and what the app shows of that.

use std::sync::atomic::Ordering;

use usir_types::identity::{OwnDeclaration, codes};
use usir_types::{Result, UserId};

use super::{DeviceIdentity, master_key_bytes};
use crate::contacts;
use crate::own::{self, Own};
use crate::signing::PublicKey;
use crate::standing::{Concern, Notes, Standing};

/// The record of [`Notes`].
pub(super) const STANDING_RECORD: &str = "standing";

impl DeviceIdentity {
    /// How the account's own identity stands, by what this device knows: this
    /// asks no server. Look again after every sync, after
    /// [`Self::set_up`] and after [`Self::was_read`].
    pub async fn standing(&self) -> Result<Standing> {
        let user = self.session_user()?;
        let is_key_identity = contacts::root_id(&user).is_some();
        let mut concerns = Vec::new();
        let own = match self.own().await {
            Ok(own) => own.filter(|own| own.user_id == user),
            Err(error) if own::is_unusable(&error) => None,
            Err(error) => return Err(error),
        };
        if is_key_identity && (own.is_none() || !self.has_seed.load(Ordering::Relaxed)) {
            concerns.extend(self.key_concern(&user).await);
        }

        // A rotation of the key goes on and replaces the identity as well.
        let is_paused = self.crypto.paused_for_key_rotation()?;
        let held = self.crypto.held_master_key().await?;
        if held.is_none() && !is_paused && self.is_replaced(&user).await? && !self.is_half_reset().await? {
            concerns.push(Concern::IdentityReplaced);
        }

        let notes = self.notes().await?;
        let current_key = own.map(|own| own.chain.current_key());
        if current_key.as_ref().is_some_and(|key| notes.is_leaked(key)) {
            concerns.push(Concern::KeyLeaked);
        }
        let news = self.news().await?;
        concerns.extend(
            [
                (notes.has_news_of_an_old_key(), Concern::OldKeyUsed),
                (news.rebuilt, Concern::IdentityRebuilt),
                (news.lost, Concern::EarlierMessagesLost),
                (news.needs_update, Concern::UpdateNeeded),
                (news.replaced, Concern::KeyReplaced),
            ]
            .into_iter()
            .filter_map(|(is_there, concern)| is_there.then_some(concern)),
        );
        concerns.sort_unstable();
        concerns.dedup();

        let held = held.as_ref().and_then(master_key_bytes);
        let may_be_shown = held.is_some_and(|master_key| match &current_key {
            Some(key) => notes.may_be_shown(key, &master_key),
            None => !is_key_identity,
        });
        Ok(Standing {
            concerns,
            shows_qr_code: may_be_shown && !is_paused,
        })
    }

    /// Whether the account `user` has another encryption identity than the last
    /// one that this device held. That it holds none does not say so: it notes
    /// which one it is about to hold a moment before the private keys are in
    /// place, and somebody may look just then.
    async fn is_replaced(&self, user: &UserId) -> Result<bool> {
        let last = self.crypto.last_held_master_key().await?;
        if last.is_none() {
            return Ok(false);
        }
        Ok(self.crypto.peer_cross_signing(user).await?.master_key != last)
    }

    /// What is wrong with the key of the key identity `user` on this phone, if
    /// anything is. While the phone is locked nobody can tell, and it is
    /// looked at again the next time.
    async fn key_concern(&self, user: &UserId) -> Option<Concern> {
        match self.read_own_key().await {
            Ok(Some(key)) if key.own.user_id == *user => None,
            Ok(_) => Some(Concern::KeyUnreadable),
            Err(error) if error.code == codes::KEY_IDENTITY_UNREADABLE => Some(Concern::KeyUnreadable),
            Err(error) if error.code == codes::KEY_IDENTITY_NEWER => Some(Concern::UpdateNeeded),
            Err(_) => None,
        }
    }

    /// The user has read about `concern`. What has happened goes away until it
    /// happens again; what still is so stays.
    pub async fn was_read(&self, concern: Concern) -> Result<()> {
        match concern {
            Concern::OldKeyUsed => self.note(Notes::told).await,
            Concern::IdentityRebuilt => self.tell(|news| news.rebuilt = false, None).await,
            Concern::EarlierMessagesLost => self.tell(|news| news.lost = false, None).await,
            Concern::KeyReplaced => self.tell(|news| news.replaced = false, None).await,
            Concern::KeyLeaked | Concern::IdentityReplaced | Concern::KeyUnreadable | Concern::UpdateNeeded => Ok(()),
        }
    }

    pub(super) async fn notes(&self) -> Result<Notes> {
        Ok(self.stored(STANDING_RECORD).await?.unwrap_or_default())
    }

    /// Notes that a check of the own declaration found `found`, with the
    /// account's master key `master_key`.
    pub(super) async fn note_found(
        &self,
        found: OwnDeclaration,
        own: &Own,
        master_key: Option<&PublicKey>,
    ) -> Result<()> {
        let key = own.chain.current_key();
        self.note(|notes| notes.found(found, &key, master_key)).await?;
        self.note_declared(found, own);
        Ok(())
    }

    /// Changes the notes with `change`.
    pub(super) async fn note(&self, change: impl FnOnce(Notes) -> Notes + Send) -> Result<()> {
        let _one = self.noting.lock().await;
        let before = self.notes().await?;
        let after = change(before.clone());
        if after == before {
            return Ok(());
        }
        let value = serde_json::to_vec(&after).expect("the notes are JSON");
        self.write_record(STANDING_RECORD.to_owned(), Some(value)).await
    }
}
