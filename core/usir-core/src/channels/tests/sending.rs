// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of the user on their way to the server. Whatever happens to
//! the network, the server and the app: none gets lost, and none is there
//! twice.

mod files;
mod places;
mod random;
mod recalls;
mod writing;

use std::future::pending;
use std::task::Poll;

use futures::future::{Either, select};
use futures::poll;
use usir_testkit::matrix::MESSAGE_IDS_KEPT;
use usir_types::archive::codes::STORAGE_FULL;
use usir_types::archive::{ArchiveChange, TimelineNote};
use usir_types::crypto::RecoverySecret;
use usir_types::error::codes::{M_FORBIDDEN, M_UNKNOWN, M_UNKNOWN_TOKEN};
use usir_types::matrix::TimelineGap;

use super::super::queue::{Back, Out};
use super::super::stamp::NUMBER;
use super::*;

const HOUR: Duration = Duration::from_secs(60 * 60);

impl Community {
    /// The app on `phone` ends, whatever it was doing, and is opened again.
    pub(super) async fn reopen(&self, phone: Phone) -> Phone {
        self.reopen_as(phone, false).await
    }

    async fn reopen_as(&self, phone: Phone, suspended: bool) -> Phone {
        let matrix = self.server.client();
        let session = phone.matrix.session().unwrap();
        matrix.restore_session(session).await.unwrap();
        self.app(matrix, phone.archive, phone.told, suspended)
    }

    /// The user of `phone` logs in there once more, which makes it another
    /// device.
    pub(super) async fn log_in_again(&self, phone: Phone) -> Phone {
        let name = phone.me.localpart().unwrap();
        let matrix = self.server.logged_in_client(name).await;
        self.app(matrix, phone.archive, phone.told, false)
    }

    /// What was said in the channel, as the server has it for `reader`.
    pub(super) async fn has(&self, reader: &Phone) -> Vec<String> {
        let all = TimelineGap::whole_timeline();
        let page = reader.matrix.fill_gap(&self.room, &all, 1000).await.unwrap();
        let messages = page.events.iter().filter(|event| work::is_message(event));
        messages
            .map(|event| event.content["body"].as_str().unwrap_or("?").to_owned())
            .collect()
    }
}

impl Phone {
    /// The user writes something, a second after the last.
    pub(super) async fn writes(&self, body: &str) -> MessageId {
        self.clock.advance(SECOND);
        self.channels.send(&self.room, text(body)).await.unwrap()
    }

    async fn takes_back(&self, id: &MessageId) -> Result<()> {
        self.channels.recall(&self.room, id).await
    }

    async fn sends_again(&self, id: &MessageId) -> Result<()> {
        self.channels.send_again(&self.room, id).await
    }

    /// The engine of the communities has said who gets the keys, before the
    /// first sync.
    async fn has_its_rule(&self) {
        let set = self.matrix.set_key_rule(&self.room, self.rule.clone());
        set.await.unwrap();
    }

    async fn message(&self, id: &MessageId) -> MessageRecord {
        self.archive.message(&self.conversation(), id).await.unwrap().unwrap()
    }

    /// Everything that can go out does. Gives the errors after which the next
    /// message waits for a better moment.
    pub(super) async fn sends_out(&self) -> Vec<UsirError> {
        let errors = Mutex::new(Vec::new());
        let pause = |(), error, _| {
            errors.lock().unwrap().push(error);
            pending()
        };
        let sending = self.channels.keep_sending(|| (), pause);
        assert_eq!(goes_on(&mut Box::pin(sending), 500).await, None);
        errors.into_inner().unwrap()
    }

