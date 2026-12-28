// SPDX-License-Identifier: AGPL-3.0-only

//! The group files of a community: the messages of a channel of their own
//! that bring one, each as the conversation there shows it.
//!
//! The list has all of them, unlike a conversation, which shows a stretch and
//! waits until the user wants more. So the phone fetches by itself what it
//! does not have yet.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use futures::stream::{BoxStream, unfold};
use futures::{FutureExt, StreamExt};
use tokio::sync::{Notify, watch};
use usir_community::ChannelKind;
use usir_core::online::{Connection, Present};
use usir_types::archive::{ArchiveChange, MessageRecord, Window as Part};
use usir_types::matrix::codes::GAP_REFUSED;
use usir_types::server_api::{ServerApi, Usage};
use usir_types::{CommunityRef, ConversationId, ErrorKind, MessageId, Timestamp, UsirError};

use super::live::{READ_AGAIN, places};
use crate::api::community::{FileSpace, GroupFileListDiff, GroupFilesState, OlderFiles};
use crate::api::conversation::{MessageContent, MessageView, RecalledBy};
use crate::conversation::timeline::{Anew, Timeline};
use crate::conversation::{Messages, Phone, until_answered};
use crate::core::{Core, Working};
use crate::lists::batches;

/// How many commits are looked at together when there are many.
const AT_ONCE: usize = 64;

/// How long until the server is asked again for messages that it did not
/// give, while it can be reached.
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// When the server is asked how much space there is after a file has come or
/// gone, which it counts a moment later: so long after that, and so long
/// after the first time.
const COUNTED_WITHIN: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(8)];

/// The group files of a community that the app has open, for everybody who
/// listens. The phone keeps up with them for as long as this is there.
pub(crate) struct GroupFiles {
    shared: Arc<Shared>,
    _work: Working,
}

struct Shared {
    /// The messages that brought them, the latest first; `None` until they
    /// were read.
    files: watch::Sender<Option<Vec<MessageView>>>,
    state: watch::Sender<GroupFilesState>,
    /// Somebody listens to the list anew.
    asked: Notify,
}

impl GroupFiles {
    pub(crate) fn open(core: &Core, community: &CommunityRef) -> Self {
        let shared = Arc::new(Shared {
            files: watch::Sender::new(None),
            state: watch::Sender::new(GroupFilesState {
                older: OlderFiles::Loading,
                space: None,
            }),
            asked: Notify::new(),
        });
        let runs = core.online.follow({
            let (shared, community, phone) = (shared.clone(), community.clone(), Phone::of(core));
            move |present| {
                let (shared, community, phone) = (shared.clone(), community.clone(), phone.clone());
                async move { shared.run(present, &community, &phone).await }.into_stream()
            }
        });
        let work = core.runtime.spawn(runs.for_each(async |()| {}));
        Self {
            shared,
            _work: Working(work.abort_handle()),
        }
    }

    /// The list. Whoever listens to it wants the older files as well: if they
    /// did not come, the server is asked again.
    pub(crate) fn list(&self) -> BoxStream<'static, Vec<GroupFileListDiff>> {
        self.shared.asked.notify_waiters();
        let mut files = self.shared.files.subscribe();
        files.mark_changed();
        let lists = unfold(files, |mut files| async {
            loop {
                files.changed().await.ok()?;
                let now = files.borrow_and_update().clone();
                if let Some(now) = now {
                    return Some((now, files));
                }
            }
        });
        batches(lists, |file| &file.message_id).boxed()
    }

    pub(crate) fn state(&self) -> watch::Receiver<GroupFilesState> {
        self.shared.state.subscribe()
    }
}

/// Says `now` to whoever listens, if that is new.
fn say<T: PartialEq>(to: &watch::Sender<T>, now: T) {
    to.send_if_modified(|before| {
        let is_new = *before != now;
        *before = now;
        is_new
    });
}

