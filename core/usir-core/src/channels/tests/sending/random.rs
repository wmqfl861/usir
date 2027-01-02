// SPDX-License-Identifier: AGPL-3.0-only

//! Everything at once, in any order.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::{fmt, mem, slice, thread};

use futures::future::{BoxFuture, join};
use usir_media::NewFile;
use usir_media::content::file_of;
use usir_types::Rng;
use usir_types::matrix::SyncPosition;

use super::super::super::kept::{Waiting, read_all};
use super::super::super::recalls::RECALL;
use super::super::super::stamp::NUMBER;
use super::super::keys::numbered;
use super::files::bytes;
use super::*;

/// How many lives there are, and how much happens in each. `WALK_FROM` and
/// `WALKS` take others, and more of them.
const LIVES: u64 = 40;
const EVENTS: usize = 40;

/// How long a message waits after a failure.
const PAUSE: Duration = Duration::from_secs(1);

/// How large the files are that alice sends: the server gets them in one
/// piece, or in two.
const FILES: [usize; 3] = [1, 1000, 70_000];

struct Dice(SeededRng);

impl Dice {
    fn below(&self, n: u64) -> u64 {
        self.0.next_u64() % n
    }

    fn once_in(&self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn pick<'a, T>(&self, all: &'a [T]) -> Option<&'a T> {
        let len = u64::try_from(all.len()).unwrap();
        (len > 0).then(|| &all[usize::try_from(self.below(len)).unwrap()])
    }
}

/// What becomes of messages and files on their way.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Weather {
    Fine,
    NoNetwork,
    /// The server is not well.
    Unwell,
    /// The same, but nobody knows whether that passes.
    Odd,
    /// The server does not take them.
    Refuses,
    /// It takes them, and nobody hears of that.
    LosesAnswers,
    /// Files do not get far.
    Slow,
}

/// The app of alice from when it is opened until it ends.
struct App {
    phone: Phone,
    /// Has the messages go out, and the server hear which files they show,
    /// whatever else happens.
    sending: BoxFuture<'static, ()>,
    /// What syncs have brought, until it is taken in.
    unheard: VecDeque<(SyncPosition, Vec<SyncItem>)>,
}

impl App {
    fn of(phone: Phone, unheard: VecDeque<(SyncPosition, Vec<SyncItem>)>) -> Self {
        let (channels, clock) = (phone.channels.clone(), phone.clock.clone());
        let telling = phone.media.clone().run();
        let sending = async move {
            let pause = |(), _, _| clock.sleep(PAUSE);
            join(channels.keep_sending(|| (), pause), telling).await;
        };
        Self {
            phone,
            sending: Box::pin(sending),
            unheard,
        }
    }
}

/// What a phone of alice goes through.
struct Life {
    community: Community,
    dice: Dice,
    weather: Weather,
    app: App,
    /// Another phone of hers.
    tablet: Phone,
    bob: Phone,
    /// How many messages there were: no two say the same.
    said: usize,
    /// What alice has written on this phone, but for what she has taken back
    /// before it went anywhere.
    written: Vec<String>,
    /// What those messages said, by what this phone calls them.
    written_here: BTreeMap<MessageId, String>,
    /// What she has taken back otherwise, on this phone.
    taken_back: BTreeMap<MessageId, String>,
    /// What she had written before her last login.
    of_earlier_logins: BTreeSet<String>,
    /// Who of both is an admin.
    admins: Vec<&'static str>,
    /// What bob has taken back, or deleted as an admin.
    of_bob: BTreeMap<EventId, String>,
    /// What alice wanted to delete of others. The server may have done that
    /// without that her phone knows.
    of_alice: BTreeMap<EventId, String>,
    /// The notices that were there before the last login of alice. This phone
    /// has the keys of these from the server, and nobody vouches for them.
    old_notices: BTreeSet<EventId>,
    /// How large the files are that went along with that: such a message does
    /// not hold up others, and is overtaken by them.
    files: BTreeMap<String, usize>,
    /// Those of them that had reached the server hours before the phone could
    /// tell it to keep the file. It deletes one after a day without that.
    late: BTreeSet<String>,
    /// Those that did not go for some reason, and so may go later than others.
    failed: BTreeSet<String>,
    /// What was on the server of bob or that of alice when they stopped to
    /// reach each other; `None` while they do.
    before: Option<BTreeSet<String>>,
    /// What was written in such times, or taken back. That came to the others
    /// later.
    late_for_others: BTreeSet<String>,
    /// How many events the server gives at a time at most.
    longest_page: usize,
    /// Whether the phone may never hear of some of that: a new login goes back
    /// no further than the page with which it comes to what it has.
    lacks_late: bool,
    /// Opens the copy of the room keys on the server.
    recovery: RecoverySecret,
    story: Story,
}

