// SPDX-License-Identifier: AGPL-3.0-only

//! [`SecurityApi`]: Logged-in devices, device verification, the recovery key and password, confirming identity changes, checking and rekeying the identity backup, and the account's own QR code.
//!
//! Defined and implemented by WP4, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! # The encryption identity
//!
//! What others encrypt to is an account's encryption identity: keys that
//! sign the account's own phones, so that nobody takes a phone that a
//! server made up for one of them. The phone in use holds its private keys.
//! A new phone gets them from the old phone, from a backup file, or from
//! the server, which keeps them encrypted; [`SecurityState::encryption`]
//! says whether this phone has them. What opens the copy on the server is
//!
//! - for a regular account, the recovery key or the recovery password,
//!   which only the user has ([`SecurityApi::set_recovery`]);
//! - for a key identity, its own key: the 12 words or the key file bring
//!   back the account and all of this, and there is no recovery key.
//!
//! # The app lock
//!
//! With the app lock on, the app asks for it before it calls
//! [`SecurityApi::set_recovery`], [`SecurityApi::reset_identity`],
//! [`SecurityApi::accept_verification`], [`SecurityApi::save_key_file`],
//! [`SecurityApi::prepare_key_replacement`], [`SecurityApi::new_key`],
//! [`SecurityApi::replace_key`], `AuthApi::unregistered_key_identity`,
//! `BackupApi::export_backup` and `BackupApi::send_to_new_phone`: with each
//! of them, whoever has the unlocked phone in their hands takes the account
//! along, or the key that it will have next. It also asks before
//! `AuthApi::delete_account` for a key identity, where no second
//! verification would stop them. Without an app lock the app asks for what
//! unlocks the phone, where the phone has that.
//!
//! It does not ask when [`SecurityApi::replace_key`] only goes on
//! ([`KeyReplacement::UnderWay`]), which this phone does by itself as well.
//!
//! It does not ask when [`SecurityApi::set_recovery`] comes directly after
//! signing up, before the user has left the pages for that: they have just
//! proved who they are, and there is nothing in the account yet. It asks when
//! they set recovery up later.
//!
//! # Secrets on the screen
//!
//! The 12 words, recovery keys and passwords, whether the app shows them or
//! the user types them:
//!
//! - The app writes them into no log, keeps them nowhere, and puts none of
//!   them on the clipboard on its own.
//! - A page that shows one keeps it out of screenshots and recordings with
//!   `FLAG_SECURE` on Android; on iOS the app can only cover it while the
//!   screen is recorded or mirrored.
//! - The user goes on only once they have kept what they were shown: the 12
//!   words are asked for again ([`NewKey::quiz`]), and of a recovery key or
//!   a generated password the app asks them to type a part.
//! - The fields they are typed into have neither suggestions nor
//!   autocorrection, and the keyboard learns nothing there (in Flutter
//!   `enableSuggestions`, `autocorrect` and
//!   `enableIMEPersonalizedLearning`).
//! - The page where the user types 12 words says not to use those of a
//!   wallet for cryptocurrency: they pass for a mnemonic too, and the phone
//!   and its backups would keep them.
//!
//! # Error codes
//!
//! Besides those of every module (`USIR_CLIENT_*`), here, in
//! [`crate::api::auth`] and in [`crate::api::backup`]:
//!
//! - `USIR_SECURITY_NO_KEY_IDENTITY` (`NotFound`): the function is for key
//!   identities, and this phone holds none.
//! - `USIR_SECURITY_KEY_IDENTITY_EXISTS` (`Conflict`): a new key already
//!   waits on this phone. The app goes on with that one or drops it first.
//! - `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` (`Internal`): the key in this
//!   phone's secure storage cannot be read ([`SecurityAlert::KeyUnreadable`]).
//! - `USIR_SECURITY_KEY_IDENTITY_NEWER` (`Unsupported`): a newer version of
//!   the app wrote the key. The app asks the user to update.
//! - `USIR_SECURITY_MNEMONIC_WORD_COUNT`,
//!   `USIR_SECURITY_MNEMONIC_UNKNOWN_WORD` and
//!   `USIR_SECURITY_MNEMONIC_CHECKSUM` (`InvalidInput`): the text is no
//!   mnemonic; see `MnemonicProblem`, whose values these are.
//! - `USIR_SECURITY_BACKUP_UNCHECKED` (`Conflict`): neither backup of the
//!   new key has been checked yet ([`NewKey::backed_up`]).
//! - `USIR_SECURITY_PASSWORD_WEAK` (`InvalidInput`): the password is not
//!   [`NewPasswordCheck::Fine`].
//! - `USIR_SECURITY_RECOVERY_SECRET_REUSED` (`InvalidInput`): the recovery
//!   key or password may open an encryption identity that the account had
//!   before. The user has used it already, or has typed it on this phone when
//!   it was to bring the keys back. The app asks for another one.
//! - `USIR_SECURITY_CROSS_SIGNING_NOT_HELD` (`Conflict`): this phone does
//!   not hold the account's encryption identity
//!   ([`EncryptionState::NotHeld`]).
//! - `USIR_SECURITY_CHECK_CHANGED` (`Conflict`): the contact's identity is
//!   no longer what the user was shown. The app shows the new one and asks
//!   again.
//! - `USIR_SECURITY_NOT_CONFIRMABLE` (`Conflict`): there is nothing the
//!   user could confirm; only verifying in person helps.
//! - `USIR_SECURITY_IN_PERSON_MISMATCH` (`Conflict`): the QR code on the
//!   contact's phone and what the servers show do not fit together. The app
//!   warns: a server, or somebody else, may be posing as the contact. It
//!   also says to try once more with the contact's phone online: where only
//!   the contact's proof was lost, its app publishes it again then. The phone
//!   remembers what was scanned ([`ContactIdentity::not_as_scanned`]).
//! - `USIR_MATRIX_KEY_ROTATION_UNDER_WAY` (`Unavailable`): not while the key
//!   is being replaced ([`KeyReplacement::UnderWay`]).
//!
//! The functions with a stream never fail.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use futures::{FutureExt, StreamExt};
use usir_core::online::changes_only;
use usir_core::{KeyBackup, OsRng};
use usir_security::password::{Password, Weakness};
use usir_security::provider::Concern;
use usir_security::stored_key::StoredKey;
use usir_types::identity::IdentityPublicKey;
use usir_types::{DeviceId, UserId, UsirError};
use zeroize::Zeroizing;

