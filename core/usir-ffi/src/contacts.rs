// SPDX-License-Identifier: AGPL-3.0-only

//! Who a contact is, as C1 shows it ([`crate::api::security`]): what the check
//! of the account found (`contracts/formats/identity.md`, "核对的结论"), next
//! to what the private chats go by for it.
//!
//! Every module that hands something to an account checks it by itself. This
//! shows the user what they find, and tells them what the user answers:
//! whatever the identity provider hears here counts for all of them.

use serde::{Deserialize, Serialize};
use usir_core::online::Modules;
use usir_dm::engine::Registered;
use usir_dm::view;
use usir_security::declaration::DeclarationError;
use usir_security::links::{LinkError, Site};
use usir_types::identity::{
    self, ChainComparison, ChainEnd, ContactAction, DeclarationStatus, IdentityCheck, IdentityVerdict,
    KeyIdentityCheck, KnownAccounts, MasterKeyBinding, Registration, ScannedIdentity, ShownIdentity, codes,
};
use usir_types::{ErrorKind, IdentityProvider, MasterKey, UserId, UsirError};

use crate::api::app::LinkTarget;
use crate::api::chats::ChatTarget;
use crate::api::security::{
    AccountKind, ContactIdentity, ContactIdentityState, ContactRef, IdentityChange, WarningReason,
};
use crate::chats;

/// The identity of the contact, compared with what `link` names, if there is
/// one.
pub(crate) async fn identity(
    modules: Modules,
    contact: ContactRef,
    link: Option<String>,
) -> Result<ContactIdentity, UsirError> {
    let contact = find(&modules, contact).await?;
    let check = if view::hides_from(&*modules.archive, &contact.user).await? {
        let last = modules.identity.last_check(&contact.user).await?;
        last.ok_or_else(|| UsirError::not_found("this phone never checked the account"))?
    } else {
        look_up(&modules, &contact).await?
    };
    let link_mismatch = link.is_some_and(|link| {
        let link = Site::OFFICIAL.parse(&link);
        !link.is_ok_and(|link| link.names(&check))
    });
    Ok(ContactIdentity {
        link_mismatch,
        ..show(&modules, &contact, &check).await?
    })
}

/// The user confirms the identity of the contact that they were `shown`.
pub(crate) async fn confirm(
    modules: Modules,
    contact: ContactRef,
    shown: String,
) -> Result<ContactIdentity, UsirError> {
    let contact = find(&modules, contact).await?;
    // Nobody was shown what is not from here.
    let shown: Shown = serde_json::from_str(&shown).map_err(|_| {
        let message = "that is not what this phone showed of an identity";
        UsirError::new(ErrorKind::Conflict, codes::CHECK_CHANGED, message)
    })?;
    let check = modules.identity.confirm_contact(&contact.user, &shown.into()).await?;
    show(&modules, &contact, &check).await
}

/// The user scanned the code on the phone of `user`, on the page for that,
/// where they came from `contact`.
pub(crate) async fn verify_in_person(
    modules: Modules,
    contact: Option<ContactRef>,
    user: UserId,
    scanned: ScannedIdentity,
) -> Result<LinkTarget, UsirError> {
    if let Some(contact) = contact
        && find(&modules, contact).await?.user != user
    {
        return Ok(LinkTarget::AnotherAccount {
            user_id: user.into_string(),
        });
    }
    match modules.identity.verify_in_person(&user, &scanned).await {
        Ok(_) => Ok(LinkTarget::VerifiedInPerson {
            user_id: user.into_string(),
        }),
        Err(error) if error.code == codes::IN_PERSON_MISMATCH => {
            let check = modules.identity.last_check(&user).await?;
            Err(match check.is_some_and(|check| is_beyond_us(&check, &scanned)) {
                true => LinkError::UnsupportedVersion.into(),
                false => error,
            })
        }
        Err(error) => Err(error),
    }
}

/// Whether nothing is known to be wrong with what the user scanned: the
/// account uses the master key in the code, and what its declaration says
/// this version of the app cannot read. A server that shows another master
/// key does not get away with such a declaration.
fn is_beyond_us(check: &IdentityCheck, scanned: &ScannedIdentity) -> bool {
    let is_newer = invalid(check) == Some(DeclarationError::UnsupportedVersion.code());
    is_newer && check.master_key.as_ref() == Some(&scanned.master_key)
}

