// SPDX-License-Identifier: AGPL-3.0-only

//! What a sync brings is stored as a whole, or the sync fails and comes again.
//!
//! A phone that has too little space left for it does not ask for it
//! ([`Space`]): it goes to several stores, and could end up in some of them
//! only. The rest here is for when that was not enough.
//!
//! A phone without any space left cannot store what the SDK makes of the
//! to-device messages of a sync, most of them room keys. The server keeps
//! these messages until a sync goes on from a later token, so they come once
//! more. But an Olm message opens only once, and the SDK by itself would lose
//! it, and with a room key everything that is encrypted with it:
//!
//! - A message that the crypto store fails with while the SDK opens it counts
//!   as one that nobody can open, and the SDK goes on. If it can store the
//!   rest, the sync has succeeded. So once the store has failed in a sync, it
//!   does nothing any more for it ([`step`]).
//! - The SDK stores an Olm session that begins with a message before it stores
//!   what is in the message. If that fails, the session is there and does not
//!   open its first message a second time. So such a session waits for
//!   everything else ([`store`]).
//! - In memory a session has moved on with every message that it has opened,
//!   and stays like that. So the SDK has to read the sessions again when a
//!   sync has failed ([`forget_sessions`]), and that at once: the next message
//!   to the same phone would store the session as it is in memory. At another
//!   time it must not: a message that is just being encrypted for that phone
//!   has already changed the session, and it has yet to be stored.
//!
//! The SDK does more in the same task, before it asks for the sync and after
//! it has taken it in: it asks for the keys of other phones, and begins
//! sessions with them. All of that is stored at once ([`answer_comes`]). The
//! SDK reads some of it again right away, and the sync may still be given up.
//!
//! What can never be read would keep every sync from succeeding. So after a
//! few that failed for another reason than want of space, the next one goes
//! without all this, as the SDK does it by itself ([`NotOpened`]).
//!
//! The SDK stores the rooms after the messages, and how far the syncs have
//! come with them. From then on it does not ask for the same again, and
//! whatever it fails with takes all that the sync brought along. There is one
//! thing left that it stores: the names that it gives to rooms by their
//! members. It works those out anew when something changes, and nobody here
//! reads them, so it does no harm when they are not stored
//! ([`store_rooms`]).
//!
//! Before all that the sync may still be given up ([`crate::http::Waiting`]).
//! The SDK has all of the answer by the time it first goes to the crypto store
//! for it, and has changed nothing yet: it notes there whose devices have
//! changed, and that before it opens the first message.
//!
//! To be checked with every upgrade of the SDK, which the tests in
//! `tests/verifying/storing.rs` do: that the task which asks for a sync takes
//! it in itself, what the SDK stores first and last, and when it forgets the
//! sessions.

use std::cell::RefCell;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::mem;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use matrix_sdk_base::crypto::olm::Session;
use matrix_sdk_base::crypto::store::CryptoStoreError;
use matrix_sdk_base::crypto::store::types::Changes;
use matrix_sdk_base::crypto::{OlmError, OlmMachine};
use matrix_sdk_base::{StateChanges, StoreError};
use usir_types::archive::codes::STORAGE_FULL;
use usir_types::{ErrorKind, UsirError};

use crate::error::passes;
use crate::http::{Stage, Waiting};

/// How often in a row the crypto store may fail while the SDK opens what
/// comes, before the SDK leaves out what it cannot open.
const TRIES: u32 = 4;

/// How much space a sync may need. The log of each of the three databases that
/// it ends up in grows to 4 MB before the database takes it over, and the
/// databases grow themselves. The app's own big files leave twice as much.
const SPACE_FOR_A_SYNC: u64 = 32 * 1024 * 1024;

/// How long a sync that ran out of space counts.
const RAN_OUT_FOR: Duration = Duration::from_secs(10 * 60);

type Result<T> = std::result::Result<T, CryptoStoreError>;

/// How many bytes are left on the disk with the directory `dir`; `None` when
/// the system does not say.
pub(crate) fn space_left(dir: &Path) -> Option<u64> {
    let disk = rustix::fs::statvfs(dir).ok()?;
    Some(disk.f_bavail.saturating_mul(disk.f_frsize))
}