use crate::api::auth::{MnemonicLanguage, Reauth};
use crate::api::task::TaskHandle;
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::task::cancelled_error;
use crate::verification::{self, Verification};
use crate::{backup, contacts, security};

/// What the user should know about the safety of this account, and what
/// they still have to do for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityState {
    /// Whether the account is a key identity, which has the 12 words and a
    /// key file instead of a recovery key. `false` without an account.
    pub key_identity: bool,
    /// Whether this phone can read and send encrypted messages.
    pub encryption: EncryptionState,
    /// What brings the account's keys back when this phone is lost.
    pub recovery: RecoveryState,
    /// How far replacing the key of a key identity has come.
    pub key_replacement: KeyReplacement,
    /// What the app warns the user about, the most urgent first; empty when
    /// nothing is wrong.
    pub alerts: Vec<SecurityAlert>,
}

/// Whether this phone holds the account's encryption identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncryptionState {
    /// Not known: the account is not logged in on this phone, or the phone
    /// does not hold the identity and has not reached the server since the
    /// app was opened.
    Unknown,
    /// The core library is at it on its own: it makes the identity of a new
    /// account, or fetches that of a key identity with its key. That takes
    /// seconds, and it tries again when the network is back. Until then
    /// nothing encrypted is read or sent.
    ///
    /// Also while it finishes what [`SecurityApi::reset_identity`] began,
    /// after the connection broke or the app was closed. Everything is read
    /// and sent then, and until the server has the new copy of the keys, what
    /// is new still goes into the old one, too.
    ///
    /// And while the key is being replaced ([`KeyReplacement::UnderWay`]).
    /// Everything is read then, and what is new goes out afterwards.
    SettingUp,
    /// This phone holds it.
    Ready,
    /// The account has one, and this phone does not hold it: a new phone.
    /// Nothing encrypted is read or sent. The user brings it over from the
    /// old phone (`BackupApi::receive_from_old_phone`, or
    /// [`SecurityApi::start_verification`]), from a backup file
    /// (`BackupApi::open_backup`) or from the server
    /// (`BackupApi::restore_from_server`); only when none of these is left,
    /// they start over ([`SecurityApi::reset_identity`]).
    ///
    /// The phone of a key identity gets here when the server does not give
    /// back what the key opens. It is the same then, except that the core
    /// library starts over on its own when the key was replaced before
    /// ([`SecurityAlert::IdentityRebuilt`]).
    NotHeld,
}

/// What brings the account's keys back on a new phone, from the server and
/// without the old phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    /// Not known, as with [`EncryptionState::Unknown`].
    Unknown,
    /// Nothing: a regular account that has set up neither. The app leads the
    /// user to [`SecurityApi::set_recovery`] when they start, and
    /// [`SecurityAlert::RecoveryMissing`] reminds them later: without it, and
    /// without the old phone or a backup file, nobody can bring the messages
    /// back. On a phone that has the encryption keys it can also be that the
    /// recovery key or password does not bring back everything any more, for
    /// example because the server has lost the backup of the message keys.
    /// Setting one again repairs that.
    Missing,
    /// The recovery key.
    Key,
    /// The recovery password.
    Password,
    /// The backup of the key identity: the 12 words or the key file.
    IdentityBackup,
}

/// How far replacing the key of a key identity has come. It is kept: after
/// the app was closed it is the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyReplacement {
    /// None is under way.
    None,
    /// A new key is on this phone, and the server does not have it: the user
    /// makes and checks its backup and goes on, or drops it
    /// ([`SecurityApi::new_key`], [`SecurityApi::replace_key`],
    /// [`SecurityApi::discard_new_key`]). It comes back to this when the
    /// server refuses the key while the phone goes on by itself, so the app
    /// reminds the user of the key that waits.
    Prepared,
    /// The server has been told, or may have been. There is no way back: this
    /// phone goes on by itself, also after the app was closed, until
    /// everything is made anew ([`SecurityAlert::KeyReplaced`]). Encrypted
    /// messages wait on it until its new encryption identity is out. The app
    /// shows this everywhere, and leads to a page with
    /// [`SecurityApi::replace_key`]: that says how far it is, and goes on at
    /// once.
    UnderWay,
}

/// Something about this account that the app warns the user about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityAlert {
    /// Somebody else holds the key of this key identity: they replaced it,
    /// and the server shows it. The app asks the user to replace the key
    /// now, and keeps asking until they did
    /// ([`SecurityApi::prepare_key_replacement`]). It adds that whoever
    /// replaced the key on another phone themselves logs out on this one.
    KeyLeaked,
    /// The account has another encryption identity than the one this phone
    /// holds. The user reset it on another phone, or somebody did who got
    /// into the account, or the server put one there. Nobody can read what
    /// is sent to that identity except whoever made it.
    ///
    /// The app says so and first asks whether the user reset it. If they
    /// did, [`EncryptionState::NotHeld`], which comes with it, says how to
    /// go on. If they did not, the phone that has the new identity is not
    /// theirs, and they must not verify this one with it: they look at
    /// [`SecurityApi::devices`], remove those they do not know, check the
    /// ways to log in to the account, and then start over: a regular account
    /// with [`SecurityApi::reset_identity`], a key identity by replacing its
    /// key ([`SecurityApi::prepare_key_replacement`]). Unless the server is
    /// not honest, whoever did this to a key identity holds its key, and
    /// that would open a new identity just as well.
    IdentityReplaced,
    /// This phone started over with a new encryption identity on its own: the
    /// key of this key identity was replaced before, and the server did not
    /// give back what belongs to the present one. Contacts are asked to
    /// confirm this account again, and earlier messages that only the
    /// servers keep may not open any more. Goes away with
    /// [`SecurityApi::dismiss_alert`].
    IdentityRebuilt,
    /// Somebody used a key that this key identity has replaced, and the
    /// server showed it to others: contacts who saw it are warned about
    /// this account, and only meeting in person ends that. This phone puts
    /// it right on its own, and replacing the key again does not help. Goes
    /// away with [`SecurityApi::dismiss_alert`].
    OldKeyUsed,
    /// While the key was replaced, the keys of some earlier messages could
    /// not be fetched from the server, or will not be. What is on this phone
    /// stays readable; a new phone cannot get those messages back from the
    /// servers, only from this phone or a backup file. Goes away with
    /// [`SecurityApi::dismiss_alert`].
    EarlierMessagesLost,
    /// The key of this key identity cannot be read from this phone's secure
    /// storage. The app first has the user check their backup, which works
    /// without the key ([`SecurityApi::check_mnemonic_backup`],
    /// [`SecurityApi::check_key_file`]). Only when it is good, they log out
    /// and log in again with it. Whoever has no backup stays logged in, as
    /// nobody could get in again, and exports the messages
    /// (`BackupApi::export_backup`).
    KeyUnreadable,
    /// A newer version of the app wrote something of this account that this
    /// version cannot read. The app asks the user to update it.
    UpdateNeeded,
    /// The user replaced the key of this key identity on this phone
    /// ([`SecurityApi::replace_key`]), and by now that is done, whether they
    /// waited for it or not. The app says that the old words and key files
    /// can be destroyed, and what is left to do: a new backup file in place
    /// of the old ones, and verifying again in person the contacts that
    /// matter. Goes away with [`SecurityApi::dismiss_alert`].
    KeyReplaced,
    /// This regular account still has neither a recovery key nor a recovery
    /// password ([`RecoveryState::Missing`]), three days after this phone
    /// first held its encryption identity without one: the user put it off.
    /// The app says what happens when the phone is lost, and leads to
    /// [`SecurityApi::set_recovery`].
    ///
    /// The least urgent one. It is there only while the account is logged in
    /// (`SessionPhase::SignedIn`) and this phone holds the encryption identity
    /// ([`EncryptionState::Ready`]), as setting up recovery needs its keys. The
    /// three days are counted on this phone and are in no backup; they start
    /// again on a new phone, and after an account had one and lost it. Goes
    /// away once the account has one, and for 30 days with
    /// [`SecurityApi::dismiss_alert`].
    ///
    /// It comes at once when [`SecurityApi::reset_identity`] was interrupted.
    /// Only then is it there together with [`EncryptionState::SettingUp`]:
    /// what the user had before may still open the old keys, so the app says
    /// that this is not finished.
    RecoveryMissing,
}