impl Shared {
    /// Keeps up with the files by what there is of the account.
    async fn run(&self, present: Present, community: &CommunityRef, phone: &Phone) {
        let (server, without) = match &present {
            Present::AtWork(modules) => (Some(modules.login.server.clone()), OlderFiles::Loading),
            Present::Kept(_) | Present::Nothing => {
                let error = UsirError::no_session();
                (None, OlderFiles::Failed { error })
            }
        };
        let files = async {
            let mut places = places(present.clone(), community, ChannelKind::Files, &phone.clock);
            let place = loop {
                match places.next().await {
                    Some(Some(place)) => break place,
                    Some(None) => {
                        say(&self.files, Some(Vec::new()));
                        self.note(|state| state.older = without.clone());
                    }
                    None => return,
                }
            };
            drop(places);
            if let Some(messages) = Messages::of(present, place, phone.clone()).await {
                List::new(self, &messages, phone, without).keep_up().await;
            }
        };
        let space = async {
            if let Some(server) = server {
                self.keep_up_with_space(&*server, community, phone).await;
            }
        };
        futures::join!(files, space);
    }

    /// Notes something of what is known besides the list.
    fn note(&self, changes: impl FnOnce(&mut GroupFilesState)) {
        let mut state = self.state.borrow().clone();
        changes(&mut state);
        say(&self.state, state);
    }

    /// Asks the account's server how much space there is, now and whenever a
    /// file has come or gone.
    async fn keep_up_with_space(&self, server: &dyn ServerApi, community: &CommunityRef, phone: &Phone) {
        let ask = async || {
            let usage = until_answered(phone, || server.media_usage(Some(community))).await;
            // It says nothing of a community that it does not know.
            if let Some(space) = usage.and_then(|usage| usage.community) {
                self.note(|state| state.space = Some(space.into()));
            }
        };
        ask().await;
        let mut files = self.files.subscribe();
        // The first list is no news.
        if files.wait_for(Option::is_some).await.is_err() {
            return;
        }
        let mut waits = [].iter();
        loop {
            let wait = waits.next();
            let is_time = async {
                match wait {
                    Some(wait) => phone.clock.sleep(*wait).await,
                    None => pending().await,
                }
            };
            tokio::select! {
                biased;
                changed = files.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    waits = COUNTED_WITHIN.iter();
                }
                () = is_time => ask().await,
            }
        }
    }
}

impl From<Usage> for FileSpace {
    fn from(usage: Usage) -> Self {
        Self {
            used_bytes: usage.used,
            limit_bytes: usage.limit,
        }
    }
}

/// A place in the channel where something is missing, and the message that
/// stands for it in the archive.
type Gap = (Timestamp, MessageId);

/// What the archive does not have of the channel.
#[derive(Clone, Debug, PartialEq)]
enum Missing {
    /// Anything.
    All,
    /// What was at these gaps: nothing when there are none.
    At(BTreeSet<Gap>),
}

/// The work on the list.
struct List<'a> {
    shared: &'a Shared,
    messages: &'a Messages,
    phone: &'a Phone,
    /// How it is with the older files while the archive does not have the
    /// channel.
    without: OlderFiles,
    /// As far as the list goes; `None` until the archive was read.
    missing: watch::Sender<Option<Missing>>,
}

impl<'a> List<'a> {
    fn new(shared: &'a Shared, messages: &'a Messages, phone: &'a Phone, without: OlderFiles) -> Self {
        Self {
            shared,
            messages,
            phone,
            without,
            missing: watch::Sender::new(None),
        }
    }

    /// Goes on until the archive closes.
    async fn keep_up(&self) {
        tokio::select! {
            () = self.follow() => {}
            () = self.fetch() => {}
        }
    }

    /// Has the list show what the archive has.
    async fn follow(&self) {
        // From before the first look, which so misses nothing.
        let mut commits = self.messages.archive().changes().ready_chunks(AT_ONCE);
        let mut news = self.messages.news().ready_chunks(AT_ONCE).fuse();
        let (mut files, mut due) = (Files::default(), Due::everything());
        loop {
            // Most of what comes is about other conversations.
            let is_due = due != Due::default();
            let is_behind = is_due && files.catch_up(self.messages, &due).await.is_err();
            if is_due && !is_behind {
                due = Due::default();
                say(&self.shared.files, Some(files.shown()));
                say(&self.missing, Some(files.missing()));
            }
            tokio::select! {
                commits = commits.next() => {
                    let Some(commits) = commits else {
                        return;
                    };
                    for change in commits.iter().flatten() {
                        due.note(change, self.messages.conversation());
                    }
                }
                Some(news) = news.next() => {
                    for anew in news {
                        due.add(anew);
                    }
                }
                () = self.phone.clock.sleep(READ_AGAIN), if is_behind => {}
            }
        }
    }

