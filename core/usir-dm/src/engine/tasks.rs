// SPDX-License-Identifier: AGPL-3.0-only

//! What the engine owes: steps that need the network, each tried until it
//! goes through. Every task follows from what the archive keeps, so a restart
//! finds the same ones again.

use std::collections::BTreeMap;
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use usir_types::archive::codes::STORAGE_FULL;
use usir_types::matrix::TimelineGap;
use usir_types::{ConversationId, ErrorKind, EventId, MessageId, RoomId, Timestamp, UserId, UsirError};

use super::clock::moved;
use super::jobs::{Finding, Outcome};
use super::stopper::Stopper;

/// The wait after the first failure; it doubles with every further one.
const FIRST_WAIT: Duration = Duration::from_secs(5);
/// The longest wait between two tries.
const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);
/// The same for a [`Task::Fetch`]: what it waits for may never come.
const LONGEST_FETCH_WAIT: Duration = Duration::from_secs(6 * 60 * 60);
/// The same when there was no space on the phone. Then nothing leaves it, and
/// whoever has made space waits for what does.
const LONGEST_WAIT_FOR_SPACE: Duration = Duration::from_secs(60);
/// How often a task is tried when it fails for a reason that waiting does
/// not seem to mend.
const MAX_REFUSALS: u32 = 5;
/// The same for a [`Task::Upload`]: the server says at once which files it
/// does not take, and the user waits to hear that.
const MAX_REFUSED_UPLOADS: u32 = 1;
/// How many failures in a row may be a matter of moments.
const PASSING: u32 = 2;
/// How many tasks run at the same time. Uploads do not count: they can take
/// minutes, and what brings them has its own limits.
const MAX_RUNNING: usize = 4;
/// How many of them get something from before, such as messages, or tell every
/// peer the same: there may be hundreds, and what the user sends does not wait
/// for them.
const MAX_FETCHES: usize = 2;

/// A step the engine owes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Task {
    /// Send the request of a chat to the peer's devices that lack it.
    SendRequest(ConversationId),
    /// Check who sent the request for a room this account is invited to.
    CheckRequest(RoomId, UserId),
    /// Join the room of a request the user accepted.
    Accept(ConversationId),
    /// Find out whether the server has lost the room of a chat, and come back
    /// into one that it has lost.
    Rejoin(ConversationId),
    /// Check the identity of a peer again.
    CheckPeer(UserId),
    /// Write the peer record of a chat to the server.
    WriteRecord(ConversationId),
    /// Read the peer record of a chat, which says something that this phone
    /// does not know.
    ReadRecord(ConversationId),
    /// Find out which record key the account has.
    FindRecordKey,
    /// Find out whether a room is a direct chat from before this phone.
    LookInto(RoomId),
    /// Leave a room.
    Leave(RoomId),
    /// Ask which devices the identity of a peer vouches for.
    FindPhones(UserId),
    /// Have the files of a message on the server, which gets the message
    /// after them.
    Upload(ConversationId, MessageId),
    /// Give the server the message of a chat whose turn it is.
    Post(ConversationId),
    /// Tell the peer's phone of the next message of a chat that the user
    /// took back.
    SendRecall(ConversationId),
    /// Delete the next copy on the server of such a message.
    Redact(ConversationId),
    /// Send the receipt that a chat owes the peer.
    SendReceipt(ConversationId),
    /// Tell the peer of a chat this side's delivery settings.
    SendPolicy(ConversationId),
    /// Ask the peer's phone to say when its app opens.
    SendWatch(ConversationId),
    /// Tell the peer's phone, which asked for it, that this app is open.
    SendOnline(ConversationId),
    /// Tell the phones of a peer that this account has replaced its key.
    SendRotation(UserId),
    /// Get a message of the peer again that was no use when it came.
    Fetch(ConversationId, EventId),
    /// Get the messages of a chat that a sync left out.
    FillGap(ConversationId, TimelineGap),
    /// Have the server wake this phone for nudges, or not, as the user wants.
    KeepNudgeRule,
    /// Tell the server whom the user blocks.
    KeepIgnoreList,
}