    /// The messages in their order, but no gap at the beginning, and with those
    /// of the user that the server has not confirmed how far they are.
    async fn shows(&self) -> Vec<String> {
        let messages = self.messages().await;
        let mut on_their_way = self.channels.outgoing(&self.room).next().await.unwrap();
        let (mut shown, mut seen) = (Vec::new(), Vec::new());
        for message in &messages {
            let what = in_words(message);
            let is_from_user = message.sender == self.me && message.marks().gap.is_none();
            let state = self.channels.state_of(&self.room, message);
            shown.push(match state.filter(|_| is_from_user) {
                Some(state) => format!("{what} ({})", how_far(&state)),
                None => what,
            });
            let state = self.channels.state_of(&self.room, message).filter(|_| is_from_user);
            seen.extend(
                state
                    .filter(|state| *state != OutgoingState::FromBackup)
                    .map(|state| Outgoing {
                        id: message.id.clone(),
                        state,
                    }),
            );
        }
        // Those that go do that in their order.
        for all in [&mut on_their_way, &mut seen] {
            all.sort_by_key(|one| matches!(one.state, OutgoingState::NotRecalled(_)).then(|| one.id.clone()));
        }
        assert_eq!(on_their_way, seen, "whoever shows one hears the same");
        let mut kept = kept::read_all::<Out>(&*self.archive, "out/").await.unwrap();
        kept.retain(|out| out.taken_back.is_none());
        let mut refused = kept::read_all::<Back>(&*self.archive, "back/").await.unwrap();
        refused.retain(|back| back.failed.is_some());
        let count = kept.len() + refused.len();
        assert_eq!(count, seen.len(), "the archive has nothing else on its way");
        if let Some(read) = read_up_to(&*self.archive, &self.room).await.unwrap() {
            let unread = messages.iter().filter(|message| message.timestamp > read);
            let unread = unread.filter(|message| counts_as_unread(message, &self.me)).count();
            let counted = self.archive.unread(&self.conversation()).await.unwrap();
            assert_eq!(counted, u32::try_from(unread).unwrap(), "{shown:?}");
        }
        shown.drain(..usize::from(shown.first().is_some_and(|first| first == "…")));
        shown
    }
}

fn how_far(state: &OutgoingState) -> &str {
    match state {
        OutgoingState::Sending => "sending",
        OutgoingState::Waiting => "waiting",
        OutgoingState::Failed(error) => &error.code,
        OutgoingState::FromBackup => "from a backup",
        OutgoingState::NotRecalled(_) => "not recalled",
    }
}

/// Goes on with `work` for that many steps, or until it ends. An archive that
/// takes turns makes a step of each time that somebody reads or writes
/// something there.
pub(super) async fn goes_on<F: Future + Unpin>(work: &mut F, steps: usize) -> Option<F::Output> {
    for _ in 0..steps {
        if let Poll::Ready(output) = poll!(&mut *work) {
            return Some(output);
        }
        tokio::task::yield_now().await;
    }
    None
}

/// The server or something in front of it is in trouble, and nobody knows
/// what became of the message.
fn unwell() -> UsirError {
    UsirError::new(ErrorKind::Unavailable, M_UNKNOWN, "502")
}

fn logged_out() -> UsirError {
    UsirError::new(ErrorKind::Unauthorized, M_UNKNOWN_TOKEN, "who are you?")
}

fn full() -> UsirError {
    UsirError::new(ErrorKind::Conflict, STORAGE_FULL, "no space on the phone")
}

pub(super) fn forbidden() -> UsirError {
    UsirError::new(ErrorKind::Forbidden, M_FORBIDDEN, "not you")
}

#[tokio::test]
async fn a_message_is_there_at_once_and_goes_out_by_itself() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let id = alice.writes("one").await;
        assert_eq!(alice.shows().await, ["one (sending)"]);
        let written = alice.message(&id).await;
        assert_eq!(written.event_id, None);

        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.shows().await, ["one"]);
        let state = alice.channels.state_of(&community.room, &written);
        assert_eq!(state, None, "it went after somebody had read that");
        let sent = alice.message(&id).await;
        assert!(sent.event_id.is_some() && sent.marks().unplaced);
        // It is the same one when the sync brings it, also once more.
        for _ in 0..2 {
            let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
            alice.hear(&items).await;
            alice.hear(&items).await;
            assert_eq!(alice.shows().await, ["one"]);
            let there = alice.message(&id).await;
            assert_eq!((&there.event_id, there.marks().unplaced), (&sent.event_id, false));
        }

        bob.sync().await;
        assert_eq!(bob.shows().await, ["one"]);
        assert_eq!(bob.stands().await.1, 1);
        let (here, there) = (alice.message(&id).await, bob.messages().await.pop().unwrap());
        assert_eq!(there.event_id, here.event_id);
        assert_eq!(
            there.content[NUMBER].is_object(),
            encrypted,
            "it tells one from its copies"
        );
        assert_eq!(there.marks().stamp, here.marks().stamp);
        assert_eq!(there.marks().stamp.is_some(), encrypted);
    }
}