/// What has happened, for whoever has to find out why a check fails.
struct Story(u64, Vec<String>);

impl Story {
    fn tell(&mut self, what: impl fmt::Display) {
        self.1.push(what.to_string());
    }
}

impl Drop for Story {
    fn drop(&mut self) {
        if thread::panicking() {
            eprintln!("life {}:\n{}", self.0, self.1.join("\n"));
        }
    }
}

/// Does `work` while the messages go out: a step of either at a time, in any
/// order. Nothing when that takes more than so many `steps`.
async fn meanwhile<T>(
    sending: &mut BoxFuture<'static, ()>,
    work: impl Future<Output = T>,
    dice: &Dice,
    steps: usize,
) -> Option<T> {
    let mut work = Box::pin(work);
    for _ in 0..steps {
        if dice.once_in(2) {
            assert!(poll!(&mut *sending).is_pending());
        } else if let Poll::Ready(done) = poll!(&mut work) {
            return Some(done);
        }
        tokio::task::yield_now().await;
    }
    assert!(steps < FOR_EVER, "it does not come to an end");
    None
}

const FOR_EVER: usize = 100_000;

impl Life {
    async fn new(seed: u64) -> Self {
        let encrypted = seed.is_multiple_of(2);
        let admins = match (seed / 2).is_multiple_of(2) {
            true => vec!["alice", "bob"],
            false => Vec::new(),
        };
        let community = Community::with_admins(encrypted, &admins).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let tablet = community.phone("alice").await;
        tablet.sync().await;
        let recovery = RecoverySecret::Key(alice.matrix.generate_recovery_key().unwrap());
        alice.matrix.enable_recovery(&recovery).await.unwrap();
        alice.matrix.reset_key_backup(&recovery).await.unwrap();
        alice.archive.take_turns();
        // Where a page ends is another place each time.
        let longest_page = [1000, 1, 3, 8][(seed / 4 % 4) as usize];
        community.server.shorten_pages(longest_page);
        Self {
            community,
            dice: Dice(SeededRng::new(seed)),
            weather: Weather::Fine,
            app: App::of(alice, VecDeque::new()),
            tablet,
            bob,
            said: 0,
            written: Vec::new(),
            written_here: BTreeMap::new(),
            taken_back: BTreeMap::new(),
            of_earlier_logins: BTreeSet::new(),
            admins,
            of_bob: BTreeMap::new(),
            of_alice: BTreeMap::new(),
            old_notices: BTreeSet::new(),
            files: BTreeMap::new(),
            late: BTreeSet::new(),
            failed: BTreeSet::new(),
            before: None,
            late_for_others: BTreeSet::new(),
            longest_page,
            lacks_late: false,
            recovery,
            story: Story(seed, Vec::new()),
        }
    }

    fn is_encrypted(&self) -> bool {
        matches!(self.community.rule, KeyRule::Community { .. })
    }

    fn becomes(&mut self, weather: Weather) {
        self.weather = weather;
        let Community { server, network, .. } = &self.community;
        network.set_reachable(weather != Weather::NoNetwork);
        server.refuse_messages(match weather {
            Weather::Unwell => Some(unwell()),
            Weather::Odd => Some(UsirError::internal("odd")),
            Weather::Refuses => Some(forbidden()),
            _ => None,
        });
        server.lose_answers_to_messages(weather == Weather::LosesAnswers);
        server.fail_files(match weather {
            Weather::Unwell => Some(unwell()),
            Weather::Odd => Some(UsirError::internal("odd")),
            Weather::Refuses => Some(forbidden()),
            _ => None,
        });
        server.cut_off_uploads(weather == Weather::LosesAnswers);
        server.stop_files_after((weather == Weather::Slow).then_some(1));
    }

    /// Something happens, and sometimes the app ends in the middle of it.
    async fn goes_on(&mut self) {
        let steps = match self.dice.once_in(6) {
            true => usize::try_from(self.dice.below(60)).unwrap(),
            false => FOR_EVER,
        };
        let is_over = match self.dice.below(32) {
            0..=4 => self.writes(steps).await,
            5..=9 => self.syncs(steps).await,
            10..=11 => {
                self.others_talk().await;
                true
            }
            12..=13 => self.time_passes().await,
            14..=15 => self.weather_changes(),
            16 => self.reads(steps).await,
            17..=18 => self.scrolls_up(steps).await,
            19..=20 => self.sends_again(steps).await,
            21..=23 => self.takes_back(steps).await,
            24..=25 => {
                self.bob_takes_back().await;
                self.may_lose_the_right().await;
                true
            }
            26 => {
                let is_over = self.deletes(steps).await;
                self.may_lose_the_right().await;
                is_over
            }
            27 => {
                self.admins_change().await;
                true
            }
            28..=29 => self.servers_part_or_meet(),
            _ => self.waits(steps).await,
        };
        if !is_over || self.dice.once_in(10) {
            self.opens_again().await;
        }
    }

