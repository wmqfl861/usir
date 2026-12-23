// SPDX-License-Identifier: AGPL-3.0-only

//! [`AuthApi`]: Server information, the five ways to sign up and log in (third-party accounts with the web flow), logging out, deleting the account, the login protection passphrase, and the progress and completion of a takeover.
//!
//! Defined and implemented by WP3（密钥身份的部分由 WP4 提供）, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! # Key identities (WP4)
//!
//! A key identity is an account without an email address or a phone
//! number: a key that this phone makes is the account. Before the user
//! chooses it, the app says, and the user confirms, that
//!
//! - the server keeps nothing that could bring the account back;
//! - without the backup, a lost phone or a deleted app means that the
//!   account and its messages are lost;
//! - we cannot bring them back either.
//!
//! The page for the backup adds what [`NewKey`] says about whoever gets hold
//! of it.
//!
//! Signing up goes: [`AuthApi::create_key_identity`], the backup of the
//! [`NewKey`] it gives, and [`AuthApi::register_key_identity`], which fails
//! until that backup has been checked. When the app was closed in between,
//! [`AuthApi::unregistered_key_identity`] gives the same key again. On
//! another phone the user logs in with the backup:
//! [`AuthApi::log_in_with_mnemonic`], or `BackupApi::open_backup` and
//! `BackupFile::log_in` for a key file.
//!
//! Neither registering nor logging in gives a result: the app follows
//! `UsirApp::session_state`, and `SecurityApi::security_state` for the rest.
//!
//! Their error codes besides those of every module (`USIR_CLIENT_*`), those
//! in [`crate::api::security`], and the server's that pass through, such as
//! `USIR_AUTH_METHOD_DISABLED`, `USIR_AUTH_INVITE_CODE_REQUIRED` and
//! `USIR_AUTH_INVITE_CODE_INVALID`:
//!
//! - `USIR_AUTH_KEY_NOT_REGISTERED` (`NotFound`): the words are a mnemonic,
//!   and no account of this server has their key. The app asks the user to
//!   check the server and the words; it never offers to register them, as
//!   the 12 words of a wallet pass for a mnemonic too.
//! - `USIR_AUTH_KEY_SUPERSEDED` (`Unauthorized`): the account has replaced
//!   this key. The app asks for the newer words or key file. It adds that
//!   when the user never replaced it, somebody else did, who has taken the
//!   account over, and that nobody can bring it back.
//! - `USIR_SECURITY_CLOCK_WRONG` (`Conflict`): this phone's clock is more
//!   than ten minutes away from the server's, which would not take what the
//!   key signs. The app asks the user to have the phone set its time.
//! - `M_USER_DEACTIVATED` (`Forbidden`): the account was deleted. Its key
//!   can never register again.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::security::NewKey;
use crate::core::Core;

/// The second verification: before something that cannot be taken back, the
/// user shows once more that the account is theirs, in one of the ways they
/// log in with. The function that starts such an operation gives this
/// object, such as `SecurityApi::remove_device`; once the user is verified,
/// the core library goes on with that operation.
///
/// WP7 drafts its functions, and WP3 implements them.
#[frb(opaque)]
pub struct Reauth {
    #[allow(dead_code, reason = "used once WP3 implements it")]
    core: Arc<Core>,
}

/// The word list of the 12 words of a key identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MnemonicLanguage {
    /// English words.
    English,
    /// Simplified Chinese characters, one for each word.
    ChineseSimplified,
}

/// What a text that the user typed amounts to as the 12 words.
#[derive(Clone, PartialEq, Eq)]
pub struct MnemonicCheck {
    /// The words in order, as they were read: separated by any white space,
    /// Chinese ones also without. While the user is typing, the last one may
    /// be the beginning of a word.
    pub words: Vec<MnemonicWord>,
    /// Why the words cannot be used yet; `None` when they can.
    pub problem: Option<MnemonicProblem>,
}

/// A word of a [`MnemonicCheck`].
#[derive(Clone, PartialEq, Eq)]
pub struct MnemonicWord {
    /// The word as it was read, in lower case.
    pub text: String,
    /// Whether it is in the word list of the others. The app marks one that
    /// is not.
    pub known: bool,
}

/// Why a text is not the 12 words of a key identity, the first that
/// applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MnemonicProblem {
    /// There are not 12 of them.
    WordCount,
    /// A word is in neither list, or they come from both.
    UnknownWord,
    /// The words are all in the list, and they do not belong together: one
    /// of them is wrong, or their order is.
    Checksum,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct AuthApi {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}

impl AuthApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }
}

// Key identities (WP4).
impl AuthApi {
    fn no_key_identities_yet(&self) -> UsirError {
        let _ = &self.core;
        UsirError::unsupported("key identities are not implemented yet")
    }

