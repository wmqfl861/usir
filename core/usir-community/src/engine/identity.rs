// SPDX-License-Identifier: AGPL-3.0-only

//! Who an account is, before this device hands it the keys of earlier
//! messages: WP4's check of a contact (`contracts/formats/identity.md`,
//! "核对的结论") ahead of [`Engine::approve`], [`Engine::invite`] and
//! [`Engine::complete_invites`].
//!
//! Which devices an account has, and which master key vouches for them, the
//! servers say: the admin's own and the account's. One of them could name
//! devices of its own, and would get the earlier messages of every channel
//! with the invitations. So the engine looks first at who the account is:
//!
//! - A key identity declares its master key in its profile, signed with the
//!   key that its account ID stands for. No server can change that. Without
//!   a declaration, or with one that does not hold, it is not invited.
//! - For any other account only the servers vouch. This device asks when the
//!   account uses another master key than one of these: the one the user
//!   confirmed or saw on its owner's phone, the one a direct chat registered,
//!   and the one that its invitations which are still going out were for.
//!   Only the first settles it. Whoever the servers put in the account's
//!   place could have asked for a chat as well.
//!
//! The master key that passed goes along with every invitation: the gateway
//! hands the keys only to devices it vouches for
//! ([`MatrixGateway::invite_with_history`]), whatever the servers say by
//! then. The engine keeps it with the member until all invitations went out
//! ([`Invitee`]), so that it stands after a restart as well. Before it goes
//! on with them by itself it looks again who they are: the user may have
//! met them since.
//!
//! In an open community there is nothing to hand over, and everyone may
//! join: nobody is checked.
//!
//! [`MatrixGateway::invite_with_history`]: usir_types::MatrixGateway::invite_with_history

use async_trait::async_trait;
use usir_types::identity::codes as contact_codes;
use usir_types::identity::{ContactAction, DeclarationStatus, IdentityCheck, IdentityVerdict, Registration};

use super::*;
use crate::codes::{
    IDENTITY_CHANGED, IDENTITY_NO_RECORD, IDENTITY_NOT_SET_UP, IDENTITY_UNPROVEN, IDENTITY_UPDATING, IDENTITY_WARNING,
};

/// How long a declaration may name another master key than the one the
/// account uses before that counts as a warning: after a reset the
/// account's app publishes a new one within seconds (`identity.md`,
/// "核对的结论").
const UPDATING_FOR: Duration = Duration::from_secs(60);

/// The reason code of `identity.md` for such a declaration.
const MASTER_KEY_MISMATCH: &str = "master_key_mismatch";

fn refused(code: &'static str, detail: &str) -> UsirError {
    UsirError::new(ErrorKind::Conflict, code, detail)
}

/// The account goes by another master key than before.
pub(super) fn identity_changed() -> UsirError {
    refused(IDENTITY_CHANGED, "the account's encryption identity changed")
}

/// What the direct chats know an account by, besides what the servers say
/// now ([`DirectContacts`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Registered {
    /// Nothing: the first time.
    Nothing,
    /// This master key: of a direct chat with the account, also one that is
    /// gone by now, or of a request from it that still waits for the user's
    /// answer; or the one that the user confirmed or saw on the account's
    /// own phone, whether they chat or not. The latest of these.
    Key(MasterKey),
    /// There was a chat with the account, but which master key it went by
    /// is lost.
    Lost,
}

/// The direct chats of this account, which register who their peers are and
/// keep whom the user blocked (WP5). `usir-core` puts the engine of the
/// direct chats behind it.
#[async_trait]
pub trait DirectContacts: Send + Sync {
    /// What the direct chats know `user` by. Asks no server. What the user
    /// told the [`IdentityProvider`] before the call counts. While the chats
    /// are not read from the archive yet it waits, and does not say
    /// [`Registered::Nothing`].
    async fn registered(&self, user: &UserId) -> Result<Registered>;

    /// Whether the user blocked `user`. While the chats are not read from
    /// the archive yet it waits.
    async fn blocked(&self, user: &UserId) -> Result<bool>;
}

