// SPDX-License-Identifier: AGPL-3.0-only

//! Moving everything from the old phone to the new one, face to face
//! (docs/protocol/wp4-migration.md).
//!
//! The new phone shows a QR code and waits ([`NewPhone::receive`]), the old
//! one scans it and connects ([`OldPhone::send`]). Both sign who they are for
//! this very channel ([`hello`]), and for an account that is no key identity
//! the user types the digits of the old phone on the new one ([`digits`]).
//! Then the content of a backup goes across, which [`crate::backup`] writes
//! on one end and takes in on the other.
//!
//! Each gives a [`Migration`], for the page that shows it.

use std::fmt;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::channel::oneshot;
use futures::future::{BoxFuture, Either, FutureExt as _, Shared, select};
use futures::stream::{BoxStream, StreamExt as _};
use usir_types::error::codes as client_codes;
use usir_types::transport::codes as transport_codes;
use usir_types::{DeviceId, ErrorKind, Result, Timestamp, UsirError};
use zeroize::Zeroizing;

use crate::backup::import::Imported;

pub mod digits;
pub mod frame;
pub mod hello;
mod line;
mod new_phone;
mod old_phone;

pub use new_phone::NewPhone;
pub(crate) use new_phone::Recognized;
pub use old_phone::OldPhone;

use frame::{Frame, StopReason};
use hello::Role;
use line::{Ended, Line};

/// How long the other phone's hello may take.
const HELLO_LIMIT: Duration = Duration::from_secs(10);
/// How long the other phone's number for the digits may take after the hello:
/// it asks the server about this one in between.
const ANSWER_LIMIT: Duration = Duration::from_secs(60);
/// How long whoever stops waits for the other phone to hear it.
const STOP_LIMIT: Duration = Duration::from_secs(2);
/// Of how many files the new phone says that they are here already. Those
/// beyond come again.
const MAX_FILES_THERE: usize = 1_000_000;

/// Error codes of moving from phone to phone.
pub mod codes {
    /// The phone at the other end is not the account's new one: nothing was
    /// sent (`Conflict`).
    pub const OTHER_PHONE: &str = "USIR_BACKUP_MIGRATION_OTHER_PHONE";
    /// The two phones do not reach each other (`Network`).
    pub const NOT_NEARBY: &str = "USIR_BACKUP_MIGRATION_NOT_NEARBY";
    /// The phone at the other end is not the account's old one, or somebody
    /// used up three QR codes before it, or the user typed wrong digits three
    /// times: nothing was taken in (`Conflict`).
    pub const REFUSED: &str = "USIR_BACKUP_MIGRATION_REFUSED";
    /// It broke off: the connection is gone, or the other phone could not go
    /// on (`Network`). The next time takes only what is missing.
    pub const INTERRUPTED: &str = "USIR_BACKUP_MIGRATION_INTERRUPTED";
}

/// Everything else in the core library of a phone.
#[async_trait]
pub trait Rest: Send + Sync {
    /// Catches up with the server a last time, for ten seconds at most, and
    /// then stops whatever changes the archive or sends messages: the sync
    /// loop, the direct chats and everything that waits to be sent. The new
    /// phone goes on with it, and what works there must not go by a half of
    /// what comes. Fails only when it cannot stop. It may be given up at any
    /// point, when the migration ends meanwhile.
    async fn stop(&self) -> Result<()>;

    /// Starts all of it again, after [`Self::stop`], also when that failed or
    /// was given up.
    async fn go_on(&self);

    /// Completes when this phone cannot go on with the migration any more, and
    /// says why: its login is over, or the app is leaving. That ends the
    /// migration.
    async fn over(&self) -> UsirError;
}

/// Which part of the content is on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The identity and the keys.
    Keys,
    /// The messages and everything else in the archive.
    Messages,
    /// The pictures, voice messages and files of the messages, which are all
    /// there now.
    Files,
}

/// Where it stands.
#[derive(Clone, PartialEq, Eq)]
pub enum State {
    /// The new phone shows this QR code.
    ShowCode {
        /// What is in it, with a secret.
        link: Zeroizing<String>,
        /// This phone, for the user to compare with what the old one shows.
        device_id: DeviceId,
        /// When another one takes its place.
        expires: Timestamp,
    },
    /// The phones connect, and find out whether each is the right one.
    Connecting,
    /// The old phone shows these digits.
    ShowDigits {
        /// Six of them.
        digits: String,
    },
    /// The new phone asks for the digits ([`Migration::enter_digits`]).
    EnterDigits,
    /// The content is on its way.
    Transferring {
        /// The bytes that the new phone has taken in.
        done: u64,
        /// About how many there are, which nobody knows before the files.
        total: Option<u64>,
        /// Which part it is at.
        stage: Stage,
    },
    /// The new phone has everything.
    Done {
        /// What came over.
        imported: Imported,
    },
    /// It ended before.
    Failed {
        /// Why; of the kind `Cancelled` when the user stopped it on either
        /// phone.
        error: UsirError,
    },
}

