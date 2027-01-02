// SPDX-License-Identifier: AGPL-3.0-only

//! When the phone sleeps, asks and shows notices while it keeps a connection
//! of its own, on a server and a system that do what the test says.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use futures::executor::LocalPool;
use futures::task::LocalSpawnExt;
use serde_json::{Value, json};
use tokio::sync::watch;
use usir_notify::connection::{Phone, Told, stay_connected};
use usir_testkit::clock::ManualClock;
use usir_testkit::platform::SeededRng;
use usir_types::push::{Arrived, Watch};
use usir_types::{ErrorKind, Result, Timestamp, UsirError};

/// What has happened, in the order in which it did.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn add(&self, what: impl Into<String>) {
        self.0.lock().unwrap().push(what.into());
    }
}

struct Server {
    log: Log,
    answers: UnboundedReceiver<Result<()>>,
    lists: Arc<Mutex<VecDeque<Result<Vec<Arrived>>>>>,
}

/// Notes when a question is given up.
struct Question(Option<Log>);

impl Drop for Question {
    fn drop(&mut self) {
        if let Some(log) = &self.0 {
            log.add("gives up");
        }
    }
}

#[async_trait]
impl Watch for Server {
    async fn wait(&mut self, limit: Duration) -> Result<()> {
        self.log.add(format!("asks for {} s", limit.as_secs()));
        let mut question = Question(Some(self.log.clone()));
        let answer = self.answers.next().await.expect("the test goes on");
        question.0 = None;
        answer
    }

    async fn arrived(&mut self, last: Option<&Arrived>) -> Result<Vec<Arrived>> {
        let last = last.map_or("nothing", |last| last.event_id.as_str());
        self.log.add(format!("looks after {last}"));
        self.lists.lock().unwrap().pop_front().unwrap_or_else(|| Ok(Vec::new()))
    }
}

struct System {
    log: Log,
    is_awake: Mutex<bool>,
}

impl Phone for System {
    fn stay_awake(&self) {
        if !std::mem::replace(&mut self.is_awake.lock().unwrap(), true) {
            self.log.add("wakes");
        }
    }

    fn may_sleep(&self, alarm: Option<Duration>) {
        let was_awake = std::mem::replace(&mut *self.is_awake.lock().unwrap(), false);
        assert!(was_awake, "it sleeps already");
        self.log.add(match alarm {
            // Waits are of a random length.
            Some(alarm) if alarm < Duration::from_secs(300) => "rests".to_owned(),
            Some(alarm) => format!("sleeps for {} s", alarm.as_secs()),
            None => "sleeps".to_owned(),
        });
    }

    fn notify(&self, arrived: &Arrived) {
        assert!(*self.is_awake.lock().unwrap());
        self.log.add(format!("shows {}", arrived.event_id.as_str()));
    }

    fn remember(&self, mark: &str) {
        let mark: Value = serde_json::from_str(mark).unwrap();
        self.log
            .add(format!("keeps {}", mark["last"]["event_id"].as_str().unwrap()));
    }
}

struct World {
    pool: LocalPool,
    clock: ManualClock,
    log: Log,
    answers: UnboundedSender<Result<()>>,
    lists: Arc<Mutex<VecDeque<Result<Vec<Arrived>>>>>,
    /// `None` once it is to end.
    told: Option<watch::Sender<Told>>,
    /// How it has ended.
    end: Arc<Mutex<Option<Result<()>>>>,
}

/// The mark of this phone after `last`.
fn mark(last: &Arrived) -> String {
    json!({ "device": "PHONE", "last": last }).to_string()
}

/// The message that came as the `n`th.
fn message(n: i64) -> Arrived {
    Arrived {
        room_id: "!room:example.org".into(),
        event_id: format!("${n}").into(),
        at: Timestamp::from_millis(n),
    }
}

impl World {
    /// The phone is online, and it has asked. The user knows of the first
    /// message.
    fn new() -> Self {
        Self::with(Some(mark(&message(1))))
    }