    async fn writes(&mut self, steps: usize) -> bool {
        self.said += 1;
        let body = format!("a{}", self.said);
        let file = self.dice.once_in(3).then(|| *self.dice.pick(&FILES).unwrap());
        self.story
            .tell(format!("writes {body}, with a file of {file:?} bytes, {steps} steps"));
        self.community.clock.advance(SECOND);
        let App { phone, sending, .. } = &mut self.app;
        let (content, with) = match file {
            Some(size) => {
                let name = body.clone();
                let taken = phone.takes_in(NewFile::Other { name }, &bytes(size)).await;
                (taken.content.clone(), Some(taken))
            }
            None => (text(&body), None),
        };
        let chat = phone.conversation();
        let files = |id: &MessageId| match with {
            Some(taken) => [taken.belong_to(&chat, id), taken.to_upload()].concat(),
            None => Vec::new(),
        };
        let writing = phone.channels.send_with(&phone.room, content, files);
        let written = meanwhile(sending, writing, &self.dice, steps).await;
        let id = match &written {
            Some(Ok(id)) => Some(id.clone()),
            Some(Err(error)) => {
                // This login has not heard of the channel yet.
                assert_eq!(error.kind, ErrorKind::NotFound);
                None
            }
            None => {
                let messages = phone.messages().await;
                let message = messages.into_iter().find(|message| says(message) == body);
                message.map(|message| message.id)
            }
        };
        if let Some(id) = id {
            self.files.extend(file.map(|size| (body.clone(), size)));
            self.written_here.insert(id, body.clone());
            self.written.push(body);
        }
        written.is_some()
    }

    async fn syncs(&mut self, steps: usize) -> bool {
        self.story.tell(format!("syncs, {steps} steps"));
        let App {
            phone,
            sending,
            unheard,
        } = &mut self.app;
        let syncing = async {
            if let Ok(items) = phone.matrix.sync_once(Duration::ZERO).await {
                unheard.push_back((phone.matrix.position(), items));
            }
            while let Some((position, items)) = unheard.front() {
                phone.hear(items).await;
                phone.matrix.taken(*position).await.unwrap();
                unheard.pop_front();
            }
            if phone.matrix.key_rule(&phone.room).as_ref() != Some(&phone.rule) {
                let _ = phone.matrix.set_key_rule(&phone.room, phone.rule.clone()).await;
            }
        };
        meanwhile(sending, syncing, &self.dice, steps).await.is_some()
    }

    async fn others_talk(&mut self) {
        let weather = self.weather;
        self.becomes(Weather::Fine);
        let (who, count) = match self.dice.below(4) {
            0 => (&self.tablet, 1),
            1 => (&self.bob, 12),
            _ => (&self.bob, 1 + self.dice.below(3)),
        };
        for _ in 0..count {
            self.said += 1;
            let body = format!("b{}", self.said);
            self.story.tell(format!("{} says {body}", who.me));
            // The tablet has another app.
            let has_number = self.is_encrypted() && who.me == self.bob.me;
            match has_number {
                true => who.sends(numbered(&body, self.said as u64)).await,
                false => who.says(&body).await,
            };
        }
        self.becomes(weather);
    }

    /// The phones hear of it with the next sync, and so perhaps before they
    /// hear of what somebody deleted as an admin.
    async fn admins_change(&mut self) {
        let weather = self.weather;
        self.becomes(Weather::Fine);
        self.admins = vec!["alice", "bob"];
        self.admins.retain(|_| self.dice.once_in(2));
        self.story.tell(format!("the admins are {:?}", self.admins));
        self.community.has_admins(&self.admins).await;
        self.becomes(weather);
    }

    /// Whoever has deleted a message is perhaps no admin any more when the
    /// other phone hears of it.
    async fn may_lose_the_right(&mut self) {
        if self.dice.once_in(3) {
            self.admins_change().await;
        }
    }

    async fn bob_takes_back(&mut self) {
        let weather = self.weather;
        self.becomes(Weather::Fine);
        self.bob.sync().await;
        let mut messages = self.bob.messages().await;
        let is_admin = self.admins.contains(&"bob");
        let may_delete = |message: &MessageRecord| is_admin || message.sender == self.bob.me;
        messages.retain(|message| may_delete(message) && stands(message));
        if let Some(message) = self.dice.pick(&messages) {
            let body = says(message);
            self.story.tell(format!("{} takes {body} back", self.bob.me));
            self.bob.channels.delete(&self.bob.room, &message.id).await.unwrap();
            assert_eq!(self.bob.sends_out().await, []);
            assert_eq!(self.bob.archive.records("channel", "back/").await.unwrap(), []);
            if self.before.is_some() {
                self.late_for_others.insert(body.clone());
            }
            self.of_bob.insert(message.event_id.clone().unwrap(), body);
        }
        self.becomes(weather);
    }

