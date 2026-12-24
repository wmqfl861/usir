// SPDX-License-Identifier: AGPL-3.0-only

//! What this device keeps of the checks of its own declaration
//! (`standing.rs`), and what the app shows of that.

use usir_types::Result;
use usir_types::identity::{OwnDeclaration, codes};

use super::{DeviceIdentity, master_key_bytes};
use crate::contacts;
use crate::own::Own;
use crate::signing::PublicKey;
use crate::standing::{Concern, Notes, Standing};

/// The record of [`Notes`].
pub(super) const STANDING_RECORD: &str = "standing";

impl DeviceIdentity {
    /// How the account's own identity stands, by what this device knows: this
    /// asks no server. Look again after every sync, after
    /// [`Self::set_up`] and after [`Self::old_key_use_was_read`].
    pub async fn standing(&self) -> Result<Standing> {
        let user = self.session_user()?;
        let is_key_identity = contacts::root_id(&user).is_some();
        let mut concerns = Vec::new();
        let own = match self.own().await {
            Ok(own) => own.filter(|own| own.user_id == user),
            Err(error) if error.code == codes::KEY_IDENTITY_NEWER => {
                concerns.push(Concern::UpdateNeeded);
                None
            }
            Err(error) if error.code == codes::KEY_IDENTITY_UNREADABLE => None,
            Err(error) => return Err(error),
        };
        if is_key_identity && own.is_none() && concerns.is_empty() {
            concerns.push(Concern::KeyUnreadable);
        }

        // A rotation of the key goes on and replaces the identity as well.
        let is_paused = self.crypto.paused_for_key_rotation()?;
        let held = self.crypto.held_master_key().await?;
        if held.is_none() && !is_paused && self.crypto.last_held_master_key().await?.is_some() {
            concerns.push(Concern::IdentityReplaced);
        }

        let notes = self.notes().await?;
        let current_key = own.map(|own| own.chain.current_key());
        if current_key.as_ref().is_some_and(|key| notes.is_leaked(key)) {
            concerns.push(Concern::KeyLeaked);
        }
        if notes.has_news_of_an_old_key() {
            concerns.push(Concern::OldKeyUsed);
        }
        concerns.sort_unstable();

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

    /// The user has read about [`Concern::OldKeyUsed`]: it goes away until
    /// somebody does it again.
    pub async fn old_key_use_was_read(&self) -> Result<()> {
        self.note(Notes::told).await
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
        self.note(|notes| notes.found(found, &key, master_key)).await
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
