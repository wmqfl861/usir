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
//! - For any other account only the servers vouch. This device notices when
//!   the account uses another master key than the one a direct chat
//!   registered, or than the one of its invitations that are still going
//!   out, and asks.
//!
//! The master key that passed goes along with every invitation: the gateway
//! hands the keys only to devices it vouches for
//! ([`MatrixGateway::invite_with_history`]), whatever the servers say by
//! then. The engine keeps it with the member until all invitations went out
//! ([`Invitee`]), so that it stands after a restart as well.
//!
//! In an open community there is nothing to hand over, and everyone may
//! join: nobody is checked.
//!
//! [`MatrixGateway::invite_with_history`]: usir_types::MatrixGateway::invite_with_history

use usir_types::identity::{ContactAction, DeclarationStatus, IdentityCheck, IdentityVerdict, Registration};

use super::*;
use crate::codes::{IDENTITY_CHANGED, IDENTITY_NOT_SET_UP, IDENTITY_UNPROVEN, IDENTITY_UPDATING, IDENTITY_WARNING};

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

/// What this device knows an account by, besides what the servers say now.
enum Known {
    /// Nothing: the first time.
    Nothing,
    /// This master key.
    Key(MasterKey),
    /// A direct chat whose registration is lost.
    Lost,
}

impl Engine {
    /// The user confirms the encryption identity of `user` that a call asked
    /// about ([`IDENTITY_CHANGED`]): the same call then goes on, as
    /// long as the account still uses it. Fails with that code when a later
    /// check found something else: then the call asks again. Fails with
    /// `ErrorKind::NotFound` when no call asked since the engine was made.
    /// After any other error the user can confirm once more.
    pub async fn confirm_identity(&self, user: &UserId) -> Result<()> {
        let shown = self.lock().asked.get(user).cloned();
        let shown = shown.ok_or_else(|| UsirError::not_found("no question about this account"))?;
        match self.identity.confirm_contact(user, &shown).await {
            Ok(_) => {
                let mut inner = self.lock();
                inner.asked.remove(user);
                inner.confirmed.insert(user.clone(), shown.master_key);
                Ok(())
            }
            Err(e) if e.kind == ErrorKind::Conflict => {
                self.lock().asked.remove(user);
                Err(identity_changed())
            }
            Err(e) => Err(e),
        }
    }

    /// Checks who `user` is before this device hands them keys in `space`,
    /// and gives the master key their devices must be signed with. Fails
    /// with one of [`crate::codes`] when the identity does not hold or the user has
    /// to confirm it first; with `Network` or `Unavailable` when it cannot
    /// be checked now.
    pub(super) async fn checked_key(&self, space: &RoomId, user: &UserId) -> Result<MasterKey> {
        let check = self.identity.check_contact(user).await?;
        let updating = self.updating(user, &check);
        let Some(master_key) = check.master_key.clone() else {
            return Err(refused(IDENTITY_NOT_SET_UP, "the account has no master key"));
        };
        // Seen on the contact's own phone, it needs no comparing.
        let known = if check.verified_in_person {
            Known::Nothing
        } else {
            self.known(space, user).await?
        };
        let registration = match &known {
            Known::Nothing => Registration::None,
            Known::Key(key) => Registration::Key(key),
            Known::Lost => Registration::Lost,
        };
        match check.action(registration) {
            ContactAction::Proceed => {
                self.lock().asked.remove(user);
                Ok(master_key)
            }
            ContactAction::Ask => {
                if let Some(shown) = check.shown() {
                    self.lock().asked.insert(user.clone(), shown);
                }
                Err(identity_changed())
            }
            ContactAction::Refuse if check.verdict() == IdentityVerdict::Unbound => Err(refused(
                IDENTITY_UNPROVEN,
                "the key identity declared no encryption identity",
            )),
            ContactAction::Refuse if updating => Err(UsirError::new(
                ErrorKind::Unavailable,
                IDENTITY_UPDATING,
                "the key identity has not declared its new encryption identity yet",
            )),
            ContactAction::Refuse => Err(refused(
                IDENTITY_WARNING,
                "the declaration of the key identity does not hold",
            )),
        }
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

    /// What this device knows `user` by: the master key the user confirmed,
    /// or else the one of their invitations in `space` that are still going
    /// out, or else the one of the latest direct chat with them.
    async fn known(&self, space: &RoomId, user: &UserId) -> Result<Known> {
        let invited = {
            let inner = self.lock();
            let invitee = inner.followed.get(space).and_then(|f| f.inviting.get(user));
            let confirmed = inner.confirmed.get(user).cloned();
            confirmed.or_else(|| invitee.map(|i| i.master_key.clone()))
        };
        if let Some(key) = invited {
            return Ok(Known::Key(key));
        }
        let mut lost = false;
        for chat in self.archive.conversations().await? {
            let Some(room) = chat.room_id.filter(|_| chat.kind == ConversationKind::Direct) else {
                continue;
            };
            match self.matrix.key_rule(&room) {
                Some(KeyRule::Direct { peer, master_key }) if peer == *user => return Ok(Known::Key(master_key)),
                Some(KeyRule::Direct { .. }) => {}
                // Nobody is registered there: the record of who is cannot be
                // read, or was not yet.
                _ => match self.matrix.members(&room).await {
                    Ok(members) => lost |= members.iter().any(|m| m.user_id == *user),
                    Err(e) if e.kind.is_retryable() => return Err(e),
                    Err(_) => {}
                },
            }
        }
        Ok(if lost { Known::Lost } else { Known::Nothing })
    }
}