#[tokio::test]
async fn whoever_shows_a_message_hears_how_far_it_is() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let mut outgoing = alice.channels.outgoing(&community.room);
    assert_eq!(outgoing.next().await, Some(Vec::new()));
    let id = alice.writes("one").await;
    let is = |state| Some(Some(vec![Outgoing { id: id.clone(), state }]));
    assert_eq!(outgoing.next().now_or_never(), is(OutgoingState::Sending));
    assert_eq!(outgoing.next().now_or_never(), None);
    community.network.set_reachable(false);
    assert_eq!(alice.sends_out().await.len(), 1);
    assert_eq!(outgoing.next().now_or_never(), is(OutgoingState::Waiting));
    // Another attempt is nothing new.
    assert_eq!(alice.sends_out().await.len(), 1);
    assert_eq!(outgoing.next().now_or_never(), None);
    community.network.set_reachable(true);
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(outgoing.next().now_or_never(), is(OutgoingState::Failed(forbidden())));
    community.server.refuse_messages(None);
    alice.channels.send_again(&community.room, &id).await.unwrap();
    assert_eq!(outgoing.next().now_or_never(), is(OutgoingState::Sending));
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(outgoing.next().now_or_never(), Some(Some(Vec::new())));
}

/// Whoever hears of a message in the archive can ask at once how far it is.
#[tokio::test]
async fn nobody_takes_a_new_message_for_one_of_a_backup() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    alice.archive.take_turns();
    let mut life = Box::pin(async {
        alice.channels.send(&alice.room, text("one")).await.unwrap();
        while alice.channels.inner.send_next(&alice.room).await.unwrap() {}
        alice.sync().await;
    });
    let mut seen = Vec::new();
    while goes_on(&mut life, 1).await.is_none() {
        for message in alice.messages().await {
            let state = alice.channels.state_of(&alice.room, &message);
            seen.push(state.as_ref().map_or("sent", how_far).to_owned());
        }
    }
    seen.dedup();
    assert_eq!(seen, ["sending", "sent"]);
}

#[tokio::test]
async fn what_is_written_without_a_network_goes_later_and_in_order() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    community.network.set_reachable(false);
    let one = alice.writes("one").await;
    for body in ["two", "three"] {
        alice.writes(body).await;
    }
    let sending = ["one (sending)", "two (sending)", "three (sending)"];
    assert_eq!(alice.shows().await, sending);
    alice.channels.send_again(&community.room, &one).await.unwrap();
    assert_eq!(alice.shows().await, sending, "it goes anyway");
    let errors = alice.sends_out().await;
    let codes: Vec<_> = errors.iter().map(|error| error.code.as_str()).collect();
    assert_eq!(codes, [codes::NOT_SENT], "the others wait for the first");
    let waiting = ["one (waiting)", "two (waiting)", "three (waiting)"];
    assert_eq!(alice.shows().await, waiting);

    // However often the app is opened meanwhile, and however late it is.
    let alice = community.reopen(alice).await;
    community.clock.advance(2 * MESSAGE_IDS_KEPT);
    let alice = community.reopen(alice).await;
    alice.sends_out().await;
    assert_eq!(alice.shows().await, sending);
    community.network.set_reachable(true);
    alice.sync().await;
    alice.writes("four").await;
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    let all = ["one", "two", "three", "four"];
    assert_eq!(alice.shows().await, all);
    assert_eq!(community.has(&bob).await, all);
}

/// The server took it, and nobody has heard of that.
#[tokio::test]
async fn an_answer_that_gets_lost_does_not_make_two_of_one() {
    for (encrypted, sync_is_first) in [(false, false), (false, true), (true, false), (true, true)] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        alice.writes("one").await;
        alice.writes("two").await;
        community.server.lose_answers_to_messages(true);
        for _ in 0..3 {
            assert_eq!(alice.sends_out().await.len(), 1);
            assert_eq!(alice.shows().await, ["one (waiting)", "two (waiting)"]);
            assert_eq!(community.has(&bob).await, ["one"]);
        }
        if sync_is_first {
            alice.sync().await;
            assert_eq!(alice.shows().await, ["one", "two (waiting)"]);
        }
        let alice = community.reopen(alice).await;
        community.server.lose_answers_to_messages(false);
        alice.has_its_rule().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.shows().await, ["one", "two"]);
        alice.sync().await;
        assert_eq!(alice.shows().await, ["one", "two"]);
        assert_eq!(community.has(&bob).await, ["one", "two"]);
    }
}