    /// Alice deletes what somebody else has written.
    async fn deletes(&mut self, steps: usize) -> bool {
        let App { phone, sending, .. } = &mut self.app;
        let mut messages = phone.messages().await;
        messages.retain(|message| message.sender != phone.me && stands(message));
        let is_admin = self.admins.contains(&"alice");
        let Some(message) = self.dice.pick(&messages).filter(|_| is_admin) else {
            return true;
        };
        let body = says(message);
        self.story.tell(format!("deletes {body}, {steps} steps"));
        self.of_alice.insert(message.event_id.clone().unwrap(), body.clone());
        let deleting = phone.channels.delete(&phone.room, &message.id);
        let done = meanwhile(sending, deleting, &self.dice, steps).await;
        if let Some(Err(error)) = &done {
            self.story.tell(format!("  {error}"));
        }
        let is_gone = !stands(&phone.message(&message.id).await);
        assert!(is_gone || !matches!(done, Some(Ok(()))), "{body} is not deleted");
        done.is_some()
    }

    async fn time_passes(&mut self) -> bool {
        let time = match self.dice.below(6) {
            0 => HOUR * 25,
            1 => HOUR * 5,
            _ => SECOND * u32::try_from(self.dice.below(100)).unwrap(),
        };
        self.story.tell(format!("{time:?} pass"));
        if time > HOUR {
            let there = self.on_the_server();
            let phone = &self.app.phone;
            for message in phone.messages().await {
                let body = self.said_by(&message);
                let has_file = self.files.contains_key(&body) && there.contains(&body);
                if has_file && !has_told_of(phone, &message).await {
                    self.late.insert(body);
                }
            }
        }
        self.community.clock.advance(time);
        true
    }

    fn weather_changes(&mut self) -> bool {
        let weather = match self.dice.below(11) {
            0..=1 => Weather::NoNetwork,
            2 => Weather::Unwell,
            3 => Weather::Odd,
            4 => Weather::Refuses,
            5..=6 => Weather::LosesAnswers,
            7 => Weather::Slow,
            _ => Weather::Fine,
        };
        self.story.tell(format!("{weather:?}"));
        self.becomes(weather);
        true
    }

    /// The servers of bob and of alice do not reach each other for a while.
    fn servers_part_or_meet(&mut self) -> bool {
        let there = self.on_the_server();
        let Community { server, room, .. } = &self.community;
        match self.before.take() {
            Some(before) => {
                let latest = 1 + self.dice.below(3) as usize;
                self.story
                    .tell(format!("the servers meet again, with {latest} messages"));
                self.late_for_others
                    .extend(there.into_iter().filter(|body| !before.contains(body)));
                server.reconnect(room, latest).unwrap();
            }
            None => {
                self.story.tell("the servers do not reach each other");
                server.cut_off(room, &[&self.bob.me]).unwrap();
                self.before = Some(there.into_iter().collect());
            }
        }
        true
    }

    async fn reads(&mut self, steps: usize) -> bool {
        let App { phone, sending, .. } = &mut self.app;
        let messages = phone.messages().await;
        let Some(message) = self.dice.pick(&messages) else {
            return true;
        };
        self.story.tell(format!("reads {}, {steps} steps", in_words(message)));
        let reading = async { phone.channels.mark_read(&phone.room, &message.id).await.unwrap() };
        meanwhile(sending, reading, &self.dice, steps).await.is_some()
    }

    async fn scrolls_up(&mut self, steps: usize) -> bool {
        let App { phone, sending, .. } = &mut self.app;
        let mut gaps = phone.messages().await;
        gaps.retain(|message| message.marks().gap.is_some());
        let Some(gap) = self.dice.pick(&gaps) else {
            return true;
        };
        self.story.tell(format!("scrolls up to a gap, {steps} steps"));
        let filling = phone.channels.fill_gap(&phone.room, &gap.id);
        meanwhile(sending, filling, &self.dice, steps).await.is_some()
    }

    /// Those that did not go; the server certainly does not have them.
    async fn sends_again(&mut self, steps: usize) -> bool {
        let App { phone, sending, .. } = &mut self.app;
        let mut messages = phone.messages().await;
        messages.retain(|message| why_not(phone, message).is_some_and(|error| error.code != MAY_BE_SENT));
        let Some(message) = self.dice.pick(&messages) else {
            return true;
        };
        self.story.tell(format!("sends {} again, {steps} steps", says(message)));
        let again = async { phone.channels.send_again(&phone.room, &message.id).await };
        match meanwhile(sending, again, &self.dice, steps).await {
            Some(Err(error)) => assert_eq!(error.kind, ErrorKind::NotFound),
            Some(Ok(())) => {}
            None => return false,
        }
        true
    }