impl State {
    /// The new phone has taken in `done` bytes. The messages begin after
    /// `messages_from` bytes and the files, about `about_bytes`, after
    /// `files_from`; both are `u64::MAX` as long as they have not begun.
    fn under_way(done: u64, messages_from: u64, files_from: u64, about_bytes: u64) -> Self {
        let (stage, total) = if done > files_from {
            let total = files_from.saturating_add(about_bytes).max(done);
            (Stage::Files, (about_bytes > 0).then_some(total))
        } else if done > messages_from {
            (Stage::Messages, None)
        } else {
            (Stage::Keys, None)
        };
        Self::Transferring { done, total, stage }
    }

    fn is_last(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Failed { .. })
    }
}

impl fmt::Debug for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShowCode { device_id, .. } => write!(f, "ShowCode({device_id:?})"),
            Self::Connecting => f.write_str("Connecting"),
            Self::ShowDigits { .. } => f.write_str("ShowDigits"),
            Self::EnterDigits => f.write_str("EnterDigits"),
            Self::Transferring { done, total, stage } => write!(f, "Transferring({done}, {total:?}, {stage:?})"),
            Self::Done { imported } => write!(f, "Done({imported:?})"),
            Self::Failed { error } => write!(f, "Failed({error:?})"),
        }
    }
}

/// A migration that is under way, on either phone. Dropping it stops it, like
/// [`Self::cancel`].
#[derive(Debug)]
pub struct Migration {
    page: Arc<Page>,
    /// While it is here, nobody has stopped it.
    going: Mutex<Option<oneshot::Sender<()>>>,
}

impl Migration {
    /// Runs one until its end, which it shows on the page. That shows `first`
    /// until then, or nothing. It ends as well when `rest` says so.
    fn start<F>(first: Option<State>, rest: Arc<dyn Rest>, run: impl FnOnce(Arc<Page>, Halt) -> F) -> Self
    where
        F: Future<Output = Result<Imported>> + Send + 'static,
    {
        let page = Arc::new(Page::new(first));
        let (going, stopped) = oneshot::channel();
        let running = run(page.clone(), Halt::new(stopped, rest));
        let its_page = page.clone();
        tokio::spawn(async move {
            its_page.show(match running.await {
                Ok(imported) => State::Done { imported },
                Err(error) => State::Failed { error },
            });
        });
        Self {
            page,
            going: Mutex::new(Some(going)),
        }
    }

    /// Where it stands: the present state first, then every change. On the new
    /// phone it begins with the QR code, as soon as there is one. Ends after
    /// [`State::Done`] or [`State::Failed`].
    pub fn states(&self) -> BoxStream<'static, State> {
        self.page.states()
    }

    /// The digits that the user typed on the new phone; anything between them
    /// is left out. `false`: they are wrong, and the user can try again. With
    /// the third wrong ones it ends.
    ///
    /// Fails with `InvalidInput` when they are not six, which is no try, or
    /// when none are asked for ([`State::EnterDigits`]).
    pub fn enter_digits(&self, typed: &str) -> Result<bool> {
        let typed = digits::typed(typed).ok_or_else(|| UsirError::invalid_input("not six digits"))?;
        self.page.answer(&typed)
    }

    /// Stops it on both phones. Does nothing once it has ended.
    pub fn cancel(&self) {
        lock(&self.going).take();
    }
}

/// Completes once this phone stops the migration: the user wants that, or the
/// phone cannot go on. Has what the other phone hears, and what this one shows.
#[derive(Clone)]
struct Halt(Shared<BoxFuture<'static, (StopReason, UsirError)>>);

impl Halt {
    /// The user stops it by dropping the other end of `stopped`.
    fn new(stopped: oneshot::Receiver<()>, rest: Arc<dyn Rest>) -> Self {
        let halt = async move {
            match select(stopped, rest.over()).await {
                Either::Left(_) => (StopReason::Cancelled, cancelled("the user stopped it")),
                Either::Right((error, _)) => (StopReason::Failed, error),
            }
        };
        Self(halt.boxed().shared())
    }

    /// What `work` gives, unless this phone stops before.
    async fn or<T>(&self, work: impl Future<Output = T>) -> Result<T, Ended> {
        match select(pin!(work), self.0.clone()).await {
            Either::Left((done, _)) => Ok(done),
            Either::Right(((tell, error), _)) => Err(Ended::Here { tell, error }),
        }
    }
}

/// How often the user can type the digits.
const TRIES: u32 = 3;

/// What a phone shows, and what the user types there.
#[derive(Debug)]
struct Page {
    shown: Mutex<Shown>,
    question: Mutex<Option<Question>>,
}

#[derive(Debug)]
struct Shown {
    /// `None` as long as there is nothing to show.
    state: Option<State>,
    subscribers: Vec<UnboundedSender<State>>,
}

/// The digits that the user is asked for.
struct Question {
    digits: String,
    tries: u32,
    right: oneshot::Sender<bool>,
}

impl fmt::Debug for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Question({} tries)", self.tries)
    }
}