/// From the moment on that the user has sent it until the archive has it at
/// its place: the app ends after each step in turn.
#[tokio::test]
async fn wherever_the_app_ends_a_message_goes_once() {
    let mut endings = Vec::new();
    for encrypted in [false, true] {
        for loses_answer in [false, true] {
            for steps in 0.. {
                let community = Community::new(encrypted).await;
                let (alice, bob) = (community.member("alice").await, community.member("bob").await);
                alice.archive.take_turns();
                community.server.lose_answers_to_messages(loses_answer);
                let is_written = AtomicBool::default();
                let life = async {
                    alice.channels.send(&alice.room, text("one")).await.unwrap();
                    is_written.store(true, Ordering::SeqCst);
                    while alice.channels.inner.send_next(&alice.room).await.unwrap_or_default() {}
                    alice.sync().await;
                };
                let has_ended = goes_on(&mut Box::pin(life), steps).await.is_some();
                let is_written = is_written.load(Ordering::SeqCst);

                community.server.lose_answers_to_messages(false);
                let alice = community.reopen(alice).await;
                let is_there = !alice.shows().await.is_empty();
                assert!(is_there || !is_written, "lost after {steps} steps");
                alice.sync().await;
                assert_eq!(alice.sends_out().await, []);
                alice.sync().await;
                let expected = ["one"; 1][..usize::from(is_there)].to_vec();
                assert_eq!(alice.shows().await, expected, "after {steps} steps");
                assert_eq!(community.has(&bob).await, expected, "after {steps} steps");
                if has_ended {
                    endings.push(steps);
                    break;
                }
            }
        }
    }
    // Otherwise it has not been ended in between.
    assert!(endings.iter().all(|steps| *steps > 20), "{endings:?}");
}

/// Something goes wrong with the archive: after each step in turn it cannot be
/// written to for once.
#[tokio::test]
async fn an_archive_that_is_full_for_a_moment_loses_nothing() {
    for steps in 0.. {
        let community = Community::new(true).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        alice.writes("one").await;
        alice.archive.take_turns();
        let mut sending = Box::pin(alice.channels.inner.send_next(&alice.room));
        let has_ended = goes_on(&mut sending, steps).await.is_some();
        alice.archive.fail_next_commit();
        if !has_ended && let Err(error) = sending.await {
            assert_eq!(error.kind, ErrorKind::Internal);
            assert_eq!(alice.shows().await, ["one (sending)"]);
        } else {
            // Nobody has written anything since.
            alice.archive.commit(Vec::new()).await.unwrap_err();
        }
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(alice.shows().await, ["one"]);
        alice.sync().await;
        assert_eq!(alice.shows().await, ["one"]);
        assert_eq!(community.has(&bob).await, ["one"]);
        if has_ended {
            assert!(steps > 10, "{steps}");
            break;
        }
    }

    // One that cannot be written at all is not there, and does not go.
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    alice.archive.fail_next_commit();
    let refused = alice.channels.send(&community.room, text("one")).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Internal);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, [""; 0]);
    assert_eq!(community.has(&alice).await, [""; 0]);
}

/// The sync brings it while the phone still waits for the answer, at each
/// moment in turn.
#[tokio::test]
async fn a_sync_can_come_before_the_answer() {
    for encrypted in [false, true] {
        for steps in 0.. {
            let community = Community::new(encrypted).await;
            let (alice, bob) = (community.member("alice").await, community.member("bob").await);
            alice.writes("one").await;
            alice.archive.take_turns();
            let mut sending = Box::pin(alice.channels.inner.send_next(&alice.room));
            let has_ended = goes_on(&mut sending, steps).await.is_some();
            match has_ended {
                true => alice.sync().await,
                false => assert_eq!(tokio::join!(sending, alice.sync()).0, Ok(true)),
            }
            assert_eq!(alice.shows().await, ["one"], "after {steps} steps");
            alice.sync().await;
            assert_eq!(alice.shows().await, ["one"], "after {steps} steps");
            assert_eq!(community.has(&bob).await, ["one"], "after {steps} steps");
            if has_ended {
                assert!(steps > 10, "{steps}");
                break;
            }
        }
    }
}