/// This account's own user link, for the QR code page and for copying.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnLink {
    /// The link; `None` while there is none, which is until
    /// [`EncryptionState::Ready`], and when this phone cannot read the key of
    /// a key identity ([`SecurityAlert::KeyUnreadable`],
    /// [`SecurityAlert::UpdateNeeded`]).
    pub link: Option<String>,
    /// Whether the app may show the link as a QR code. Others verify this
    /// account in person by scanning it, so it must not be shown while the
    /// key or the identity in it may be somebody else's too: the app then
    /// shows the alert or [`KeyReplacement::UnderWay`] in its place, and
    /// without either, that the code is being renewed, which the core
    /// library does on its own. A page that shows the code takes it away at
    /// once when this turns `false`. Copying the link stays possible, as an
    /// opened link verifies nothing.
    pub show_qr_code: bool,
}

/// Whether a password that the user chooses will do, for a backup file or
/// a key file as for a recovery password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewPasswordCheck {
    /// It will do.
    Fine,
    /// It has fewer than 12 characters.
    TooShort,
    /// It has digits only, or one or two different characters: whoever has
    /// the file, or the server, would guess it.
    TooSimple,
}

/// Whose key a backup of a key identity holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyBackupCheck {
    /// The key this account uses now: the backup is good.
    Current,
    /// The new key that is about to take its place
    /// ([`KeyReplacement::Prepared`], [`KeyReplacement::UnderWay`]): this
    /// backup is good as well, and the user keeps both until the new key is
    /// in place.
    Next,
    /// A key that this account has replaced: the backup opens nothing any
    /// more. The app says to make a new one and to destroy this one.
    Earlier,
    /// Another key identity's.
    Other,
}

/// A device that is logged in to this account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountDevice {
    /// Opaque, stable identifier, for [`SecurityApi::remove_device`].
    pub device_id: String,
    /// The name it gave itself when it logged in, such as the phone's
    /// model. Whoever logged in chose it, so it proves nothing.
    pub name: Option<String>,
    /// This phone.
    pub this_phone: bool,
    /// It is the new phone that is taking the account over right now.
    pub taking_over: bool,
    /// The account's encryption identity has signed it, so it can read the
    /// encrypted messages. One that is not signed is a new phone that the
    /// user has not verified yet, or somebody else's.
    pub verified: bool,
    /// When the server last heard from it, milliseconds since the Unix
    /// epoch.
    pub last_seen_at_ms: Option<i64>,
}

/// Another phone of this account asks to be verified with this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationRequest {
    /// Opaque, for [`SecurityApi::accept_verification`].
    pub request_id: String,
    /// The phone that asks, as in [`AccountDevice::device_id`].
    pub device_id: String,
    /// Its name, as in [`AccountDevice::name`].
    pub device_name: Option<String>,
}

/// Where verifying two phones of this account stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerificationState {
    /// The other phone has not accepted yet.
    Waiting,
    /// Both phones show these seven emoji, in this order. The user compares
    /// them and answers with [`DeviceVerification::confirm`], on both and
    /// within about a minute.
    Compare {
        /// The emoji.
        emoji: Vec<VerificationEmoji>,
    },
    /// The user confirmed here, and the other phone has not yet, or the keys
    /// are on their way. The app keeps the page open on both phones until
    /// this changes.
    WaitingForOther,
    /// Done: the new phone has the encryption identity from the old one.
    /// It can restore the messages on the server now, with
    /// `BackupApi::restore_from_server` and no recovery key.
    Done,
    /// Ended without a result: the two phones do not have the same, one of
    /// them cancelled or declined, or it took too long.
    Ended {
        /// The user said on one of the phones that the emoji differ, or the
        /// keys that came are not those that the emoji stand for. The app
        /// warns: somebody may be in between.
        differed: bool,
    },
}

/// One of the emoji that two phones compare (Matrix, "SAS method: emoji").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationEmoji {
    /// The emoji itself.
    pub symbol: String,
    /// Its number in the table of the Matrix specification, 0 to 63, by
    /// which the app shows its name in the user's language: phones draw the
    /// same emoji differently.
    pub number: u32,
}