impl Task {
    fn is_upload(&self) -> bool {
        matches!(self, Self::Upload(..))
    }

    /// Whether a run of it ends in the middle when nobody wants it any more
    /// ([`Tasks::cancel`]): an upload, which would go on for long, and a
    /// request, which would reach the peer behind the next one and push that
    /// one aside.
    fn can_stop(&self) -> bool {
        matches!(self, Self::Upload(..) | Self::SendRequest(_))
    }

    fn is_fetch(&self) -> bool {
        matches!(
            self,
            Self::Fetch(..) | Self::FillGap(..) | Self::ReadRecord(_) | Self::LookInto(_) | Self::SendRotation(_)
        )
    }

    /// The chat in whose room the task has the server do something that it
    /// refuses once it has lost the room.
    pub fn needs_room_of(&self) -> Option<&ConversationId> {
        match self {
            Self::Post(id) | Self::Redact(id) | Self::FillGap(id, _) => Some(id),
            _ => None,
        }
    }

    /// The chat in which the task sends something to the peer's phone,
    /// other than the request.
    pub fn sends_in(&self) -> Option<&ConversationId> {
        match self {
            Self::Post(id)
            | Self::SendRecall(id)
            | Self::SendReceipt(id)
            | Self::SendPolicy(id)
            | Self::SendWatch(id)
            | Self::SendOnline(id) => Some(id),
            _ => None,
        }
    }
}

/// One run of a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub task: Task,
    /// The number that the delivery of the chat gave what this run sends.
    pub attempt: Option<u64>,
    number: u64,
}

/// What follows from a run that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failed {
    /// The task is tried again.
    Again,
    /// Trying again soon does not help. The task is gone; see
    /// [`Tasks::once_more`].
    GivenUp,
    /// The task was cancelled while it ran.
    Cancelled,
}

/// What keeps a task from going through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trouble<'a> {
    /// The last try got no answer.
    NoAnswer,
    /// It was given up for this, and is tried once more much later. Or the
    /// phone is full, and it is tried until there is space.
    GivenUp(&'a UsirError),
}

/// The tasks and when each is due.
#[derive(Debug, Default)]
pub(super) struct Tasks {
    entries: BTreeMap<Task, Entry>,
    runs: u64,
}

#[derive(Debug)]
struct Entry {
    due: Timestamp,
    /// The server asked not to try before.
    not_before: Timestamp,
    failures: u32,
    /// Why the last run failed.
    error: Option<UsirError>,
    /// It was given up for that, and nobody asked for it since.
    given_up: bool,
    /// The number of the run under way.
    running: Option<u64>,
    /// What stops that run when the entry goes.
    stopper: Option<Stopper<Outcome<Finding>>>,
    /// Asked for again while it ran, and for when.
    again: Option<Timestamp>,
}

impl Entry {
    fn new(due: Timestamp) -> Self {
        Self {
            due,
            not_before: Timestamp::UNIX_EPOCH,
            failures: 0,
            error: None,
            given_up: false,
            running: None,
            stopper: None,
            again: None,
        }
    }

    /// Whether the last run failed because nobody answered: no network, or a
    /// server that is away.
    fn had_no_answer(&self) -> bool {
        let kind = self.error.as_ref().map(|error| error.kind);
        matches!(kind, Some(ErrorKind::Network | ErrorKind::Unavailable))
    }

    /// Whether the last run failed because the phone was full.
    fn had_no_space(&self) -> bool {
        self.error.as_ref().is_some_and(|error| error.code == STORAGE_FULL)
    }
}

impl Tasks {
    /// The task is due at `due`, or earlier when it already was, but not
    /// before the time the server asked to wait for. One that runs now runs
    /// once more, at `due`.
    pub fn schedule(&mut self, task: Task, due: Timestamp) {
        match self.entries.get_mut(&task) {
            Some(entry) if entry.running.is_some() => {
                entry.again = Some(entry.again.map_or(due, |again| again.min(due)));
            }
            Some(entry) => {
                entry.due = entry.due.min(due).max(entry.not_before);
                entry.failures = 0;
                entry.given_up = false;
            }
            None => {
                self.entries.insert(task, Entry::new(due));
            }
        }
    }

