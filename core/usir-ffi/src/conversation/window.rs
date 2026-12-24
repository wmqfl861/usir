// SPDX-License-Identifier: AGPL-3.0-only

//! A stretch of the messages of a conversation, as the app shows it
//! ([`crate::api::conversation::MessageWindow`]).
//!
//! The archive has the messages, and a [`Timeline`] says how each of them
//! shows. After every change that can concern the window it reads its stretch
//! of the archive once more, makes anew what shows differently now, and tells
//! its listeners what has changed. So there is one way for all that can
//! happen: a message comes in, moves, gets another ID or goes away, somebody
//! has another name, messages come in at a gap.
//!
//! What there is of the account ends whenever the user logs in or out
//! ([`Online::follow`]), and whoever keeps the archive for longer keeps the
//! account from being deleted. So a window has only what it shows
//! ([`Shared`]). The archive belongs to a [`Run`], which can be dropped
//! wherever it waits; then another one begins with what there is of the
//! account by now, and looks at the whole stretch first. Two things make that
//! work: a run changes what the window has at once, without waiting in
//! between, and what the app waits for is part of it
//! ([`WindowEdge::Loading`]), for the next run to go on with.

use std::collections::{HashMap, HashSet};
use std::future::{Future, pending};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::future::BoxFuture;
use futures::stream::FuturesUnordered;
use futures::{FutureExt, StreamExt};
use tokio::sync::Notify;
#[cfg(doc)]
use usir_core::Online;
use usir_core::online::Present;
use usir_types::archive::{ArchiveChange, MessageRecord, Window as Part};
use usir_types::{Clock, ErrorKind, MessageId, Timestamp, UsirError};

use super::timeline::{Anew, Shown, Timeline, each_unread, none_if_gone};
use crate::api::conversation::{
    GapState, TimelineDiff, TimelineItem, WindowEdge, WindowEdges, WindowPlace, WindowStart,
};
use crate::core::{Core, Working};
use crate::lists::{ListChange, changes};

const SIZE: Size = Size { limit: 300, batch: 100 };

/// How many commits are looked at together when there are many.
const AT_ONCE: usize = 64;

/// How long until an archive is read again that could not be.
const READ_AGAIN: Duration = Duration::from_secs(5);

/// How much a window has.
#[derive(Clone, Copy)]
struct Size {
    /// How many messages at most.
    limit: usize,
    /// How many when it opens, and how many more come at a time.
    batch: usize,
}

/// An open window. It closes when this is dropped.
pub(crate) struct Window {
    shared: Arc<Shared>,
    _run: Working,
}

impl Window {
    /// Opens a window on what `timeline` makes of whatever there is of the
    /// account, which is `None` without one. The window goes on with the next
    /// one for as long as it is open.
    pub(crate) async fn open<T, F>(
        core: &Core,
        start: WindowStart,
        timeline: impl Fn(Present) -> F + Send + 'static,
    ) -> Result<Self, UsirError>
    where
        T: Timeline + 'static,
        F: Future<Output = Option<T>> + Send + 'static,
    {
        let now = timeline(core.online.present().await?).await;
        let shared = Shared::open(&now.ok_or_else(UsirError::no_session)?, start, SIZE).await?;
        let shared = Arc::new(shared);
        let runs = core.online.follow({
            let (shared, clock) = (shared.clone(), core.clock.clone());
            move |present| {
                let (timeline, shared, clock) = (timeline(present), shared.clone(), clock.clone());
                let run = async move {
                    match timeline.await {
                        Some(timeline) => Run::new(&shared, &timeline).go(&*clock).await,
                        None => shared.rest().await,
                    }
                };
                run.into_stream()
            }
        });
        Ok(Self::with(core, shared, runs.for_each(async |()| {})))
    }

    /// Opens a window on something that stays as it is.
    pub(crate) async fn open_kept<T>(core: &Core, start: WindowStart, timeline: T) -> Result<Self, UsirError>
    where
        T: Timeline + 'static,
    {
        let shared = Arc::new(Shared::open(&timeline, start, SIZE).await?);
        let run = {
            let (shared, clock) = (shared.clone(), core.clock.clone());
            async move { Run::new(&shared, &timeline).go(&*clock).await }
        };
        Ok(Self::with(core, shared, run))
    }

    fn with(core: &Core, shared: Arc<Shared>, run: impl Future<Output = ()> + Send + 'static) -> Self {
        let work = {
            let shared = shared.clone();
            async move {
                run.await;
                shared.close();
            }
        };
        Self {
            shared,
            _run: Working(core.runtime.spawn(work).abort_handle()),
        }
    }