/// Whose identity the app asks about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContactRef {
    /// An account that the app shows by its ID, or that comes from a link
    /// or QR code (`LinkTarget::User`).
    User {
        /// The account.
        user_id: String,
    },
    /// An entry of a community's member list, which shows no account ID, as
    /// in `ChatTarget::Member`.
    Member {
        /// The community.
        community_id: String,
        /// The `handle` of the entry.
        member_id: String,
    },
    /// The peer of a private chat, whether the chat shows its account ID or
    /// not. With `ChatAlert::PeerChoiceNeeded` it has none, and the calls
    /// fail with `USIR_CHAT_IDENTITY_UNCONFIRMED`: the user chooses the peer
    /// first (`Conversation::choose_peer`).
    Chat {
        /// The chat.
        chat_id: String,
    },
}

/// What kind of account a contact has, which says who vouches for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    /// A regular account: its server vouches for it.
    Regular,
    /// A key identity: its key vouches for it, once
    /// [`ContactIdentityState::Fine`] says that the check passed. Never show
    /// an account as checked because of its kind.
    KeyIdentity,
    /// An account of another kind of server, or one whose ID only looks like
    /// one of ours: only its server vouches for it.
    Other,
}

/// What this phone knows of the identity of a contact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactIdentity {
    /// The account; `None` where the app does not show it, as with
    /// [`ContactRef::Member`].
    pub user_id: Option<String>,
    /// What kind of account it is.
    pub kind: AccountKind,
    /// What the check found, and so whether anything goes to it.
    pub state: ContactIdentityState,
    /// The user verified this identity in person, on this phone or on the
    /// one it was moved from. Together with
    /// [`ContactIdentityState::Unproven`] the app shows both: verified in
    /// person, and not proven otherwise.
    pub verified_in_person: bool,
    /// The link that the app passed along is not the one of this account with
    /// the identity that the servers show: it names another identity or
    /// another account, or is no link to an account at all. The app warns,
    /// whatever `state` is: the link is old, or it or the server is not
    /// honest. Asking the contact for a new link, or meeting in person,
    /// settles it. Always `false` from [`SecurityApi::confirm_contact`],
    /// which gets no link.
    pub link_mismatch: bool,
    /// The user scanned the code on the contact's phone, and it is of another
    /// identity than the one that the servers show. The app warns, whatever
    /// `state` is: a server, or somebody else, may be posing as the contact,
    /// or it was an old code. This goes along with a backup, and stays until
    /// a scan fits, the user confirms the contact all the same, or the
    /// servers show what the user scanned. Never together with
    /// `verified_in_person`.
    pub not_as_scanned: bool,
    /// What the user was shown, opaque, for
    /// [`SecurityApi::confirm_contact`]; `None` when there is nothing to
    /// confirm.
    pub shown: Option<String>,
    /// A fixed identifier of what the check found, such as `forked`, for
    /// support only; the app has one text for each `state`.
    pub detail: Option<String>,
}

/// What the check of a contact's identity found. Private messages and
/// invitations to encrypted communities go through only with [`Self::Fine`],
/// and with [`Self::Unproven`] once the user verified the contact in person
/// ([`ContactIdentity::verified_in_person`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactIdentityState {
    /// Nothing speaks against it.
    Fine,
    /// The contact's app has not set up encryption yet, so nothing could be
    /// encrypted to it. There is nothing to confirm; it does so when the
    /// contact logs in.
    NotSetUp,
    /// Another identity than the one this phone knows, or than the user
    /// scanned. The app says what changed and advises to ask the contact in
    /// person or by phone, not in this chat, where the answer comes from
    /// whoever has the new identity. It calls
    /// [`SecurityApi::confirm_contact`] when the user goes ahead.
    Changed {
        /// What changed.
        change: IdentityChange,
        /// The user had verified the identity from before in person. The
        /// app then suggests to meet again and scan the new code rather
        /// than only to confirm.
        was_verified_in_person: bool,
    },
    /// This phone was restored from the server only and does not know who
    /// the contact was before. The user confirms with
    /// [`SecurityApi::confirm_contact`] that this is them.
    Unconfirmed,
    /// The contact is making a new identity, and what its server shows does
    /// not fit together yet, which usually takes seconds. The app says so and
    /// asks again a minute later; there is nothing to confirm. What still
    /// does not fit a minute after this phone first saw it is a
    /// [`Self::Warning`], also when the app was closed in between.
    Updating,
    /// A key identity whose app has not published yet that the identity is
    /// its own, so only the servers vouch for it: the contact's, and this
    /// account's own, which the phone asks. There is nothing to confirm: its
    /// app publishes that when it is online, or the user verifies the
    /// contact in person.
    Unproven,
    /// The identity fails its check: somebody may be posing as the contact.
    /// There is nothing to confirm; only verifying in person ends it, where
    /// `reason` does not ask for something else first.
    Warning {
        /// Why, where the app has something of its own to say about it.
        reason: WarningReason,
    },
}

/// Why the check of a contact's identity ends in a warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningReason {
    /// What the servers show is in a format that this version of the app
    /// does not know. The contact may use a newer version, or somebody
    /// tampered with it: the app says both and asks the user to update it.
    /// Before that, verifying in person fails as well: with
    /// `USIR_LINK_NEWER_VERSION` when the account uses the identity in the
    /// code, so that nothing else is wrong with it, and otherwise with the
    /// mismatch. When there is no newer version, it is as with
    /// [`Self::NotRight`].
    UpdateNeeded,
    /// One of the keys that this key identity had replaced itself with two
    /// different ones, so it has leaked. The app adds that the identity this
    /// phone knew before may not be the contact's either.
    KeyLeaked,
    /// Anything else: what the servers show of the identity is missing, is
    /// not signed as it should be, or is an earlier one. Verifying in person
    /// ends it once the contact's app has published it again, which it does
    /// when it is online: the app asks for the contact's phone to be online
    /// while the user scans the code.
    NotRight,
}

/// What changed about a contact's identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityChange {
    /// The contact has another encryption identity. They made a new one, for
    /// example after losing a phone without a backup; or, unless it is a key
    /// identity ([`AccountKind::KeyIdentity`]), a server put one of its own
    /// there: the contact's, or this account's own, which the phone asks.
    /// The two look the same, and the app says both, without naming one of
    /// the servers.
    Reset,
    /// A key identity has another key, and the one before says so: the
    /// contact replaced it, or somebody did who got hold of the old one. The
    /// app says both.
    KeyReplaced,
    /// A key identity that this phone knows from another account, such as
    /// one on the server it moved away from.
    OtherAccount {
        /// This phone could check that other account again just now. When it
        /// could not, the app adds that the contact may have replaced the
        /// key there, which would not show here.
        rechecked: bool,
    },
    /// Nothing: this phone knows the identity, or sees it for the first time.
    /// But it is not the one that the user scanned
    /// ([`ContactIdentity::not_as_scanned`]), which says it all.
    NotAsScanned,
}