    fn with(mark: Option<String>) -> Self {
        let mut world = Self::offline(mark);
        assert_eq!(world.happens(), ["wakes", "sleeps"]);
        world.system(|told| (told.is_online, told.networks) = (true, 1));
        assert_eq!(world.happens(), ["wakes", "asks for 270 s"]);
        world
    }

    fn offline(mark: Option<String>) -> Self {
        let (answers, answered) = mpsc::unbounded();
        let (told, telling) = watch::channel(Told::default());
        let world = Self {
            pool: LocalPool::new(),
            clock: ManualClock::default(),
            log: Log::default(),
            answers,
            lists: Arc::default(),
            told: Some(told),
            end: Arc::default(),
        };
        let mut server = Server {
            log: world.log.clone(),
            answers: answered,
            lists: world.lists.clone(),
        };
        let system = System {
            log: world.log.clone(),
            is_awake: Mutex::new(false),
        };
        let (clock, end) = (world.clock.clone(), world.end.clone());
        let connected = async move {
            let (device, rng) = ("PHONE".into(), SeededRng::new(1));
            let mark = mark.as_deref();
            let ended = stay_connected(&mut server, &system, telling, &device, mark, &clock, &rng);
            *end.lock().unwrap() = Some(ended.await);
        };
        world.pool.spawner().spawn_local(connected).unwrap();
        world
    }

    /// What happens until it waits for something again.
    fn happens(&mut self) -> Vec<String> {
        self.pool.run_until_stalled();
        std::mem::take(&mut *self.log.0.lock().unwrap())
    }

    fn system(&self, change: impl FnOnce(&mut Told)) {
        self.told.as_ref().unwrap().send_modify(change);
    }

    fn answers(&self, answer: Result<()>) {
        self.answers.unbounded_send(answer).unwrap();
    }

    /// The next list, the newest first.
    fn lists(&self, list: Result<Vec<Arrived>>) {
        self.lists.lock().unwrap().push_back(list);
    }

    fn pass(&self, seconds: u64) {
        self.clock.advance(Duration::from_secs(seconds));
    }

    /// The phone has fallen asleep over the question.
    fn sleeps(&mut self) {
        self.pass(2);
        assert_eq!(self.happens(), ["sleeps for 300 s"]);
    }

    /// Rests now, and asks again after this time, in milliseconds.
    fn rests(&mut self) -> i64 {
        assert_eq!(self.happens().last().map(String::as_str), Some("rests"));
        let now = usir_types::Clock::now(&self.clock);
        let until = self.clock.advance_to_next().expect("an end of the rest");
        until.as_millis() - now.as_millis()
    }
}

fn unreachable_server() -> UsirError {
    UsirError::network("on purpose")
}

#[test]
fn the_phone_sleeps_until_the_server_answers() {
    let mut world = World::new();
    world.pass(1);
    assert!(world.happens().is_empty(), "the question may not have left yet");
    world.pass(1);
    assert_eq!(world.happens(), ["sleeps for 300 s"]);
    // Nothing has happened in all that time.
    world.pass(268);
    world.answers(Ok(()));
    assert_eq!(world.happens(), ["wakes", "looks after $1", "asks for 270 s"]);
    world.sleeps();

    // Several came at once.
    world.lists(Ok(vec![message(3), message(2)]));
    world.answers(Ok(()));
    let shown = ["shows $2", "keeps $2", "shows $3", "keeps $3"];
    let expected = [&["wakes", "looks after $1"][..], &shown, &["asks for 270 s"]].concat();
    assert_eq!(world.happens(), expected);
    // The next one comes before the phone sleeps again.
    world.lists(Ok(vec![message(4)]));
    world.answers(Ok(()));
    let expected = ["looks after $3", "shows $4", "keeps $4", "asks for 270 s"];
    assert_eq!(world.happens(), expected);
    assert!(world.end.lock().unwrap().is_none());
}

