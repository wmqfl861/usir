// SPDX-License-Identifier: AGPL-3.0-only

//! What the syncs bring, on its way into the archive.
//!
//! The device brings it again after a restart of the app, until it is told
//! that all of it is stored ([`MatrixGateway::taken`]). That is when each of
//! the modules which use it has stored its part. The modules of a login can
//! end before that, and then the next ones get what these had not stored
//! ([`Unstored::by`]).
//!
//! Then the archive also has the messages that notifications told of before
//! those syncs, as far as it gets them, and these are forgotten
//! ([`Unstored::have_brought`]).

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use usir_types::archive::codes;
use usir_types::matrix::{SyncItem, SyncPosition};
use usir_types::{Clock, MatrixGateway, Result};

use super::announced::{Announcement, Told};

/// How many syncs are kept for the next modules. They pile up as long as the
/// direct chats cannot be read, or another phone has the account.
const MOST: usize = 1000;

/// How often a module gets something that it cannot store. After that it goes
/// on without: what never works must not hold up the rest.
const TRIES: u32 = 4;

/// The wait before the second time. Every further one is twice as long.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest of these waits.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// The modules that store what the syncs bring.
#[derive(Clone, Copy)]
pub(super) enum Keeper {
    Identity,
    Chats,
    Communities,
    Channels,
}

/// How many they are.
const KEEPERS: usize = 4;

/// What one sync has brought.
#[derive(Clone)]
pub(super) struct Batch {
    pub(super) position: SyncPosition,
    pub(super) items: Arc<[SyncItem]>,
}

/// What the syncs for a login have brought and not every [`Keeper`] has
/// stored.
pub(super) struct Unstored {
    matrix: Arc<dyn MatrixGateway>,
    told: Told,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The oldest first.
    batches: VecDeque<Batch>,
    /// Up to where each has stored them.
    stored: [SyncPosition; KEEPERS],
    /// There were too many, and the oldest are not here any more. So nothing
    /// counts as stored from now on, and the next start of the app brings all
    /// of them again.
    is_incomplete: bool,
    /// What notifications told of, and up to where everything has to be stored
    /// before it is forgotten.
    told: BTreeMap<Announcement, SyncPosition>,
}

impl State {
    /// Up to where everybody has stored what is here.
    fn by_all(&self) -> SyncPosition {
        self.stored.into_iter().min().unwrap_or_default()
    }

    /// Takes out what notifications told of and can be forgotten by now.
    fn take_told(&mut self) -> Vec<Announcement> {
        let by_all = self.by_all();
        let done = self.told.extract_if(.., |_, position| *position <= by_all);
        done.map(|(message, _)| message).collect()
    }
}