/// The new key of a key identity while the user makes a backup of it: for a
/// new account (`AuthApi::create_key_identity`) or in place of the present
/// key ([`SecurityApi::prepare_key_replacement`]). The user backs it up as
/// 12 words or as a key file, and one of the two has to be checked before
/// anything goes on: without a backup, a lost phone means a lost account,
/// and nobody can bring it back.
///
/// The page for the backup says that whoever gets hold of it is the user:
/// they can take the account over, and replacing the key later does not
/// bring it back then; and they can register the same identity on another
/// server, where contacts who have not seen a newer key cannot tell.
///
/// The key stays on this phone until it is used or dropped, so the app can
/// be closed in between and get this object again.
#[frb(opaque)]
pub struct NewKey {
    /// Of whichever key waits where this one does.
    backup: KeyBackup,
    key: IdentityPublicKey,
    user_id: UserId,
    registered: bool,
}

impl NewKey {
    /// `key`, which waits where `backup` says.
    pub(crate) fn of(key: &StoredKey, backup: &KeyBackup) -> Self {
        Self {
            backup: backup.clone(),
            key: key.public_key(),
            user_id: key.user_id().clone(),
            registered: !key.is_new(),
        }
    }

    /// The account the key is for. A new account gets this ID when it is
    /// registered.
    #[frb(sync)]
    pub fn user_id(&self) -> String {
        self.user_id.to_string()
    }

    /// The server of that account, for `AuthApi::server_info`. When the user
    /// comes back to a key that is not registered yet, the app shows the
    /// name and asks the server whether it wants an invite code.
    #[frb(sync)]
    pub fn server_name(&self) -> String {
        self.user_id.server_name().unwrap_or_default().to_owned()
    }

    /// Whether the server has the account already, as far as this phone
    /// knows (`AuthApi::unregistered_key_identity` says how that comes).
    /// Then there is a backup, nothing shows the words, and
    /// `AuthApi::register_key_identity` just logs in to it. As this phone
    /// may be the only one with the key, the app says before it drops it
    /// that without the backup the account is lost.
    #[frb(sync)]
    pub fn registered(&self) -> bool {
        self.registered
    }

    /// Whether a backup has been checked, by [`Self::answer_quiz`] or
    /// [`Self::check_key_file`]; kept like the key itself. Of one that is to
    /// replace the account's key, not after another login on this phone: the
    /// user may have thrown the backup away since. This and everything below
    /// fails with `USIR_CLIENT_NOT_FOUND` once the key does not wait any more.
    pub async fn backed_up(&self) -> Result<bool, UsirError> {
        self.backup.is_checked(&self.key).await
    }

    /// The 12 words in order, for the user to write down, on a page of their
    /// own ("Secrets on the screen" above). Fails with
    /// `USIR_CLIENT_NOT_FOUND` once a backup has been checked: nothing shows
    /// them as long as [`Self::backed_up`] says so.
    pub async fn words(&self) -> Result<Vec<String>, UsirError> {
        let mut words = self.backup.words(&self.key).await?;
        Ok(std::mem::take(&mut *words))
    }

    /// Which words the app asks for, to see that the user has them: three
    /// positions from 1 to 12, in ascending order. They stay the same until
    /// they are answered.
    pub async fn quiz(&self) -> Result<Vec<u32>, UsirError> {
        let places = self.backup.quiz(&self.key).await?;
        Ok(places.into_iter().map(|place| place as u32).collect())
    }

    /// The user's answer to [`Self::quiz`], the words in the order of the
    /// positions, however they are written (as in `AuthApi::check_mnemonic`).
    /// `true`: the backup is checked. `false`: at least one is wrong; the
    /// app shows the words again and then asks the next quiz, which has other
    /// positions. Fails with `USIR_CLIENT_INVALID_INPUT` when there are not
    /// as many words as positions.
    pub async fn answer_quiz(&self, words: Vec<String>) -> Result<bool, UsirError> {
        let words = Zeroizing::new(words);
        self.backup.answer_quiz(&self.key, &words).await
    }

    /// Writes a key file: the key and nothing else, encrypted with
    /// `password`, to the new file `path`, which the app then hands to
    /// wherever the user wants to keep it. The app does not put the account
    /// ID into the file's name. Takes about a second. Fails with
    /// `USIR_SECURITY_PASSWORD_WEAK`.
    pub async fn save_key_file(&self, path: String, password: String) -> Result<(), UsirError> {
        let password = Zeroizing::new(password);
        self.backup.save_file(&self.key, path.into(), &password).await
    }

    /// Reads a key file back, to see that the user has it and knows the
    /// password: `path` is the file from where the user put it, not the one
    /// the app wrote, and `password` is typed again. `true`: it holds this
    /// key, and the backup is checked. `false`: it holds another one. Fails
    /// like `BackupApi::open_backup` when it cannot be opened.
    pub async fn check_key_file(&self, path: String, password: String) -> Result<bool, UsirError> {
        let password = Zeroizing::new(password);
        self.backup.check_file(&self.key, path.into(), &password).await
    }
}

/// Two phones of this account verify each other, side by side: the old
/// phone gives the new one the encryption identity. From
/// [`SecurityApi::start_verification`] on the new phone and
/// [`SecurityApi::accept_verification`] on the old one. The app cancels it
/// ([`Self::cancel`]) when the user leaves the page. Dropping this object
/// cancels it too, but in Dart that happens only at some later time.
#[frb(opaque)]
pub struct DeviceVerification {
    core: Arc<Core>,
    verification: Verification,
}

impl DeviceVerification {
    /// Where it stands: the current state first, then every change. Ends
    /// after [`VerificationState::Done`] or [`VerificationState::Ended`]. The
    /// app listens from the start: the phones do not get to the end without.
    pub fn states(&self, sink: StreamSink<VerificationState>) -> Result<(), UsirError> {
        self.core.forward(self.verification.states(), sink);
        Ok(())
    }

