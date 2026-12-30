// SPDX-License-Identifier: AGPL-3.0-only

//! Which files are to come to this phone, in which order, and what became of
//! those that did not; and which ones are on their way to the server.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::{AbortHandle, AbortRegistration};
use serde_json::Value;
use tokio::sync::watch;
use usir_types::archive::ArchiveChange;
use usir_types::{ConversationId, ErrorKind, MessageId, Timestamp, UsirError};

use crate::codes::NOT_AS_SENT;
use crate::content::{RemoteFile, file_of, small_of};

/// How often a file is asked for until it counts as failed.
const TRIES: u32 = 5;

/// How long until the second time. After each further one it is twice as long.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest of these waits, also when the server asks for a longer one.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// How many files wait at most that only lists ask for. The user has scrolled
/// past the older ones long ago.
const FOR_LISTS_WAITING: usize = 60;

/// How long until a file is asked for again that did not come so many times,
/// the last time because of `error`. `None` when it counts as failed.
pub(crate) fn wait_after(failures: u32, error: &UsirError) -> Option<Duration> {
    if !error.is_retryable() || failures >= TRIES {
        return None;
    }
    let doubled = FIRST_WAIT.saturating_mul(1 << failures.saturating_sub(1));
    let asked = Duration::from_millis(error.retry_after_ms.unwrap_or_default());
    Some(doubled.max(asked).min(LONGEST_WAIT))
}

/// One of the two files of a message.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Which {
    pub(crate) conversation: ConversationId,
    pub(crate) message: MessageId,
    /// The small version of its image.
    pub(crate) is_small: bool,
}

impl Which {
    pub(crate) fn of(conversation: &ConversationId, message: &MessageId, is_small: bool) -> Self {
        Self {
            conversation: conversation.clone(),
            message: message.clone(),
            is_small,
        }
    }

    /// What its message, which says `content`, tells of it.
    pub(crate) fn said_in(&self, content: &Value) -> Option<RemoteFile> {
        if self.is_small {
            small_of(content)
        } else {
            file_of(content)
        }
    }
}

/// How the file of a message is that is not just here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// It is coming, or waits for its turn.
    Coming,
    /// It is here, and on its way to the server, or waits for its turn.
    Leaving,
    /// It did not come. The user can ask for it again.
    Failed(UsirError),
    /// No server has it any more.
    Gone,
}

impl State {
    /// Whether it is no use to ask for the file again: what is wrong lies in
    /// the file or in what the server says about it, and not on this phone.
    pub(crate) fn is_final(&self) -> bool {
        match self {
            Self::Coming | Self::Leaving => false,
            Self::Failed(error) => match error.kind {
                ErrorKind::Forbidden | ErrorKind::NotFound | ErrorKind::InvalidInput => true,
                _ => error.code == NOT_AS_SENT,
            },
            Self::Gone => true,
        }
    }
}

/// How much of a file has come, or has left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// How many bytes have so far.
    pub done: u64,
    /// How many there are, as far as anybody says so.
    pub total: Option<u64>,
    /// It is on its way to the server, and not from there.
    pub leaves: bool,
}

/// What keeps the files apart that come at the same time, and those that
/// leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lane {
    /// What the user looks at and waits for: images and voice messages.
    InSight,
    /// The other files. They can be large.
    Other,
}

impl Lane {
    pub(crate) const ALL: [Self; 2] = [Self::InSight, Self::Other];

    /// How many of them come at a time, and how many leave.
    pub(crate) fn at_once(self) -> usize {
        match self {
            Self::InSight => 4,
            Self::Other => 2,
        }
    }
}

/// Who asks for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asks {
    /// The user, who waits until it has come.
    User,
    /// A list with an image in it, for as long as that is on the screen.
    List,
}

/// The files of messages that are to come to this phone, and why others did
/// not. Whoever has the login keeps this: [`Media`](crate::Media) is made anew
/// several times within one, and each goes on with what the one before had
/// not brought. A clone is the same.
#[derive(Clone, Default)]
pub struct Expected(Arc<watch::Sender<Files>>);

impl Expected {
    /// Follows the files.
    pub(crate) fn follow(&self) -> watch::Receiver<Files> {
        self.0.subscribe()
    }

    /// Looks at them.
    pub(crate) fn now<T>(&self, look: impl FnOnce(&Files) -> T) -> T {
        look(&self.0.borrow())
    }