/// Who turns this on gets no notices of what they have read long ago, and
/// neither does who logs in anew.
#[test]
fn it_begins_with_what_comes_from_now_on() {
    let of_another = mark(&message(1)).replace("PHONE", "OTHER");
    for mark in [None, Some(of_another), Some("nonsense".to_owned())] {
        let mut world = World::with(mark);
        world.lists(Ok(vec![message(7)]));
        world.answers(Ok(()));
        assert_eq!(world.happens(), ["looks after nothing", "keeps $7", "asks for 270 s"]);
    }

    // An account that has never got a notice gets its first one.
    let mut world = World::with(None);
    world.answers(Ok(()));
    assert_eq!(world.happens(), ["looks after nothing", "keeps ", "asks for 270 s"]);
    world.lists(Ok(vec![message(1)]));
    world.answers(Ok(()));
    assert_eq!(
        world.happens(),
        ["looks after ", "shows $1", "keeps $1", "asks for 270 s"]
    );
}

#[test]
fn it_follows_the_networks_of_the_phone() {
    let mut world = World::new();
    world.sleeps();
    world.system(|told| told.networks += 1);
    assert_eq!(world.happens(), ["wakes", "gives up", "asks for 270 s"]);
    world.sleeps();
    // No alarm wakes a phone without a network.
    world.system(|told| told.is_online = false);
    assert_eq!(world.happens(), ["wakes", "gives up", "sleeps"]);
    world.pass(100_000);
    assert!(world.happens().is_empty());
    world.system(|told| (told.is_online, told.networks) = (true, 3));
    assert_eq!(world.happens(), ["wakes", "asks for 270 s"]);
}

#[test]
fn it_asks_anew_when_the_answer_does_not_come() {
    let mut world = World::new();
    world.sleeps();
    world.pass(300);
    world.system(|told| told.alarms += 1);
    assert_eq!(world.happens(), ["wakes", "gives up", "asks for 270 s"]);
}

#[test]
fn it_waits_longer_after_each_failure() {
    let mut world = World::new();
    // At most a second and two seconds: not worth an alarm.
    for longest in [1_000, 2_000] {
        world.answers(Err(unreachable_server()));
        assert!(world.happens().is_empty());
        let now = usir_types::Clock::now(&world.clock);
        let until = world.clock.advance_to_next().expect("an end of the wait");
        let waited = until.as_millis() - now.as_millis();
        assert!((longest / 2..=longest).contains(&waited), "{waited} ms");
        assert_eq!(world.happens(), ["asks for 270 s"]);
    }
    for longest in [4, 8, 16, 32, 64, 128, 256, 300, 300].map(|seconds| seconds * 1000) {
        world.answers(Err(unreachable_server()));
        let waited = world.rests();
        assert!((longest / 2..=longest).contains(&waited), "{waited} ms");
        assert_eq!(world.happens(), ["wakes", "asks for 270 s"]);
    }
    // The alarm ends a wait as well, and another network begins anew.
    world.answers(Err(unreachable_server()));
    assert_eq!(world.happens(), ["rests"]);
    world.system(|told| told.alarms += 1);
    assert_eq!(world.happens(), ["wakes", "asks for 270 s"]);
    world.system(|told| told.networks += 1);
    assert_eq!(world.happens(), ["gives up", "asks for 270 s"]);
    world.answers(Err(unreachable_server()));
    assert!(world.happens().is_empty());
    world.pass(1);
    assert_eq!(world.happens(), ["asks for 270 s"]);

    // The server says how long, within reason.
    let busy = |ms| Err(UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "").with_retry_after_ms(ms));
    for (asked, waited) in [(20_000, 20_000), (u64::MAX, 600_000)] {
        world.answers(busy(asked));
        world.happens();
        let now = usir_types::Clock::now(&world.clock);
        let until = world.clock.advance_to_next().expect("an end of the wait");
        assert_eq!(until.as_millis() - now.as_millis(), waited);
        assert_eq!(world.happens(), ["wakes", "asks for 270 s"]);
    }
}