#[tokio::test]
async fn what_the_server_refuses_stays_and_the_others_go() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let one = alice.writes("one").await;
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.sends_out().await, [], "nothing waits for another attempt");
    assert_eq!(*alice.told.lost.lock().unwrap(), std::slice::from_ref(&community.room));
    assert_eq!(alice.shows().await, ["one (M_FORBIDDEN)"]);
    community.server.refuse_messages(None);
    alice.writes("two").await;
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    let alice = community.reopen(alice).await;
    alice.sync().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["one (M_FORBIDDEN)", "two"]);

    // The user wants it to go now: it is the last one then.
    let before = alice.message(&one).await;
    alice.clock.advance(SECOND);
    alice.channels.send_again(&community.room, &one).await.unwrap();
    assert_eq!(alice.shows().await, ["two", "one (sending)"]);
    assert_eq!(alice.message(&one).await.sent_at(), community.clock.now());
    assert!(before.sent_at() < community.clock.now());
    alice.channels.send_again(&community.room, &one).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    alice.channels.send_again(&community.room, &one).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["two", "one"]);
    assert_eq!(community.has(&bob).await, ["two", "one"]);

    let nowhere = MessageId::new("nowhere");
    let of_bob = MessageId::of_event(&bob.says("three").await);
    alice.sync().await;
    for other in [nowhere, of_bob] {
        let refused = alice.channels.send_again(&community.room, &other).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound);
    }
}

/// Of some errors nobody knows whether they pass.
#[tokio::test]
async fn a_message_does_not_go_again_and_again_for_ever() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    alice.writes("one").await;
    community.server.refuse_messages(Some(UsirError::internal("odd")));
    for _ in 0..4 {
        assert_eq!(alice.sends_out().await, [UsirError::internal("odd")]);
        assert_eq!(alice.shows().await, ["one (waiting)"]);
    }
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["one (USIR_CLIENT_INTERNAL)"]);
    // The next one has as many attempts.
    alice.writes("two").await;
    assert_eq!(alice.sends_out().await.len(), 1);
    assert_eq!(alice.shows().await, ["one (USIR_CLIENT_INTERNAL)", "two (waiting)"]);

    // A server that is not well for a while is something else, and so is a
    // login that has ended: the next one goes on. On a full phone the user has
    // to hear why, and makes space.
    let is = |how: &str| ["one (USIR_CLIENT_INTERNAL)".to_owned(), format!("two ({how})")];
    for (passes, how) in [(unwell(), "waiting"), (full(), STORAGE_FULL), (logged_out(), "waiting")] {
        community.server.refuse_messages(Some(passes.clone()));
        for _ in 0..20 {
            assert_eq!(alice.sends_out().await, std::slice::from_ref(&passes));
        }
        assert_eq!(alice.shows().await, is(how));
    }
    community.server.refuse_messages(None);
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["one (USIR_CLIENT_INTERNAL)", "two"]);
}

/// A server that went back to a backup may not know any more that the account
/// is in the channel.
#[tokio::test]
async fn a_message_goes_once_the_account_is_back_in() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    let server = community.server.clone();
    *alice.told.comes_back.lock().unwrap() = Box::new(move || {
        server.refuse_messages(None);
        Ok(true)
    });
    community.server.refuse_messages(Some(forbidden()));
    alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["one"]);
    assert_eq!(alice.told.lost.lock().unwrap().len(), 1);

    // Without a network nobody can tell.
    community.server.refuse_messages(Some(forbidden()));
    let mut is_reachable = false;
    let server = community.server.clone();
    *alice.told.comes_back.lock().unwrap() = Box::new(move || {
        if !std::mem::replace(&mut is_reachable, true) {
            return Err(UsirError::network("not now"));
        }
        server.refuse_messages(None);
        Ok(true)
    });
    alice.writes("two").await;
    assert_eq!(alice.sends_out().await, [UsirError::network("not now")]);
    assert_eq!(alice.shows().await, ["one", "two (waiting)"]);
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["one", "two"]);

    // It is in, and the server refuses all the same: that is all.
    community.server.refuse_messages(Some(forbidden()));
    *alice.told.comes_back.lock().unwrap() = Box::new(|| Ok(true));
    alice.writes("three").await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["one", "two", "three (M_FORBIDDEN)"]);
    assert_eq!(alice.told.lost.lock().unwrap().len(), 4);
    assert_eq!(community.has(&bob).await, ["one", "two"]);
}