    /// Where the user starts to read.
    pub(crate) fn place(&self) -> WindowPlace {
        self.shared.lock().place.clone()
    }

    /// Gives `listener` the items and then every change of them, until it
    /// answers that nobody listens any more.
    pub(crate) fn items(&self, listener: impl Fn(Vec<TimelineDiff>) -> bool + Send + 'static) {
        self.shared.items(listener);
    }

    /// Gives `listener` what lies beyond the ends and then every change of
    /// that, after the change of the items that it goes with.
    pub(crate) fn edges(&self, listener: impl Fn(WindowEdges) -> bool + Send + 'static) {
        self.shared.edges(listener);
    }

    /// See [`MessageWindow::load_older`].
    ///
    /// [`MessageWindow::load_older`]: crate::api::conversation::MessageWindow::load_older
    pub(crate) async fn load_older(&self) {
        self.shared.load(Side::Older).await;
    }

    /// See [`MessageWindow::load_newer`].
    ///
    /// [`MessageWindow::load_newer`]: crate::api::conversation::MessageWindow::load_newer
    pub(crate) async fn load_newer(&self) {
        self.shared.load(Side::Newer).await;
    }

    /// See [`MessageWindow::fill_gap`].
    ///
    /// [`MessageWindow::fill_gap`]: crate::api::conversation::MessageWindow::fill_gap
    pub(crate) async fn fill_gap(&self, gap_id: String) {
        self.shared.fill_gap(gap_id).await;
    }
}

/// One of the two ends of a window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Older,
    Newer,
}

impl Side {
    fn of(self, edges: &mut WindowEdges) -> &mut WindowEdge {
        match self {
            Self::Older => &mut edges.older,
            Self::Newer => &mut edges.newer,
        }
    }
}

/// What a window has, for whoever works on it and whoever listens to it.
struct Shared {
    size: Size,
    /// How far the user had read when it opened ([`Timeline::read_up_to`]).
    read: Option<Timestamp>,
    inner: Mutex<Inner>,
    /// The app wants something.
    asked: Notify,
    /// Something may have come that the app waits for.
    answered: Notify,
}

type Listener<T> = Box<dyn Fn(T) -> bool + Send>;

struct Inner {
    place: WindowPlace,
    /// Whether messages are missing where the unread ones begin: another one
    /// is the first when some of them come.
    begins_with_gap: bool,
    /// The messages of the stretch, the oldest first.
    entries: Vec<Arc<Entry>>,
    /// The gaps that are not just open.
    gaps: HashMap<String, GapState>,
    edges: WindowEdges,
    /// What the listeners have.
    items: Vec<TimelineItem>,
    told_edges: WindowEdges,
    item_listeners: Vec<Listener<Vec<TimelineDiff>>>,
    edge_listeners: Vec<Listener<WindowEdges>>,
    /// Nothing comes any more, because the core library closes.
    is_closed: bool,
}

/// A message of a stretch.
struct Entry {
    record: MessageRecord,
    shown: Option<Shown>,
}

/// Where a message stands in the timeline.
type Place<'a> = (Timestamp, &'a MessageId);

fn place(record: &MessageRecord) -> Place<'_> {
    (record.timestamp, &record.id)
}

/// What tells the items of a window apart.
pub(crate) fn item_id(item: &TimelineItem) -> &str {
    match item {
        TimelineItem::Message { message } => &message.message_id,
        TimelineItem::Note { id, .. } | TimelineItem::Gap { id, .. } => id,
    }
}

impl From<ListChange<TimelineItem>> for TimelineDiff {
    fn from(change: ListChange<TimelineItem>) -> Self {
        match change {
            ListChange::Reset { items } => Self::Reset { items },
            ListChange::Insert { index, item } => Self::Insert { index, item },
            ListChange::Update { index, item } => Self::Update { index, item },
            ListChange::Remove { index } => Self::Remove { index },
        }
    }
}

impl Inner {
    /// The items as they are now.
    fn shown(&self) -> Vec<TimelineItem> {
        let mut ids = HashSet::new();
        let shown = self.entries.iter().filter_map(|entry| entry.shown.as_ref());
        // One that moves or gets another ID may be there twice for a moment.
        let once = shown.filter(|shown| ids.insert(item_id(&shown.item)));
        once.map(|shown| match &shown.item {
            TimelineItem::Gap { id, state } => TimelineItem::Gap {
                id: id.clone(),
                state: self.gaps.get(id).unwrap_or(state).clone(),
            },
            item => item.clone(),
        })
        .collect()
    }