/// Some networks break every connection after a while. It had been good.
#[test]
fn a_connection_that_breaks_is_replaced_at_once() {
    let mut world = World::new();
    for _ in 0..20 {
        world.sleeps();
        world.pass(60);
        world.answers(Err(unreachable_server()));
        assert_eq!(world.happens(), ["wakes"]);
        world.pass(1);
        assert_eq!(world.happens(), ["asks for 270 s"]);
    }
}

/// The server said that there was something. It does not say so again.
#[test]
fn it_looks_until_it_knows_what_there_is() {
    let mut world = World::new();
    world.sleeps();
    world.answers(Ok(()));
    world.lists(Err(unreachable_server()));
    world.lists(Err(unreachable_server()));
    world.lists(Ok(vec![message(2)]));
    assert_eq!(world.happens(), ["wakes", "looks after $1"]);
    world.pass(1);
    assert_eq!(world.happens(), ["looks after $1"]);
    world.pass(2);
    let expected = ["looks after $1", "shows $2", "keeps $2", "asks for 270 s"];
    assert_eq!(world.happens(), expected);
}

/// People join a community, one after the other, and nobody wants to hear of
/// it.
#[test]
fn a_busy_room_does_not_keep_the_phone_awake() {
    let mut world = World::new();
    let nothing = |world: &mut World| {
        world.pass(5);
        world.happens();
        world.answers(Ok(()));
    };
    for _ in 0..5 {
        nothing(&mut world);
        assert_eq!(world.happens().last().unwrap(), "asks for 270 s");
    }
    for _ in 0..2 {
        nothing(&mut world);
        assert_eq!(world.happens(), ["wakes", "looks after $1"]);
        world.pass(2);
        assert_eq!(world.happens(), ["asks for 270 s"]);
    }
    for longest in [4, 8, 16, 30, 30].map(|seconds| seconds * 1000) {
        nothing(&mut world);
        let rested = world.rests();
        assert!((longest / 2..=longest).contains(&rested), "{rested} ms");
        assert_eq!(world.happens(), ["wakes", "asks for 270 s"]);
    }
    // A notice, or a quiet minute, and it hears of everything at once again.
    world.lists(Ok(vec![message(2)]));
    nothing(&mut world);
    assert_eq!(world.happens().last().unwrap(), "asks for 270 s");
    nothing(&mut world);
    assert_eq!(world.happens().last().unwrap(), "asks for 270 s");
}

/// The user has written to somebody, closes the app and waits for an answer.
#[test]
fn it_does_not_rest_once_the_user_has_left_the_app() {
    let mut world = World::new();
    for _ in 0..12 {
        world.happens();
        world.answers(Ok(()));
        world.happens();
        world.clock.advance_to_next();
    }
    world.happens();
    world.answers(Ok(()));
    assert_eq!(world.happens().last().unwrap(), "rests");
    world.system(|told| told.leaves += 1);
    assert_eq!(world.happens(), ["wakes", "asks for 270 s"]);
    // And from there on as in the beginning.
    for _ in 0..5 {
        world.answers(Ok(()));
        assert_eq!(world.happens(), ["looks after $1", "asks for 270 s"]);
    }
}

#[test]
fn it_ends_with_the_login_or_when_it_is_told() {
    let mut world = World::new();
    world.sleeps();
    let logged_out = UsirError::new(ErrorKind::Unauthorized, "M_UNKNOWN_TOKEN", "");
    world.answers(Err(logged_out));
    assert_eq!(world.happens(), ["wakes"]);
    let end = world.end.lock().unwrap().take();
    assert_eq!(end.unwrap().unwrap_err().kind, ErrorKind::Unauthorized);

    // Over a question, without a network, and while it rests.
    let asks = World::with(None);
    let is_offline = World::offline(None);
    let mut rests = World::with(None);
    for _ in 0..3 {
        rests.answers(Err(unreachable_server()));
        rests.happens();
        rests.pass(2);
    }
    for mut world in [asks, is_offline, rests] {
        world.happens();
        world.told = None;
        world.happens();
        assert!(world.end.lock().unwrap().take().unwrap().is_ok());
    }
}