/// An account that the app names.
struct Contact {
    user: UserId,
    /// Whether the app shows its ID.
    shows_id: bool,
    /// Whether the account is there for certain, whatever the servers say of
    /// it: it is a member of a community, or in a private chat.
    is_there: bool,
}

async fn find(modules: &Modules, contact: ContactRef) -> Result<Contact, UsirError> {
    Ok(match contact {
        ContactRef::User { user_id } => Contact {
            user: UserId::new(user_id),
            shows_id: true,
            is_there: false,
        },
        ContactRef::Member {
            community_id,
            member_id,
        } => {
            let member = ChatTarget::Member {
                community_id,
                member_id,
            };
            Contact {
                user: chats::find(modules, member).await?.user,
                shows_id: false,
                is_there: true,
            }
        }
        ContactRef::Chat { chat_id } => {
            let chat = chats::read(modules, chat_id).await?;
            Contact {
                shows_id: !chat.is_through_community(),
                user: chat.peer.ok_or_else(chats::no_peer)?,
                is_there: true,
            }
        }
    })
}

/// Asks the servers who the contact is.
async fn look_up(modules: &Modules, contact: &Contact) -> Result<IdentityCheck, UsirError> {
    let check = modules.identity.check_contact(&contact.user).await?;
    if check.master_key.is_none() && !contact.is_there {
        // A server says the same of an account that is not there. That one has
        // no name either.
        let matrix = &modules.login.device.matrix;
        match matrix.profile_field(&contact.user, "displayname").await {
            Ok(None) => return Err(UsirError::not_found("no such account")),
            Err(error) if error.is_retryable() => return Err(error),
            // It has one, or its server shows nobody's.
            _ => {}
        }
    }
    Ok(check)
}

/// What the app shows of `check`. Whether a link fits it does not say.
async fn show(modules: &Modules, contact: &Contact, check: &IdentityCheck) -> Result<ContactIdentity, UsirError> {
    let registered = modules.chats.registered(contact.user.clone()).await?;
    let is_overdue = modules.identity.is_overdue(&contact.user).await?;
    Ok(describe(contact, check, &registered, is_overdue))
}

/// The same. `registered` is what the private chats go by for the account, and
/// `is_overdue` whether it has had the time to publish a new declaration.
fn describe(contact: &Contact, check: &IdentityCheck, registered: &Registered, is_overdue: bool) -> ContactIdentity {
    let state = state(check, registered, is_overdue);
    let asks = matches!(
        state,
        ContactIdentityState::Changed { .. } | ContactIdentityState::Unconfirmed
    );
    // Only a meeting settles who that is, whatever else speaks against it.
    let can_confirm = asks && check.verdict() != IdentityVerdict::Unbound;
    let shown = check.shown().filter(|_| can_confirm);
    ContactIdentity {
        user_id: contact.shows_id.then(|| contact.user.to_string()),
        kind: match check.kind {
            identity::AccountKind::Regular => AccountKind::Regular,
            identity::AccountKind::Key => AccountKind::KeyIdentity,
            identity::AccountKind::Other => AccountKind::Other,
        },
        state,
        verified_in_person: check.verified_in_person,
        link_mismatch: false,
        not_as_scanned: check.not_as_scanned,
        shown: shown.map(|shown| Shown::from(shown).to_text()),
        detail: check.key_identity.as_ref().and_then(detail),
    }
}

