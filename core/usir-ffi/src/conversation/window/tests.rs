// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::{BTreeMap, VecDeque};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Wake, Waker};

use async_trait::async_trait;
use futures::channel::mpsc;
use futures::future::poll_fn;
use futures::stream::BoxStream;
use serde_json::{Value, json};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::ManualClock;
use usir_testkit::platform::SeededRng;
use usir_types::archive::{Archive, ConversationKind, ConversationRecord, Mutation};
use usir_types::{ConversationId, Rng, UserId};

use super::*;
use crate::api::conversation::{HistoryStart, MessageContent, MessageView, Quote};

const ME: &str = "@me:s";
const PEER: &str = "@peer:s";
const SMALL: Size = Size { limit: 6, batch: 2 };

/// Random numbers.
struct Dice(SeededRng);

impl Dice {
    /// One of `0..sides`.
    fn throw(&self, sides: usize) -> usize {
        let mut bytes = [0; 8];
        self.0.fill_bytes(&mut bytes);
        usize::try_from(u64::from_le_bytes(bytes) % sides as u64).unwrap()
    }

    fn one_of<'a, T>(&self, all: &'a [T]) -> Option<&'a T> {
        (!all.is_empty()).then(|| &all[self.throw(all.len())])
    }
}

/// Lets others go first, `times` times.
async fn step_back(mut times: usize) {
    poll_fn(|context| match times {
        0 => Poll::Ready(()),
        _ => {
            times -= 1;
            context.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await;
}

/// An archive that takes its time, and can fail.
struct SlowArchive {
    inner: MemoryArchive,
    dice: Dice,
    fails: AtomicBool,
}

impl SlowArchive {
    async fn wait(&self) -> Result<(), UsirError> {
        step_back(self.dice.throw(3)).await;
        match self.fails.load(Ordering::Relaxed) {
            true => Err(UsirError::internal("the archive cannot be read")),
            false => Ok(()),
        }
    }
}

#[async_trait]
impl Archive for SlowArchive {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>, UsirError> {
        self.inner.commit(mutations).await
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>, UsirError> {
        self.wait().await?;
        self.inner.conversation(id).await
    }

    async fn conversations(&self) -> Result<Vec<ConversationRecord>, UsirError> {
        self.wait().await?;
        self.inner.conversations().await
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>, UsirError> {
        self.wait().await?;
        self.inner.message(conversation, id).await
    }

    async fn messages(&self, conversation: &ConversationId, window: Part) -> Result<Vec<MessageRecord>, UsirError> {
        self.wait().await?;
        self.inner.messages(conversation, window).await
    }

    async fn unread(&self, conversation: &ConversationId) -> Result<u32, UsirError> {
        self.wait().await?;
        self.inner.unread(conversation).await
    }

    async fn total_unread(&self) -> Result<u64, UsirError> {
        self.wait().await?;
        self.inner.total_unread().await
    }

    async fn setting(&self, key: &str) -> Result<Option<Value>, UsirError> {
        self.wait().await?;
        self.inner.setting(key).await
    }

    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>, UsirError> {
        self.wait().await?;
        self.inner.record(module, key).await
    }

    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>, UsirError> {
        self.wait().await?;
        self.inner.records(module, prefix).await
    }

    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.inner.changes()
    }
}

/// What the world has besides the archive.
#[derive(Default)]
struct World {
    /// Messages that only the server has, the oldest first.
    older: Vec<MessageRecord>,
    /// The same for what is missing at gaps.
    missing: BTreeMap<String, Vec<MessageRecord>>,
    /// The next answers of the server are errors.
    refuses: usize,
    /// How often it was asked for something older.
    asked: usize,
    /// There is something older, but none of it comes.
    withholds: bool,
    /// How far the user has read, when that is known.
    read: Option<i64>,
    /// A name that every item shows.
    name: usize,
    /// How far messages are.
    progress: BTreeMap<String, usize>,
    listeners: Vec<mpsc::UnboundedSender<Anew>>,
}

/// A conversation in which every message is a number, with what else belongs
/// to it.
#[derive(Clone)]
struct Fake {
    archive: Arc<SlowArchive>,
    id: ConversationId,
    world: Arc<Mutex<World>>,
}

impl Fake {
    fn new(seed: u64) -> Self {
        let fake = Self {
            archive: Arc::new(SlowArchive {
                inner: MemoryArchive::new(),
                dice: Dice(SeededRng::new(seed)),
                fails: AtomicBool::new(false),
            }),
            id: ConversationId::new("c"),
            world: Arc::default(),
        };
        fake.begin();
        fake
    }

    /// There is such a conversation.
    fn begin(&self) {
        self.commit([Mutation::PutConversation(ConversationRecord {
            id: self.id.clone(),
            kind: ConversationKind::Channel,
            room_id: None,
            last_activity: Timestamp::from_millis(0),
            data: Value::Null,
        })]);
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    fn commit(&self, mutations: impl IntoIterator<Item = Mutation>) {
        let commit = self.archive.inner.commit(mutations.into_iter().collect());
        commit.now_or_never().expect("it is in memory").unwrap();
    }

    fn record(&self, id: &str, at: i64, content: Value) -> MessageRecord {
        MessageRecord {
            conversation: self.id.clone(),
            id: MessageId::new(id),
            sender: UserId::new(PEER),
            timestamp: Timestamp::from_millis(at),
            event_id: None,
            content,
        }
    }

    /// Message number `number`, at that time.
    fn message(&self, number: usize) -> MessageRecord {
        self.record(&format!("m{number:04}"), at(number), json!({ "n": number }))
    }

    fn put(&self, numbers: impl IntoIterator<Item = usize>) {
        self.commit(
            numbers
                .into_iter()
                .map(|number| Mutation::PutMessage(self.message(number))),
        );
    }

    /// The whole timeline in the archive.
    fn all(&self) -> Vec<MessageRecord> {
        let all = self
            .archive
            .inner
            .messages(&self.id, Part::Latest { limit: usize::MAX });
        all.now_or_never().expect("it is in memory").unwrap_or_default()
    }

    /// The items of the whole timeline.
    fn shown(&self) -> Vec<TimelineItem> {
        let all = self.all();
        let shown = all.iter().enumerate().filter_map(|(index, record)| {
            let shown = self.show_now(record)?;
            (index > 0 || !is_gap(record)).then_some(shown.item)
        });
        shown.collect()
    }

    fn show_now(&self, record: &MessageRecord) -> Option<Shown> {
        let fast = |id: &MessageId| {
            let message = self.archive.inner.message(&self.id, id).now_or_never();
            message.expect("it is in memory").unwrap()
        };
        let quotes = quoted(record);
        let key = format!("out/{}", record.id);
        let kept = self.archive.inner.record("dm", &key).now_or_never();
        let kept = kept.expect("it is in memory").unwrap();
        self.view(record, quotes.as_ref().and_then(fast), kept)
    }

    fn view(&self, record: &MessageRecord, quoted: Option<MessageRecord>, kept: Option<Vec<u8>>) -> Option<Shown> {
        let content = &record.content;
        if content["hidden"] == true {
            return None;
        }
        let id = content["was"].as_str().unwrap_or(record.id.as_str()).to_owned();
        if is_gap(record) {
            let state = GapState::Open;
            return Some(Shown {
                item: TimelineItem::Gap { id, state },
                quotes: None,
            });
        }
        let world = self.world();
        let progress = world.progress.get(record.id.as_str());
        let text = format!("{} {} {progress:?} {kept:?}", content["n"], world.name);
        let quotes = self::quoted(record);
        let quote = quotes.as_ref().map(|quoted_id| Quote {
            // What is quoted is part of the answer.
            message_id: format!("{quoted_id} {:?}", quoted.map(|quoted| quoted.content)),
            quoted: None,
        });
        Some(Shown {
            item: TimelineItem::Message {
                message: MessageView {
                    message_id: id,
                    sender: None,
                    outgoing: record.sender == UserId::new(ME),
                    sent_at_ms: record.timestamp.as_millis(),
                    content: MessageContent::Text {
                        text,
                        mentions: Vec::new(),
                    },
                    quote,
                    mentions_me: content["to_me"] == true,
                    unproven: None,
                    deleted_by_operator: false,
                    sending: None,
                    path: None,
                    actions: Vec::new(),
                },
            },
            quotes,
        })
    }

    fn tell(&self, anew: &Anew) {
        let listeners = &mut self.world().listeners;
        listeners.retain(|listener| listener.unbounded_send(anew.clone()).is_ok());
    }

    /// The server gives `count` of what is missing at a gap, the newest
    /// first, and there is no gap any more once that was all.
    fn fill(&self, gap: &str, count: usize) {
        let (came, is_all) = {
            let mut world = self.world();
            let missing = world.missing.entry(gap.to_owned()).or_default();
            let came = missing.split_off(missing.len().saturating_sub(count));
            (came, missing.is_empty())
        };
        let gone = is_all.then(|| Mutation::DeleteMessage {
            conversation: self.id.clone(),
            id: MessageId::new(gap),
        });
        self.commit(came.into_iter().map(Mutation::PutMessage).chain(gone));
    }

    fn answer(&self) -> Result<(), UsirError> {
        let mut world = self.world();
        match world.refuses {
            0 => Ok(()),
            _ => {
                world.refuses -= 1;
                Err(UsirError::network("no answer"))
            }
        }
    }
}

/// When the message with that number was sent. There is time in between.
fn at(number: usize) -> i64 {
    i64::try_from(number).unwrap() * 10
}

fn is_gap(record: &MessageRecord) -> bool {
    record.content["gap"] == true
}

fn quoted(record: &MessageRecord) -> Option<MessageId> {
    record.content["quotes"].as_str().map(MessageId::new)
}

impl Timeline for Fake {
    fn archive(&self) -> &dyn Archive {
        &*self.archive
    }

    fn conversation(&self) -> &ConversationId {
        &self.id
    }

    async fn show(&self, record: &MessageRecord) -> Result<Option<Shown>, UsirError> {
        if is_gap(record) {
            // One before all messages stands for what is older, and says so
            // nowhere else.
            let (anchor, limit) = (record.id.clone(), 1);
            let before = none_if_gone(self.archive.messages(&self.id, Part::Before { anchor, limit }).await)?;
            if before.is_empty() {
                return Ok(None);
            }
        }
        let quoted = match quoted(record) {
            Some(quoted) => self.archive.message(&self.id, &quoted).await?,
            None => None,
        };
        let kept = self.archive.record("dm", &format!("out/{}", record.id)).await?;
        Ok(self.view(record, quoted, kept))
    }

    fn is_unread_at_first(&self, record: &MessageRecord) -> bool {
        record.sender == UserId::new(PEER) && record.content["n"].is_number()
    }

    async fn read_up_to(&self) -> Result<Option<Timestamp>, UsirError> {
        self.archive.wait().await?;
        Ok(self.world().read.map(Timestamp::from_millis))
    }

    fn is_gap(&self, record: &MessageRecord) -> bool {
        is_gap(record)
    }

    fn mentions_me(&self, record: &MessageRecord) -> bool {
        record.content["to_me"] == true
    }

    fn about(&self, change: &ArchiveChange) -> Anew {
        match change {
            ArchiveChange::RecordChanged { key, .. } => match key.strip_prefix("out/") {
                Some(id) => Anew::Message(MessageId::new(id)),
                None => Anew::Nothing,
            },
            _ => Anew::Nothing,
        }
    }

    fn news(&self) -> BoxStream<'static, Anew> {
        let (listener, news) = mpsc::unbounded();
        self.world().listeners.push(listener);
        news.boxed()
    }

    async fn start(&self) -> Result<Option<HistoryStart>, UsirError> {
        Ok(self.world().older.is_empty().then_some(HistoryStart::Beginning))
    }

    async fn fetch_older(&self) -> Result<(), UsirError> {
        self.world().asked += 1;
        step_back(self.archive.dice.throw(5)).await;
        self.answer()?;
        let came = {
            let mut world = self.world();
            if world.withholds {
                return Ok(());
            }
            let left = world.older.len().saturating_sub(self.archive.dice.throw(4) + 1);
            world.older.split_off(left)
        };
        self.commit(came.into_iter().map(Mutation::PutMessage));
        step_back(self.archive.dice.throw(5)).await;
        Ok(())
    }

    async fn fill_gap(&self, gap_id: &str) -> Result<(), UsirError> {
        step_back(self.archive.dice.throw(5)).await;
        self.answer()?;
        self.fill(gap_id, self.archive.dice.throw(4) + 1);
        step_back(self.archive.dice.throw(5)).await;
        Ok(())
    }
}

/// Knows whether something wants to go on.
#[derive(Default)]
struct Bell(AtomicBool);

impl Wake for Bell {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// What the app keeps of the items, as the rules of C1 say.
#[derive(Default)]
struct Screen {
    items: Vec<TimelineItem>,
    edges: Option<WindowEdges>,
    /// Every batch, in order.
    batches: Vec<Vec<TimelineDiff>>,
}

impl Screen {
    fn take(&mut self, batch: Vec<TimelineDiff>) {
        assert!(!batch.is_empty());
        for change in batch.clone() {
            match change {
                TimelineDiff::Reset { items } => {
                    assert!(self.batches.is_empty(), "only the first is the whole list");
                    self.items = items;
                }
                TimelineDiff::Insert { index, item } => {
                    let is_new = self.items.iter().all(|other| item_id(other) != item_id(&item));
                    assert!(is_new, "{item:?} is there already");
                    self.items.insert(index as usize, item);
                }
                TimelineDiff::Update { index, item } => {
                    let before = std::mem::replace(&mut self.items[index as usize], item.clone());
                    assert_eq!(item_id(&before), item_id(&item));
                    assert_ne!(before, item);
                }
                TimelineDiff::Remove { index } => drop(self.items.remove(index as usize)),
            }
        }
        self.batches.push(batch);
    }
}

type Work = Pin<Box<dyn Future<Output = ()> + Send>>;

/// A window that a test works on step by step.
struct Bench {
    fake: Fake,
    clock: ManualClock,
    shared: Arc<Shared>,
    screen: Arc<Mutex<Screen>>,
    run: Option<Work>,
    /// What the app waits for.
    calls: VecDeque<Work>,
    bell: Arc<Bell>,
}

impl Bench {
    fn open(fake: &Fake, start: WindowStart, size: Size) -> Self {
        Self::try_open(fake, start, size, || {}).unwrap()
    }

    /// Opens a window, with whatever else happens `meanwhile`.
    fn try_open(fake: &Fake, start: WindowStart, size: Size, mut meanwhile: impl FnMut()) -> Result<Self, UsirError> {
        let bell = Arc::new(Bell::default());
        let mut open = Box::pin(Shared::open(fake, start, size));
        let waker = Waker::from(bell.clone());
        let shared = loop {
            if let Poll::Ready(opened) = open.as_mut().poll(&mut Context::from_waker(&waker)) {
                break opened?;
            }
            meanwhile();
        };
        let mut bench = Self {
            fake: fake.clone(),
            clock: ManualClock::new(Timestamp::from_millis(0)),
            shared: Arc::new(shared),
            screen: Arc::default(),
            run: None,
            calls: VecDeque::new(),
            bell,
        };
        bench.listen();
        bench.begin();
        Ok(bench)
    }

    fn listen(&mut self) {
        let screen = self.screen.clone();
        self.shared.items(move |batch| {
            screen.lock().unwrap().take(batch);
            true
        });
        let screen = self.screen.clone();
        self.shared.edges(move |edges| {
            let before = screen.lock().unwrap().edges.replace(edges.clone());
            assert_ne!(before, Some(edges), "nothing is new");
            true
        });
    }

    /// Begins a run, in place of the one before.
    fn begin(&mut self) {
        let (shared, fake, clock) = (self.shared.clone(), self.fake.clone(), self.clock.clone());
        self.run = Some(Box::pin(async move { Run::new(&shared, &fake).go(&clock).await }));
    }

    fn call<F: Future<Output = ()> + Send + 'static>(&mut self, call: impl FnOnce(Arc<Shared>) -> F) {
        self.calls.push_back(Box::pin(call(self.shared.clone())));
        // It begins at once.
        self.poll();
    }

    fn load(&mut self, side: Side) {
        self.call(async move |shared| shared.load(side).await);
    }

    fn fill_gap(&mut self, gap: String) {
        self.call(async move |shared| shared.fill_gap(gap).await);
    }

    fn poll(&mut self) {
        let waker = Waker::from(self.bell.clone());
        let mut context = Context::from_waker(&waker);
        if let Some(run) = &mut self.run {
            assert!(run.as_mut().poll(&mut context).is_pending(), "it goes on for ever");
        }
        self.calls
            .retain_mut(|call| call.as_mut().poll(&mut context).is_pending());
    }

    /// Goes on until nothing happens any more.
    fn settle(&mut self) {
        for _ in 0..100_000 {
            self.bell.0.store(false, Ordering::Relaxed);
            self.poll();
            if !self.bell.0.load(Ordering::Relaxed) {
                return;
            }
        }
        panic!("it does not come to rest");
    }

    fn place(&self) -> WindowPlace {
        self.shared.lock().place.clone()
    }

    fn items(&self) -> Vec<TimelineItem> {
        self.screen.lock().unwrap().items.clone()
    }

    fn edges(&self) -> WindowEdges {
        self.screen.lock().unwrap().edges.clone().unwrap()
    }

    /// The numbers of the messages that show.
    fn numbers(&self) -> Vec<usize> {
        let items = self.items();
        let number = |item: &TimelineItem| match item {
            TimelineItem::Message { message } => match &message.content {
                MessageContent::Text { text, .. } => text.split(' ').next().unwrap().parse().ok(),
                _ => None,
            },
            _ => None,
        };
        items.iter().filter_map(number).collect()
    }

    /// What the app has is a part of the timeline without anything missing,
    /// and what it knows of the ends is right.
    fn check(&self) {
        let (items, edges, all) = (self.items(), self.edges(), self.fake.shown());
        assert_eq!(items, self.shared.lock().shown(), "the listener has it all");
        assert!(self.calls.is_empty(), "nobody waits any more: {edges:?}");
        assert!(items.len() <= self.shared.size.limit);
        let all: Vec<_> = all.into_iter().map(|item| self.with_gap(item)).collect();
        let from = match items.first() {
            Some(first) => all.iter().position(|item| item_id(item) == item_id(first)).unwrap(),
            None => all.len(),
        };
        let to = from + items.len();
        assert_eq!(items, all[from..to], "of {all:?}");
        match &edges.older {
            WindowEdge::End { start } => {
                assert_eq!((from, start), (0, &Some(HistoryStart::Beginning)));
                assert!(self.fake.world().older.is_empty());
            }
            WindowEdge::Loading => panic!("nobody loads"),
            WindowEdge::More | WindowEdge::Failed { .. } => {}
        }
        for edge in [&edges.older, &edges.newer] {
            if let WindowEdge::Failed { error } = edge {
                assert_ne!(error.kind, ErrorKind::NotFound, "a message that is gone is no reason");
            }
        }
        match &edges.newer {
            WindowEdge::End { start } => assert_eq!((to, start), (all.len(), &None)),
            WindowEdge::Loading => panic!("nobody loads"),
            WindowEdge::More | WindowEdge::Failed { .. } => assert!(!items.is_empty()),
        }
    }

    fn with_gap(&self, item: TimelineItem) -> TimelineItem {
        match item {
            TimelineItem::Gap { id, state } => {
                let state = self.shared.lock().gaps.get(&id).cloned().unwrap_or(state);
                assert_ne!(state, GapState::Loading, "nobody asks");
                TimelineItem::Gap { id, state }
            }
            item => item,
        }
    }
}

fn end(start: Option<HistoryStart>) -> WindowEdge {
    WindowEdge::End { start }
}

const LATEST: WindowStart = WindowStart::Latest;
const BEGINNING: Option<HistoryStart> = Some(HistoryStart::Beginning);

fn message(id: impl Into<String>) -> WindowStart {
    WindowStart::Message { message_id: id.into() }
}

fn set_unread(fake: &Fake, count: u32) {
    fake.commit([Mutation::SetUnread {
        conversation: fake.id.clone(),
        count,
    }]);
}

#[test]
fn it_opens_at_the_end_and_goes_back_as_far_as_there_is_something() {
    let fake = Fake::new(1);
    fake.put(0..250);
    let mut bench = Bench::open(&fake, LATEST, SIZE);
    let at_the_end = WindowPlace {
        message_id: None,
        first_unread: None,
    };
    assert_eq!(bench.place(), at_the_end);
    assert_eq!(bench.numbers(), Vec::from_iter(150..250));
    assert_eq!(
        (bench.edges().older, bench.edges().newer),
        (WindowEdge::More, end(None))
    );
    for from in [50, 0] {
        bench.load(Side::Older);
        assert_eq!(bench.edges().older, WindowEdge::Loading);
        bench.settle();
        assert_eq!(bench.numbers(), Vec::from_iter(from..250));
    }
    assert_eq!(bench.edges().older, end(BEGINNING));
    // All that came is in one batch each time, and nothing comes at an end.
    assert_eq!(bench.screen.lock().unwrap().batches.len(), 3);
    bench.load(Side::Older);
    bench.load(Side::Newer);
    assert!(bench.calls.is_empty());
    bench.settle();
    assert_eq!(bench.screen.lock().unwrap().batches.len(), 3);
    fake.put([250]);
    bench.settle();
    assert_eq!(bench.numbers(), Vec::from_iter(0..251));
    bench.check();
}

#[test]
fn it_never_has_more_than_300() {
    let fake = Fake::new(2);
    fake.put(0..500);
    let mut bench = Bench::open(&fake, LATEST, SIZE);
    for from in [300, 200, 100] {
        bench.load(Side::Older);
        bench.settle();
        assert_eq!(bench.numbers(), Vec::from_iter((from..500).take(300)));
        bench.check();
    }
    // It has let go of the newest, and takes in no new ones.
    assert_eq!(bench.edges().newer, WindowEdge::More);
    fake.put([500]);
    bench.settle();
    assert_eq!(bench.numbers(), Vec::from_iter(100..400));
    bench.load(Side::Newer);
    bench.settle();
    assert_eq!(bench.numbers(), Vec::from_iter(200..500));
    assert_eq!(
        (bench.edges().older, bench.edges().newer),
        (WindowEdge::More, WindowEdge::More)
    );
    bench.load(Side::Newer);
    bench.settle();
    assert_eq!(bench.numbers(), Vec::from_iter(201..501));
    assert_eq!(bench.edges().newer, end(None));
    // It is full, so what comes now stays outside.
    fake.put([501]);
    bench.settle();
    assert_eq!(bench.numbers(), Vec::from_iter(201..501));
    assert_eq!(bench.edges().newer, WindowEdge::More);
    bench.check();
}

#[test]
fn it_opens_where_the_user_has_not_read() {
    let fake = Fake::new(3);
    fake.put(0..250);
    let opened = |start| {
        let bench = Bench::open(&fake, start, SIZE);
        bench.check();
        let place = bench.place();
        (place.message_id, place.first_unread, bench.numbers())
    };
    let some = |id: &str| Some(id.to_owned());
    let all_read = (None, None, Vec::from_iter(150..250));
    for start in [LATEST, WindowStart::FirstUnread, WindowStart::FirstMention] {
        assert_eq!(opened(start), all_read);
    }
    // One of the user's own, one that does not show and a gap do not count.
    let mut own = fake.message(200);
    own.sender = UserId::new(ME);
    let mut line = fake.message(201);
    line.content = json!({ "gap": true });
    fake.commit([own, line].map(Mutation::PutMessage));
    set_unread(&fake, 120);
    let unread = some("m0128");
    let (place, first_unread, numbers) = opened(WindowStart::FirstUnread);
    assert_eq!((place, first_unread), (unread.clone(), unread.clone()));
    assert_eq!(numbers, Vec::from_iter(78..178));
    assert_eq!(opened(LATEST).0, None);
    assert_eq!(opened(LATEST).1, unread);
    // Nothing mentions the user, and then something does.
    assert_eq!(opened(WindowStart::FirstMention).0, unread);
    for number in [100, 239, 245] {
        let mut mention = fake.message(number);
        mention.content["to_me"] = true.into();
        fake.commit([Mutation::PutMessage(mention)]);
    }
    let (place, first_unread, numbers) = opened(WindowStart::FirstMention);
    assert_eq!((place, first_unread), (some("m0239"), unread.clone()));
    assert_eq!(numbers.last(), Some(&249));
    // More than there are.
    set_unread(&fake, 1000);
    assert_eq!(opened(WindowStart::FirstUnread).0, some("m0000"));
    // Around another one.
    let (place, first_unread, numbers) = opened(message("m0020"));
    assert_eq!((place, first_unread), (some("m0020"), some("m0000")));
    assert_eq!(numbers, Vec::from_iter(0..100));
    let nowhere = Bench::try_open(&fake, message("m9999"), SIZE, || {}).err().unwrap();
    assert_eq!(nowhere.kind, ErrorKind::NotFound);
    fake.commit([Mutation::DeleteConversation(fake.id.clone())]);
    assert_eq!(opened(WindowStart::FirstUnread), (None, None, vec![]));
}

#[test]
fn it_opens_whatever_goes_away_in_between() {
    for seed in 0..60 {
        let (dice, fake) = (Dice(SeededRng::new(seed)), Fake::new(seed));
        fake.put(0..20);
        let mut mention = fake.message(15);
        mention.content["to_me"] = true.into();
        fake.commit([Mutation::PutMessage(mention)]);
        set_unread(&fake, 12);
        for start in [LATEST, WindowStart::FirstUnread, WindowStart::FirstMention] {
            let goes_away = || {
                let gone = dice.one_of(&fake.all()).map(|record| Mutation::DeleteMessage {
                    conversation: fake.id.clone(),
                    id: record.id.clone(),
                });
                fake.commit(gone);
            };
            let mut bench = Bench::try_open(&fake, start, SMALL, goes_away).unwrap();
            bench.settle();
            bench.check();
        }
    }
}

#[test]
fn what_the_phone_does_not_have_comes_from_the_server() {
    let fake = Fake::new(4);
    fake.put(10..12);
    fake.world().older = (0..10).map(|number| fake.message(number)).collect();
    let mut bench = Bench::open(&fake, LATEST, SMALL);
    assert_eq!(bench.edges().older, WindowEdge::More);
    fake.world().refuses = 1;
    bench.load(Side::Older);
    bench.settle();
    let error = UsirError::network("no answer");
    assert_eq!(bench.edges().older, WindowEdge::Failed { error });
    assert_eq!((bench.numbers(), fake.world().asked), (vec![10, 11], 1));
    // Nothing is tried again before the app asks.
    fake.put([12]);
    bench.settle();
    assert_eq!(fake.world().asked, 1);
    bench.load(Side::Older);
    assert_eq!(bench.edges().older, WindowEdge::Loading);
    bench.settle();
    assert_eq!(fake.world().asked, 2);
    assert!(bench.numbers()[0] < 10);
    bench.check();
    for _ in 0..12 {
        bench.load(Side::Older);
        bench.settle();
        bench.check();
    }
    assert_eq!(
        (bench.numbers(), bench.edges().older),
        (Vec::from_iter(0..6), end(BEGINNING))
    );
    // One answer without any is enough for once.
    fake.world().older = vec![fake.record("older", -1, json!({ "n": 0 }))];
    fake.world().withholds = true;
    let mut bench = Bench::open(&fake, message("m0000"), SMALL);
    let asked = fake.world().asked;
    bench.load(Side::Older);
    bench.settle();
    assert_eq!((bench.edges().older, fake.world().asked), (WindowEdge::More, asked + 1));
}

#[test]
fn what_is_missing_comes_in_at_its_gap() {
    let fake = Fake::new(5);
    fake.put([1, 9]);
    let missing = (0..3).map(|n| fake.record(&format!("n{n}"), 30 + n, json!({ "n": 100 + n })));
    fake.world().missing.insert("gap".to_owned(), missing.collect());
    fake.commit([Mutation::PutMessage(fake.record("gap", 20, json!({ "gap": true })))]);
    let mut bench = Bench::open(&fake, LATEST, SIZE);
    let gap_is = |bench: &Bench| {
        let states = bench.items().into_iter().filter_map(|item| match item {
            TimelineItem::Gap { state, .. } => Some(state),
            _ => None,
        });
        states.collect::<Vec<_>>()
    };
    assert_eq!(gap_is(&bench), [GapState::Open]);
    // One that is not there is no gap.
    bench.fill_gap("m0001".to_owned());
    assert!(bench.calls.is_empty());

    fake.world().refuses = 1;
    bench.fill_gap("gap".to_owned());
    assert_eq!(gap_is(&bench), [GapState::Loading]);
    // Asking again does not wait.
    bench.fill_gap("gap".to_owned());
    assert_eq!(bench.calls.len(), 1);
    bench.settle();
    let error = UsirError::network("no answer");
    let failed = [GapState::Failed { error }];
    assert_eq!(gap_is(&bench), failed);
    bench.shared.refuse(&UsirError::no_session());
    assert_eq!(gap_is(&bench), failed, "nobody has asked again");
    bench.check();
    while !gap_is(&bench).is_empty() {
        bench.fill_gap("gap".to_owned());
        assert_eq!(gap_is(&bench), [GapState::Loading]);
        bench.settle();
        bench.check();
    }
    assert_eq!(bench.numbers(), [1, 100, 101, 102, 9]);
}

/// What the user has not read can begin with something that is missing.
#[test]
fn it_opens_at_a_gap_after_what_the_user_has_read() {
    for is_before_all in [false, true] {
        let fake = Fake::new(8);
        fake.put(if is_before_all { 9..11 } else { 0..11 });
        fake.commit((3..9).map(|number| Mutation::DeleteMessage {
            conversation: fake.id.clone(),
            id: fake.message(number).id,
        }));
        fake.commit([Mutation::PutMessage(fake.record("gap", at(3), json!({ "gap": true })))]);
        // The user has seen three of them, and written the first of the rest.
        let mut own = fake.message(4);
        own.sender = UserId::new(ME);
        let missing = [own].into_iter().chain((5..9).map(|number| fake.message(number)));
        fake.world().missing.insert("gap".to_owned(), missing.collect());
        fake.world().read = Some(at(2));
        set_unread(&fake, 2);

        let some = |id: &str| Some(id.to_owned());
        // Each opens at what it was asked for, and all know what is new.
        let starts = [
            (WindowStart::FirstUnread, None),
            (LATEST, Some(None)),
            (message("m0010"), Some(some("m0010"))),
        ];
        let mut benches = starts.map(|(start, at)| (Bench::open(&fake, start, SIZE), at));
        let mut begins = |first: Option<String>| {
            for (bench, at) in &mut benches {
                bench.settle();
                let place = bench.place();
                assert_eq!(place.message_id, at.clone().unwrap_or(first.clone()));
                assert_eq!(place.first_unread, first);
                bench.check();
            }
        };
        // The app sees no gap before the first of all messages.
        begins(if is_before_all { some("m0009") } else { some("gap") });

        // The latest come first, and what is still missing stays ahead.
        fake.fill("gap", 2);
        begins(if is_before_all { some("m0007") } else { some("gap") });
        // What the user reads meanwhile was new when the windows opened.
        fake.world().read = Some(at(9));
        fake.fill("gap", 3);
        begins(some("m0005"));

        // Now it stays, also when it is taken back.
        fake.commit([Mutation::DeleteMessage {
            conversation: fake.id.clone(),
            id: fake.message(5).id,
        }]);
        begins(some("m0005"));
        let later = Bench::open(&fake, WindowStart::FirstUnread, SIZE);
        assert_eq!(later.place().first_unread, some("m0010"));
    }
}

/// All that the user has not read can be missing. Then a window opens at the
/// end, which is where the user stays.
#[test]
fn what_is_unread_can_come_in_before_the_end() {
    let fake = Fake::new(12);
    let mut own = fake.message(9);
    own.sender = UserId::new(ME);
    let gap = fake.record("gap", at(3), json!({ "gap": true }));
    fake.commit([gap, own].map(Mutation::PutMessage));
    let missing = (5..9).map(|number| fake.message(number)).collect();
    fake.world().missing.insert("gap".to_owned(), missing);
    fake.world().read = Some(at(2));
    let mut bench = Bench::open(&fake, WindowStart::FirstUnread, SIZE);
    assert_eq!(bench.place().first_unread, None);
    fake.fill("gap", 4);
    bench.settle();
    let place = WindowPlace {
        message_id: None,
        first_unread: Some("m0005".to_owned()),
    };
    assert_eq!(bench.place(), place);
}

/// One gap after the other, and nothing in between that the user has not read.
#[test]
fn there_can_be_more_than_one_gap_where_the_unread_messages_begin() {
    let fake = Fake::new(9);
    fake.put([0, 1, 9]);
    for (gap, place) in [("gap1", 20), ("gap2", 40)] {
        fake.commit([Mutation::PutMessage(fake.record(gap, place, json!({ "gap": true })))]);
        let line = fake.record(&format!("{gap}/line"), place + 5, json!({ "line": true }));
        fake.world().missing.insert(gap.to_owned(), vec![line]);
    }
    fake.world().read = Some(at(1));
    set_unread(&fake, 1);
    // It finds the message although it reads the archive by twos.
    let mut bench = Bench::open(&fake, WindowStart::FirstUnread, Size { limit: 6, batch: 2 });
    for (gap, next) in [("gap1", "gap2"), ("gap2", "m0009")] {
        assert_eq!(bench.place().first_unread.as_deref(), Some(gap));
        fake.fill(gap, 1);
        bench.settle();
        assert_eq!(bench.place().first_unread.as_deref(), Some(next));
    }
}

/// A gap in a window that is full: what lies furthest from it goes.
#[test]
fn what_comes_in_the_middle_pushes_out_what_is_far_away() {
    for (gap, all, edge) in [
        (1, vec![1, 100, 101, 102, 2, 3], (WindowEdge::More, WindowEdge::More)),
        (4, vec![3, 4, 100, 101, 102, 5], (WindowEdge::More, end(None))),
    ] {
        let fake = Fake::new(6);
        fake.put(0..6);
        let mut bench = Bench::open(&fake, LATEST, Size { limit: 6, batch: 5 });
        assert_eq!(bench.edges().older, WindowEdge::More);
        fake.commit((0..3).map(|n| {
            let message = fake.record(&format!("n{n}"), at(gap) + 1 + n, json!({ "n": 100 + n }));
            Mutation::PutMessage(message)
        }));
        bench.settle();
        assert_eq!(bench.numbers(), all);
        assert_eq!((bench.edges().older, bench.edges().newer), edge);
        bench.check();
    }
}

/// The same for what comes before the beginning.
#[test]
fn what_comes_at_an_end_of_a_full_window_stays_outside() {
    let fake = Fake::new(13);
    fake.put(10..16);
    let mut bench = Bench::open(&fake, LATEST, Size { limit: 6, batch: 6 });
    assert_eq!(bench.edges().older, end(BEGINNING));
    fake.put(7..10);
    bench.settle();
    assert_eq!(bench.numbers(), Vec::from_iter(10..16));
    assert_eq!(bench.edges().older, WindowEdge::More);
    bench.check();
}

#[test]
fn a_window_stays_where_it_is_when_its_first_message_moves_away() {
    let fake = Fake::new(14);
    fake.put(0..100);
    let mut bench = Bench::open(&fake, message("m0040"), SMALL);
    for side in [Side::Older, Side::Newer] {
        bench.load(side);
        bench.settle();
    }
    assert_eq!(bench.numbers(), Vec::from_iter(37..43));
    let mut first = fake.message(37);
    first.timestamp = Timestamp::from_millis(at(100));
    fake.commit([Mutation::PutMessage(first)]);
    bench.settle();
    assert_eq!(bench.numbers(), Vec::from_iter(38..43));
    bench.check();
}

#[test]
fn an_answer_changes_with_what_it_quotes() {
    let fake = Fake::new(7);
    fake.put(0..3);
    let mut answer = fake.message(3);
    answer.content["quotes"] = "m0001".into();
    fake.commit([Mutation::PutMessage(answer)]);
    let mut bench = Bench::open(&fake, LATEST, SIZE);
    let changed = |bench: &Bench| {
        let screen = bench.screen.lock().unwrap();
        let ids = screen.batches.last().unwrap().iter().map(|change| match change {
            TimelineDiff::Update { item, .. } => item_id(item).to_owned(),
            other => panic!("{other:?}"),
        });
        ids.collect::<Vec<_>>()
    };
    let mut quoted = fake.message(1);
    quoted.content["n"] = 7.into();
    fake.commit([Mutation::PutMessage(quoted)]);
    bench.settle();
    assert_eq!(changed(&bench), ["m0001", "m0003"]);
    // Also one that is not in the window, or not there at all.
    let mut bench = Bench::open(&fake, LATEST, Size { limit: 6, batch: 2 });
    fake.commit([Mutation::DeleteMessage {
        conversation: fake.id.clone(),
        id: MessageId::new("m0001"),
    }]);
    bench.settle();
    assert_eq!(changed(&bench), ["m0003"]);
    fake.put([1]);
    bench.settle();
    assert_eq!(changed(&bench), ["m0003"]);
    // What is about one message changes only that.
    fake.commit([Mutation::SetRecord {
        module: "dm".to_owned(),
        key: "out/m0002".to_owned(),
        value: Some(vec![1]),
    }]);
    bench.settle();
    assert_eq!(changed(&bench), ["m0002"]);
}

/// A message that the server gives another ID stays the same for the app.
#[test]
fn a_message_can_get_another_id() {
    let fake = Fake::new(8);
    fake.put(0..2);
    let mut bench = Bench::open(&fake, LATEST, SIZE);
    let mut own = fake.message(5);
    fake.commit([Mutation::PutMessage(own.clone())]);
    fake.put([6]);
    bench.settle();
    let exchange = |own: &mut MessageRecord, id: &str, time: i64| {
        let before = Mutation::DeleteMessage {
            conversation: fake.id.clone(),
            id: own.id.clone(),
        };
        own.id = MessageId::new(id);
        own.content["was"] = "m0005".into();
        own.timestamp = Timestamp::from_millis(time);
        fake.commit([before, Mutation::PutMessage(own.clone())]);
    };
    let last = |bench: &Bench| bench.screen.lock().unwrap().batches.last().unwrap().clone();
    let shown = |own: &MessageRecord| fake.show_now(own).unwrap().item;
    exchange(&mut own, "e1", at(5) + 1);
    bench.settle();
    let (index, item) = (2, shown(&own));
    assert_eq!(last(&bench), [TimelineDiff::Update { index, item }]);
    // It comes after another one now.
    exchange(&mut own, "e2", at(7));
    bench.settle();
    let (index, item) = (3, shown(&own));
    let moves = [TimelineDiff::Remove { index: 2 }, TimelineDiff::Insert { index, item }];
    assert_eq!(last(&bench), moves);
    bench.check();
    // Both are there for a moment.
    let batches = bench.screen.lock().unwrap().batches.len();
    let before = own.id.clone();
    own.id = MessageId::new("e3");
    fake.commit([Mutation::PutMessage(own.clone())]);
    bench.settle();
    fake.commit([Mutation::DeleteMessage {
        conversation: fake.id.clone(),
        id: before,
    }]);
    bench.settle();
    assert_eq!(bench.screen.lock().unwrap().batches.len(), batches);
    bench.check();
    // The app knows it by its first ID.
    let bench = Bench::open(&fake, message("e3"), SIZE);
    assert_eq!(bench.place().message_id.as_deref(), Some("m0005"));
}

/// Everything ends when the user logs out, and begins anew afterwards.
#[test]
fn it_goes_on_when_something_else_works_for_the_account() {
    let fake = Fake::new(9);
    fake.put(0..100);
    let mut bench = Bench::open(&fake, message("m0040"), SMALL);
    bench.settle();
    let batches = |bench: &Bench| bench.screen.lock().unwrap().batches.len();
    assert_eq!((bench.numbers(), batches(&bench)), (vec![39, 40], 1));
    bench.begin();
    bench.settle();
    assert_eq!(batches(&bench), 1, "nothing is new");
    // What the app waits for comes all the same, and what has changed.
    bench.run = None;
    bench.load(Side::Older);
    bench.load(Side::Newer);
    fake.commit([Mutation::DeleteMessage {
        conversation: fake.id.clone(),
        id: MessageId::new("m0039"),
    }]);
    bench.settle();
    assert_eq!((bench.calls.len(), batches(&bench)), (2, 1));
    bench.begin();
    bench.settle();
    assert_eq!(bench.numbers(), [37, 38, 40, 41, 42]);
    bench.check();

    // Nobody is logged in.
    let shared = bench.shared.clone();
    bench.run = Some(Box::pin(async move { shared.rest().await }));
    bench.load(Side::Older);
    bench.settle();
    let error = UsirError::no_session();
    assert_eq!(bench.edges().older, WindowEdge::Failed { error });
    bench.check();
}

#[test]
fn it_ends_with_the_core_library() {
    let fake = Fake::new(10);
    fake.put(0..100);
    fake.commit([Mutation::PutMessage(fake.record(
        "gap",
        at(100),
        json!({ "gap": true }),
    ))]);
    let mut bench = Bench::open(&fake, LATEST, SMALL);
    bench.settle();
    bench.run = None;
    bench.load(Side::Older);
    bench.settle();
    assert_eq!(bench.calls.len(), 1);
    bench.shared.close();
    bench.settle();
    assert!(bench.calls.is_empty());
    assert_eq!(Arc::strong_count(&bench.screen), 1, "nobody tells it anything");
    bench.load(Side::Older);
    bench.fill_gap("gap".to_owned());
    bench.settle();
    assert!(bench.calls.is_empty());
    // Whoever listens now hears how it was.
    let items = bench.items();
    bench.screen = Arc::default();
    bench.listen();
    assert_eq!((bench.items(), items.len()), (items, 2));
    assert_eq!(Arc::strong_count(&bench.screen), 1);
}

#[test]
fn an_archive_that_cannot_be_read_is_read_again() {
    let fake = Fake::new(11);
    fake.put(0..10);
    let mut bench = Bench::open(&fake, LATEST, SMALL);
    bench.settle();
    fake.archive.fails.store(true, Ordering::Relaxed);
    fake.put([10]);
    bench.load(Side::Older);
    bench.settle();
    let error = UsirError::internal("the archive cannot be read");
    assert_eq!(
        (bench.numbers(), bench.edges().older),
        (vec![8, 9], WindowEdge::Failed { error })
    );
    fake.archive.fails.store(false, Ordering::Relaxed);
    bench.settle();
    assert_eq!(bench.numbers(), [8, 9]);
    bench.clock.advance(READ_AGAIN);
    bench.settle();
    assert_eq!(bench.numbers(), [8, 9, 10]);
    let failed = Bench::try_open(&fake, message("m0003"), SMALL, || {});
    assert!(failed.is_ok());
    fake.archive.fails.store(true, Ordering::Relaxed);
    assert!(Bench::try_open(&fake, LATEST, SMALL, || {}).is_err());
}

/// When there is a lot that the app does not show, it does not have to ask
/// again and again.
#[test]
fn what_does_not_show_does_not_count_as_more() {
    let fake = Fake::new(12);
    let hidden = |number| {
        let mut message = fake.message(number);
        message.content["hidden"] = true.into();
        Mutation::PutMessage(message)
    };
    fake.put([0, 1]);
    fake.commit((2..30).map(hidden));
    fake.put([30, 31]);
    fake.commit((32..60).map(hidden));
    fake.put([60, 61]);
    let size = Size { limit: 100, batch: 3 };
    let mut bench = Bench::open(&fake, message("m0030"), size);
    assert_eq!(bench.numbers(), [30, 31]);
    bench.load(Side::Older);
    bench.settle();
    assert_eq!(bench.numbers(), [0, 1, 30, 31]);
    bench.load(Side::Newer);
    bench.settle();
    assert_eq!(bench.numbers(), [0, 1, 30, 31, 60, 61]);
    bench.check();
}

/// The first gap says that there is something older, which is what the edge
/// says already.
#[test]
fn a_gap_before_all_messages_does_not_show() {
    let fake = Fake::new(16);
    let gap = |id: &str, at| Mutation::PutMessage(fake.record(id, at, json!({ "gap": true })));
    fake.commit([gap("first", at(10) + 5)]);
    fake.put(20..23);
    fake.world().older = (15..20).map(|number| fake.message(number)).collect();
    let mut bench = Bench::open(&fake, LATEST, SIZE);
    assert_eq!((bench.items().len(), bench.edges().older), (3, WindowEdge::More));
    while !fake.world().older.is_empty() {
        bench.load(Side::Older);
        bench.settle();
        bench.check();
    }
    assert_eq!((bench.items().len(), bench.numbers()), (8, Vec::from_iter(15..23)));

    // It is one like any other while something is before it.
    let ids = |bench: &Bench| {
        bench
            .items()
            .iter()
            .map(|item| item_id(item).to_owned())
            .collect::<Vec<_>>()
    };
    fake.put([10]);
    bench.settle();
    assert_eq!(ids(&bench)[..3], ["m0010", "first", "m0015"]);
    let gone = Mutation::DeleteMessage {
        conversation: fake.id.clone(),
        id: fake.message(10).id,
    };
    fake.commit([gone]);
    bench.settle();
    assert_eq!(ids(&bench)[0], "m0015");
    bench.check();
}

#[test]
fn a_window_of_which_nothing_is_left_goes_to_the_end() {
    let fake = Fake::new(17);
    fake.put(0..20);
    let mut bench = Bench::open(&fake, message("m0005"), SMALL);
    assert_eq!((bench.numbers(), bench.edges().newer), (vec![4, 5], WindowEdge::More));
    let mut hidden = [fake.message(4), fake.message(5)];
    for message in &mut hidden {
        message.content["hidden"] = true.into();
    }
    fake.commit(hidden.map(Mutation::PutMessage));
    bench.settle();
    assert_eq!((bench.numbers(), bench.edges().newer), (vec![18, 19], end(None)));
    bench.check();
}

#[test]
fn a_window_follows_the_archive_whatever_happens() {
    for seed in 0..150 {
        let dice = Dice(SeededRng::new(seed));
        let fake = Fake::new(seed);
        // The numbers go up from the middle, so that there is room before.
        let mut next = 1000 + dice.throw(12);
        fake.put(1000..next);
        let older = 1000 - dice.throw(12);
        fake.world().older = (older..1000).map(|number| fake.message(number)).collect();
        if dice.throw(2) == 0 {
            // It stands for all that is older, which comes in after it.
            fake.commit([Mutation::PutMessage(fake.record("before", 0, json!({ "gap": true })))]);
        }
        let start = match dice.one_of(&fake.all()) {
            Some(record) if dice.throw(2) == 0 => WindowStart::Message {
                message_id: record.id.to_string(),
            },
            _ => LATEST,
        };
        let mut bench = Bench::open(&fake, start, SMALL);
        for _ in 0..60 {
            for _ in 0..=dice.throw(3) {
                happen(&dice, &mut bench, &mut next);
                for _ in 0..dice.throw(6) {
                    bench.poll();
                }
            }
            bench.settle();
            if fake.archive.fails.swap(false, Ordering::Relaxed) {
                // It has another look after a while.
                bench.clock.advance(READ_AGAIN);
                bench.settle();
            }
            bench.check();
        }
    }
}

/// Something random happens.
fn happen(dice: &Dice, bench: &mut Bench, next: &mut usize) {
    let fake = bench.fake.clone();
    let all = fake.all();
    let some = dice.one_of(&all).cloned();
    let id_of = |record: &MessageRecord| record.id.clone();
    match (dice.throw(18), some) {
        // New ones, as they mostly come.
        (0..=2, _) => {
            let count = dice.throw(3) + 1;
            fake.put(*next..*next + count);
            *next += count;
        }
        // One that quotes another, which may not be there.
        (3, some) => {
            let mut answer = fake.message(*next);
            answer.content["quotes"] = match some {
                Some(quoted) => quoted.id.as_str().into(),
                None => "m9999".into(),
            };
            fake.commit([Mutation::PutMessage(answer)]);
            *next += 1;
        }
        // One of this account.
        (4, _) => {
            let mut own = fake.message(*next);
            own.sender = UserId::new(ME);
            fake.commit([Mutation::PutMessage(own)]);
            *next += 1;
        }
        // The server has it, and gives it an ID and a place.
        (5, Some(mut record)) if record.sender == UserId::new(ME) && !record.id.as_str().starts_with('e') => {
            let before = Mutation::DeleteMessage {
                conversation: fake.id.clone(),
                id: record.id.clone(),
            };
            record.content["was"] = record.id.as_str().into();
            record.id = MessageId::new(format!("e{}", record.id));
            record.timestamp = Timestamp::from_millis(at(*next) - 5);
            fake.commit([before, Mutation::PutMessage(record)]);
        }
        // Something between two others, with nothing to show at times.
        (6, Some(record)) => {
            let id = format!("x{}", *next);
            let mut other = fake.record(&id, record.timestamp.as_millis() + 1, json!({ "n": *next }));
            if dice.throw(3) == 0 {
                other.content["hidden"] = true.into();
            }
            fake.commit([Mutation::InsertMessage(other)]);
            *next += 1;
        }
        // Something is missing there.
        (7, Some(record)) => {
            let time = record.timestamp.as_millis();
            let id = format!("g{}", *next);
            let missing = (0..dice.throw(9) + 1).map(|n| {
                let number = *next * 100 + n;
                fake.record(&format!("n{number}"), time + 3, json!({ "n": number }))
            });
            let missing = missing.collect();
            fake.world().missing.insert(id.clone(), missing);
            let gap = fake.record(&id, time + 2, json!({ "gap": true }));
            fake.commit([Mutation::InsertMessage(gap)]);
            *next += 1;
        }
        // It changes, or moves.
        (8, Some(mut record)) if record.content["n"].is_number() => {
            record.content["n"] = (*next).into();
            if dice.throw(2) == 0 {
                record.timestamp = Timestamp::from_millis(record.timestamp.as_millis() - 15 + dice.throw(30) as i64);
            }
            fake.commit([Mutation::PutMessage(record)]);
        }
        (9, Some(_)) => {
            let gone = (0..=dice.throw(4)).filter_map(|_| dice.one_of(&all)).map(id_of);
            let conversation = fake.id.clone();
            fake.commit(gone.map(|id| Mutation::DeleteMessage {
                conversation: conversation.clone(),
                id,
            }));
        }
        (10, Some(record)) => fake.commit([Mutation::SetRecord {
            module: "dm".to_owned(),
            key: format!("out/{}", record.id),
            value: Some(vec![dice.throw(3) as u8]),
        }]),
        (11, Some(record)) => {
            let id = record.id.to_string();
            fake.world().progress.insert(id, dice.throw(3));
            fake.tell(&Anew::Message(record.id));
        }
        (12, _) => {
            fake.world().name += 1;
            fake.tell(&Anew::All);
        }
        (13, _) => bench.load(Side::Older),
        (14, _) => bench.load(Side::Newer),
        (15, _) => {
            let gaps = bench.items().into_iter().filter_map(|item| match item {
                TimelineItem::Gap { id, .. } => Some(id),
                _ => None,
            });
            if let Some(gap) = dice.one_of(&gaps.collect::<Vec<_>>()) {
                bench.fill_gap(gap.clone());
            }
        }
        // Somebody logs in or out.
        (16, _) => {
            bench.run = None;
            bench.begin();
        }
        (17, _) => match dice.throw(4) {
            0 => fake.archive.fails.store(true, Ordering::Relaxed),
            1 if dice.throw(4) == 0 => {
                fake.world().older.clear();
                fake.commit([Mutation::DeleteConversation(fake.id.clone())]);
                fake.begin();
            }
            _ => fake.world().refuses = 1,
        },
        _ => {}
    }
}