    async fn takes_back(&mut self, steps: usize) -> bool {
        let App { phone, sending, .. } = &mut self.app;
        let mut messages = phone.messages().await;
        messages.retain(|message| message.sender == phone.me && stands(message));
        let Some(message) = self.dice.pick(&messages) else {
            return true;
        };
        let body = says(message);
        self.story.tell(format!("takes {body} back, {steps} steps"));
        let back = async { phone.channels.recall(&phone.room, &message.id).await.unwrap() };
        let is_over = meanwhile(sending, back, &self.dice, steps).await.is_some();
        let messages = phone.messages().await;
        match messages.iter().find(|now| now.id == message.id) {
            Some(now) if stands(now) => {
                assert!(!is_over || self.has_refused_it(now), "{body} is not taken back");
            }
            Some(_) => {
                self.taken_back.insert(message.id.clone(), body);
            }
            // It went from the phone without a trace, and without having gone
            // anywhere else.
            None if !self.taken_back.contains_key(&message.id) => {
                self.written.retain(|written| *written != body);
                self.files.remove(&body);
            }
            None => {}
        }
        is_over
    }

    /// Whether the server did not delete the own `message` that was taken
    /// back, and so it stands again.
    fn has_refused_it(&self, message: &MessageRecord) -> bool {
        let phone = &self.app.phone;
        let state = phone.channels.state_of(&phone.room, message);
        matches!(state, Some(OutgoingState::NotRecalled(_)))
    }

    /// What `message` said, also when somebody has taken it back.
    fn said_by(&self, message: &MessageRecord) -> String {
        if message.recalled_by().is_none() {
            return says(message);
        }
        let of_event = || {
            let event = message.event_id.as_ref()?;
            self.of_bob.get(event).or_else(|| self.of_alice.get(event))
        };
        // Of one that somebody has deleted the phone may never hear which event
        // it was.
        let here = self.taken_back.get(&message.id);
        let here = here.or_else(|| self.written_here.get(&message.id));
        let body = here.or_else(of_event);
        body.expect("somebody has taken it back").clone()
    }

    /// Nothing but the messages that go out.
    async fn waits(&mut self, steps: usize) -> bool {
        let steps = steps.min(300);
        self.story.tell(format!("waits for {steps} steps"));
        for _ in 0..steps {
            assert!(poll!(&mut self.app.sending).is_pending());
            tokio::task::yield_now().await;
        }
        steps == 300
    }

    /// The app ends, wherever it was, and is opened again; or only what works
    /// in it is made anew; or the user logs in once more.
    async fn opens_again(&mut self) {
        let phone = self.app.phone.clone();
        let weather = self.weather;
        self.becomes(Weather::Fine);
        let (phone, unheard) = match self.dice.below(8) {
            0..=2 => {
                self.story.tell("begins anew");
                let phone = self.community.app(phone.matrix, phone.archive, phone.told, false);
                (phone, mem::take(&mut self.app.unheard))
            }
            3 => {
                self.story.tell("logs in once more");
                self.lacks_late |= self.longest_page < 1000;
                let notices = self.community.notices(&self.bob);
                self.old_notices = notices.into_iter().map(|notice| notice.event_id).collect();
                self.of_earlier_logins.extend(self.written.iter().cloned());
                (self.logs_in_again(phone).await, VecDeque::new())
            }
            _ => {
                self.story.tell("opens the app again");
                (self.community.reopen(phone).await, VecDeque::new())
            }
        };
        if self.dice.once_in(2) {
            // The first sync of a login has to come before that.
            let _ = phone.matrix.set_key_rule(&phone.room, phone.rule.clone()).await;
        }
        self.app = App::of(phone, unheard);
        self.becomes(weather);
    }

    /// The new login has the keys of the one before.
    async fn logs_in_again(&self, phone: Phone) -> Phone {
        // They are on the server after the next sync, of which the app does
        // not take in anything any more.
        phone.matrix.sync_once(Duration::ZERO).await.unwrap();
        let phone = self.community.log_in_again(phone).await;
        phone.matrix.recover(&self.recovery).await.unwrap();
        phone.sync().await;
        phone.matrix.restore_room_keys_from_backup().await.unwrap();
        phone
    }

    /// Whoever writes to the archive right now comes to an end.
    async fn comes_to_rest(&mut self) {
        let App { phone, sending, .. } = &mut self.app;
        let inner = &phone.channels.inner;
        let rests = async {
            inner.queue.read(&*inner.archive).await.unwrap();
            // Whoever waits for the lock already would get it after us, and
            // keep it.
            while inner.writing.try_lock().is_err() {
                tokio::task::yield_now().await;
            }
        };
        meanwhile(sending, rests, &self.dice, FOR_EVER).await;
    }