impl Page {
    fn new(first: Option<State>) -> Self {
        Self {
            shown: Mutex::new(Shown {
                state: first,
                subscribers: Vec::new(),
            }),
            question: Mutex::default(),
        }
    }

    fn show(&self, state: State) {
        let mut shown = lock(&self.shown);
        shown
            .subscribers
            .retain(|subscriber| subscriber.unbounded_send(state.clone()).is_ok());
        if state.is_last() {
            shown.subscribers.clear();
        }
        shown.state = Some(state);
    }

    fn states(&self) -> BoxStream<'static, State> {
        let mut shown = lock(&self.shown);
        let (subscriber, states) = unbounded();
        if let Some(state) = &shown.state {
            let _ = subscriber.unbounded_send(state.clone());
        }
        if !shown.state.as_ref().is_some_and(State::is_last) {
            shown.subscribers.push(subscriber);
        }
        states.boxed()
    }

    /// Asks the user for `digits`. Completes with whether they came, or with
    /// `false` after the last try.
    fn ask(&self, digits: String) -> oneshot::Receiver<bool> {
        let (right, answer) = oneshot::channel();
        *lock(&self.question) = Some(Question {
            digits,
            tries: TRIES,
            right,
        });
        self.show(State::EnterDigits);
        answer
    }

    fn answer(&self, typed: &str) -> Result<bool> {
        let mut question = lock(&self.question);
        let Some(asked) = question.as_mut() else {
            return Err(UsirError::invalid_input("no digits are asked for"));
        };
        let right = asked.digits == typed;
        asked.tries -= 1;
        if (right || asked.tries == 0)
            && let Some(asked) = question.take()
        {
            let _ = asked.right.send(right);
        }
        Ok(right)
    }

    /// Nothing is asked for any more.
    fn stop_asking(&self) {
        lock(&self.question).take();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn cancelled(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Cancelled, client_codes::CANCELLED, why)
}

fn other_phone() -> UsirError {
    let why = "the phone at the other end is not the new phone of this account";
    UsirError::new(ErrorKind::Conflict, codes::OTHER_PHONE, why)
}

fn refused(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Conflict, codes::REFUSED, why)
}

/// What `error` of the connector is to the user.
fn not_nearby(error: UsirError) -> UsirError {
    if [transport_codes::UNREACHABLE, transport_codes::CONNECT_FAILED].contains(&error.code.as_str()) {
        return UsirError::new(ErrorKind::Network, codes::NOT_NEARBY, error.message);
    }
    error
}

/// Ends `line` for the reason `ended`, on the phone `here`, and gives what
/// that is to the user.
async fn end(line: Line, ended: Ended, here: Role) -> UsirError {
    let last = match &ended {
        Ended::Here { tell, .. } => Some(Frame::Stop(*tell)),
        Ended::Wrong(_) => Some(Frame::Stop(StopReason::Failed)),
        Ended::Stopped(_) | Ended::Lost => None,
    };
    line.finish(last, STOP_LIMIT).await;
    ended.into_error(here)
}

impl Ended {
    fn into_error(self, here: Role) -> UsirError {
        let interrupted = |why: String| UsirError::new(ErrorKind::Network, codes::INTERRUPTED, why);
        match self {
            Self::Here { error, .. } => error,
            Self::Stopped(StopReason::Cancelled) => cancelled("the user stopped it on the other phone"),
            Self::Stopped(StopReason::NotOwn) if here == Role::Old => other_phone(),
            Self::Stopped(StopReason::NotOwn) => refused("the old phone does not know this one"),
            Self::Stopped(StopReason::WrongDigits) => refused("wrong digits on the new phone"),
            Self::Stopped(StopReason::Failed) => interrupted("the other phone could not go on".to_owned()),
            Self::Lost => interrupted("the other phone is gone".to_owned()),
            Self::Wrong(what) => interrupted(format!("the other phone does not keep to the protocol: {what}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The old phone says about how many bytes the files have, and is wrong
    /// when some come in or go meanwhile. The bar never goes beyond its end.
    #[test]
    fn there_is_never_more_done_than_there_is() {
        let shown = |done, files_from, about_bytes| match State::under_way(done, 10, files_from, about_bytes) {
            State::Transferring { done, total, stage } => (done, total, stage),
            _ => unreachable!("it is under way"),
        };
        assert_eq!(shown(10, u64::MAX, 50), (10, None, Stage::Keys));
        assert_eq!(shown(11, u64::MAX, 50), (11, None, Stage::Messages));
        assert_eq!(shown(100, 100, 50), (100, None, Stage::Messages));
        assert_eq!(shown(101, 100, 50), (101, Some(150), Stage::Files));
        assert_eq!(shown(160, 100, 50), (160, Some(160), Stage::Files));
        // It did not know of any.
        assert_eq!(shown(160, 100, 0), (160, None, Stage::Files));
    }
}