    /// Changes something, if `change` says that it did.
    pub(crate) fn change(&self, change: impl FnOnce(&mut Files) -> bool) {
        self.0.send_if_modified(change);
    }

    /// `which`, of `size` bytes, is on its way to the server for as long as
    /// somebody has the answer.
    pub(crate) fn leave(&self, which: Which, size: Option<u64>) -> Leaving {
        let progress = Arc::new(watch::Sender::new(Progress {
            done: 0,
            total: size,
            leaves: true,
        }));
        self.change(|files| {
            files.leaving.insert(which.clone(), progress.clone());
            files.note(&which);
            true
        });
        Leaving {
            expected: self.clone(),
            which,
            progress,
        }
    }

    /// Somebody has the files of a message go to the server for as long as
    /// they have the first answer. The second one stops that
    /// ([`Self::stop_upload`]).
    pub(crate) fn upload(&self, conversation: &ConversationId, message: &MessageId) -> (Uploading, AbortRegistration) {
        let (stop, stopped) = AbortHandle::new_pair();
        let uploading = Uploading {
            expected: self.clone(),
            message: (conversation.clone(), message.clone()),
        };
        self.change(|files| {
            files.uploads.insert(uploading.message.clone(), stop);
            false
        });
        (uploading, stopped)
    }

    /// Stops an upload of the files of a message, and waits until it has
    /// ended.
    pub(crate) async fn stop_upload(&self, conversation: &ConversationId, message: &MessageId) {
        let message = (conversation.clone(), message.clone());
        let has_ended = |files: &Files| {
            let upload = files.uploads.get(&message);
            upload.map(AbortHandle::abort).is_none()
        };
        let _ = self.follow().wait_for(has_ended).await;
    }
}

/// See [`Expected::upload`].
pub(crate) struct Uploading {
    expected: Expected,
    message: (ConversationId, MessageId),
}

impl Drop for Uploading {
    fn drop(&mut self) {
        self.expected
            .change(|files| files.uploads.remove(&self.message).is_some());
    }
}

/// See [`Expected::leave`].
pub(crate) struct Leaving {
    expected: Expected,
    which: Which,
    progress: Arc<watch::Sender<Progress>>,
}

impl Leaving {
    /// What says how much of the file has gone.
    pub(crate) fn progress(&self) -> Arc<watch::Sender<Progress>> {
        self.progress.clone()
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        self.expected.change(|files| {
            let on_its_way = files.leaving.get(&self.which);
            // Another attempt may have begun meanwhile.
            let is_this = on_its_way.is_some_and(|progress| Arc::ptr_eq(progress, &self.progress));
            if is_this {
                files.leaving.remove(&self.which);
                files.note(&self.which);
            }
            is_this
        });
    }
}

#[derive(Default)]
pub(crate) struct Files {
    coming: BTreeMap<Which, Coming>,
    leaving: BTreeMap<Which, Arc<watch::Sender<Progress>>>,
    /// What stops the uploads that are going on, by the message.
    uploads: BTreeMap<(ConversationId, MessageId), AbortHandle>,
    missing: BTreeMap<Which, Missing>,
    /// How many have been asked for so far.
    asked: u64,
    /// How often the state of one has changed so far.
    changes: u64,
    /// Which of these changes the last one of each was.
    changed: BTreeMap<Which, u64>,
}

/// A file that did not come.
struct Missing {
    /// What its message told of it. The same message can come again and tell
    /// of another place: whether it is there nobody knows yet.
    said: Option<RemoteFile>,
    /// Neither [`State::Coming`] nor [`State::Leaving`].
    state: State,
}

struct Coming {
    lane: Lane,
    for_whom: Asks,
    /// Which one it is of all that were asked for so far.
    number: u64,
    /// The more, the later it was asked for.
    turn: u64,
    /// How often it did not come.
    failures: u32,
    /// Not before this.
    from: Option<Timestamp>,
    /// Stops what brings it right now.
    at_work: Option<AbortHandle>,
    progress: Arc<watch::Sender<Progress>>,
}

/// A file to bring now.
pub(crate) struct Job {
    pub(crate) which: Which,
    number: u64,
    pub(crate) stopped: AbortRegistration,
    pub(crate) progress: Arc<watch::Sender<Progress>>,
}

/// What became of a [`Job`].
pub(crate) enum Outcome {
    /// It is here, or nobody wants it any more.
    Done,
    /// No server has it.
    Gone,
    Failed(UsirError),
}