    /// Has the archive get what is missing, the latest first.
    async fn fetch(&self) {
        let older = |older| self.shared.note(|state| state.older = older);
        let mut missing = self.missing.subscribe();
        // The server does not have what was at these gaps any more.
        let mut refused = HashSet::new();
        // It failed, and tries again by itself. The app hears of that when
        // something comes.
        let mut is_quiet = false;
        loop {
            let now = missing.borrow_and_update().clone();
            let (next, how) = match now {
                None => (None, None),
                Some(Missing::All) => (None, Some(self.without.clone())),
                Some(Missing::At(gaps)) => {
                    let mut latest_first = gaps.into_iter().rev().map(|(_, gap)| gap);
                    match latest_first.find(|gap| !refused.contains(gap)) {
                        Some(gap) if is_quiet => (Some(gap), None),
                        Some(gap) => (Some(gap), Some(OlderFiles::Loading)),
                        None => (None, Some(OlderFiles::Complete)),
                    }
                }
            };
            if let Some(how) = how {
                older(how);
            }
            is_quiet = false;
            let Some(gap) = next else {
                if missing.changed().await.is_err() {
                    return;
                }
                continue;
            };
            match self.messages.fill_gap(gap.as_str()).await {
                Ok(()) => self.until_seen(&gap, &mut missing).await,
                Err(error) if error.code == GAP_REFUSED => drop(refused.insert(gap)),
                Err(error) => {
                    // When the server only wants a pause, nothing is wrong.
                    if error.kind != ErrorKind::RateLimited {
                        older(OlderFiles::Failed { error: error.clone() });
                    }
                    is_quiet = tokio::select! {
                        () = self.until_worth_a_try(&error) => true,
                        _ = missing.changed() => true,
                        () = self.shared.asked.notified() => false,
                    };
                }
            }
        }
    }

    /// Waits until the list knows as well that nothing is missing any more at
    /// `gap`, if that is so.
    async fn until_seen(&self, gap: &MessageId, missing: &mut watch::Receiver<Option<Missing>>) {
        let messages = self.messages;
        if let Ok(None) = messages.archive().message(messages.conversation(), gap).await {
            let is_seen = |missing: &Option<Missing>| match missing {
                Some(Missing::At(gaps)) => gaps.iter().all(|(_, other)| other != gap),
                Some(Missing::All) | None => true,
            };
            // It fails only when all of this ends.
            let _ = missing.wait_for(is_seen).await;
        }
    }

    /// Waits until the server may answer something else than `error`: until it
    /// can be reached, and for some time when it can.
    async fn until_worth_a_try(&self, error: &UsirError) {
        if !error.is_retryable() {
            return pending().await;
        }
        let mut connection = self.phone.connection.clone();
        if *connection.borrow() == Connection::Connected {
            let at_least = Duration::from_millis(error.retry_after_ms.unwrap_or_default());
            self.phone.clock.sleep(at_least.max(ASK_AGAIN)).await;
        }
        if connection.wait_for(|now| *now == Connection::Connected).await.is_err() {
            pending().await
        }
    }
}

/// What has to be looked at again.
#[derive(Default, PartialEq)]
struct Due {
    /// Everything.
    all: bool,
    /// The archive may have the channel now.
    has_come: bool,
    /// How all of them show.
    shown: bool,
    /// These messages.
    messages: BTreeSet<MessageId>,
}

impl Due {
    fn everything() -> Self {
        Self {
            all: true,
            ..Self::default()
        }
    }