    /// Tells the listeners what is new: the items first, and then what lies
    /// beyond them.
    fn tell(&mut self) {
        let items = self.shown();
        let news = changes(&self.items, &items, item_id);
        if !news.is_empty() {
            let batch: Vec<TimelineDiff> = news.into_iter().map(Into::into).collect();
            self.item_listeners.retain(|listener| listener(batch.clone()));
            self.items = items;
        }
        if self.edges != self.told_edges {
            let edges = &self.edges;
            self.edge_listeners.retain(|listener| listener(edges.clone()));
            self.told_edges = edges.clone();
        }
    }
}

impl Shared {
    /// A window on `timeline` that begins where `start` says.
    async fn open<T: Timeline>(timeline: &T, start: WindowStart, size: Size) -> Result<Self, UsirError> {
        let look = Look { timeline, size };
        let read = timeline.read_up_to().await?;
        let unread = look.unread(read).await?;
        let target = match start {
            WindowStart::Latest => None,
            WindowStart::FirstUnread => unread.first.clone(),
            WindowStart::FirstMention => match &unread.first {
                Some(first) => look.first_mention(first).await?.or_else(|| unread.first.clone()),
                None => None,
            },
            WindowStart::Message { message_id } => {
                let found = timeline.find(&message_id).await?;
                Some(found.ok_or_else(|| UsirError::not_found("no such message"))?)
            }
        };
        let place = WindowPlace {
            message_id: look.id_of(target.as_ref()).await?,
            first_unread: look.id_of(unread.first.as_ref()).await?,
        };
        let stretch = match target {
            Some(target) => look.around(target).await?,
            None => look.latest().await?,
        };
        let entries = look.entries(stretch.records, &[], &Due::default()).await?;
        let mut edges = WindowEdges {
            older: WindowEdge::More,
            newer: WindowEdge::More,
        };
        stretch.older.settle(&mut edges.older);
        stretch.newer.settle(&mut edges.newer);
        let mut inner = Inner {
            place,
            begins_with_gap: unread.begins_with_gap,
            entries,
            gaps: HashMap::new(),
            told_edges: edges.clone(),
            edges,
            items: Vec::new(),
            item_listeners: Vec::new(),
            edge_listeners: Vec::new(),
            is_closed: false,
        };
        inner.items = inner.shown();
        Ok(Self {
            size,
            read,
            inner: Mutex::new(inner),
            asked: Notify::new(),
            answered: Notify::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn items(&self, listener: impl Fn(Vec<TimelineDiff>) -> bool + Send + 'static) {
        let mut inner = self.lock();
        let all = TimelineDiff::Reset {
            items: inner.items.clone(),
        };
        if listener(vec![all]) && !inner.is_closed {
            inner.item_listeners.push(Box::new(listener));
        }
    }

    fn edges(&self, listener: impl Fn(WindowEdges) -> bool + Send + 'static) {
        let mut inner = self.lock();
        if listener(inner.told_edges.clone()) && !inner.is_closed {
            inner.edge_listeners.push(Box::new(listener));
        }
    }

    /// Changes something of the window, all at once, and tells whoever listens
    /// or waits.
    fn change(&self, change: impl FnOnce(&mut Inner)) {
        let mut inner = self.lock();
        change(&mut inner);
        inner.tell();
        drop(inner);
        self.answered.notify_waiters();
    }

    /// Waits until something is so of the window.
    async fn until(&self, is_so: impl Fn(&mut Inner) -> bool) {
        loop {
            // From before the look, which so misses nothing.
            let answered = self.answered.notified();
            if is_so(&mut self.lock()) {
                return;
            }
            answered.await;
        }
    }

    fn is_loading(&self, side: Side) -> bool {
        *side.of(&mut self.lock().edges) == WindowEdge::Loading
    }

    async fn load(&self, side: Side) {
        let begins = |inner: &mut Inner| {
            let edge = side.of(&mut inner.edges);
            let begins = matches!(edge, WindowEdge::More | WindowEdge::Failed { .. });
            if begins && !inner.is_closed {
                *edge = WindowEdge::Loading;
                inner.tell();
                return true;
            }
            false
        };
        if !begins(&mut self.lock()) {
            return;
        }
        self.asked.notify_one();
        self.until(|inner| *side.of(&mut inner.edges) != WindowEdge::Loading)
            .await;
    }

    async fn fill_gap(&self, gap_id: String) {
        let begins = |inner: &mut Inner| {
            let is_it = |item: &TimelineItem| match item {
                TimelineItem::Gap { id, state } => *id == gap_id && *state != GapState::Loading,
                _ => false,
            };
            let begins = inner.items.iter().any(is_it) && !inner.is_closed;
            if begins {
                inner.gaps.insert(gap_id.clone(), GapState::Loading);
                inner.tell();
            }
            begins
        };
        if !begins(&mut self.lock()) {
            return;
        }
        self.asked.notify_one();
        self.until(|inner| inner.gaps.get(&gap_id) != Some(&GapState::Loading))
            .await;
    }

    /// Nothing that the app waits for comes.
    fn refuse(&self, error: &UsirError) {
        self.change(|inner| {
            for side in [Side::Older, Side::Newer] {
                let edge = side.of(&mut inner.edges);
                if *edge == WindowEdge::Loading {
                    *edge = WindowEdge::Failed { error: error.clone() };
                }
            }
            for state in inner.gaps.values_mut() {
                if *state == GapState::Loading {
                    *state = GapState::Failed { error: error.clone() };
                }
            }
        });
    }

    /// There is no account. The window stays as it is.
    async fn rest(&self) {
        loop {
            self.refuse(&UsirError::no_session());
            self.asked.notified().await;
        }
    }

    /// Nothing comes any more, and whoever listens hears that.
    fn close(&self) {
        self.lock().is_closed = true;
        self.refuse(&UsirError::closed("the app is closing"));
        let mut inner = self.lock();
        inner.item_listeners.clear();
        inner.edge_listeners.clear();
    }
}

/// What has to be looked at again.
#[derive(Default)]
struct Due {
    /// Which messages the stretch has.
    stretch: bool,
    /// How all of them show.
    all: bool,
    /// How these show, and those that quote them.
    messages: HashSet<MessageId>,
}

impl Due {
    fn everything() -> Self {
        Self {
            stretch: true,
            all: true,
            messages: HashSet::new(),
        }
    }

    fn is_nothing(&self) -> bool {
        !self.stretch && !self.all && self.messages.is_empty()
    }

    fn note<T: Timeline>(&mut self, timeline: &T, change: &ArchiveChange) {
        let ours = timeline.conversation();
        match change {
            ArchiveChange::MessageAdded { conversation, id }
            | ArchiveChange::MessageUpdated { conversation, id }
            | ArchiveChange::MessageDeleted { conversation, id }
                if conversation == ours =>
            {
                self.stretch = true;
                self.messages.insert(id.clone());
            }
            ArchiveChange::ConversationDeleted { id } if id == ours => self.stretch = true,
            _ => {}
        }
        self.add(timeline.about(change));
    }

    fn add(&mut self, anew: Anew) {
        match anew {
            Anew::Nothing => {}
            Anew::Message(id) => drop(self.messages.insert(id)),
            Anew::All => self.all = true,
        }
    }

    fn has(&self, entry: &Entry) -> bool {
        let quotes = entry.shown.as_ref().and_then(|shown| shown.quotes.as_ref());
        self.all || self.messages.contains(&entry.record.id) || quotes.is_some_and(|id| self.messages.contains(id))
    }
}

/// Some of the timeline, without anything missing in between.
struct Stretch {
    records: Vec<MessageRecord>,
    older: Beyond,
    newer: Beyond,
}

/// What a look at the archive says about what lies beyond an end.
enum Beyond {
    /// Nothing new.
    AsBefore,
    /// There is something, which the window does not take in.
    Something,
    /// It is like this from now on.
    Now(WindowEdge),
}

impl Beyond {
    fn settle(self, edge: &mut WindowEdge) {
        match self {
            // What the app waits for, or was told about, stays.
            Self::Something if matches!(edge, WindowEdge::End { .. }) => *edge = WindowEdge::More,
            Self::AsBefore | Self::Something => {}
            Self::Now(now) => *edge = now,
        }
    }
}

/// Where the messages begin that the user has not read.
#[derive(Default)]
struct Unread {
    /// The first item: a message, or a gap in which there can be some.
    first: Option<MessageRecord>,
    /// Whether messages are missing there. The app sees no gap before the
    /// first message that it has ([`Timeline::start`]).
    begins_with_gap: bool,
}

/// Reads the archive for a window.
struct Look<'a, T> {
    timeline: &'a T,
    size: Size,
}

impl<T: Timeline> Look<'_, T> {
    async fn read(&self, part: Part) -> Result<Vec<MessageRecord>, UsirError> {
        let archive = self.timeline.archive();
        archive.messages(self.timeline.conversation(), part).await
    }

    /// What lies before the first message that the archive has.
    async fn beginning(&self) -> Result<WindowEdge, UsirError> {
        Ok(match self.timeline.start().await? {
            Some(start) => WindowEdge::End { start: Some(start) },
            None => WindowEdge::More,
        })
    }

    /// What the app calls a message.
    async fn id_of(&self, record: Option<&MessageRecord>) -> Result<Option<String>, UsirError> {
        let shown = match record {
            Some(record) => self.timeline.show(record).await?,
            None => None,
        };
        Ok(shown.map(|shown| item_id(&shown.item).to_owned()))
    }

    /// What the user has not read: what comes after `read`, or if nobody knows
    /// that, as many as the archive counts.
    async fn unread(&self, read: Option<Timestamp>) -> Result<Unread, UsirError> {
        let mut unread = Unread::default();
        let Some(position) = read else {
            each_unread(self.timeline, self.size.batch, |record| unread.first = Some(record)).await?;
            return Ok(unread);
        };
        let limit = self.size.batch;
        let mut part = Part::Since { position, limit };
        loop {
            let records = none_if_gone(self.read(part).await)?;
            let Some(last) = records.last() else {
                return Ok(unread);
            };
            let anchor = last.id.clone();
            for record in records {
                let is_gap = self.timeline.is_gap(&record);
                unread.begins_with_gap |= is_gap;
                let is_first = match is_gap {
                    true => self.timeline.show(&record).await?.is_some(),
                    false => self.timeline.is_unread_at_first(&record),
                };
                if is_first {
                    unread.first = Some(record);
                    return Ok(unread);
                }
            }
            part = Part::After { anchor, limit };
        }
    }

    /// The first message from `unread` on that mentions the user.
    async fn first_mention(&self, unread: &MessageRecord) -> Result<Option<MessageRecord>, UsirError> {
        let is_one = |record: &MessageRecord| self.timeline.mentions_me(record);
        let mut records = vec![unread.clone()];
        loop {
            let anchor = records.last().map(|last| last.id.clone());
            if let Some(found) = records.into_iter().find(is_one) {
                return Ok(Some(found));
            }
            let Some(anchor) = anchor else {
                return Ok(None);
            };
            let limit = self.size.batch;
            records = none_if_gone(self.read(Part::After { anchor, limit }).await)?;
        }
    }

    /// The end of the timeline; nothing for a conversation that is not there.
    async fn latest(&self) -> Result<Stretch, UsirError> {
        let limit = self.size.batch + 1;
        let mut records = none_if_gone(self.read(Part::Latest { limit }).await)?;
        let has_more = records.len() == limit;
        if has_more {
            records.remove(0);
        }
        Ok(Stretch {
            records,
            older: Beyond::Now(match has_more {
                true => WindowEdge::More,
                false => self.beginning().await?,
            }),
            newer: Beyond::Now(WindowEdge::End { start: None }),
        })
    }

    /// The part of the timeline with `target` in the middle, or as near to
    /// that as there are others.
    async fn around(&self, target: MessageRecord) -> Result<Stretch, UsirError> {
        let limit = self.size.batch;
        // If it goes away just now, the first look of the run finds the rest.
        let anchor = target.id.clone();
        let mut older = none_if_gone(self.read(Part::Before { anchor, limit }).await)?;
        let anchor = target.id.clone();
        let mut newer = none_if_gone(self.read(Part::After { anchor, limit }).await)?;
        let others = limit - 1;
        let behind = newer.len().min(others / 2);
        let ahead = older.len().min(others - behind);
        let behind = newer.len().min(others - ahead);
        let (has_older, has_newer) = (older.len() > ahead, newer.len() > behind);
        newer.truncate(behind);
        let mut records = older.split_off(older.len() - ahead);
        records.push(target);
        records.append(&mut newer);
        Ok(Stretch {
            records,
            older: Beyond::Now(match has_older {
                true => WindowEdge::More,
                false => self.beginning().await?,
            }),
            newer: Beyond::Now(match has_newer {
                true => WindowEdge::More,
                false => WindowEdge::End { start: None },
            }),
        })
    }

    /// The stretch of `before`, as the archive has it now: what is between its
    /// ends, and what has come beyond one where there was nothing.
    async fn again(&self, before: &[Arc<Entry>], edges: &WindowEdges) -> Result<Stretch, UsirError> {
        let bound = |entry: Option<&Arc<Entry>>, edge: &WindowEdge| {
            let entry = entry.filter(|_| !matches!(edge, WindowEdge::End { .. }))?;
            Some((entry.record.timestamp, entry.record.id.clone()))
        };
        let (from, to) = (bound(before.first(), &edges.older), bound(before.last(), &edges.newer));
        let is_in = |record: &MessageRecord| {
            let place = place(record);
            from.as_ref().is_none_or(|(at, id)| (*at, id) <= place)
                && to.as_ref().is_none_or(|(at, id)| place <= (*at, id))
        };
        let limit = 2 * self.size.limit;
        for (index, entry) in before.iter().enumerate() {
            // One that is still where it was says where the stretch is.
            let id = &entry.record.id;
            let now = self
                .timeline
                .archive()
                .message(self.timeline.conversation(), id)
                .await?;
            let Some(now) = now.filter(|now| place(now) == place(&entry.record)) else {
                continue;
            };
            let is_first = index == 0 && from.is_some();
            let anchor = id.clone();
            let older = match is_first {
                true => Ok(Vec::new()),
                false => self.read(Part::Before { anchor, limit }).await,
            };
            let anchor = id.clone();
            let newer = self.read(Part::After { anchor, limit }).await;
            let (older, newer) = match (older, newer) {
                (Ok(older), Ok(newer)) => (older, newer),
                (Err(error), _) | (_, Err(error)) if error.kind == ErrorKind::NotFound => continue,
                (Err(error), _) | (_, Err(error)) => return Err(error),
            };
            let has_newer = newer.last().is_some_and(|last| !is_in(last));
            let all = older.into_iter().chain([now]).chain(newer);
            let mut records: Vec<_> = all.filter(is_in).collect();
            // It cuts at every end at which there is more than this has read.
            let (cuts_older, cuts_newer) = cut(&mut records, before, self.size.limit);
            return Ok(Stretch {
                records,
                older: match cuts_older {
                    true => Beyond::Something,
                    false => Beyond::AsBefore,
                },
                newer: match has_newer || cuts_newer {
                    true => Beyond::Something,
                    false => Beyond::Now(WindowEdge::End { start: None }),
                },
            });
        }
        self.latest().await
    }

    /// How `records` show. Those that `before` has already, and that are not
    /// `due`, show as before.
    async fn entries(
        &self,
        records: Vec<MessageRecord>,
        before: &[Arc<Entry>],
        due: &Due,
    ) -> Result<Vec<Arc<Entry>>, UsirError> {
        let known: HashMap<_, _> = before.iter().map(|entry| (&entry.record.id, entry)).collect();
        let mut entries = Vec::with_capacity(records.len());
        for record in records {
            let as_before = known
                .get(&record.id)
                .filter(|entry| entry.record == record && !due.has(entry));
            entries.push(match as_before {
                Some(entry) => Arc::clone(entry),
                None => {
                    let shown = self.timeline.show(&record).await?;
                    Arc::new(Entry { record, shown })
                }
            });
        }
        Ok(entries)
    }
}

/// Takes off what is too much, and says at which ends: what has come there
/// since `before`, and otherwise what lies furthest from what has come.
fn cut(records: &mut Vec<MessageRecord>, before: &[Arc<Entry>], limit: usize) -> (bool, bool) {
    let known: HashSet<_> = before.iter().map(|entry| &entry.record.id).collect();
    let is_new = |record: &MessageRecord| !known.contains(&record.id);
    let all = records.len();
    let (mut from, mut to) = (0, all);
    while to - from > limit && is_new(&records[to - 1]) {
        to -= 1;
    }
    while to - from > limit && is_new(&records[from]) {
        from += 1;
    }
    let first = records[from..to].iter().position(is_new).map_or(from, |at| from + at);
    let last = records[from..to]
        .iter()
        .rposition(is_new)
        .map_or(to, |at| from + at + 1);
    while to - from > limit {
        match first.saturating_sub(from) > to.saturating_sub(last) {
            true => from += 1,
            false => to -= 1,
        }
    }
    records.truncate(to);
    records.drain(..from);
    (from > 0, to < all)
}

/// The work on a window for as long as there is the same of the account.
struct Run<'a, T> {
    shared: &'a Shared,
    look: Look<'a, T>,
    due: Due,
    /// Asks the server for something older.
    fetch: Option<BoxFuture<'a, Result<(), UsirError>>>,
    /// The server has just been asked for something older.
    has_fetched: bool,
    /// Ask the server for what is missing at gaps.
    fills: FuturesUnordered<BoxFuture<'a, Filled>>,
    /// The gaps that these are for.
    filling: HashSet<String>,
    /// What became of some, after which the stretch has to be read again.
    filled: Vec<Filled>,
}