impl Unstored {
    pub(super) fn new(matrix: Arc<dyn MatrixGateway>, told: Told) -> Self {
        Self {
            matrix,
            told,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The last sync has brought `items`; `None` when that is nothing.
    pub(super) fn add(&self, items: Vec<SyncItem>) -> Option<Batch> {
        if items.is_empty() {
            return None;
        }
        let batch = Batch {
            position: self.matrix.position(),
            items: items.into(),
        };
        let mut state = self.state();
        state.batches.push_back(batch.clone());
        if state.batches.len() > MOST {
            state.batches.pop_front();
            state.is_incomplete = true;
        }
        Some(batch)
    }

    /// What `keeper` has not stored, the oldest first.
    pub(super) fn by(&self, keeper: Keeper) -> Vec<Batch> {
        let state = self.state();
        let stored = state.stored[keeper as usize];
        let batches = state.batches.iter().filter(|batch| batch.position > stored);
        batches.cloned().collect()
    }

    /// The syncs have brought the messages `told`, of which notifications told
    /// the user, as far as the app gets them at all: they are forgotten once
    /// everything that has come so far is stored.
    pub(super) async fn have_brought(&self, told: Vec<Announcement>) {
        let done = {
            let mut state = self.state();
            if state.is_incomplete {
                return;
            }
            // Without any there is nothing to wait for.
            let last = state.batches.back().map(|batch| batch.position).unwrap_or_default();
            for message in told {
                state.told.entry(message).or_insert(last);
            }
            state.take_told()
        };
        self.told.forget(done).await;
    }

    /// `keeper` has stored what has come up to `position`.
    async fn stored(&self, keeper: Keeper, position: SyncPosition) {
        let (by_all, told) = {
            let mut state = self.state();
            state.stored[keeper as usize] = position;
            let by_all = state.by_all();
            state.batches.retain(|batch| batch.position > by_all);
            if state.is_incomplete {
                return;
            }
            (by_all, state.take_told())
        };
        // The next time makes up for a failure.
        let _ = self.matrix.taken(by_all).await;
        self.told.forget(told).await;
    }
}

/// The way of what each sync brings to `keeper`.
pub(super) fn queue<T>(unstored: &Arc<Unstored>, keeper: Keeper) -> (Outbox<T>, Inbox<T>) {
    let (to, batches) = mpsc::unbounded_channel();
    let (stored, is_stored) = watch::channel(unstored.state().stored[keeper as usize]);
    let outbox = Outbox {
        to,
        last: SyncPosition::default(),
        is_stored,
    };
    let inbox = Inbox {
        batches,
        at: None,
        stored,
        unstored: unstored.clone(),
        keeper,
    };
    (outbox, inbox)
}

pub(super) struct Outbox<T> {
    to: mpsc::UnboundedSender<(SyncPosition, T)>,
    last: SyncPosition,
    is_stored: watch::Receiver<SyncPosition>,
}

impl<T> Outbox<T> {
    /// What the sync that ended at `position` brings.
    pub(super) fn send(&mut self, position: SyncPosition, what: T) {
        // A module that has ended needs none.
        let _ = self.to.send((position, what));
        self.last = position;
    }

    /// Waits until the module has stored all of it, or has ended.
    pub(super) async fn settled(&mut self) {
        let last = self.last;
        let _ = self.is_stored.wait_for(|stored| *stored >= last).await;
    }

    /// How far the module is, for another one ([`Inbox::comes_after`]).
    pub(super) fn progress(&self) -> Progress {
        Progress(self.is_stored.clone())
    }
}

/// How far a module has stored what the syncs bring.
pub(super) struct Progress(watch::Receiver<SyncPosition>);

pub(super) struct Inbox<T> {
    batches: mpsc::UnboundedReceiver<(SyncPosition, T)>,
    /// What the module is at came up to here.
    at: Option<SyncPosition>,
    stored: watch::Sender<SyncPosition>,
    unstored: Arc<Unstored>,
    keeper: Keeper,
}

impl<T> Inbox<T> {
    /// What the next sync brings; `None` when there is none any more. Whoever
    /// asks has stored what came before.
    pub(super) async fn next(&mut self) -> Option<T> {
        if let Some(position) = self.at.take() {
            self.unstored.stored(self.keeper, position).await;
            self.stored.send_replace(position);
        }
        let (position, what) = self.batches.recv().await?;
        self.at = Some(position);
        Some(what)
    }

    /// Waits until the module of `other` has stored its part of what this one
    /// is at, or has ended.
    pub(super) async fn comes_after(&self, other: &mut Progress) {
        let _ = other.0.wait_for(|stored| Some(*stored) >= self.at).await;
    }
}

/// Has a module take something in, and once more after a failure: that means
/// that it could not be stored. Without room on the phone nothing else can be
/// stored either, so it waits for that.
pub(super) async fn insist<T, F>(clock: &dyn Clock, takes_in: impl Fn() -> F) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    let (mut tries, mut wait) = (0, FIRST_WAIT);
    loop {
        let failure = match takes_in().await {
            Ok(done) => return Ok(done),
            Err(e) => e,
        };
        if ![codes::STORAGE_FULL, codes::BUSY].contains(&failure.code.as_str()) {
            tries += 1;
        }
        if tries == TRIES {
            return Err(failure);
        }
        clock.sleep(wait).await;
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::future::ready;

    use futures::FutureExt;
    use serde_json::json;
    use tempfile::TempDir;
    use usir_testkit::clock::ManualClock;
    use usir_types::matrix::PLAIN_TO_DEVICE_TYPES;
    use usir_types::{ErrorKind, UserId, UsirError};

    use super::super::announced::Announced;
    use super::*;
    use crate::account::{Account, Login};
    use crate::test_phone::{ALICE, Phone, World};

    /// The phone of Alice, whose syncs the test starts.
    struct Device {
        world: World,
        phone: Phone,
        account: Account,
        unstored: Arc<Unstored>,
        /// Where it says what notifications told of.
        told: TempDir,
        /// How many messages were sent to it.
        sent: u64,
    }

    impl Device {
        async fn new() -> Self {
            let world = World::new();
            let phone = Phone::new(&world);
            let account = phone.open().await;
            world.log_in(&account, ALICE).await.unwrap();
            let told = tempfile::tempdir().unwrap();
            let unstored = unstored_of(&account, &told);
            Self {
                world,
                phone,
                account,
                unstored,
                told,
                sent: 0,
            }
        }

        /// The app starts again.
        async fn restart(self) -> Self {
            let Self {
                world,
                phone,
                account,
                told,
                sent,
                ..
            } = self;
            drop(self.unstored);
            phone.close(account).await;
            let account = phone.open().await;
            let unstored = unstored_of(&account, &told);
            Self {
                world,
                phone,
                account,
                unstored,
                told,
                sent,
            }
        }

        /// A message arrives at the server.
        fn send(&mut self) {
            let (service, login) = (UserId::new("@service:fake.usir.test"), login(&self.account));
            let user = login.device.matrix.session().unwrap().user_id;
            let content = json!({ "n": self.sent });
            let matrix = self.world.server.matrix();
            let kind = PLAIN_TO_DEVICE_TYPES[0];
            let sent = matrix.send_plain_to_device(&service, &user, Some(&login.device_id), kind, content);
            sent.unwrap();
            self.sent += 1;
        }

        /// The next sync, and which messages it brought.
        async fn sync(&self) -> Vec<u64> {
            let matrix = login(&self.account).device.matrix;
            let items = matrix.sync_once(Duration::ZERO).await.unwrap();
            let numbers = numbers(&items);
            self.unstored.add(items);
            numbers
        }

        /// Everything that has come is stored by `keeper`.
        async fn store(&self, keeper: Keeper) {
            let position = login(&self.account).device.matrix.position();
            self.unstored.stored(keeper, position).await;
        }

        /// A notification tells of `event`.
        async fn tell_of(&self, event: &str) {
            let message = Announcement::new(&[0; 32], &"!room".into(), &event.into(), false, None);
            Announced::beside(self.told.path()).add(&message).await.unwrap();
        }

        /// The syncs have brought what notifications told of so far.
        async fn brought(&self) {
            self.unstored.have_brought(self.unstored.told.now().await).await;
        }

        /// Of how many messages notifications told that count as not here yet.
        async fn missing(&self) -> usize {
            self.unstored.told.now().await.len()
        }

        /// The messages that `keeper` has not stored.
        fn left(&self, keeper: Keeper) -> Vec<u64> {
            let batches = self.unstored.by(keeper);
            batches.iter().flat_map(|batch| numbers(&batch.items)).collect()
        }
    }

    fn login(account: &Account) -> Login {
        account.state().login.unwrap()
    }

    fn unstored_of(account: &Account, told: &TempDir) -> Arc<Unstored> {
        let told = Told::beside(told.path(), &watch::Sender::default());
        Arc::new(Unstored::new(login(account).device.matrix, told))
    }

    fn numbers(items: &[SyncItem]) -> Vec<u64> {
        let numbers = items.iter().filter_map(|item| match item {
            SyncItem::ToDevice(message) => message.content["n"].as_u64(),
            _ => None,
        });
        numbers.collect()
    }

    const ALL: [Keeper; KEEPERS] = [Keeper::Identity, Keeper::Chats, Keeper::Communities, Keeper::Channels];

    #[tokio::test]
    async fn it_is_stored_once_everybody_has_stored_it() {
        let mut device = Device::new().await;
        for expected in [vec![0], vec![1]] {
            device.send();
            assert_eq!(device.sync().await, expected);
            device.store(Keeper::Identity).await;
        }
        device.store(Keeper::Communities).await;
        device.store(Keeper::Channels).await;
        device.send();
        assert_eq!(device.sync().await, [2]);
        assert_eq!(
            ALL.map(|keeper| device.left(keeper)),
            [vec![2], vec![0, 1, 2], vec![2], vec![2]]
        );
        // One of them has none of it.
        device = device.restart().await;
        assert_eq!(device.sync().await, [0, 1, 2]);
        device.store(Keeper::Chats).await;
        device.send();
        assert_eq!(device.sync().await, [3]);
        for keeper in [Keeper::Identity, Keeper::Communities, Keeper::Channels] {
            device.store(keeper).await;
        }
        assert_eq!(ALL.map(|keeper| device.left(keeper)), [vec![], vec![3], vec![], vec![]]);
        device = device.restart().await;
        assert_eq!(device.sync().await, [3]);
        for keeper in ALL {
            device.store(keeper).await;
        }
        device.send();
        device = device.restart().await;
        assert_eq!(device.sync().await, [4]);
    }

    /// What a module writes about a sync can go behind what another one has
    /// written about the same.
    #[tokio::test]
    async fn a_module_can_come_after_another() {
        let mut device = Device::new().await;
        let next = async |device: &mut Device| {
            device.send();
            device.sync().await;
            device.unstored.by(Keeper::Communities).pop().unwrap().position
        };
        let one = next(&mut device).await;
        let (mut to_channels, mut channels) = queue(&device.unstored, Keeper::Channels);
        let (mut to_communities, mut communities) = queue(&device.unstored, Keeper::Communities);
        let mut progress = to_channels.progress();
        to_communities.send(one, "one");
        assert_eq!(communities.next().await, Some("one"));
        assert_eq!(communities.comes_after(&mut progress).now_or_never(), None);
        to_channels.send(one, "one");
        assert_eq!(channels.next().await, Some("one"));
        assert_eq!(communities.comes_after(&mut progress).now_or_never(), None);
        // Whoever asks for the next has stored that.
        assert_eq!(channels.next().now_or_never(), None);
        assert_eq!(communities.comes_after(&mut progress).now_or_never(), Some(()));

        // The next channels do not get what these have stored.
        let (to_channels, channels) = queue::<&str>(&device.unstored, Keeper::Channels);
        let mut progress = to_channels.progress();
        assert_eq!(communities.comes_after(&mut progress).now_or_never(), Some(()));
        // Nobody waits for those that have ended.
        let two = next(&mut device).await;
        to_communities.send(two, "two");
        assert_eq!(communities.next().await, Some("two"));
        assert_eq!(communities.comes_after(&mut progress).now_or_never(), None);
        drop(channels);
        assert_eq!(communities.comes_after(&mut progress).now_or_never(), Some(()));
    }

    /// The archive has a message once everybody has stored what came with it.
    /// Until then the notification of it counts.
    #[tokio::test]
    async fn what_was_told_of_counts_until_it_is_stored() {
        let mut device = Device::new().await;
        device.tell_of("$one").await;
        device.send();
        assert_eq!(device.sync().await, [0]);
        device.brought().await;
        for keeper in [Keeper::Identity, Keeper::Communities, Keeper::Channels] {
            device.store(keeper).await;
            assert_eq!(device.missing().await, 1);
        }
        // This one may come with the next sync.
        device.tell_of("$two").await;
        device.store(Keeper::Chats).await;
        assert_eq!(device.missing().await, 1);

        // That one brings something else.
        device.send();
        assert_eq!(device.sync().await, [1]);
        device.brought().await;
        // And after that there is nothing for the third.
        device.tell_of("$three").await;
        assert_eq!(device.sync().await, [0; 0]);
        device.brought().await;
        assert_eq!(device.missing().await, 2);
        for keeper in ALL {
            assert_eq!(device.missing().await, 2);
            device.store(keeper).await;
        }
        assert_eq!(device.missing().await, 0);
        device.tell_of("$four").await;
        device.brought().await;
        assert_eq!(device.missing().await, 0);
    }

    /// More than the next modules could get here comes again with the next
    /// start.
    #[tokio::test]
    async fn too_much_waits_for_the_next_start() {
        let mut device = Device::new().await;
        let most = MOST as u64;
        device.tell_of("$one").await;
        for _ in 0..=most {
            device.send();
            device.sync().await;
        }
        device.brought().await;
        assert_eq!(device.left(Keeper::Chats), (1..=most).collect::<Vec<_>>());
        for keeper in ALL {
            device.store(keeper).await;
            assert_eq!(device.left(keeper), [0; 0]);
        }
        device.brought().await;
        assert_eq!(device.missing().await, 1);
        device = device.restart().await;
        assert_eq!(device.sync().await, (0..=most).collect::<Vec<_>>());
    }

    /// Has a module take in something that fails with `code` the first
    /// `failures` times, and gives the outcome, how often it was asked and how
    /// long all of that took.
    async fn insisted(code: &'static str, failures: u32) -> (Result<()>, u32, Duration) {
        let (clock, asked) = (ManualClock::default(), Cell::new(0));
        let before = clock.now();
        let takes_in = || {
            asked.set(asked.get() + 1);
            ready(match asked.get() > failures {
                true => Ok(()),
                false => Err(UsirError::new(ErrorKind::Conflict, code, "it cannot be stored")),
            })
        };
        let time = async {
            loop {
                tokio::task::yield_now().await;
                clock.advance_to_next();
            }
        };
        let done = tokio::select! {
            done = insist(&clock, takes_in) => done,
            () = time => unreachable!("it goes on for ever"),
        };
        (done, asked.get(), clock.now().saturating_duration_since(before))
    }

    #[tokio::test]
    async fn only_a_full_phone_is_waited_for() {
        for code in [codes::STORAGE_FULL, codes::BUSY] {
            let (done, asked, took) = insisted(code, 8).await;
            done.unwrap();
            let waits = 1 + 2 + 4 + 8 + 16 + 32 + 60 + 60;
            assert_eq!((asked, took), (9, Duration::from_secs(waits)), "{code}");
        }
        let (done, asked, took) = insisted(codes::UNREADABLE, 3).await;
        done.unwrap();
        assert_eq!((asked, took), (4, Duration::from_secs(1 + 2 + 4)));
        let (done, asked, _) = insisted(codes::UNREADABLE, 4).await;
        assert_eq!((done.unwrap_err().code.as_str(), asked), (codes::UNREADABLE, 4));
    }
}