#[tokio::test]
async fn nothing_goes_while_the_account_is_suspended() {
    let community = Community::new(true).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    // The server took the first one before that, and nobody has heard of it.
    community.server.lose_answers_to_messages(true);
    alice.writes("one").await;
    let two = alice.writes("two").await;
    alice.sends_out().await;
    community.server.lose_answers_to_messages(false);
    community.server.set_suspended(&alice.me, true);
    assert_eq!(alice.sends_out().await, [UsirError::suspended()]);
    assert_eq!(alice.shows().await, ["one", "two (waiting)"]);
    assert_eq!(*alice.told.lost.lock().unwrap(), [], "the account is in the channel");

    // The phone knows it by now.
    let alice = community.reopen_as(alice, true).await;
    alice.sync().await;
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["one", "two (M_USER_SUSPENDED)"]);
    let refused = [
        alice.channels.send(&community.room, text("three")).await.map(|_| ()),
        alice.channels.send_again(&community.room, &two).await,
    ];
    assert_eq!(refused, [(); 2].map(|()| Err(UsirError::suspended())));

    // It goes by itself once that is over.
    community.server.set_suspended(&alice.me, false);
    let alice = community.reopen(alice).await;
    assert_eq!(alice.shows().await, ["one", "two (sending)"]);
    alice.sync().await;
    assert_eq!(alice.sends_out().await, []);
    alice.sync().await;
    assert_eq!(alice.shows().await, ["one", "two"]);
    assert_eq!(community.has(&bob).await, ["one", "two"]);
}

/// The server forgets the ID of a message after a day. If it has it, the next
/// sync brings that; otherwise only the user can decide that it goes again.
#[tokio::test]
async fn after_a_day_nobody_can_tell_whether_a_message_went() {
    for encrypted in [false, true] {
        for has_arrived in [false, true] {
            let community = Community::new(encrypted).await;
            let (alice, bob) = (community.member("alice").await, community.member("bob").await);
            community.server.lose_answers_to_messages(has_arrived);
            community.server.refuse_messages((!has_arrived).then(unwell));
            let one = alice.writes("one").await;
            assert_eq!(alice.sends_out().await.len(), 1);
            community.server.lose_answers_to_messages(false);
            community.server.refuse_messages(None);

            let alice = community.reopen(alice).await;
            community.clock.advance(23 * HOUR);
            alice.has_its_rule().await;
            assert_eq!(alice.sends_out().await, []);
            assert_eq!(alice.shows().await, ["one (waiting)"], "until there was a sync");
            alice.sync().await;
            assert_eq!(alice.sends_out().await, []);
            if has_arrived {
                assert_eq!(alice.shows().await, ["one"]);
                assert_eq!(alice.message(&one).await.id, one);
            } else {
                assert_eq!(alice.shows().await, ["one (USIR_CHANNEL_MAY_BE_SENT)"]);
                alice.channels.send_again(&community.room, &one).await.unwrap();
                assert_eq!(alice.sends_out().await, []);
                alice.sync().await;
                assert_eq!(alice.shows().await, ["one"]);
            }
            assert_eq!(community.has(&bob).await, ["one"]);
        }
    }
}

/// The server took it, and refused it when it came once more. The next login
/// does not take that for the whole truth.
#[tokio::test]
async fn a_message_that_was_refused_may_be_there_all_the_same() {
    let community = Community::new(false).await;
    let (alice, bob) = (community.member("alice").await, community.member("bob").await);
    bob.says("zero").await;
    alice.sync().await;
    let one = alice.writes("one").await;
    community.server.lose_answers_to_messages(true);
    assert_eq!(alice.sends_out().await.len(), 1);
    community.server.lose_answers_to_messages(false);
    community.server.refuse_messages(Some(forbidden()));
    assert_eq!(alice.sends_out().await, []);
    assert_eq!(alice.shows().await, ["zero", "one (M_FORBIDDEN)"]);
    community.server.refuse_messages(None);

    let alice = community.log_in_again(alice).await;
    alice.sync().await;
    alice.channels.send_again(&community.room, &one).await.unwrap();
    assert_eq!(alice.sends_out().await, []);
    let shown = alice.shows().await;
    assert_eq!(
        shown,
        ["zero", "…", "one (USIR_CHANNEL_MAY_BE_SENT)"],
        "nobody has said so"
    );
    let gap = alice.gap_after("zero").await;
    alice.channels.fill_gap(&community.room, &gap).await.unwrap();
    assert_eq!(alice.shows().await, ["zero", "one"]);
    assert_eq!(community.has(&bob).await, ["zero", "one"]);
}