    /// Has the task at `due`, unless it is there already, whenever it is due
    /// then.
    pub fn ensure(&mut self, task: Task, due: Timestamp) {
        self.entries.entry(task).or_insert_with(|| Entry::new(due));
    }

    /// Tries a task that was given up for `error` once more at `due`; when
    /// that fails as well, it is given up again.
    pub fn once_more(&mut self, task: Task, error: UsirError, due: Timestamp) {
        let entry = Entry {
            failures: MAX_REFUSALS - 1,
            error: Some(error),
            given_up: true,
            ..Entry::new(due)
        };
        self.entries.insert(task, entry);
    }

    /// What the task needs is there now, or it is for something else now: if
    /// there is such a task, it is due at `now` as if it had never failed,
    /// but not before the time the server asked to wait for. A run under way
    /// counts no more, and ends if it can stop.
    pub fn start_over(&mut self, task: &Task, now: Timestamp) {
        if let Some(entry) = self.entries.get_mut(task) {
            let not_before = entry.not_before;
            *entry = Entry {
                not_before,
                ..Entry::new(now.max(not_before))
            };
        }
    }

    /// Forgets the task. When it runs now, that run is told apart from a
    /// later one of the same task; one that can stop ends with this.
    pub fn cancel(&mut self, task: &Task) {
        self.entries.remove(task);
    }

    /// Whether the task is due some time, or runs now.
    pub fn has(&self, task: &Task) -> bool {
        self.entries.contains_key(task)
    }

    /// Whether the task is there, and seems to go through soon.
    pub fn goes_well(&self, task: &Task) -> bool {
        self.entries.get(task).is_some_and(|entry| entry.failures <= PASSING)
    }