/// What became of a gap.
type Filled = (String, Result<(), UsirError>);

impl<'a, T: Timeline> Run<'a, T> {
    fn new(shared: &'a Shared, timeline: &'a T) -> Self {
        Self {
            shared,
            look: Look {
                timeline,
                size: shared.size,
            },
            due: Due::everything(),
            fetch: None,
            has_fetched: false,
            fills: FuturesUnordered::new(),
            filling: HashSet::new(),
            filled: Vec::new(),
        }
    }

    /// Goes on until the archive closes.
    async fn go(mut self, clock: &dyn Clock) {
        let timeline = self.look.timeline;
        // From before the first look, which so misses nothing.
        let mut commits = timeline.archive().changes().ready_chunks(AT_ONCE);
        let mut news = timeline.news().ready_chunks(AT_ONCE).fuse();
        loop {
            let is_behind = match self.catch_up().await {
                Ok(()) => false,
                Err(error) => {
                    self.shared.refuse(&error);
                    true
                }
            };
            let fetched = async {
                match &mut self.fetch {
                    Some(fetch) => fetch.await,
                    None => pending().await,
                }
            };
            tokio::select! {
                biased;
                commits = commits.next() => {
                    let Some(commits) = commits else {
                        return;
                    };
                    for change in commits.iter().flatten() {
                        self.due.note(timeline, change);
                    }
                }
                Some(news) = news.next() => {
                    for anew in news {
                        self.due.add(anew);
                    }
                }
                fetched = fetched => {
                    self.fetch = None;
                    match fetched {
                        Ok(()) => {
                            self.due.stretch = true;
                            self.has_fetched = true;
                        }
                        Err(error) => self.not_loaded(Side::Older, error),
                    }
                }
                Some(filled) = self.fills.next() => {
                    self.due.stretch = true;
                    self.filling.remove(&filled.0);
                    self.filled.push(filled);
                }
                () = self.shared.asked.notified() => {}
                () = clock.sleep(READ_AGAIN), if is_behind => {}
            }
        }
    }

