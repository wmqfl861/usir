// SPDX-License-Identifier: AGPL-3.0-only

//! [`KeyBackup`]: the user makes a backup of the key that waits on this phone
//! and shows that they have it (WP4, C1 `NewKey`). Until then the key is not
//! registered: a lost phone would mean a lost account.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use usir_security::quiz::Quiz;
use usir_security::stored_key::StoredKey;
use usir_types::{Clock, Result, Rng, UserId, UsirError};
use zeroize::Zeroizing;

use crate::account::Account;
use crate::backup_files::{self, BackupFile};

#[cfg(test)]
mod tests;

/// See the module documentation. A clone shares everything.
///
/// Every method names the account that it is about, and fails with
/// `NotFound` when the key of that one does not wait
/// ([`Account::waiting_key`]).
#[derive(Clone)]
pub struct KeyBackup {
    inner: Arc<Inner>,
}

struct Inner {
    account: Account,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    /// The words that the user is asked for, until they answer.
    asked: Mutex<Option<(UserId, Quiz)>>,
}

impl KeyBackup {
    /// The backup of the key that waits in `account`. `clock` and `rng` are
    /// those that it was opened with.
    pub fn new(account: &Account, clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> Self {
        Self {
            inner: Arc::new(Inner {
                account: account.clone(),
                clock,
                rng,
                asked: Mutex::default(),
            }),
        }
    }

    fn asked(&self) -> MutexGuard<'_, Option<(UserId, Quiz)>> {
        self.inner.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn key(&self, user_id: &UserId) -> Result<StoredKey> {
        let waiting = self.inner.account.waiting_key().await?;
        let waiting = waiting.filter(|key| key.user_id() == user_id);
        waiting.ok_or_else(|| UsirError::not_found("that key does not wait on this phone"))
    }

    /// Whether the user has shown that they have a backup.
    pub async fn is_checked(&self, user_id: &UserId) -> Result<bool> {
        Ok(self.key(user_id).await?.is_backed_up())
    }

    /// The 12 words. Fails with `NotFound` once there is a backup.
    pub async fn words(&self, user_id: &UserId) -> Result<Zeroizing<Vec<String>>> {
        let words = self.key(user_id).await?.words();
        words.ok_or_else(|| UsirError::not_found("the words are shown until there is a backup"))
    }

    /// Which words the user is asked for: their places, which count from 1,
    /// in ascending order. They stay the same until the user answers.
    pub async fn quiz(&self, user_id: &UserId) -> Result<Vec<usize>> {
        self.key(user_id).await?;
        let mut asked = self.asked();
        let quiz = match asked.take() {
            Some((of, quiz)) if of == *user_id => quiz,
            _ => Quiz::new(&*self.inner.rng),
        };
        let (_, quiz) = asked.insert((user_id.clone(), quiz));
        Ok(quiz.places().to_vec())
    }

    /// Whether `words` are those that [`Self::quiz`] asks for. If so, the
    /// user has a backup; if not, the next quiz asks for others. Fails with
    /// `InvalidInput` when they are not as many, or none was asked for.
    pub async fn answer_quiz(&self, user_id: &UserId, words: &[String]) -> Result<bool> {
        let key = self.key(user_id).await?;
        let is_right = {
            let mut asked = self.asked();
            let quiz = match &mut *asked {
                Some((of, quiz)) if of == user_id && quiz.places().len() == words.len() => quiz,
                _ => return Err(UsirError::invalid_input("not as many words as were asked for")),
            };
            let is_right = key.has_words(quiz.places(), words);
            *quiz = quiz.next(&*self.inner.rng);
            is_right
        };
        if is_right {
            self.inner.account.key_is_backed_up(user_id).await?;
        }
        Ok(is_right)
    }

    /// Writes a key file to `path`, where no file is yet. Fails as
    /// [`backup_files::write_front`].
    pub async fn save_file(&self, user_id: &UserId, path: PathBuf, password: &str) -> Result<()> {
        let key = self.key(user_id).await?;
        let front = key.key_file(self.inner.clock.now());
        backup_files::write_front(path, front, password, Arc::clone(&self.inner.rng)).await
    }

    /// Whether the file at `path` is a backup of the key. If so, the user has
    /// one. Fails as [`BackupFile::open`] and [`BackupFile::check`].
    pub async fn check_file(&self, user_id: &UserId, path: PathBuf, password: &str) -> Result<bool> {
        let key = self.key(user_id).await?;
        let file = BackupFile::open(path, password).await?;
        if !key.is_in(file.front()) {
            return Ok(false);
        }
        file.check(|_| Ok(())).await?;
        self.inner.account.key_is_backed_up(user_id).await?;
        Ok(true)
    }
}