/// Whether there is space for a sync.
///
/// Some need more than [`SPACE_FOR_A_SYNC`], such as the first one of an
/// account in many communities. Such a one ends without space when everything
/// was fetched, and would do so again and again. So after it there have to be
/// that many bytes more than it left behind, or some time passes: something
/// else may have taken the space and given it back.
#[derive(Default)]
pub(crate) struct Space {
    /// What the last sync left behind when it ran out of space, and when that
    /// was.
    ran_out: Option<(u64, Duration)>,
}

impl Space {
    /// Fails with [`STORAGE_FULL`] when `left` at the time `now` is too little
    /// for a sync.
    pub(crate) fn suffices(&self, left: Option<u64>, now: Duration) -> usir_types::Result<()> {
        let before = self.ran_out.filter(|(_, then)| now < *then + RAN_OUT_FOR);
        let needed = before.map_or(0, |(left, _)| left).saturating_add(SPACE_FOR_A_SYNC);
        match left {
            Some(left) if left < needed => Err(UsirError::new(
                ErrorKind::Conflict,
                STORAGE_FULL,
                "sync: too little space left",
            )),
            // Whoever cannot tell hears it from the stores.
            _ => Ok(()),
        }
    }

    /// A sync has ended at the time `now`, with this error if it failed, and
    /// has left this much space behind.
    pub(crate) fn synced(&mut self, error: Option<&UsirError>, left: Option<u64>, now: Duration) {
        match error {
            None => self.ran_out = None,
            Some(error) if error.code == STORAGE_FULL => self.ran_out = left.map(|left| (left, now)),
            Some(_) => {}
        }
    }
}

/// The answers in a row that the SDK has not taken in because the crypto store
/// failed. They come again.
#[derive(Default)]
pub(crate) struct NotOpened {
    /// How many, other than for want of space.
    times: u32,
    /// The Olm sessions in memory are still ahead of the stored ones.
    pub(crate) is_ahead: bool,
}

impl NotOpened {
    /// There is another one, with this error of the store.
    pub(crate) fn add(&mut self, error: &OlmError) {
        self.times += u32::from(!passes(error));
    }

    /// Whether the next sync had better fail as well than lose something.
    pub(crate) fn may_fail(&self) -> bool {
        self.times < TRIES
    }
}

/// How far a task is with what a sync brings.
enum Progress {
    /// It has not come yet, or all the messages are stored.
    Elsewhere,
    /// The SDK takes the messages in by itself.
    Alone,
    /// The SDK opens the messages. These sessions begin with some of them.
    Opening(Vec<Session>),
    /// The store has failed.
    Failed(Failure),
    /// The rooms are stored as well. The SDK does not ask for it again.
    Over,
}

/// What the store has failed with first. The SDK gets it for every call after
/// that too, and with the last one whoever asked for the sync.
#[derive(Clone, Debug)]
struct Failure(Arc<CryptoStoreError>);

impl Display for Failure {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Error for Failure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.0)
    }
}

impl From<Failure> for CryptoStoreError {
    fn from(failure: Failure) -> Self {
        Self::backend(failure)
    }
}

/// A sync that a task asks for.
struct Sync {
    progress: RefCell<Progress>,
    /// Whoever wants to give it up asks here.
    waiting: Arc<Waiting>,
}

tokio::task_local! {
    /// The one that this task asks for.
    static SYNC: Sync;

    /// This task only wants the SDK to forget its sessions.
    static FORGETTING: ();
}

/// Runs `sync`, in which the SDK asks for a sync and takes it in, and tells
/// `waiting` when it begins with that. `as_a_whole`: it had better fail than
/// lose a message.
pub(crate) async fn take_in<F: Future>(waiting: Arc<Waiting>, sync: F, as_a_whole: bool) -> F::Output {
    let begins = if as_a_whole {
        Progress::Elsewhere
    } else {
        Progress::Alone
    };
    let progress = RefCell::new(begins);
    SYNC.scope(Sync { progress, waiting }, sync).await
}

/// Does `change` when this task asks for a sync.
fn in_a_sync<T>(change: impl FnOnce(&mut Progress) -> T) -> Option<T> {
    SYNC.try_with(|sync| change(&mut sync.progress.borrow_mut())).ok()
}