    /// Does all that is due, and all that the app waits for as far as the
    /// archive has it.
    async fn catch_up(&mut self) -> Result<(), UsirError> {
        let mut was_gone = false;
        loop {
            if !self.due.is_nothing() {
                self.look_again().await?;
                self.due = Due::default();
            }
            for (gap, filled) in self.filled.drain(..) {
                self.shared.change(|inner| match filled {
                    // It is open again, or not there any more.
                    Ok(()) => drop(inner.gaps.remove(&gap)),
                    Err(error) => drop(inner.gaps.insert(gap, GapState::Failed { error })),
                });
            }
            self.fill_gaps();
            let mut is_gone = false;
            for side in [Side::Older, Side::Newer] {
                match self.load(side).await {
                    Ok(()) => {}
                    // The message that it was to go on from.
                    Err(error) if error.kind == ErrorKind::NotFound && !was_gone => is_gone = true,
                    Err(error) => self.not_loaded(side, error),
                }
            }
            if !is_gone {
                return Ok(());
            }
            was_gone = true;
            self.due.stretch = true;
        }
    }

    /// Has the window show what the archive has now.
    async fn look_again(&mut self) -> Result<(), UsirError> {
        let (before, edges, begins_with_gap) = {
            let inner = self.shared.lock();
            (inner.entries.clone(), inner.edges.clone(), inner.begins_with_gap)
        };
        let stretch = match self.due.stretch {
            true => self.look.again(&before, &edges).await?,
            false => Stretch {
                records: before.iter().map(|entry| entry.record.clone()).collect(),
                older: Beyond::AsBefore,
                newer: Beyond::AsBefore,
            },
        };
        if self.due.stretch {
            // How the first of all messages shows can depend on being that.
            let (was_first, is_first) = (before.first().map(|entry| &entry.record), stretch.records.first());
            let first = [was_first, is_first].into_iter().flatten();
            self.due.messages.extend(first.map(|record| record.id.clone()));
        }
        let mut entries = self.look.entries(stretch.records, &before, &self.due).await?;
        let (mut older, mut newer) = (stretch.older, stretch.newer);
        if show_nothing(&entries) {
            // Nobody looks at this part any more.
            let latest = self.look.latest().await?;
            entries = self.look.entries(latest.records, &before, &self.due).await?;
            (older, newer) = (latest.older, latest.newer);
        }
        // Some of what was missing where the unread ones begin may be here.
        let unread = match begins_with_gap && self.due.stretch {
            true => {
                let unread = self.look.unread(self.shared.read).await?;
                Some((self.look.id_of(unread.first.as_ref()).await?, unread.begins_with_gap))
            }
            false => None,
        };
        self.shared.change(|inner| {
            inner.entries = entries;
            older.settle(&mut inner.edges.older);
            newer.settle(&mut inner.edges.newer);
            if let Some((first, begins_with_gap)) = unread {
                let place = &mut inner.place;
                if place.message_id.is_some() && place.message_id == place.first_unread {
                    place.message_id.clone_from(&first);
                }
                place.first_unread = first;
                inner.begins_with_gap = begins_with_gap;
            }
        });
        Ok(())
    }