fn state(check: &IdentityCheck, registered: &Registered, is_overdue: bool) -> ContactIdentityState {
    if check.master_key.is_none() {
        return ContactIdentityState::NotSetUp;
    }
    let verdict = check.verdict();
    let changed = |change| ContactIdentityState::Changed {
        change,
        // Otherwise it is only the private chats that knew another one.
        was_verified_in_person: verdict == IdentityVerdict::Changed && check.accepted_in_person,
    };
    let registration = match registered {
        Registered::Nothing => Registration::None,
        Registered::Asked(key) | Registered::Key(key) => Registration::Key(key),
        Registered::Lost => Registration::Lost,
    };
    let asks = check.action(registration) == ContactAction::Ask;
    match verdict {
        IdentityVerdict::Warning if is_updating(check) && !is_overdue => ContactIdentityState::Updating,
        IdentityVerdict::Warning => ContactIdentityState::Warning { reason: warning(check) },
        IdentityVerdict::Changed => changed(change(check)),
        _ if asks && *registered == Registered::Lost => ContactIdentityState::Unconfirmed,
        _ if asks => changed(IdentityChange::Reset),
        IdentityVerdict::Unbound => ContactIdentityState::Unproven,
        IdentityVerdict::NoObjection => ContactIdentityState::Fine,
    }
}

/// The reason code of a declaration that fails.
fn invalid(check: &IdentityCheck) -> Option<&str> {
    match &check.key_identity.as_ref()?.declaration {
        DeclarationStatus::Invalid { reason } => Some(reason),
        _ => None,
    }
}

/// Whether the declaration names another master key than the account uses, as
/// it does for some seconds whenever a contact makes a new identity.
fn is_updating(check: &IdentityCheck) -> bool {
    invalid(check) == Some(DeclarationError::MasterKeyMismatch.code())
}

fn warning(check: &IdentityCheck) -> WarningReason {
    if invalid(check) == Some(DeclarationError::UnsupportedVersion.code()) {
        return WarningReason::UpdateNeeded;
    }
    match check.key_identity.as_ref().map(|key| &key.declaration) {
        Some(DeclarationStatus::Valid {
            chain: ChainComparison::Forked,
            ..
        }) => WarningReason::KeyLeaked,
        _ => WarningReason::NotRight,
    }
}

fn change(check: &IdentityCheck) -> IdentityChange {
    let but_for_the_scan = IdentityCheck {
        not_as_scanned: false,
        ..check.clone()
    };
    if but_for_the_scan.verdict() == IdentityVerdict::NoObjection {
        return IdentityChange::NotAsScanned;
    }
    let key_identity = check.key_identity.as_ref();
    match key_identity.map(|key| (&key.accounts, &key.declaration)) {
        // Whether it has replaced its key as well, the user asks it anyway.
        Some((KnownAccounts::Others { rechecked, .. }, _)) => IdentityChange::OtherAccount { rechecked: *rechecked },
        Some((_, DeclarationStatus::Valid { chain, .. })) if *chain == ChainComparison::Extended => {
            IdentityChange::KeyReplaced
        }
        _ => IdentityChange::Reset,
    }
}

/// The result code of `identity.md` for what stands out about a key identity.
fn detail(check: &KeyIdentityCheck) -> Option<String> {
    let code = match &check.declaration {
        DeclarationStatus::Missing => "missing",
        DeclarationStatus::Invalid { reason } => reason,
        DeclarationStatus::Valid { chain, master_key, .. } => match (chain, master_key) {
            (ChainComparison::New | ChainComparison::Same, MasterKeyBinding::New | MasterKeyBinding::Accepted) => {
                return None;
            }
            (ChainComparison::New | ChainComparison::Same, master_key) => master_key.as_str(),
            (chain, _) => chain.as_str(),
        },
    };
    Some(code.to_owned())
}

/// [`ContactIdentity::shown`], which only this reads again.
#[derive(Serialize, Deserialize)]
struct Shown {
    master_key: MasterKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    declaration: Option<(ChainEnd, i64)>,
}

impl Shown {
    fn to_text(&self) -> String {
        serde_json::to_string(self).expect("two keys and a time are JSON")
    }
}

impl From<ShownIdentity> for Shown {
    fn from(shown: ShownIdentity) -> Self {
        let ShownIdentity {
            master_key,
            declaration,
        } = shown;
        Self {
            master_key,
            declaration,
        }
    }
}

impl From<Shown> for ShownIdentity {
    fn from(shown: Shown) -> Self {
        let Shown {
            master_key,
            declaration,
        } = shown;
        Self {
            master_key,
            declaration,
        }
    }
}

#[cfg(test)]
mod tests;
