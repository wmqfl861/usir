// SPDX-License-Identifier: AGPL-3.0-only

//! [`KeyBackup`]: the user makes a backup of a new key and shows that they
//! have it (WP4, C1 `NewKey`). Until then the key is not registered, nor does
//! it take the place of another: a lost phone would mean a lost account.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use usir_security::quiz::Quiz;
use usir_security::stored_key::StoredKey;
use usir_types::identity::IdentityPublicKey;
use usir_types::{Clock, Result, Rng, UsirError};
use zeroize::Zeroizing;

use crate::account::Account;
use crate::backup_files::{self, BackupFile};

#[cfg(test)]
mod tests;

/// Where a new key waits until it is used or dropped. There is one at a time.
#[async_trait]
pub trait NewKeyPlace: Send + Sync {
    /// The key that waits there, if there is one.
    async fn waiting(&self) -> Result<Option<StoredKey>>;

    /// The user has shown that they have a backup of `key`, which is kept like
    /// the key itself. Fails with `NotFound` when that does not wait there.
    async fn is_backed_up(&self, key: &StoredKey) -> Result<()>;
}

/// That of a new account.
#[async_trait]
impl NewKeyPlace for Account {
    async fn waiting(&self) -> Result<Option<StoredKey>> {
        self.waiting_key().await
    }

    async fn is_backed_up(&self, key: &StoredKey) -> Result<()> {
        self.key_is_backed_up(key.user_id()).await
    }
}

/// See the module documentation. A clone shares everything.
///
/// Every method names the key that it is about, and fails with `NotFound`
/// when that does not wait any more, and as [`NewKeyPlace::waiting`].
#[derive(Clone)]
pub struct KeyBackup {
    inner: Arc<Inner>,
}

struct Inner {
    place: Arc<dyn NewKeyPlace>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    /// The words that the user is asked for, until they answer.
    asked: Mutex<Option<(IdentityPublicKey, Quiz)>>,
}

impl KeyBackup {
    /// The backup of whichever key waits in `place`.
    pub fn new(place: Arc<dyn NewKeyPlace>, clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> Self {
        Self {
            inner: Arc::new(Inner {
                place,
                clock,
                rng,
                asked: Mutex::default(),
            }),
        }
    }

    fn asked(&self) -> MutexGuard<'_, Option<(IdentityPublicKey, Quiz)>> {
        self.inner.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn key(&self, key: &IdentityPublicKey) -> Result<StoredKey> {
        let waiting = self.inner.place.waiting().await?;
        let waiting = waiting.filter(|waiting| waiting.public_key() == *key);
        waiting.ok_or_else(|| UsirError::not_found("that key does not wait on this phone"))
    }

    /// Whether the user has shown that they have a backup.
    pub async fn is_checked(&self, key: &IdentityPublicKey) -> Result<bool> {
        Ok(self.key(key).await?.is_backed_up())
    }

    /// The 12 words. Fails with `NotFound` once there is a backup.
    pub async fn words(&self, key: &IdentityPublicKey) -> Result<Zeroizing<Vec<String>>> {
        let words = self.key(key).await?.words();
        words.ok_or_else(|| UsirError::not_found("the words are shown until there is a backup"))
    }

    /// Which words the user is asked for: their places, which count from 1,
    /// in ascending order. They stay the same until the user answers.
    pub async fn quiz(&self, key: &IdentityPublicKey) -> Result<Vec<usize>> {
        self.key(key).await?;
        let mut asked = self.asked();
        let quiz = match asked.take() {
            Some((of, quiz)) if of == *key => quiz,
            _ => Quiz::new(&*self.inner.rng),
        };
        let (_, quiz) = asked.insert((key.clone(), quiz));
        Ok(quiz.places().to_vec())
    }

    /// Whether `words` are those that [`Self::quiz`] asks for. If so, the
    /// user has a backup; if not, the next quiz asks for others. Fails with
    /// `InvalidInput` when they are not as many, or none was asked for.
    pub async fn answer_quiz(&self, key: &IdentityPublicKey, words: &[String]) -> Result<bool> {
        let waiting = self.key(key).await?;
        let is_right = {
            let mut asked = self.asked();
            let quiz = match &mut *asked {
                Some((of, quiz)) if of == key && quiz.places().len() == words.len() => quiz,
                _ => return Err(UsirError::invalid_input("not as many words as were asked for")),
            };
            let is_right = waiting.has_words(quiz.places(), words);
            *quiz = quiz.next(&*self.inner.rng);
            is_right
        };
        if is_right {
            self.inner.place.is_backed_up(&waiting).await?;
        }
        Ok(is_right)
    }

    /// Writes a key file to `path`, where no file is yet. Fails as
    /// [`backup_files::write_front`].
    pub async fn save_file(&self, key: &IdentityPublicKey, path: PathBuf, password: &str) -> Result<()> {
        let front = self.key(key).await?.key_file(self.inner.clock.now());
        backup_files::write_front(path, front, password, Arc::clone(&self.inner.rng)).await
    }

    /// Whether the file at `path` is a backup of the key. If so, the user has
    /// one. Fails as [`BackupFile::open`] and [`BackupFile::check`].
    pub async fn check_file(&self, key: &IdentityPublicKey, path: PathBuf, password: &str) -> Result<bool> {
        let waiting = self.key(key).await?;
        let file = BackupFile::open(path, password).await?;
        if !waiting.is_in(file.front()) {
            return Ok(false);
        }
        file.check(|_| Ok(())).await?;
        self.inner.place.is_backed_up(&waiting).await?;
        Ok(true)
    }
}