    /// What is in the channel, as the server has it.
    fn on_the_server(&self) -> Vec<String> {
        let Community { server, room, .. } = &self.community;
        let all = server.everything_in(room, &self.bob.matrix).unwrap();
        let messages = all.iter().filter(|event| work::is_message(event));
        messages
            .map(|event| event.content["body"].as_str().unwrap_or("?").to_owned())
            .collect()
    }

    /// What is in the channel on `phone`. Where there was no room left for one,
    /// it is at the place of the next one, and the IDs decide which of them
    /// comes first. Here these are as on the server.
    async fn timeline_of(&self, phone: &Phone) -> Vec<MessageRecord> {
        let there = self.on_the_server();
        let mut messages = phone.messages().await;
        for same in messages.chunk_by_mut(|one, other| one.timestamp == other.timestamp) {
            same.sort_by_key(|message| {
                let body = message.marks().gap.is_none().then(|| says(message));
                body.map(|body| there.iter().position(|there| *there == body))
            });
        }
        messages
    }

    /// No message is lost or there twice, none is somewhere else than on the
    /// server, and none is missing without a sign.
    async fn check(&mut self) {
        self.comes_to_rest().await;
        let there = self.on_the_server();
        if let Some(before) = &self.before {
            let new = there.iter().filter(|body| !before.contains(*body));
            self.late_for_others.extend(new.cloned());
        }
        let phone = &self.app.phone;
        self.story.tell(format!("  {}", phone.shows().await.join(", ")));
        let messages = self.timeline_of(phone).await;
        let mut seen = BTreeSet::new();
        let mut on_their_way = BTreeSet::new();
        for message in messages.iter().filter(|message| message.marks().gap.is_none()) {
            let body = self.said_by(message);
            assert!(seen.insert(body.clone()), "{body} is there twice");
            if message.event_id.is_none() || message.marks().unplaced || !stands(message) {
                on_their_way.insert(body.clone());
            }
            if why_not(phone, message).is_some() {
                self.failed.insert(body);
            } else if stands(message) && self.taken_back.contains_key(&message.id) {
                assert!(self.has_refused_it(message), "{body} was taken back");
                // When its answers got lost, the server has deleted it.
                on_their_way.insert(body);
            }
        }
        let taken_back: BTreeSet<&String> = self.taken_back.values().collect();
        for body in &self.written {
            let never_went = taken_back.contains(body) && !there.contains(body);
            assert!(seen.contains(body) || never_went, "{body} is lost");
        }
        // The phone has not heard of these yet, or not from somebody whom it
        // can believe that.
        on_their_way.extend(self.of_bob.values().chain(self.of_alice.values()).cloned());
        // So it is with what bob writes while the servers do not reach each
        // other. Later it is somewhere else than on the server.
        let of_bob = self.late_for_others.iter().filter(|body| body.starts_with('b'));
        on_their_way.extend(of_bob.cloned());
        let twice = there.iter().collect::<BTreeSet<_>>().len() < there.len();
        assert!(!twice, "the server has one twice: {there:?}");

        // From where on the server must have the next one, and whether the
        // phone says that something is missing before that.
        let (mut next, mut has_gap) = (0, true);
        for message in &messages {
            if message.marks().gap.is_some() {
                has_gap = true;
                continue;
            }
            let body = self.said_by(message);
            if on_their_way.contains(&body) {
                continue;
            }
            let at = there.iter().position(|there| *there == body);
            let at = at.unwrap_or_else(|| panic!("the server does not have {body}"));
            assert!(at >= next, "{body} is somewhere else on the server: {there:?}");
            let missing = there[next..at].iter().find(|body| !on_their_way.contains(*body));
            assert!(has_gap || missing.is_none(), "{missing:?} is missing without a sign");
            (next, has_gap) = (at + 1, false);
        }
    }