    /// What keeps the task from going through, as far as its last run shows.
    pub fn trouble(&self, task: &Task) -> Option<Trouble<'_>> {
        let entry = self.entries.get(task)?;
        let error = entry.error.as_ref()?;
        if entry.given_up || entry.had_no_space() {
            return Some(Trouble::GivenUp(error));
        }
        entry.had_no_answer().then_some(Trouble::NoAnswer)
    }

    /// Whether the task runs now.
    pub fn is_running(&self, task: &Task) -> bool {
        self.entries.get(task).is_some_and(|entry| entry.running.is_some())
    }

    /// The tasks that could run now if they were due: none when enough run.
    fn waiting(&self) -> impl Iterator<Item = (&Task, &Entry)> {
        let (mut all, mut fetches) = (0, 0);
        for (task, _) in self.entries.iter().filter(|(_, entry)| entry.running.is_some()) {
            all += usize::from(!task.is_upload());
            fetches += usize::from(task.is_fetch());
        }
        let may_run = move |task: &Task| all < MAX_RUNNING && !(task.is_fetch() && fetches >= MAX_FETCHES);
        let waiting = self.entries.iter().filter(|(_, entry)| entry.running.is_none());
        waiting.filter(move |(task, _)| may_run(task))
    }

    /// Begins a run of the task due longest; `None` when none is due or
    /// enough are running.
    pub fn start_next(&mut self, now: Timestamp) -> Option<Run> {
        let due = self.waiting().filter(|(_, entry)| entry.due <= now);
        let task = due.min_by_key(|(_, entry)| entry.due)?.0.clone();
        let entry = self.entries.get_mut(&task)?;
        self.runs += 1;
        entry.running = Some(self.runs);
        entry.again = None;
        Some(Run {
            task,
            attempt: None,
            number: self.runs,
        })
    }

    /// `step` is what `run`, which begins now, does. Gives the same in a way
    /// that ends when the task is forgotten or starts over, if it is one that
    /// can.
    pub fn follow(
        &mut self,
        run: &Run,
        step: BoxFuture<'static, Outcome<Finding>>,
    ) -> BoxFuture<'static, Outcome<Finding>> {
        let Some(entry) = self.current(run).filter(|_| run.task.can_stop()) else {
            return step;
        };
        let (stopper, goes_on) = Stopper::new(step);
        entry.stopper = Some(stopper);
        goes_on.map(|outcome| outcome.unwrap_or_else(Outcome::stopped)).boxed()
    }

    /// The uploads that are under way, or tried again later.
    pub fn uploads(&self) -> impl Iterator<Item = (&ConversationId, &MessageId)> {
        self.entries.keys().filter_map(|task| match task {
            Task::Upload(chat, message) => Some((chat, message)),
            _ => None,
        })
    }

    /// The messages of this chat whose files are just going to the server.
    pub fn running_uploads(&self, id: &ConversationId) -> impl Iterator<Item = &MessageId> {
        let running = self.entries.iter().filter(|(_, entry)| entry.running.is_some());
        running.filter_map(move |(task, _)| match task {
            Task::Upload(chat, message) if chat == id => Some(message),
            _ => None,
        })
    }

    /// Whether the server took the files of a message in this chat not at
    /// all, so that they need a channel.
    pub fn has_refused_upload(&self, id: &ConversationId) -> bool {
        let is_one = |task: &Task| matches!(task, Task::Upload(chat, _) if chat == id);
        self.entries.iter().any(|(task, entry)| entry.given_up && is_one(task))
    }

    /// The entry of the task that `run` is the current run of.
    fn current(&mut self, run: &Run) -> Option<&mut Entry> {
        self.entries
            .get_mut(&run.task)
            .filter(|entry| entry.running == Some(run.number))
    }

    /// The run did what the task was for. `false` when the task was
    /// cancelled meanwhile.
    pub fn done(&mut self, run: &Run) -> bool {
        let Some(entry) = self.current(run) else {
            return false;
        };
        match entry.again {
            Some(due) => *entry = Entry::new(due),
            None => drop(self.entries.remove(&run.task)),
        }
        true
    }

    /// The run failed.
    pub fn failed(&mut self, run: &Run, error: &UsirError, now: Timestamp) -> Failed {
        let Some(entry) = self.current(run) else {
            return Failed::Cancelled;
        };
        (entry.running, entry.stopper) = (None, None);
        entry.failures += 1;
        let refusals = match run.task.is_upload() {
            true => MAX_REFUSED_UPLOADS,
            false => MAX_REFUSALS,
        };
        // Space on the phone is there again once the user has made some.
        let passes = error.is_retryable() || error.code == STORAGE_FULL;
        if !passes && entry.failures >= refusals {
            self.entries.remove(&run.task);
            return Failed::GivenUp;
        }
        entry.error = Some(error.clone());
        if let Some(wait) = error.retry_after_ms {
            entry.not_before = now.saturating_add(Duration::from_millis(wait));
        }
        let longest = match run.task {
            _ if entry.had_no_space() => LONGEST_WAIT_FOR_SPACE,
            Task::Fetch(..) => LONGEST_FETCH_WAIT,
            _ => LONGEST_WAIT,
        };
        let due = now.saturating_add(wait_after(entry.failures).min(longest));
        entry.due = entry.again.map_or(due, |again| again.min(due)).max(entry.not_before);
        Failed::Again
    }

    /// What the run was for is not there yet: it is tried again a few times.
    pub fn not_yet(&mut self, run: &Run, now: Timestamp) -> Failed {
        self.failed(run, &UsirError::not_found("not there yet"), now)
    }

    /// When the next task is due; `None` when none waits or enough are
    /// running.
    pub fn next_due(&self) -> Option<Timestamp> {
        self.waiting().map(|(_, entry)| entry.due).min()
    }

    /// The user set the clock ahead by so many milliseconds, or back. The
    /// tasks are due as soon as before.
    pub fn clock_was_set(&mut self, by: i64) {
        for entry in self.entries.values_mut() {
            entry.due = moved(entry.due, by);
            entry.not_before = moved(entry.not_before, by);
            entry.again = entry.again.map(|again| moved(again, by));
        }
    }

    /// The network is back, or the server: what failed for want of an answer
    /// is due now, but not before the time the server asked to wait for.
    pub fn back_online(&mut self, now: Timestamp) {
        for entry in self.entries.values_mut() {
            if entry.had_no_answer() && entry.running.is_none() {
                entry.due = entry.due.min(now).max(entry.not_before);
                entry.failures = 0;
            }
        }
    }
}