    fn note(&mut self, change: &ArchiveChange, ours: &ConversationId) {
        match change {
            ArchiveChange::MessageAdded { conversation, id }
            | ArchiveChange::MessageUpdated { conversation, id }
            | ArchiveChange::MessageDeleted { conversation, id }
                if conversation == ours =>
            {
                self.messages.insert(id.clone());
            }
            ArchiveChange::ConversationPut { id } if id == ours => self.has_come = true,
            ArchiveChange::ConversationDeleted { id } if id == ours => self.all = true,
            _ => {}
        }
    }

    fn add(&mut self, anew: Anew) {
        match anew {
            Anew::Nothing => {}
            Anew::Message(id) => drop(self.messages.insert(id)),
            Anew::All => self.shown = true,
        }
    }
}

/// What the archive has of the channel, as far as the list goes.
#[derive(Default)]
struct Files {
    /// It has the channel.
    are_there: bool,
    /// The messages that belong in the list, and how they show.
    messages: HashMap<MessageId, (MessageRecord, MessageView)>,
    gaps: BTreeSet<Gap>,
}

impl Files {
    /// Looks at what is `due`. When that fails, it is to be done once more.
    async fn catch_up(&mut self, messages: &Messages, due: &Due) -> Result<(), UsirError> {
        if due.all || (due.has_come && !self.are_there) {
            *self = Self::read(messages).await?;
        }
        let mut others = Vec::new();
        for id in &due.messages {
            let message = messages.archive().message(messages.conversation(), id).await?;
            self.gaps.retain(|(_, gap)| gap != id);
            self.messages.remove(id);
            others.extend(message);
        }
        self.take_in(others, messages).await?;
        if due.shown {
            let all = self.messages.values_mut();
            let (records, shown): (Vec<_>, Vec<_>) = all.map(|(record, view)| (&*record, view)).unzip();
            let views = messages.views(&records).await?;
            for (shown, view) in shown.into_iter().zip(views) {
                *shown = view;
            }
        }
        Ok(())
    }

    /// Everything that the archive has.
    async fn read(messages: &Messages) -> Result<Self, UsirError> {
        let mut files = Self::default();
        // At once, as nothing goes away in between.
        let all = Part::Latest { limit: usize::MAX };
        match messages.archive().messages(messages.conversation(), all).await {
            Ok(all) => {
                files.are_there = true;
                files.take_in(all, messages).await?;
            }
            // It does not have the channel, or not yet.
            Err(error) if error.kind == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        Ok(files)
    }

    async fn take_in(&mut self, records: Vec<MessageRecord>, messages: &Messages) -> Result<(), UsirError> {
        let is_gap = |record: &MessageRecord| record.marks().gap.is_some();
        let (gaps, records): (Vec<_>, Vec<_>) = records.into_iter().partition(is_gap);
        self.gaps.extend(gaps.into_iter().map(|gap| (gap.timestamp, gap.id)));
        let views = messages.views(&records.iter().collect::<Vec<_>>()).await?;
        let files = records.into_iter().zip(views).filter(|(_, view)| is_file(view));
        let files = files.map(|(record, view)| (record.id.clone(), (record, view)));
        self.messages.extend(files);
        Ok(())
    }

    /// As the app shows them.
    fn shown(&self) -> Vec<MessageView> {
        let mut messages: Vec<_> = self.messages.values().collect();
        messages.sort_by_key(|(record, _)| Reverse((record.timestamp, &record.id)));
        messages.into_iter().map(|(_, view)| view.clone()).collect()
    }

    fn missing(&self) -> Missing {
        match self.are_there {
            true => Missing::At(self.gaps.clone()),
            false => Missing::All,
        }
    }
}

/// Whether a message is in the list: one that brings a file, one of which
/// nobody can tell, and what is left of an own one that the operator of the
/// server deleted. That is where the user can ask why.
fn is_file(message: &MessageView) -> bool {
    match &message.content {
        MessageContent::File { .. }
        | MessageContent::Image { .. }
        | MessageContent::Voice { .. }
        | MessageContent::Unreadable { .. } => true,
        MessageContent::Unvouched { text, .. } => text.is_none(),
        MessageContent::Recalled { by } => message.outgoing && *by == RecalledBy::Operator,
        MessageContent::Text { .. } | MessageContent::Unknown => false,
    }
}