/// The server answers a request of this task: the sync, or another one.
/// Returns whether the SDK comes here with what the answer brings, before it
/// changes anything.
pub(crate) fn answer_comes(is_sync: bool) -> bool {
    let is_opening = in_a_sync(|progress| {
        match progress {
            Progress::Elsewhere if is_sync => *progress = Progress::Opening(Vec::new()),
            // There was nothing new, and the SDK has gone on.
            Progress::Opening(sessions) if !is_sync && sessions.is_empty() => *progress = Progress::Elsewhere,
            _ => {}
        }
        matches!(progress, Progress::Opening(_))
    });
    is_opening.unwrap_or(false)
}

/// The SDK goes to the crypto store. After the answer to a sync that is the
/// first thing it does with it.
fn takes_in() {
    let _ = SYNC.try_with(|sync| {
        if matches!(*sync.progress.borrow(), Progress::Opening(_)) {
            sync.waiting.is_at(Stage::TakenIn);
        }
    });
}

/// Runs `call`, something that the SDK wants of the crypto store. After a
/// failure while it opens the messages of a sync, it fails like that one.
pub(crate) async fn step<T>(call: impl Future<Output = Result<T>>) -> Result<T> {
    takes_in();
    let before = in_a_sync(|progress| match progress {
        Progress::Failed(failure) => Some(failure.clone()),
        _ => None,
    });
    if let Some(failure) = before.flatten() {
        return Err(failure.into());
    }
    call.await.map_err(|e| {
        let is_opening = in_a_sync(|progress| matches!(progress, Progress::Opening(_)));
        if !is_opening.unwrap_or(false) {
            return e;
        }
        let failure = Failure(Arc::new(e));
        in_a_sync(|progress| *progress = Progress::Failed(failure.clone()));
        failure.into()
    })
}

/// Stores `changes` for the SDK with `save`, but not the sessions among them
/// while it opens the messages of a sync. They come with what it stores last.
pub(crate) async fn store<F>(mut changes: Changes, save: impl FnOnce(Changes) -> F) -> Result<()>
where
    F: Future<Output = Result<()>>,
{
    if FORGETTING.try_with(|()| ()).is_ok() {
        // As it is there already.
        return Ok(());
    }
    // How far the syncs have come.
    let is_last = changes.next_batch_token.is_some();
    in_a_sync(|progress| {
        if let Progress::Opening(waiting) = progress {
            waiting.append(&mut changes.sessions);
            if is_last {
                changes.sessions = mem::take(waiting);
            }
        }
    });
    step(save(changes)).await?;
    if is_last {
        in_a_sync(|progress| *progress = Progress::Elsewhere);
    }
    Ok(())
}

/// Stores `changes` for the SDK in the state store with `save`.
pub(crate) async fn store_rooms(
    changes: &StateChanges,
    save: impl Future<Output = std::result::Result<(), StoreError>>,
) -> std::result::Result<(), StoreError> {
    let saved = save.await;
    if in_a_sync(|progress| matches!(progress, Progress::Over)) == Some(true) {
        // The names of the rooms.
        return Ok(());
    }
    // How far the syncs have come.
    if saved.is_ok() && changes.sync_token.is_some() {
        in_a_sync(|progress| *progress = Progress::Over);
    }
    saved
}

/// Has the SDK read the Olm sessions from the store again.
///
/// It forgets them when it stores the device that it runs on, whose keys each
/// of them has a copy of. Nothing about that device changes here, so nothing
/// is stored: there may be no space for it, and another task may have changed
/// the device meanwhile.
pub(crate) async fn forget_sessions(machine: &OlmMachine) -> Result<()> {
    let own = machine.get_device(machine.user_id(), machine.device_id(), None).await?;
    // The SDK never deletes it.
    let own = own.ok_or(CryptoStoreError::AccountUnset)?;
    let storing = own.set_local_trust(own.local_trust_state());
    FORGETTING.scope((), storing).await
}

#[cfg(test)]
mod tests {
    use std::io;

    use matrix_sdk::ruma::{device_id, user_id};
    use matrix_sdk_base::crypto::olm::Account;
    use matrix_sdk_base::crypto::vodozemac::olm::{Account as Theirs, SessionConfig};
    use rusqlite::ffi::{Error as SqliteError, SQLITE_FULL};

    use super::*;