    /// The user compared the emoji: `same` or not. Fails with
    /// `USIR_CLIENT_INVALID_INPUT` when there is nothing to compare
    /// ([`VerificationState::Compare`]).
    pub async fn confirm(&self, same: bool) -> Result<(), UsirError> {
        self.verification.confirm(same).await
    }

    /// Cancels it on both phones. Does nothing once it has ended.
    pub async fn cancel(&self) -> Result<(), UsirError> {
        self.verification.cancel().await
    }
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct SecurityApi {
    core: Arc<Core>,
}

impl SecurityApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// The state of this account's security: the current one first, then
    /// every change. It covers what the user has not finished, too, such as
    /// setting up recovery after signing up, so the app needs nothing else
    /// to take it up again after it was closed.
    pub fn security_state(&self, sink: StreamSink<SecurityState>) -> Result<(), UsirError> {
        let states = self.core.online.security().map(|now| security::security_state(&now));
        self.core.forward(changes_only(states.boxed()), sink);
        Ok(())
    }

    /// The user has read `alert`. [`SecurityAlert::OldKeyUsed`],
    /// [`SecurityAlert::EarlierMessagesLost`],
    /// [`SecurityAlert::IdentityRebuilt`] and [`SecurityAlert::KeyReplaced`]
    /// go away with it, and [`SecurityAlert::RecoveryMissing`] for 30 days; the
    /// others stay until what they are about is settled.
    pub async fn dismiss_alert(&self, alert: SecurityAlert) -> Result<(), UsirError> {
        let online = &self.core.online;
        match alert {
            SecurityAlert::OldKeyUsed => online.was_read(Concern::OldKeyUsed).await,
            SecurityAlert::IdentityRebuilt => online.was_read(Concern::IdentityRebuilt).await,
            SecurityAlert::EarlierMessagesLost => online.was_read(Concern::EarlierMessagesLost).await,
            SecurityAlert::KeyReplaced => online.was_read(Concern::KeyReplaced).await,
            SecurityAlert::RecoveryMissing => online.put_off_recovery().await,
            _ => Ok(()),
        }
    }

    /// This account's own user link: the current one first, then every
    /// change.
    pub fn own_link(&self, sink: StreamSink<OwnLink>) -> Result<(), UsirError> {
        let links = self.core.online.security().map(security::own_link);
        self.core.forward(changes_only(links.boxed()), sink);
        Ok(())
    }

    /// Whether `password` will do as a new one, for the hint next to the
    /// field. Reading an existing file never asks this.
    #[frb(sync)]
    pub fn check_new_password(&self, password: String) -> NewPasswordCheck {
        match Password::new(&Zeroizing::new(password)).weakness() {
            None => NewPasswordCheck::Fine,
            Some(Weakness::TooShort) => NewPasswordCheck::TooShort,
            Some(Weakness::TooSimple) => NewPasswordCheck::TooSimple,
        }
    }

    /// A new random password that is easy to type, for "generate one for me"
    /// next to the field. The app shows it, and the user has to keep it
    /// ("Secrets on the screen" above).
    #[frb(sync)]
    pub fn generate_password(&self) -> String {
        Password::generate(&OsRng).text().to_owned()
    }

    /// A new random recovery key, in groups of four characters. It does
    /// nothing yet: the app shows it, the user keeps it ("Secrets on the
    /// screen" above), and then it goes into [`Self::set_recovery`].
    #[frb(sync)]
    pub fn generate_recovery_key(&self) -> String {
        usir_matrix::generate_recovery_key().to_string()
    }

    /// Sets up what brings a regular account's keys back from the server, or
    /// replaces it: the one before opens nothing any more, and the user need
    /// not know it. `secret` is a recovery key from
    /// [`Self::generate_recovery_key`] or a password of the user's own; the
    /// core library tells them apart. Takes a few seconds.
    ///
    /// Fails with `USIR_SECURITY_PASSWORD_WEAK` for a password that
    /// [`Self::check_new_password`] does not find fine, with
    /// `USIR_SECURITY_RECOVERY_SECRET_REUSED` for one that may open what the
    /// account had before the last [`Self::reset_identity`], with
    /// `USIR_SECURITY_CROSS_SIGNING_NOT_HELD` on a phone that does not hold
    /// the encryption identity, and with `USIR_CLIENT_UNSUPPORTED` for a key
    /// identity, which has its own backup.
    pub async fn set_recovery(&self, secret: String) -> Result<(), UsirError> {
        let secret = Zeroizing::new(secret);
        self.core.online.set_recovery(&secret).await
    }

    /// Starts over with a new encryption identity when nothing brings the
    /// old one back ([`EncryptionState::NotHeld`]), or when somebody else
    /// may have it. The app explains it and asks first, as it cannot be
    /// undone: contacts see that this account has a new identity and have to
    /// confirm it, and those who verified it in person have to do so again.
    /// The messages on the server from before stay readable where this phone
    /// has a way to their keys: the old identity, or the key of a key identity.
    /// With a regular account whose old identity it does not hold
    /// ([`EncryptionState::NotHeld`]) they can no longer be read here.
    ///
    /// It does not help a key identity whose key somebody else may have:
    /// that key opens the new identity just as well. Replacing the key does
    /// ([`Self::prepare_key_replacement`]).
    ///
    /// A regular account gets a new recovery key or password with it,
    /// `secret` as in [`Self::set_recovery`]: one that it has had already
    /// could bring the old identity back. For a key identity, whose key opens
    /// the new one too, it is `None`.
    ///
    /// Gives the second verification that the user has to pass first
    /// ([`Reauth`]), after which the core library does the rest; `None` when
    /// it is done already, as with a key identity. Fails with
    /// `USIR_SECURITY_RECOVERY_SECRET_REUSED` when the account has had
    /// `secret` already, or the user has typed it on this phone and it did not
    /// bring the keys back (`BackupApi::restore_from_server`), with
    /// `USIR_SECURITY_PASSWORD_WEAK`, with `USIR_CLIENT_INVALID_INPUT` for a
    /// regular account without `secret` and for a key identity with one, and
    /// with `USIR_CLIENT_UNSUPPORTED` for a key identity whose key somebody
    /// else has ([`SecurityAlert::KeyLeaked`])
    /// or was replaced before. For a key identity whose account is suspended
    /// (`SessionReason::AccountSuspended`) it fails with `M_USER_SUSPENDED`:
    /// the server would not let it tell its contacts that the new identity is
    /// its own.
    ///
    /// Once the server has taken the new identity, this phone does the rest
    /// on its own, also after the network broke in between. When the app is
    /// closed before that, `secret` is lost, and the user sets up another one
    /// ([`SecurityAlert::RecoveryMissing`], which comes at once then).
    pub async fn reset_identity(&self, secret: Option<String>) -> Result<Option<Reauth>, UsirError> {
        let secret = secret.map(Zeroizing::new);
        let secret = secret.as_ref().map(|secret| secret.as_str());
        let reauth = self.core.online.reset_identity(&self.core.logins, secret).await?;
        Ok(reauth.map(Reauth::new))
    }