    /// Reads `text` as 12 words, on every change of the field they are typed
    /// or pasted into. Asks no server: whether an account has them only
    /// logging in shows.
    #[frb(sync)]
    pub fn check_mnemonic(&self, text: String) -> Result<MnemonicCheck, UsirError> {
        let _ = text;
        Err(self.no_key_identities_yet())
    }

    /// The words of the lists that begin with `prefix`, to complete a word
    /// that is being typed: at most eight, in the order of the list, none
    /// for an empty `prefix`. Four letters are enough to tell the English
    /// words apart.
    #[frb(sync)]
    pub fn complete_mnemonic_word(&self, prefix: String) -> Result<Vec<String>, UsirError> {
        let _ = prefix;
        Err(self.no_key_identities_yet())
    }

    /// Makes a key identity on this phone for a new account on `server`: the
    /// name of the server that the user chose or typed, as `server_info`
    /// found it to be right. What the key signs is for the server of this
    /// name, so it must not be a name that only the server itself claims:
    /// that server could use the signature to log in on another one.
    ///
    /// Nothing is sent yet: the user first makes a backup of the key. Fails with
    /// `USIR_SECURITY_KEY_IDENTITY_EXISTS` while one waits
    /// ([`Self::unregistered_key_identity`]), and with
    /// `USIR_CLIENT_INVALID_INPUT` when `server` is not a server name in
    /// lower case or an account is logged in.
    pub async fn create_key_identity(&self, server: String, language: MnemonicLanguage) -> Result<NewKey, UsirError> {
        let _ = (server, language);
        Err(self.no_key_identities_yet())
    }

    /// The key identity that this phone made and has not registered, after
    /// the app was closed; `None` when there is none. The app asks on its
    /// first page whether the user wants to go on with it.
    ///
    /// Fails with `USIR_SECURITY_KEY_IDENTITY_UNREADABLE` when the phone's
    /// secure storage holds a key that cannot be read. Nobody can use that
    /// one any more, and the app offers to drop it
    /// ([`Self::discard_key_identity`]): whoever has a backup of it logs in
    /// with that.
    pub async fn unregistered_key_identity(&self) -> Result<Option<NewKey>, UsirError> {
        Err(self.no_key_identities_yet())
    }

    /// Drops the key identity that waits on this phone, or one that cannot
    /// be read. The app asks first: the words the user wrote down are
    /// worthless when the account was never registered. Does nothing when
    /// there is none. Fails with `USIR_SECURITY_KEY_IDENTITY_NEWER` for the
    /// key of a newer version of the app, and with
    /// `USIR_SECURITY_KEY_IDENTITY_IN_USE` (`Conflict`) for the one of the
    /// account that is logged in.
    pub async fn discard_key_identity(&self) -> Result<(), UsirError> {
        Err(self.no_key_identities_yet())
    }

    /// Registers the key identity that waits on this phone and logs in to
    /// it. `invite_code` for a server that asks for one (`server_info`).
    /// Takes seconds, as the core library first solves the server's puzzle
    /// against mass registration; `prepare_human_check` can do that ahead of
    /// time.
    ///
    /// Can be called again after an error: when the server had registered
    /// the account before its answer was lost, this logs in to it. Fails
    /// with `USIR_SECURITY_BACKUP_UNCHECKED` until a backup of the key has
    /// been checked ([`NewKey::backed_up`]), and with
    /// `USIR_SECURITY_NO_KEY_IDENTITY` when none waits.
    pub async fn register_key_identity(&self, invite_code: Option<String>) -> Result<(), UsirError> {
        let _ = invite_code;
        Err(self.no_key_identities_yet())
    }

    /// Logs in to a key identity on `server`, as with
    /// [`Self::create_key_identity`], with its 12 words, as the user typed
    /// them, in either language. This never registers an account. An account
    /// that is in use on another phone is taken over from it.
    ///
    /// Then the core library fetches the account's keys on its own
    /// (`SecurityApi::security_state`), and the app offers what brings back
    /// the messages: the old phone, a backup file, or
    /// `BackupApi::restore_from_server`.
    ///
    /// Fails with `USIR_SECURITY_MNEMONIC_WORD_COUNT`,
    /// `USIR_SECURITY_MNEMONIC_UNKNOWN_WORD` or
    /// `USIR_SECURITY_MNEMONIC_CHECKSUM` when the text is not 12 words, with
    /// `USIR_AUTH_KEY_NOT_REGISTERED` when the server has no such account,
    /// with `USIR_AUTH_KEY_SUPERSEDED` when the account has replaced this
    /// key, and with `USIR_SECURITY_KEY_IDENTITY_EXISTS` while a key identity
    /// that is not registered waits on this phone.
    pub async fn log_in_with_mnemonic(&self, server: String, mnemonic: String) -> Result<(), UsirError> {
        let _ = (server, mnemonic);
        Err(self.no_key_identities_yet())
    }
}