    fn not_loaded(&self, side: Side, error: UsirError) {
        self.shared.change(|inner| {
            let edge = side.of(&mut inner.edges);
            if *edge == WindowEdge::Loading {
                *edge = WindowEdge::Failed { error };
            }
        });
    }

    fn fill_gaps(&mut self) {
        let inner = self.shared.lock();
        for (gap, state) in &inner.gaps {
            if *state == GapState::Loading && self.filling.insert(gap.clone()) {
                let (timeline, gap) = (self.look.timeline, gap.clone());
                let fill = async move {
                    let filled = timeline.fill_gap(&gap).await;
                    (gap, filled)
                };
                self.fills.push(fill.boxed());
            }
        }
    }

    /// Brings what the app waits for at an end; from the archive, or if that
    /// has nothing, from the server a little later.
    async fn load(&mut self, side: Side) -> Result<(), UsirError> {
        while self.shared.is_loading(side) {
            match side {
                Side::Newer => self.load_newer().await?,
                Side::Older if self.fetch.is_some() => return Ok(()),
                Side::Older => {
                    let has_fetched = std::mem::take(&mut self.has_fetched);
                    if self.load_older().await? {
                        continue;
                    }
                    match self.look.beginning().await? {
                        WindowEdge::More if !has_fetched => {
                            self.fetch = Some(self.look.timeline.fetch_older().boxed());
                        }
                        edge => self.shared.change(|inner| inner.edges.older = edge),
                    }
                }
            }
        }
        Ok(())
    }