    /// The devices logged in to this account, this phone first, then the
    /// one the server heard from last.
    pub async fn devices(&self) -> Result<Vec<AccountDevice>, UsirError> {
        let devices = self.core.online.devices().await?;
        Ok(devices.into_iter().map(Into::into).collect())
    }

    /// Logs another device out. What is on it stays there: the messages, the
    /// keys to read them, and on the phone of a key identity the key, with
    /// which it can log in again. So when a phone was lost or taken away,
    /// the app goes on to [`Self::prepare_key_replacement`], or for a regular
    /// account to [`Self::reset_identity`] with a new recovery key or
    /// password.
    ///
    /// Gives the second verification that the user has to pass first, after
    /// which the core library does it; `None` when it is done already, as
    /// with a key identity, whose key signs for it: the app asks the user to
    /// confirm before it calls. Fails with `USIR_CLIENT_NOT_FOUND` for a
    /// device that is not logged in (any more), and with
    /// `USIR_CLIENT_INVALID_INPUT` for this phone, which `AuthApi` logs out.
    pub async fn remove_device(&self, device_id: String) -> Result<Option<Reauth>, UsirError> {
        let reauth = self.core.logins.remove_device(&DeviceId::new(device_id)).await?;
        Ok(reauth.map(Reauth::new))
    }

    /// Asks the other phone of this account to verify this one, which is new
    /// ([`EncryptionState::NotHeld`]). Fails with `USIR_CLIENT_NOT_FOUND`
    /// when no other phone of the account holds the encryption identity.
    pub async fn start_verification(&self) -> Result<DeviceVerification, UsirError> {
        let verification = Verification::ask(&self.core).await?;
        let core = Arc::clone(&self.core);
        Ok(DeviceVerification { core, verification })
    }

    /// The requests of other phones of this account that wait for an answer
    /// here: the whole list first and on every change. One that was
    /// answered, withdrawn or waited for ten minutes is gone.
    pub fn verification_requests(&self, sink: StreamSink<Vec<VerificationRequest>>) -> Result<(), UsirError> {
        self.core.forward(verification::requests(&self.core), sink);
        Ok(())
    }

    /// Accepts a request. The app first asks the user whether they are
    /// logging in on a new phone right now, and shows which one asks: it
    /// gets everything this phone can read. If they are not, somebody else
    /// has logged in to the account: the app declines the request, has the
    /// user remove that device ([`Self::remove_device`]) and check the ways
    /// to log in to the account. Fails with `USIR_CLIENT_NOT_FOUND` when the
    /// request is gone.
    pub async fn accept_verification(&self, request_id: String) -> Result<DeviceVerification, UsirError> {
        let verification = Verification::accept(&self.core, &request_id).await?;
        let core = Arc::clone(&self.core);
        Ok(DeviceVerification { core, verification })
    }

    /// Declines a request. Does nothing when it is gone.
    pub async fn decline_verification(&self, request_id: String) -> Result<(), UsirError> {
        self.core.online.decline_verification(&request_id).await
    }

    /// The identity of a contact, for its page and before the user confirms
    /// a change. Asks the servers, which tells them that this phone looks at
    /// the account, so the app calls it when the user opens the page, not
    /// for every entry of a list. `link` is the link or the content of the
    /// QR code that the user came from, if any: the account, the identity
    /// and, of a key identity, the current key in it are compared with what
    /// the servers show ([`ContactIdentity::link_mismatch`]).
    ///
    /// Asks no server about an account that is blocked, or whose message
    /// request the user has not answered: the contact's server could tell
    /// from the question that this phone is in use. It gives what this phone
    /// found the last time then; a request is checked before it shows.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` when there is no such account,
    /// chat or member, or when it asks no server and this phone never
    /// checked the account, and with `USIR_CLIENT_NETWORK` or another
    /// retryable error when a server does not answer, which says nothing
    /// about the contact.
    pub async fn contact_identity(
        &self,
        contact: ContactRef,
        link: Option<String>,
    ) -> Result<ContactIdentity, UsirError> {
        let online = &self.core.online;
        online.with(|modules| contacts::identity(modules, contact, link)).await
    }

    /// The user confirms that the identity they were shown is the contact's:
    /// `shown` is [`ContactIdentity::shown`] of what they saw. Messages and
    /// invitations go to it from now on, and it is what later changes are
    /// compared with. Gives the identity as it reads now, and asks no server.
    ///
    /// Fails with `USIR_SECURITY_CHECK_CHANGED` when this phone has found
    /// something else since, and with `USIR_SECURITY_NOT_CONFIRMABLE` when
    /// that is nothing the user can confirm: the app shows the identity
    /// anew. Fails with `USIR_CLIENT_NOT_FOUND` when the chat or member is
    /// gone, or when this phone never checked the account.
    ///
    /// Verifying in person is stronger, and the app offers it next to this:
    /// each scans the QR code on the other's phone
    /// (`UsirApp::open_link` with `LinkEntry::InPersonScan`).
    pub async fn confirm_contact(&self, contact: ContactRef, shown: String) -> Result<ContactIdentity, UsirError> {
        let online = &self.core.online;
        online.with(|modules| contacts::confirm(modules, contact, shown)).await
    }

    /// Whether these 12 words are the backup of this key identity, for the
    /// user to see that what they wrote down is right. Works with
    /// [`SecurityAlert::KeyUnreadable`] too, where this phone may have to ask
    /// the server which key is the present one: then it fails with
    /// `USIR_CLIENT_NETWORK` or another retryable error when that does not
    /// answer, and with `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` when nobody
    /// can say. Also fails with the `USIR_SECURITY_MNEMONIC_*` codes, and
    /// with `USIR_SECURITY_NO_KEY_IDENTITY` for a regular account.
    pub async fn check_mnemonic_backup(&self, mnemonic: String) -> Result<KeyBackupCheck, UsirError> {
        let mnemonic = Zeroizing::new(mnemonic);
        Ok(self.core.online.check_mnemonic(&mnemonic).await?.into())
    }