/// Not every server names them, not even to the phone that sent them. Then
/// their numbers say so, and where there are none the answer does.
#[tokio::test]
async fn a_server_need_not_say_which_message_an_event_is() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        community.server.lose_answers_to_messages(true);
        let one = alice.writes("one").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        bob.says("two").await;
        let mut items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
        for item in &mut items {
            if let SyncItem::Timeline(event) = item {
                event.sent_as = None;
            }
        }
        alice.hear(&items).await;
        alice.matrix.taken(alice.matrix.position()).await.unwrap();
        let shown: &[&str] = match encrypted {
            true => &["one", "two"],
            false => &["one", "two", "one (waiting)"],
        };
        assert_eq!(alice.shows().await, shown);
        for _ in 0..2 {
            assert_eq!(alice.sends_out().await, []);
            assert_eq!(alice.shows().await, ["one", "two"]);
            assert!(alice.message(&one).await.event_id.is_some(), "it keeps its ID");
            alice.sync().await;
        }
        assert_eq!(community.has(&bob).await, ["one", "two"]);
    }
}

/// Whatever the server says of which message it is.
#[tokio::test]
async fn what_somebody_else_says_is_not_the_message_on_its_way() {
    let community = Community::new(false).await;
    let alice = community.member("alice").await;
    let one = alice.writes("one").await;
    let mut of_bob = community.text("one", "bob");
    of_bob.sent_as = Some(one.clone());
    alice.hear_of(&[&of_bob]).await;
    assert_eq!(alice.shows().await, ["one", "one (sending)"]);
    assert_eq!(alice.message(&one).await.event_id, None);
}

/// The user says the same now and then, and on two phones at once.
#[tokio::test]
async fn the_same_text_need_not_be_the_same_message() {
    for has_arrived in [false, true] {
        let community = Community::new(false).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let tablet = community.phone("alice").await;
        tablet.sync().await;
        // The server names what this phone has sent.
        community.server.refuse_messages(Some(unwell()));
        alice.writes("hi").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.refuse_messages(None);
        tablet.says("hi").await;
        alice.sync().await;
        assert_eq!(alice.shows().await, ["hi", "hi (waiting)"]);
        assert_eq!(alice.sends_out().await, []);
        alice.sync().await;
        assert_eq!(alice.shows().await, ["hi"; 2]);

        // After the next login it does not any more. One from long before is
        // another one, and so is the second of two.
        tablet.says("hi").await;
        community.clock.advance(HOUR);
        community.server.lose_answers_to_messages(has_arrived);
        community.server.refuse_messages((!has_arrived).then(unwell));
        let last = alice.writes("hi").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        community.server.refuse_messages(None);
        if has_arrived {
            tablet.says("hi").await;
        }
        let alice = community.log_in_again(alice).await;
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        let not_known = "hi (USIR_CHANNEL_MAY_BE_SENT)";
        assert_eq!(alice.shows().await, ["hi", "hi", "…", not_known]);
        let gap = alice.gap_after("hi").await;
        alice.channels.fill_gap(&community.room, &gap).await.unwrap();
        let shown = match has_arrived {
            true => vec!["hi"; 5],
            false => vec!["hi", "hi", "hi", not_known],
        };
        assert_eq!(alice.shows().await, shown);
        assert_eq!(alice.message(&last).await.event_id.is_some(), has_arrived);
        assert_eq!(community.has(&bob).await.len(), 3 + 2 * usize::from(has_arrived));
    }
}

/// The server never knew the ID of another device, and need not: nobody has
/// tried yet.
#[tokio::test]
async fn the_next_login_goes_on_with_what_waits() {
    for encrypted in [false, true] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        community.network.set_reachable(false);
        alice.writes("one").await;
        alice.writes("two").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.network.set_reachable(true);

        let alice = community.log_in_again(alice).await;
        alice.sync().await;
        // From then on it is this one's.
        community.server.lose_answers_to_messages(true);
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        assert_eq!(alice.shows().await, ["one (waiting)", "two (waiting)"]);
        assert_eq!(alice.sends_out().await, []);
        for _ in 0..2 {
            assert_eq!(alice.shows().await, ["one", "two"]);
            alice.sync().await;
        }
        assert_eq!(community.has(&bob).await.len(), 2);
    }
}