impl Files {
    /// Nothing is at work yet: what was, ended in the middle.
    pub(crate) fn begin(&mut self) {
        for coming in self.coming.values_mut() {
            coming.at_work = None;
        }
    }

    /// The network has gone or is back. What was on its way does not come any
    /// more, and everything has all of its tries before it.
    pub(crate) fn begin_anew(&mut self) {
        for coming in self.coming.values_mut() {
            if let Some(at_work) = coming.at_work.take() {
                at_work.abort();
            }
            coming.progress.send_replace(Progress::default());
            (coming.failures, coming.from) = (0, None);
        }
    }

    pub(crate) fn is_coming(&self, which: &Which) -> bool {
        self.coming.contains_key(which)
    }

    /// The files that are coming of the messages that `change` is about.
    pub(crate) fn concerned(&self, change: &ArchiveChange) -> Vec<Which> {
        let is_concerned = |which: &&Which| match change {
            ArchiveChange::MessageUpdated { conversation, id } | ArchiveChange::MessageDeleted { conversation, id } => {
                which.conversation == *conversation && which.message == *id
            }
            ArchiveChange::ConversationDeleted { id } => which.conversation == *id,
            _ => false,
        };
        self.coming.keys().filter(is_concerned).cloned().collect()
    }

    /// How `which` is, whose message says `content`, unless nobody has asked
    /// for it where it is now, or it is where it is to be.
    pub(crate) fn state(&self, which: &Which, content: &Value) -> Option<State> {
        if self.is_coming(which) {
            Some(State::Coming)
        } else if self.leaving.contains_key(which) {
            Some(State::Leaving)
        } else {
            let missing = self.missing.get(which)?;
            (missing.said == which.said_in(content)).then(|| missing.state.clone())
        }
    }

    /// How often [`Self::state`] has changed so far, of all files together.
    pub(crate) fn changes(&self) -> u64 {
        self.changes
    }

    /// The messages of a conversation whose file has got another state since
    /// there were so many [`Self::changes`]. It may be the old one again: who
    /// has looked in between has seen something else.
    pub(crate) fn changed_since(&self, changes: u64, conversation: &ConversationId) -> Vec<MessageId> {
        let ours = |(which, number): &(&Which, &u64)| {
            which.conversation == *conversation && !which.is_small && **number > changes
        };
        let ours = self.changed.iter().filter(ours);
        ours.map(|(which, _)| which.message.clone()).collect()
    }

    /// `which` has another state now.
    fn note(&mut self, which: &Which) {
        self.changes += 1;
        self.changed.insert(which.clone(), self.changes);
    }

    /// How much of it has come or left, for as long as it is on its way.
    pub(crate) fn progress(&self, which: &Which) -> Option<watch::Receiver<Progress>> {
        let coming = self.coming.get(which).map(|coming| &coming.progress);
        let progress = coming.or_else(|| self.leaving.get(which));
        progress.map(|progress| progress.subscribe())
    }

    /// `which` is to come, unless it is on its way already. One that only a
    /// list has asked for so far takes its turn anew.
    pub(crate) fn ask(&mut self, which: Which, lane: Lane, for_whom: Asks) -> bool {
        self.asked += 1;
        if let Some(coming) = self.coming.get_mut(&which) {
            if coming.for_whom == Asks::List {
                (coming.for_whom, coming.turn) = (for_whom, self.asked);
            }
            return false;
        }
        self.missing.remove(&which);
        self.note(&which);
        let coming = Coming {
            lane,
            for_whom,
            number: self.asked,
            turn: self.asked,
            failures: 0,
            from: None,
            at_work: None,
            progress: Arc::default(),
        };
        self.coming.insert(which, coming);
        self.forget_old_ones();
        true
    }

    /// Drops the one that a list asked for first, when too many wait.
    fn forget_old_ones(&mut self) {
        let waits = |(_, coming): &(&Which, &Coming)| coming.for_whom == Asks::List && coming.at_work.is_none();
        let waiting = || self.coming.iter().filter(waits);
        if waiting().count() > FOR_LISTS_WAITING
            && let Some((oldest, _)) = waiting().min_by_key(|(_, coming)| coming.turn)
        {
            let oldest = oldest.clone();
            self.coming.remove(&oldest);
            self.note(&oldest);
        }
    }

    /// `which` need not come any more.
    pub(crate) fn give_up(&mut self, which: &Which) -> bool {
        let Some(coming) = self.coming.remove(which) else {
            return false;
        };
        if let Some(at_work) = coming.at_work {
            at_work.abort();
        }
        self.note(which);
        true
    }