impl Engine {
    /// The user confirms the encryption identity of `user` that a call asked
    /// about ([`IDENTITY_CHANGED`], [`IDENTITY_NO_RECORD`]): the same call
    /// then goes on, as long as the account still uses it. Fails with the
    /// first of these codes when a later check found something else: then
    /// the call asks again. Fails with `ErrorKind::NotFound` when no call
    /// asked since the engine was made. Only a `Conflict` that tells the
    /// contact's check apart (`USIR_SECURITY_CHECK_CHANGED`,
    /// `USIR_SECURITY_NOT_CONFIRMABLE`) counts as the identity changing; any
    /// other error — for one, no space to save the confirmation
    /// (`USIR_ARCHIVE_STORAGE_FULL`) — passes through unchanged and the
    /// question stays, so the user can confirm once more.
    pub async fn confirm_identity(&self, user: &UserId) -> Result<()> {
        let shown = self.lock().asked.get(user).cloned();
        let shown = shown.ok_or_else(|| UsirError::not_found("no question about this account"))?;
        match self.identity.confirm_contact(user, &shown).await {
            Ok(_) => {
                let now = self.clock.now();
                let mut inner = self.lock();
                inner.asked.remove(user);
                inner.reports.confirmed(user, now);
                Ok(())
            }
            Err(e)
                if e.kind == ErrorKind::Conflict
                    && (e.code == contact_codes::CHECK_CHANGED || e.code == contact_codes::NOT_CONFIRMABLE) =>
            {
                self.lock().asked.remove(user);
                Err(identity_changed())
            }
            Err(e) => Err(e),
        }
    }

    /// Checks who `user` is before this device hands them keys or sends them
    /// a report, and gives the master key their devices must be signed with.
    /// `used` is the one that it did so for before, if it did. Fails with one
    /// of [`crate::codes`] when the identity does not hold or the user has to
    /// confirm it first; with `Network` or `Unavailable` when it cannot be
    /// checked now.
    pub(super) async fn checked_key(&self, user: &UserId, used: Option<&MasterKey>) -> Result<MasterKey> {
        let (master_key, question) = self.who_is(user, used).await?;
        let mut inner = self.lock();
        match question {
            Some(shown) => {
                inner.asked.insert(user.clone(), shown);
            }
            None if master_key.is_ok() => {
                inner.asked.remove(user);
            }
            None => {}
        }
        master_key
    }

    /// The master key of `user` if this device can be sure of it, as
    /// [`Self::checked_key`]; otherwise why not, and what the user would
    /// confirm. Fails when it cannot be checked now.
    pub(super) async fn who_is(
        &self,
        user: &UserId,
        used: Option<&MasterKey>,
    ) -> Result<(Result<MasterKey>, Option<ShownIdentity>)> {
        let check = self.identity.check_contact(user).await?;
        let updating = self.updating(user, &check);
        let Some(master_key) = check.master_key.clone() else {
            let none = refused(IDENTITY_NOT_SET_UP, "the account has no master key");
            return Ok((Err(none), None));
        };
        let registered = self.contacts.registered(user).await?;
        let registration = match &registered {
            Registered::Nothing => Registration::None,
            Registered::Key(key) => Registration::Key(key),
            Registered::Lost => Registration::Lost,
        };
        let replaced = replaced(&check, used);
        let refusal = match check.action(registration) {
            ContactAction::Proceed if !replaced => return Ok((Ok(master_key), None)),
            ContactAction::Proceed | ContactAction::Ask => {
                let changed = replaced || check.verdict() == IdentityVerdict::Changed;
                let error = if registered == Registered::Lost && !changed {
                    let detail = "who the direct chat with the account was with is lost";
                    refused(IDENTITY_NO_RECORD, detail)
                } else {
                    identity_changed()
                };
                return Ok((Err(error), check.shown()));
            }
            ContactAction::Refuse if check.verdict() == IdentityVerdict::Unbound => {
                refused(IDENTITY_UNPROVEN, "the key identity declared no encryption identity")
            }
            ContactAction::Refuse if updating => UsirError::new(
                ErrorKind::Unavailable,
                IDENTITY_UPDATING,
                "the key identity has not declared its new encryption identity yet",
            ),
            ContactAction::Refuse => refused(IDENTITY_WARNING, "the declaration of the key identity does not hold"),
        };
        Ok((Err(refusal), None))
    }

    /// Whether the account seems to be renewing its encryption identity: its
    /// declaration names another master key than it uses, for less than
    /// [`UPDATING_FOR`] since this device first saw that.
    fn updating(&self, user: &UserId, check: &IdentityCheck) -> bool {
        let now = self.clock.now();
        let mut inner = self.lock();
        match check.key_identity.as_ref().map(|k| &k.declaration) {
            Some(DeclarationStatus::Invalid { reason }) if reason == MASTER_KEY_MISMATCH => {
                let first = *inner.updating.entry(user.clone()).or_insert(now);
                now < first.saturating_add(UPDATING_FOR)
            }
            _ => {
                inner.updating.remove(user);
                false
            }
        }
    }
}

/// Whether the account uses another master key now than `used`, the one that
/// this device handed it something for before, and the user has not accepted
/// this one. Whatever a direct chat registered since. A key identity declares
/// its master key: there the verdict tells.
fn replaced(check: &IdentityCheck, used: Option<&MasterKey>) -> bool {
    let accepted = check.accepted == check.master_key;
    check.key_identity.is_none() && !accepted && used.is_some_and(|key| Some(key) != check.master_key.as_ref())
}