    /// Everything is well again, and whatever is missing gets there.
    async fn ends_well(&mut self) {
        self.story.tell("everything is well again");
        self.becomes(Weather::Fine);
        if self.before.is_some() {
            self.servers_part_or_meet();
        }
        for round in 0.. {
            assert!(round < 100, "it does not come to an end");
            for _ in 0..3 {
                self.syncs(FOR_EVER).await;
                self.waits(FOR_EVER).await;
                self.community.clock.advance(PAUSE);
            }
            self.syncs(FOR_EVER).await;
            let mut pages = 0;
            while self.app.phone.messages().await.iter().any(|m| m.marks().gap.is_some()) {
                self.scrolls_up(FOR_EVER).await;
                pages += 1;
                assert!(pages < 1000, "the gaps do not end");
            }
            self.check().await;
            // Nothing is missing any more: what the server does not have is
            // not there.
            let there = self.on_the_server();
            let phone = &self.app.phone;
            let messages = phone.messages().await;
            let mut is_over = phone.archive.records("channel", "back/").await.unwrap().is_empty();
            for message in messages.iter().filter(|message| stands(message)) {
                let body = says(message);
                if why_not(phone, message).is_some() {
                    self.story.tell(format!("sends {body} once more"));
                    assert!(!there.contains(&body), "nobody has seen that {body} went");
                    phone.channels.send_again(&phone.room, &message.id).await.unwrap();
                    is_over = false;
                } else if self.has_refused_it(message) {
                    self.story.tell(format!("takes {body} back once more"));
                    phone.channels.recall(&phone.room, &message.id).await.unwrap();
                } else if self.of_alice.values().any(|other| *other == body) && !there.contains(&body) {
                    is_over = false;
                    if !self.admins.contains(&"alice") {
                        self.story.tell("alice is an admin again");
                        self.admins = vec!["alice"];
                        self.community.has_admins(&self.admins).await;
                        break;
                    }
                    self.story.tell(format!("deletes {body} once more"));
                    phone.channels.delete(&phone.room, &message.id).await.unwrap();
                }
            }
            if is_over {
                break;
            }
        }

        let there = self.on_the_server();
        let phone = &self.app.phone;
        assert_eq!(phone.archive.records("channel", "was/").await.unwrap(), []);
        // Of those that alice has taken back the phone never finds out about
        // some whether they went, because it is another device by now.
        let outs = read_all::<Out>(&*phone.archive, "out/").await.unwrap();
        assert!(outs.iter().all(|out| out.taken_back.is_some()), "{outs:?}");
        self.shows_all(phone, &there, self.lacks_late).await;
        let taken_back: BTreeSet<&String> = self.taken_back.values().collect();
        // What bob has deleted can have gone once more, when nobody had told
        // the phone that it was there before.
        let of_bob: BTreeSet<&String> = self.of_bob.values().collect();
        for body in self.written.iter().filter(|body| !of_bob.contains(body)) {
            assert_ne!(there.contains(body), taken_back.contains(body), "{body}");
        }
        // The event of a deleted one does not come any more, either. Where the
        // word of the server is not enough, it still stands.
        for message in phone.messages().await.iter().filter(|message| message.marks().unplaced) {
            let by_bob = |event| self.of_bob.contains_key(event);
            let is_deleted = !stands(message) || message.event_id.as_ref().is_some_and(by_bob);
            assert!(is_deleted, "{} has no place", says(message));
        }
        let waits = |body: &&String| {
            let is_overtaken = self.failed.contains(*body) || self.files.contains_key(*body);
            !is_overtaken && !of_bob.contains(body)
        };
        let went = there.iter().filter(|body| body.starts_with('a')).filter(waits);
        let stand = self.written.iter().filter(|body| !taken_back.contains(body));
        let in_order = stand.filter(waits);
        assert!(went.eq(in_order), "in another order: {there:?}");

        // Whoever else is there has them all as well, each once.
        self.bob.sync().await;
        let mut pages = 0;
        while self.bob.messages().await.iter().any(|m| m.marks().gap.is_some()) {
            pages += 1;
            assert!(pages < 1000, "the gaps of bob do not end");
            let gap = self.bob.messages().await.into_iter().find(|m| m.marks().gap.is_some());
            self.bob
                .channels
                .fill_gap(&self.bob.room, &gap.unwrap().id)
                .await
                .unwrap();
        }
        // What he has deleted, and alice has sent once more, has the number of
        // the one that he has deleted. His phone takes it for a copy.
        let shown = self.shown_on(&self.bob).await;
        let is_a_copy = |body: &String| self.is_encrypted() && of_bob.contains(body) && !shown.contains(body);
        let for_bob: Vec<_> = there.iter().filter(|body| !is_a_copy(body)).cloned().collect();
        self.shows_all(&self.bob, &for_bob, false).await;
        self.files_are_there(&there).await;
    }

    /// `phone` shows `there`: each message once, and in this order what did not
    /// come late, which it alone may lack.
    async fn shows_all(&self, phone: &Phone, there: &[String], lacks_late: bool) {
        let shown = self.shown_on(phone).await;
        let in_time = |all: &[String]| {
            let in_time = all.iter().filter(|body| !self.late_for_others.contains(*body));
            in_time.cloned().collect::<Vec<_>>()
        };
        assert_eq!(in_time(&shown), in_time(there));
        let sorted = |all: &[String]| {
            let mut all = all.to_vec();
            all.retain(|body| !lacks_late || shown.contains(body));
            all.sort_unstable();
            all
        };
        assert_eq!(sorted(&shown), sorted(there));
    }