    /// The next one to bring in `lane`, if there is a place for it: first what
    /// the user has asked for, in that order, and then what is for lists, the
    /// last one first, which the user looks at now.
    pub(crate) fn next(&mut self, lane: Lane, now: Timestamp) -> Option<Job> {
        let in_lane = |coming: &&mut Coming| coming.lane == lane;
        let at_work = self.coming.values_mut().filter(in_lane);
        if at_work.filter(|coming| coming.at_work.is_some()).count() >= lane.at_once() {
            return None;
        }
        let may_come = |(_, coming): &(&Which, &mut Coming)| {
            coming.lane == lane && coming.at_work.is_none() && coming.from.is_none_or(|from| from <= now)
        };
        let turn = |(_, coming): &(&Which, &mut Coming)| match coming.for_whom {
            Asks::User => coming.turn,
            Asks::List => u64::MAX - coming.turn,
        };
        let (which, coming) = self.coming.iter_mut().filter(may_come).min_by_key(turn)?;
        let (stops, stopped) = AbortHandle::new_pair();
        coming.at_work = Some(stops);
        coming.progress.send_replace(Progress::default());
        Some(Job {
            which: which.clone(),
            number: coming.number,
            stopped,
            progress: coming.progress.clone(),
        })
    }

    /// How long until the next one may be asked for again.
    pub(crate) fn wait(&self, now: Timestamp) -> Option<Duration> {
        // Those whose time has come wait for a place.
        let later = self
            .coming
            .values()
            .filter_map(|coming| coming.from)
            .filter(|from| *from > now);
        later.min().map(|from| from.saturating_duration_since(now))
    }

    /// Notes what became of the file with this number, whose message said
    /// `content`.
    pub(crate) fn settle(
        &mut self,
        which: &Which,
        number: u64,
        content: &Value,
        outcome: Outcome,
        now: Timestamp,
    ) -> bool {
        // Somebody may have given it up meanwhile, and asked for it again.
        let Some(coming) = self.coming.get_mut(which).filter(|coming| coming.number == number) else {
            return false;
        };
        coming.failures += 1;
        coming.at_work = None;
        let state = match outcome {
            Outcome::Failed(error) => {
                if let Some(wait) = wait_after(coming.failures, &error) {
                    coming.from = Some(now.saturating_add(wait));
                    return true;
                }
                Some(State::Failed(error))
            }
            Outcome::Gone => Some(State::Gone),
            Outcome::Done => None,
        };
        self.coming.remove(which);
        if let Some(state) = state {
            let said = which.said_in(content);
            self.missing.insert(which.clone(), Missing { said, state });
        }
        self.note(which);
        true
    }
}

impl Job {
    pub(crate) fn number(&self) -> u64 {
        self.number
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody gives a file up just when it has come to nothing, and asks for
    /// it again.
    #[test]
    fn who_asks_again_does_not_get_the_old_answer() {
        let which = Which::of(&ConversationId::new("chat"), &MessageId::new("message"), false);
        let (now, says) = (Timestamp::from_millis(0), Value::Null);
        let mut files = Files::default();
        files.ask(which.clone(), Lane::Other, Asks::User);
        let old = files.next(Lane::Other, now).unwrap();
        assert!(files.give_up(&which) && !files.give_up(&which));
        assert!(!files.settle(&which, old.number(), &says, Outcome::Gone, now));
        files.ask(which.clone(), Lane::Other, Asks::User);
        let new = files.next(Lane::Other, now).unwrap();
        assert!(!files.settle(&which, old.number(), &says, Outcome::Gone, now));
        assert_eq!(files.state(&which, &says), Some(State::Coming));
        assert!(files.settle(&which, new.number(), &says, Outcome::Gone, now));
        assert_eq!(files.state(&which, &says), Some(State::Gone));
    }

    #[test]
    fn one_that_is_forgotten_has_changed() {
        let chat = ConversationId::new("chat");
        let mut files = Files::default();
        let mut ask = |number: usize| {
            let message = MessageId::new(format!("{number}"));
            let before = files.changes();
            files.ask(Which::of(&chat, &message, false), Lane::InSight, Asks::List);
            files.changed_since(before, &chat)
        };
        for number in 1..=FOR_LISTS_WAITING {
            assert_eq!(ask(number), [MessageId::new(format!("{number}"))]);
        }
        assert_eq!(ask(100), ["1", "100"].map(MessageId::new));
    }
}