    /// Takes in what the archive has before the stretch; `false` when it has
    /// nothing there.
    async fn load_older(&mut self) -> Result<bool, UsirError> {
        let mut before = self.shared.lock().entries.clone();
        let Some(first) = before.first() else {
            return Ok(false);
        };
        let (anchor, limit) = (first.record.id.clone(), self.shared.size.batch + 1);
        let mut records = self.look.read(Part::Before { anchor, limit }).await?;
        if records.is_empty() {
            return Ok(false);
        }
        let has_more = records.len() == limit;
        if has_more {
            records.remove(0);
        }
        let mut entries = self.look.entries(records, &[], &Due::default()).await?;
        let edge = match has_more {
            true => WindowEdge::More,
            false => self.look.beginning().await?,
        };
        let edge = still_loading_if_nothing_shows(edge, &entries);
        entries.append(&mut before);
        let is_cut = entries.len() > self.shared.size.limit;
        entries.truncate(self.shared.size.limit);
        self.shared.change(|inner| {
            inner.entries = entries;
            inner.edges.older = edge;
            if is_cut {
                Beyond::Something.settle(&mut inner.edges.newer);
            }
        });
        Ok(true)
    }

    /// Takes in what the archive has after the stretch.
    async fn load_newer(&mut self) -> Result<(), UsirError> {
        let mut entries = self.shared.lock().entries.clone();
        let limit = self.shared.size.batch + 1;
        let mut records = match entries.last() {
            Some(last) => {
                let anchor = last.record.id.clone();
                self.look.read(Part::After { anchor, limit }).await?
            }
            // Then the archive has nothing at all.
            None => Vec::new(),
        };
        let has_more = records.len() == limit;
        records.truncate(self.shared.size.batch);
        let mut newer = self.look.entries(records, &[], &Due::default()).await?;
        let edge = match has_more {
            true => still_loading_if_nothing_shows(WindowEdge::More, &newer),
            false => WindowEdge::End { start: None },
        };
        entries.append(&mut newer);
        let too_many = entries.len().saturating_sub(self.shared.size.limit);
        entries.drain(..too_many);
        self.shared.change(|inner| {
            inner.entries = entries;
            inner.edges.newer = edge;
            if too_many > 0 {
                Beyond::Something.settle(&mut inner.edges.older);
            }
        });
        Ok(())
    }
}

/// The edge after some more came: when the app shows none of that, there has
/// to come more still.
fn still_loading_if_nothing_shows(edge: WindowEdge, came: &[Arc<Entry>]) -> WindowEdge {
    match edge {
        WindowEdge::More if show_nothing(came) => WindowEdge::Loading,
        edge => edge,
    }
}

fn show_nothing(entries: &[Arc<Entry>]) -> bool {
    entries.iter().all(|entry| entry.shown.is_none())
}

#[cfg(test)]
mod tests;