    /// The messages that stand on `phone`, but for those that the server does
    /// not have any more. Somebody has taken these back, and the phone could
    /// not hear that from them: the server never took the notice, or nobody
    /// vouches for its key; or it is about an own message from before the last
    /// login, of which the phone did not know yet that it had gone, or does
    /// not know with which key.
    async fn shown_on(&self, phone: &Phone) -> Vec<String> {
        let all = self.community.server.everything_in(&phone.room, &phone.matrix).unwrap();
        let there: BTreeSet<&EventId> = all.iter().map(|event| &event.event_id).collect();
        let mut notices: Vec<_> = all.iter().filter(|event| event.event_type == RECALL).collect();
        let waiting = read_all::<Waiting>(&*phone.archive, "waits/").await.unwrap();
        notices.retain(|notice| {
            let waits = |waiting: &Waiting| waiting.message.as_str() == notice.event_id.as_str();
            let is_old = phone.me != self.bob.me && self.old_notices.contains(&notice.event_id);
            !is_old && !waiting.iter().any(waits)
        });
        let told: BTreeSet<_> = notices
            .iter()
            .filter_map(|notice| notice.content["event_id"].as_str())
            .collect();

        let mut shown = Vec::new();
        for message in self.timeline_of(phone).await.iter().filter(|message| stands(message)) {
            let event = message.event_id.as_ref().expect("nothing waits any more");
            if there.contains(event) {
                shown.push(says(message));
                continue;
            }
            let marks = message.marks();
            let has_no_stamp = marks.stamp.is_none() && message.content.get(NUMBER).is_some();
            let is_told = !self.is_encrypted() || told.contains(event.as_str());
            let body = says(message);
            let is_unsure = (marks.unplaced || has_no_stamp) && self.of_earlier_logins.contains(&body);
            let lacks_it = self.lacks_late && phone.me != self.bob.me && self.late_for_others.contains(&body);
            assert!(!is_told || is_unsure || lacks_it, "{body} was taken back");
        }
        shown
    }

    /// The server keeps the files that messages show, and no others. These are
    /// `there`.
    async fn files_are_there(&self, there: &[String]) {
        let phone = &self.app.phone;
        // The first time the server can say that an event with a file is
        // deleted by now, and only then hears that it can go.
        for _ in 0..2 {
            phone.media.settle_all().await.unwrap();
        }
        assert_eq!(phone.archive.noted_files("media").await.unwrap(), []);
        assert_eq!(phone.archive.records("media", "").await.unwrap(), []);
        self.community.clock.advance(DAY * 2);
        let mut used = 0;
        for message in self.bob.messages().await {
            let body = says(&message);
            let Some(size) = self.files.get(&body).filter(|_| there.contains(&body)) else {
                continue;
            };
            let uri = file_of(&message.content).unwrap().uri;
            let is_there = self.community.server.file_at(&uri).is_some();
            assert!(is_there || self.late.contains(&body), "the file of {body} is gone");
            if is_there {
                assert_eq!(self.bob.opens_file(&message.id).await, bytes(*size));
                used += size;
            }
        }
        assert_eq!(self.community.used(phone).await, used as u64);
    }
}

/// Whether `message` says something: it is no gap, and nobody has taken it
/// back.
fn stands(message: &MessageRecord) -> bool {
    message.marks().gap.is_none() && message.recalled_by().is_none()
}

fn says(message: &MessageRecord) -> String {
    message.content["body"].as_str().unwrap_or("?").to_owned()
}

/// Whether the server has heard from `phone` which event shows the file of
/// `message`.
async fn has_told_of(phone: &Phone, message: &MessageRecord) -> bool {
    let Some(event) = &message.event_id else {
        return false;
    };
    let ids = slice::from_ref(&message.id);
    let files = phone.archive.files_of(&phone.conversation(), ids).await.unwrap();
    let untold = phone.archive.records("media", "shown/").await.unwrap();
    let is_about = |word: &[u8]| String::from_utf8_lossy(word).contains(event.as_str());
    files.iter().all(|file| file.notes.is_empty()) && !untold.iter().any(|(_, word)| is_about(word))
}

/// Why the own `message` did not go.
fn why_not(phone: &Phone, message: &MessageRecord) -> Option<UsirError> {
    let is_own = message.sender == phone.me && message.marks().gap.is_none();
    match phone.channels.state_of(&phone.room, message).filter(|_| is_own) {
        Some(OutgoingState::Failed(error)) => Some(error),
        _ => None,
    }
}

#[tokio::test]
async fn whatever_happens_each_message_goes_once() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(or);
    let from = number("WALK_FROM", 0);
    for seed in from..from + number("WALKS", LIVES) {
        let mut life = Life::new(seed).await;
        for _ in 0..EVENTS {
            life.goes_on().await;
            life.check().await;
        }
        life.ends_well().await;
    }
}
