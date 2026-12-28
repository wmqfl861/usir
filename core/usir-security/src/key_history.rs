// SPDX-License-Identifier: AGPL-3.0-only

//! Whose a key is that has replaced another one, on a phone that has nothing
//! but its 12 words. The words give the key, but the ID of the account comes
//! from the first key that it had. The server says which account the key lets
//! the user in to, and is not believed: every replacement was signed with the
//! key before it, and this looks for those signatures where only somebody
//! with the present key can have put them (contracts/formats/identity.md,
//! "自己的链从哪里读、怎么核对").
//!
//! So a server cannot have the phone take another account for its own, which
//! would then get what the user does and keeps here.

use usir_types::crypto::{KeyRotationChain, RecoverySecret};
use usir_types::error::codes as error_codes;
use usir_types::identity::codes as identity_codes;
use usir_types::{CryptoGateway, ErrorKind, MatrixGateway, Result, UserId, UsirError};

use crate::canonical_json::Value;
use crate::declaration::DeclarationError;
use crate::own::{Own, OwnKey};
use crate::own_chain::{self, IDENTITY_CHAIN_SECRET, OwnChain};
use crate::provider::{DECLARATION_FIELD, is_not_readable};
use crate::signing::PublicKey;
use crate::stored_key::{StoredKey, codes};

/// Where the replacements are looked for, in this order.
#[derive(Clone, Copy, Debug)]
enum Place {
    /// The secret for them.
    Secret,
    /// What a replacement writes down before the server hears of the new key,
    /// and deletes once the secret is there.
    Transition,
    /// The account's declaration in its profile.
    Profile,
}

/// What a place has.
enum Found {
    /// The replacements of the account, up to the key.
    Chain(OwnChain),
    /// Something that only a later version of the app can read.
    Newer,
    /// Nothing that counts.
    Nothing,
}

impl From<Result<OwnChain, DeclarationError>> for Found {
    fn from(read: Result<OwnChain, DeclarationError>) -> Self {
        match read {
            Ok(chain) => Self::Chain(chain),
            Err(DeclarationError::UnsupportedVersion) => Self::Newer,
            Err(_) => Self::Nothing,
        }
    }
}

/// The account whose replacements are looked for.
struct Search<'a> {
    account: &'a UserId,
    /// Its present key.
    key: PublicKey,
    /// What opens its secret storage.
    recovery: RecoverySecret,
    matrix: &'a dyn MatrixGateway,
    crypto: &'a dyn CryptoGateway,
}

impl StoredKey {
    /// This key as the present one of `account`. It is known by its words
    /// ([`Self::from_mnemonic`]), and the server says that this is the
    /// account: it has logged in the device of `matrix` and `crypto` with it.
    /// Until this has answered, the key is not to be kept.
    ///
    /// Fails with `NotFound`
    /// [`KEY_HISTORY_MISSING`](codes::KEY_HISTORY_MISSING) when the server has
    /// shown nothing that says so, and with `Unsupported`
    /// `USIR_SECURITY_KEY_IDENTITY_NEWER` when only a later version of the app
    /// can read what it has. When the server did not answer about one of the
    /// places, it may well be there: fails with that error, and is to be tried
    /// again. Fails with `Unavailable` `M_UNKNOWN` when it cannot be that
    /// account: it is on another server than the user has chosen, or the key
    /// is from a file, which says whose it is.
    pub async fn of_account(
        self,
        account: &UserId,
        matrix: &dyn MatrixGateway,
        crypto: &dyn CryptoGateway,
    ) -> Result<Self> {
        if self.user_id() == account {
            return Ok(self);
        }
        // What the key signs names the server, and counts there.
        if self.is_rotated() || account.server_name() != Some(self.server_name()) {
            return Err(UsirError::new(
                ErrorKind::Unavailable,
                error_codes::M_UNKNOWN,
                "the server let the user in to an account that is not the one of the key",
            ));
        }
        let search = Search {
            account,
            key: self.0.own.chain.current_key(),
            recovery: self.0.recovery()?,
            matrix,
            crypto,
        };
        let mut unanswered = None;
        let mut is_newer = false;
        for place in [Place::Secret, Place::Transition, Place::Profile] {
            match search.look_in(place).await {
                Ok(Found::Chain(chain)) => {
                    let user_id = account.clone();
                    let own = Own { user_id, chain };
                    return Ok(Self(OwnKey { own, ..self.0 }));
                }
                Ok(Found::Newer) => is_newer = true,
                Ok(Found::Nothing) => {}
                Err(error) => unanswered = unanswered.or(Some(error)),
            }
        }
        Err(match (unanswered, is_newer) {
            (Some(error), _) => error,
            (None, true) => UsirError::new(
                ErrorKind::Unsupported,
                identity_codes::KEY_IDENTITY_NEWER,
                "a later version of the app wrote down which keys the account has replaced",
            ),
            (None, false) => UsirError::new(
                ErrorKind::NotFound,
                codes::KEY_HISTORY_MISSING,
                "the server shows nothing that says whose the key is",
            ),
        })
    }
}

impl Search<'_> {
    async fn look_in(&self, place: Place) -> Result<Found> {
        let (matrix, crypto) = (self.matrix, self.crypto);
        let (user, key) = (self.account.as_str(), &self.key);
        let found = match place {
            Place::Secret => crypto
                .secret(&self.recovery, IDENTITY_CHAIN_SECRET)
                .await
                .map(|secret| {
                    let secret = secret.as_ref().map(|secret| std::str::from_utf8(secret.expose()));
                    match secret {
                        Some(Ok(text)) => own_chain::read_identity_chain(text, user, key).into(),
                        _ => Found::Nothing,
                    }
                }),
            Place::Transition => crypto.key_rotation_chain(&self.recovery).await.map(|kept| match kept {
                KeyRotationChain::Chain(chain) => own_chain::verify_own_chain(&chain, user, key).into(),
                KeyRotationChain::Newer => Found::Newer,
                KeyRotationChain::Missing | KeyRotationChain::Malformed => Found::Nothing,
            }),
            Place::Profile => {
                let shown = matrix.profile_field(self.account, DECLARATION_FIELD).await?;
                let shown = shown.as_ref().and_then(Value::from_json);
                Ok(shown.map_or(Found::Nothing, |shown| {
                    own_chain::chain_of_declaration(&shown, user, key).into()
                }))
            }
        };
        match found {
            Err(error) if is_not_readable(&error) => Ok(Found::Nothing),
            found => found,
        }
    }
}