/// The wait after this many failures in a row.
fn wait_after(failures: u32) -> Duration {
    FIRST_WAIT.saturating_mul(2u32.saturating_pow(failures.saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_millis(secs * 1_000)
    }

    fn leave(n: u32) -> Task {
        Task::Leave(RoomId::new(format!("!{n}:s")))
    }

    /// Begins the run that has to be due now.
    fn start(tasks: &mut Tasks, now: Timestamp) -> Run {
        tasks.start_next(now).expect("a task is due")
    }

    fn down() -> UsirError {
        UsirError::network("down")
    }

    #[test]
    fn the_task_due_longest_goes_first_and_only_four_run() {
        let mut tasks = Tasks::default();
        for n in 0..6 {
            tasks.schedule(leave(n), at(10 - i64::from(n)));
        }
        assert_eq!(tasks.next_due(), Some(at(5)));
        assert_eq!(tasks.start_next(at(4)), None, "none is due");
        let runs: Vec<_> = std::iter::from_fn(|| tasks.start_next(at(10))).collect();
        let started: Vec<_> = runs.iter().map(|run| run.task.clone()).collect();
        assert_eq!(started, [leave(5), leave(4), leave(3), leave(2)]);
        assert_eq!(tasks.next_due(), None, "enough run");
        assert!(tasks.done(&runs[1]));
        assert_eq!(start(&mut tasks, at(10)).task, leave(1));
    }

    #[test]
    fn failures_wait_longer_each_time() {
        let mut tasks = Tasks::default();
        tasks.schedule(leave(0), at(0));
        let mut now = at(0);
        let mut waits = Vec::new();
        for _ in 0..9 {
            let run = start(&mut tasks, now);
            assert_eq!(tasks.failed(&run, &down(), now), Failed::Again);
            let next = tasks.next_due().unwrap();
            waits.push(next.saturating_duration_since(now).as_secs());
            now = next;
        }
        assert_eq!(waits, [5, 10, 20, 40, 80, 160, 320, 600, 600]);
    }

    #[test]
    fn the_server_says_how_long_to_wait() {
        let mut tasks = Tasks::default();
        tasks.schedule(leave(0), at(0));
        let run = start(&mut tasks, at(0));
        let limited = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "429").with_retry_after_ms(3_600_000);
        assert_eq!(tasks.failed(&run, &limited, at(0)), Failed::Again);
        assert_eq!(tasks.next_due(), Some(at(3_600)));
        tasks.schedule(leave(0), at(1));
        assert_eq!(tasks.next_due(), Some(at(3_600)), "whoever asks for it meanwhile");
        tasks.schedule(leave(1), at(1));
        assert_eq!(tasks.next_due(), Some(at(1)));
    }

    /// By a thousand seconds here, back and ahead again.
    #[test]
    fn what_is_due_moves_along_when_the_clock_is_set() {
        let mut tasks = Tasks::default();
        tasks.schedule(leave(0), at(0));
        let run = start(&mut tasks, at(0));
        let limited = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "429").with_retry_after_ms(60_000);
        tasks.failed(&run, &limited, at(0));
        tasks.clock_was_set(-1_000_000);
        assert_eq!(tasks.next_due(), Some(at(60 - 1_000)));
        tasks.schedule(leave(0), at(-1_000));
        assert_eq!(tasks.next_due(), Some(at(60 - 1_000)), "the server asked for that");

        // Somebody asks for it again while it runs.
        let run = start(&mut tasks, at(60 - 1_000));
        tasks.schedule(leave(0), at(90 - 1_000));
        tasks.clock_was_set(1_000_000);
        assert!(tasks.done(&run));
        assert_eq!(tasks.next_due(), Some(at(90)));
    }

    #[test]
    fn refusals_end_after_five_tries() {
        let mut tasks = Tasks::default();
        let refused = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no");
        tasks.schedule(leave(0), at(0));
        let mut outcomes = Vec::new();
        while let Some(now) = tasks.next_due() {
            let run = start(&mut tasks, now);
            outcomes.push(tasks.failed(&run, &refused, now));
        }
        assert_eq!(outcomes, [[Failed::Again; 4].as_slice(), &[Failed::GivenUp]].concat());

        tasks.once_more(leave(0), refused.clone(), at(9_000));
        assert_eq!(tasks.next_due(), Some(at(9_000)));
        let run = start(&mut tasks, at(9_000));
        assert_eq!(tasks.failed(&run, &refused, at(9_000)), Failed::GivenUp);
    }

    /// The user makes space, sooner or later.
    #[test]
    fn a_full_phone_is_no_refusal() {
        let full = UsirError::new(ErrorKind::Conflict, STORAGE_FULL, "no space on the phone");
        let (chat, file) = (ConversationId::new("chat"), MessageId::new("file"));
        for task in [leave(0), Task::Upload(chat, file)] {
            let mut tasks = Tasks::default();
            tasks.schedule(task, at(0));
            for _ in 0..20 {
                let now = tasks.next_due().unwrap();
                let run = start(&mut tasks, now);
                assert_eq!(tasks.failed(&run, &full, now), Failed::Again);
                assert_eq!(tasks.trouble(&run.task), Some(Trouble::GivenUp(&full)));
                let wait = tasks.next_due().unwrap().saturating_duration_since(now);
                assert!(wait <= LONGEST_WAIT_FOR_SPACE);
            }
        }
    }

    #[test]
    fn a_task_says_what_keeps_it() {
        let refused = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no");
        let limited = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "429");
        let busy = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "503");
        let cases = [
            (down(), Some(Trouble::NoAnswer)),
            (busy, Some(Trouble::NoAnswer)),
            // Those two answered, and it may go through the next time.
            (limited, None),
            (refused.clone(), None),
        ];
        for (error, trouble) in cases {
            let mut tasks = Tasks::default();
            assert_eq!(tasks.trouble(&leave(0)), None, "there is none");
            tasks.schedule(leave(0), at(0));
            assert_eq!(tasks.trouble(&leave(0)), None, "it did not begin");
            let run = start(&mut tasks, at(0));
            tasks.failed(&run, &error, at(0));
            assert_eq!(tasks.trouble(&leave(0)), trouble);
            let again = start(&mut tasks, at(5));
            assert_eq!(tasks.trouble(&leave(0)), trouble, "while it is tried again");
            tasks.failed(&again, &error, at(5));
            tasks.start_over(&leave(0), at(6));
            assert_eq!(tasks.trouble(&leave(0)), None, "that was before");
        }

        let mut tasks = Tasks::default();
        tasks.once_more(leave(0), refused.clone(), at(9_000));
        assert_eq!(tasks.trouble(&leave(0)), Some(Trouble::GivenUp(&refused)));
        tasks.ensure(leave(0), at(0));
        assert_eq!(tasks.trouble(&leave(0)), Some(Trouble::GivenUp(&refused)));
        tasks.schedule(leave(0), at(1));
        assert_eq!(tasks.trouble(&leave(0)), None, "somebody asks for it");
    }

    fn fetch(n: u32) -> Task {
        Task::Fetch(ConversationId::new("dm/!1:s"), EventId::new(format!("${n}")))
    }

    #[test]
    fn fetches_leave_room_for_the_others_and_wait_longer() {
        let mut tasks = Tasks::default();
        let page = Task::FillGap(ConversationId::new("dm/!1:s"), TimelineGap::new("token"));
        tasks.schedule(page.clone(), at(0));
        for n in 1..5 {
            tasks.schedule(fetch(n), at(1));
        }
        tasks.schedule(leave(0), at(9));
        let first = start(&mut tasks, at(10));
        assert_eq!(first.task, page);
        assert_eq!(start(&mut tasks, at(10)).task, fetch(1));
        assert_eq!(start(&mut tasks, at(10)).task, leave(0), "though it is due later");
        assert_eq!(tasks.start_next(at(10)), None);
        assert_eq!(tasks.next_due(), None, "no other fetch can begin");
        tasks.schedule(leave(1), at(20));
        assert_eq!(tasks.next_due(), Some(at(20)));
        assert!(tasks.done(&first));
        assert_eq!(start(&mut tasks, at(10)).task, fetch(2));

        let mut tasks = Tasks::default();
        tasks.schedule(fetch(0), at(0));
        let mut now = at(0);
        let mut waits = Vec::new();
        for _ in 0..15 {
            let run = start(&mut tasks, now);
            assert_eq!(tasks.failed(&run, &down(), now), Failed::Again);
            let next = tasks.next_due().unwrap();
            waits.push(next.saturating_duration_since(now).as_secs());
            now = next;
        }
        assert_eq!(waits[..3], [5, 10, 20]);
        assert_eq!(waits[10..], [5_120, 10_240, 20_480, 21_600, 21_600]);
    }

    #[test]
    fn uploads_take_no_place_from_the_others() {
        let upload = |n: u32| Task::Upload(ConversationId::new("dm/!1:s"), MessageId::new(format!("m{n}")));
        let mut tasks = Tasks::default();
        for n in 0..=MAX_RUNNING as u32 {
            tasks.schedule(upload(n), at(0));
            tasks.schedule(leave(n), at(1));
        }
        let runs: Vec<_> = std::iter::from_fn(|| tasks.start_next(at(1))).collect();
        assert_eq!(runs.len(), MAX_RUNNING + 1 + MAX_RUNNING);
        assert_eq!(tasks.uploads().count(), MAX_RUNNING + 1);
        assert!(!tasks.is_running(&leave(MAX_RUNNING as u32)));
    }

    #[test]
    fn a_page_that_does_not_open_comes_again_four_times() {
        let mut tasks = Tasks::default();
        let task = Task::FillGap(ConversationId::new("dm/!1:s"), TimelineGap::new("gap"));
        assert!(!tasks.goes_well(&task));
        tasks.ensure(task.clone(), at(0));
        let mut tries = Vec::new();
        while let Some(now) = tasks.next_due() {
            assert_eq!(tasks.goes_well(&task), tries.len() < 3);
            let run = start(&mut tasks, now);
            tries.push((now, tasks.not_yet(&run, now)));
        }
        let again = [0, 5, 15, 35].map(|second| (at(second), Failed::Again));
        assert_eq!(tries, [again.as_slice(), &[(at(75), Failed::GivenUp)]].concat());
        assert!(!tasks.goes_well(&task));
    }

    #[test]
    fn ensuring_a_task_leaves_one_that_is_there_as_it_is() {
        let mut tasks = Tasks::default();
        tasks.ensure(leave(0), at(50));
        tasks.ensure(leave(0), at(10));
        assert_eq!(tasks.next_due(), Some(at(50)));
        let run = start(&mut tasks, at(50));
        assert_eq!(tasks.failed(&run, &down(), at(50)), Failed::Again);
        tasks.ensure(leave(0), at(50));
        assert_eq!(tasks.next_due(), Some(at(55)), "it waits as long as before");
        let run = start(&mut tasks, at(55));
        tasks.ensure(leave(0), at(56));
        assert!(tasks.has(&leave(0)));
        assert!(tasks.done(&run));
        assert!(!tasks.has(&leave(0)), "nor does it run once more");
    }

    #[test]
    fn a_task_that_starts_over_waits_for_the_server_alone() {
        let mut tasks = Tasks::default();
        tasks.start_over(&leave(0), at(0));
        assert_eq!(tasks.next_due(), None, "there is none");

        tasks.schedule(leave(0), at(0));
        for now in [0, 5, 15, 35] {
            let run = start(&mut tasks, at(now));
            assert_eq!(tasks.failed(&run, &down(), at(now)), Failed::Again);
        }
        assert_eq!(tasks.next_due(), Some(at(75)));
        tasks.start_over(&leave(0), at(40));
        let run = start(&mut tasks, at(40));
        assert_eq!(tasks.failed(&run, &down(), at(40)), Failed::Again);
        assert_eq!(tasks.next_due(), Some(at(45)), "the first failure");

        let run = start(&mut tasks, at(45));
        tasks.start_over(&leave(0), at(46));
        assert!(!tasks.done(&run), "that one is out of date");
        let run = start(&mut tasks, at(46));
        let limited = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "429").with_retry_after_ms(60_000);
        assert_eq!(tasks.failed(&run, &limited, at(46)), Failed::Again);
        tasks.start_over(&leave(0), at(50));
        assert_eq!(tasks.next_due(), Some(at(106)));
    }

    #[test]
    fn asked_for_while_it_runs_it_runs_once_more() {
        let mut tasks = Tasks::default();
        tasks.schedule(leave(0), at(0));
        let first = start(&mut tasks, at(0));
        assert!(tasks.is_running(&leave(0)));
        tasks.schedule(leave(0), at(2));
        tasks.schedule(leave(0), at(90));
        assert_eq!(tasks.next_due(), None, "it still runs");
        assert!(tasks.done(&first));
        let second = start(&mut tasks, at(3));
        tasks.schedule(leave(0), at(90));
        assert!(tasks.done(&second));
        assert_eq!(tasks.next_due(), Some(at(90)), "not before it was asked for");
        let third = start(&mut tasks, at(90));
        assert!(tasks.done(&third));
        assert_eq!(tasks.next_due(), None);

        for (asked, due) in [(at(100), at(101)), (at(103), at(103)), (at(150), at(106))] {
            tasks.schedule(leave(0), at(100));
            let run = start(&mut tasks, at(100));
            tasks.schedule(leave(0), asked);
            assert_eq!(tasks.failed(&run, &down(), at(101)), Failed::Again);
            assert_eq!(
                tasks.next_due().map(|due| due.max(at(101))),
                Some(due),
                "without a longer wait"
            );
            tasks.cancel(&leave(0));
        }
    }

    #[test]
    fn the_network_coming_back_ends_the_wait_for_it() {
        let mut tasks = Tasks::default();
        let limited = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "429").with_retry_after_ms(60_000);
        let busy = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "503");
        let busy_for = busy.clone().with_retry_after_ms(60_000);
        for (n, error) in [down(), limited, busy, busy_for].into_iter().enumerate() {
            let task = leave(u32::try_from(n).unwrap());
            tasks.schedule(task, at(0));
            let run = start(&mut tasks, at(0));
            tasks.failed(&run, &error, at(0));
        }
        tasks.back_online(at(1));
        let runs = [0, 2].map(|n| {
            let run = start(&mut tasks, at(1));
            assert_eq!(run.task, leave(n));
            run
        });
        assert_eq!(tasks.start_next(at(1)), None, "the server's wait still holds");
        assert_eq!(tasks.next_due(), Some(at(60)));
        for run in runs {
            tasks.failed(&run, &down(), at(1));
            assert_eq!(tasks.next_due(), Some(at(6)), "as after a first failure");
            tasks.cancel(&run.task);
        }
    }

    #[test]
    fn the_end_of_a_cancelled_run_changes_nothing() {
        let mut tasks = Tasks::default();
        tasks.schedule(leave(0), at(0));
        let cancelled = start(&mut tasks, at(0));
        tasks.cancel(&leave(0));
        assert!(!tasks.is_running(&leave(0)));
        assert_eq!(tasks.failed(&cancelled, &down(), at(1)), Failed::Cancelled);
        assert_eq!(tasks.next_due(), None);

        // Nor for a later run of the same task.
        tasks.schedule(leave(0), at(2));
        let later = start(&mut tasks, at(2));
        assert!(!tasks.done(&cancelled));
        assert_eq!(tasks.failed(&cancelled, &down(), at(3)), Failed::Cancelled);
        assert!(tasks.is_running(&leave(0)));
        assert!(tasks.done(&later));
    }
}