    /// Whether this file is a backup of this key identity: a key file, or a
    /// backup file that holds the key as well. Works with
    /// [`SecurityAlert::KeyUnreadable`] too, and fails then as
    /// [`Self::check_mnemonic_backup`] does. Also fails like
    /// `BackupApi::open_backup` when it cannot be opened, with
    /// `USIR_BACKUP_NO_KEY` when it holds no key, and with
    /// `USIR_SECURITY_NO_KEY_IDENTITY` for a regular account.
    pub async fn check_key_file(&self, path: String, password: String) -> Result<KeyBackupCheck, UsirError> {
        let password = Zeroizing::new(password);
        let found = self.core.online.check_key_file(path.into(), &password).await?;
        Ok(found.into())
    }

    /// Writes a key file of this key identity, as [`NewKey::save_key_file`]
    /// does for a new key: another backup, for example when the user no
    /// longer has the 12 words. Fails with `USIR_SECURITY_PASSWORD_WEAK`,
    /// with `USIR_SECURITY_KEY_IDENTITY_UNREADABLE`, and with
    /// `USIR_SECURITY_NO_KEY_IDENTITY` for a regular account.
    pub async fn save_key_file(&self, path: String, password: String) -> Result<(), UsirError> {
        let password = Zeroizing::new(password);
        self.core.online.save_key_file(path.into(), &password).await
    }

    /// Makes a new key for this key identity, to replace the present one
    /// when somebody else may have it. Nothing is sent yet: the user makes a
    /// backup of the new key ([`NewKey`]), and then
    /// [`Self::replace_key`] puts it in place.
    ///
    /// Before this, the app says what replacing the key does:
    ///
    /// - The old words and key files open nothing any more once it is done.
    ///   Until then the user keeps the old backup and the new one: while the
    ///   server has not answered, nobody can say which of the two logs in.
    /// - The account's other devices are logged out.
    /// - Contacts are asked to confirm, and those who verified the user in
    ///   person have to meet them again.
    /// - Backup files from before give back only messages from then on. The
    ///   user makes a new one afterwards and deletes the old ones.
    ///
    /// And what it cannot do:
    ///
    /// - It does not bring back an account that somebody else has already
    ///   taken over.
    /// - Whoever has the old key can still register the same identity on
    ///   another server, where contacts who have not seen the new key cannot
    ///   tell.
    /// - Whoever had the old words may have altered which identity this
    ///   phone knows a contact by. The user verifies the contacts that matter
    ///   in person.
    ///
    /// With [`SecurityAlert::UpdateNeeded`] the app advises to update first,
    /// as some earlier messages on the servers are lost otherwise
    /// ([`SecurityAlert::EarlierMessagesLost`]). The user can go on without.
    ///
    /// Fails with `USIR_SECURITY_KEY_IDENTITY_EXISTS` while a new key waits
    /// ([`Self::new_key`]), with `USIR_MATRIX_KEY_ROTATION_UNDER_WAY` while
    /// one is being put in place, with `USIR_SECURITY_NO_KEY_IDENTITY` for a
    /// regular account, and with `USIR_AUTH_KEY_CHAIN_FULL` when the key was
    /// replaced 64 times, after which only a new account helps.
    pub async fn prepare_key_replacement(&self, language: MnemonicLanguage) -> Result<NewKey, UsirError> {
        let online = &self.core.online;
        let key = online.prepare_key_replacement(language.into()).await?;
        Ok(NewKey::of(&key, online.new_key_backup()))
    }

    /// The new key that waits ([`KeyReplacement::Prepared`]), after the app
    /// was closed; `None` when none does.
    pub async fn new_key(&self) -> Result<Option<NewKey>, UsirError> {
        let online = &self.core.online;
        let waiting = online.new_key().await?;
        Ok(waiting.map(|key| NewKey::of(&key, online.new_key_backup())))
    }

    /// Drops the new key that waits; its backups are worthless then, which
    /// the app says. Does nothing when none waits. Fails with
    /// `USIR_MATRIX_KEY_ROTATION_UNDER_WAY` once [`Self::replace_key`] has
    /// told the server.
    pub async fn discard_new_key(&self) -> Result<(), UsirError> {
        self.core.online.discard_new_key().await
    }

    /// Puts the new key in place, or goes on with that at once after it
    /// stopped ([`KeyReplacement::UnderWay`]), for example for lack of a
    /// network. Returns at once with the task, whose `stage` is
    ///
    /// - `submit`: telling the server, which logs the other devices out;
    /// - `identity`: making and publishing the new encryption identity;
    /// - `messages`: fetching the keys of earlier messages from the server
    ///   and backing them up again.
    ///
    /// While nothing was sent, cancelling it leaves the new key as it was.
    /// After that there is no way back ([`KeyReplacement::UnderWay`]): this
    /// phone goes on by itself when the task is cancelled or fails, so the app
    /// lets the user leave the page instead. Once everything is done there is
    /// [`SecurityAlert::KeyReplaced`], also while they are still on that page.
    ///
    /// Fails with `USIR_SECURITY_BACKUP_UNCHECKED` before a backup was
    /// checked, and with `USIR_CLIENT_NOT_FOUND` when no new key waits. The
    /// task fails with `USIR_AUTH_KEY_ROTATION_CONFLICT` (`Conflict`) when
    /// somebody else has replaced the key before, and with
    /// `USIR_AUTH_KEY_SUPERSEDED` (`Unauthorized`) when they replaced the new
    /// one: the account is theirs, and as [`Self::prepare_key_replacement`]
    /// says, nothing brings it back. The app says so, and has the user export
    /// the messages (`BackupApi::export_backup`).
    pub async fn replace_key(&self) -> Result<TaskHandle, UsirError> {
        let replacing = self.core.online.replace_key().await?;
        let (task, _) = backup::run(&self.core, move |reporter| {
            async move {
                let stages = |stage| reporter.progress(security::progress(stage));
                tokio::select! {
                    biased;
                    () = reporter.cancelled() => Err(cancelled_error()),
                    replaced = replacing.run(&stages) => replaced,
                }
            }
            .boxed()
        });
        Ok(task)
    }
}