/// A login ends while messages go out, after each step in turn. What is under
/// way comes to its end before that, so the next login knows what has gone.
#[tokio::test]
async fn the_next_login_knows_what_has_gone() {
    let texts = ["one", "two"];
    for steps in 0.. {
        let community = Community::new(true).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        for body in texts {
            alice.writes(body).await;
        }
        alice.archive.take_turns();
        let ending = alice.clone();
        let mut sending = Box::pin(ending.channels.keep_sending(|| (), |(), _, _| pending()));
        assert_eq!(goes_on(&mut sending, steps).await, None);
        let stopping = Box::pin(ending.channels.stop_sending());
        let Either::Right((_stopped, mut sending)) = select(sending, stopping).await else {
            panic!("it goes on until it is dropped");
        };
        let gone = community.has(&bob).await;
        assert_eq!(goes_on(&mut sending, 100).await, None);
        assert_eq!(community.has(&bob).await, gone, "nothing goes after the end");
        drop(sending);

        let alice = community.log_in_again(alice).await;
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(community.has(&bob).await, texts);
        let mut shown = alice.shows().await;
        shown.retain(|shown| shown != "…");
        assert_eq!(shown, texts, "after {steps} steps");
        if gone == texts {
            assert!(steps > 10, "{steps}");
            break;
        }
    }
}

/// The server shows what the user has written as another message, before the
/// phone has heard of the first.
#[tokio::test]
async fn an_own_message_has_no_copies() {
    let community = Community::new(true).await;
    let alice = community.member("alice").await;
    let one = alice.writes("one").await;
    assert_eq!(alice.sends_out().await, []);
    let event = alice.message(&one).await.event_id.unwrap();
    let copy = community.server.replay_message(&community.room, &event).unwrap();
    let items = alice.matrix.sync_once(Duration::ZERO).await.unwrap();
    let is_copy = |item: &&SyncItem| matches!(item, SyncItem::Timeline(event) if event.event_id == copy);
    let copies: Vec<_> = items.iter().filter(is_copy).cloned().collect();
    assert_eq!(copies.len(), 1);
    for items in [&copies, &items, &copies] {
        alice.hear(items).await;
        assert_eq!(alice.shows().await, ["one"]);
        assert_eq!(alice.message(&one).await.event_id.as_ref(), Some(&event));
    }
}

/// The server knows the ID only from the device that had it. A message with a
/// number is known by that, and any other by what it says.
#[tokio::test]
async fn the_next_login_finds_what_went_before_it() {
    for (encrypted, has_arrived, keys_are_first) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let community = Community::new(encrypted).await;
        let (alice, bob) = (community.member("alice").await, community.member("bob").await);
        let secret = RecoverySecret::Key(alice.matrix.generate_recovery_key().unwrap());
        alice.matrix.enable_recovery(&secret).await.unwrap();
        alice.matrix.reset_key_backup(&secret).await.unwrap();
        alice.writes("zero").await;
        assert_eq!(alice.sends_out().await, []);
        alice.sync().await;
        community.server.lose_answers_to_messages(has_arrived);
        community.server.refuse_messages((!has_arrived).then(unwell));
        let one = alice.writes("one").await;
        alice.writes("two").await;
        assert_eq!(alice.sends_out().await.len(), 1);
        community.server.lose_answers_to_messages(false);
        community.server.refuse_messages(None);
        // The room keys are in the key backup after the next sync, of which
        // the app does not take in anything any more.
        alice.matrix.sync_once(Duration::ZERO).await.unwrap();

        let alice = community.log_in_again(alice).await;
        let mut keys = alice.matrix.room_keys();
        let recovers = async || {
            alice.matrix.recover(&secret).await.unwrap();
            alice.matrix.restore_room_keys_from_backup().await.unwrap();
        };
        // Its first sync leaves everything out.
        alice.sync().await;
        assert_eq!(alice.sends_out().await, []);
        assert_eq!(
            alice.shows().await,
            ["zero", "…", "one (USIR_CHANNEL_MAY_BE_SENT)", "two"]
        );
        if keys_are_first {
            recovers().await;
        }
        let gap = alice.gap_after("zero").await;
        alice.channels.fill_gap(&community.room, &gap).await.unwrap();
        if encrypted && !keys_are_first {
            recovers().await;
            alice.opens(&mut keys).await;
        }
        let shown: &[&str] = match has_arrived {
            true => &["zero", "one", "two"],
            false => &["zero", "one (USIR_CHANNEL_MAY_BE_SENT)", "two"],
        };
        assert_eq!(alice.shows().await, shown, "{encrypted} {keys_are_first}");
        alice.sync().await;
        assert_eq!(alice.shows().await, shown, "{encrypted} {keys_are_first}");
        assert_eq!(community.has(&bob).await.len(), 2 + usize::from(has_arrived));
        assert_eq!(alice.message(&one).await.event_id.is_some(), has_arrived);
    }
}