    /// What the SDK stores of a session that begins.
    fn begins() -> Changes {
        let ours = Account::with_device_id(user_id!("@alice:hs1.usir.test"), device_id!("PHONE"));
        let mut theirs = Theirs::new();
        theirs.generate_one_time_keys(1);
        let one_time_key = *theirs.one_time_keys().values().next().unwrap();
        let session = ours.create_outbound_session_helper(
            SessionConfig::default(),
            theirs.curve25519_key(),
            one_time_key,
            false,
            ours.device_keys(),
        );
        Changes {
            sessions: vec![session.unwrap()],
            ..Changes::default()
        }
    }

    /// Only a message that comes with a sync comes again. Whatever else the
    /// SDK does there, it does once: before the answer, after it when nothing
    /// is new, and after it has stored what was in the messages.
    #[test]
    fn only_sessions_that_begin_with_a_message_wait() {
        usir_testkit::block_on(async {
            let stored = RefCell::new(Vec::new());
            let store = async |changes| {
                let save = async |changes: Changes| {
                    stored.borrow_mut().push(changes.sessions.len());
                    Ok(())
                };
                store(changes, save).await.unwrap();
            };
            let ends = || Changes {
                next_batch_token: Some("s1".to_owned()),
                ..begins()
            };
            let sync = async {
                store(begins()).await;
                answer_comes(true);
                store(begins()).await;
                store(begins()).await;
                store(ends()).await;
                store(begins()).await;
            };
            take_in(Arc::default(), sync, true).await;
            assert_eq!(stored.take(), [1, 0, 0, 3, 1]);

            let sync = async {
                answer_comes(false);
                store(begins()).await;
                answer_comes(true);
                answer_comes(false);
                store(begins()).await;
            };
            take_in(Arc::default(), sync, true).await;
            assert_eq!(stored.take(), [1, 1]);
        });
    }

    /// Until the SDK comes here for its answer a sync may still be given up.
    /// When it is left to itself it does not say that it has come so far.
    #[test]
    fn who_is_left_alone_does_not_say_how_far_it_is() {
        usir_testkit::block_on(async {
            for as_a_whole in [true, false] {
                let says_so = take_in(Arc::default(), async { answer_comes(true) }, as_a_whole);
                assert_eq!(says_so.await, as_a_whole);
            }
            // Nobody asks for a sync here.
            assert!(!answer_comes(true));
        });
    }

    /// The SDK says nothing of a failure while it opens a message. What it
    /// stores last fails for the same reason then, and want of space is no
    /// reason to leave anything out, however long it lasts.
    #[test]
    fn the_last_one_fails_with_what_came_first() {
        usir_testkit::block_on(async {
            let full = || rusqlite::Error::SqliteFailure(SqliteError::new(SQLITE_FULL), None);
            let call = || step(async { Err::<(), _>(CryptoStoreError::backend(full())) });
            let sync = async {
                call().await.unwrap_err();
                answer_comes(true);
                call().await.unwrap_err();
                store(begins(), async |_| panic!("it is over")).await
            };
            let failure = OlmError::Store(take_in(Arc::default(), sync, true).await.unwrap_err());
            let mut before = NotOpened::default();
            for _ in 0..=TRIES {
                before.add(&failure);
            }
            assert!(before.may_fail());
        });
    }

    /// Once the SDK has noted how far the syncs have come, a failure would
    /// only lose what this one brought.
    #[test]
    fn nothing_fails_after_the_rooms_are_stored() {
        usir_testkit::block_on(async {
            let save = async |token: Option<&str>, is_full: bool| {
                let changes = StateChanges {
                    sync_token: token.map(str::to_owned),
                    ..StateChanges::default()
                };
                let full = || StoreError::backend(io::Error::from(io::ErrorKind::StorageFull));
                let saved = store_rooms(&changes, async { if is_full { Err(full()) } else { Ok(()) } });
                saved.await.is_ok()
            };
            for as_a_whole in [true, false] {
                let sync = async {
                    assert!(!save(None, true).await);
                    assert!(!save(Some("s1"), true).await);
                    assert!(save(None, false).await);
                    assert!(!save(Some("s1"), true).await);
                    assert!(save(Some("s1"), false).await);
                    assert!(save(None, true).await);
                };
                take_in(Arc::default(), sync, as_a_whole).await;
            }
            // Nobody asks for a sync here.
            assert!(save(Some("s1"), false).await);
            assert!(!save(None, true).await);
        });
    }
}
