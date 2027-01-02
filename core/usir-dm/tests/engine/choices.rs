// SPDX-License-Identifier: AGPL-3.0-only

//! What the two sides choose for a chat: the four combinations of "never
//! through the server", the exceptions that the user makes for a message,
//! what the app hears of those that wait, and "hide IP".

use std::slice::from_ref;
use std::time::Duration;

use usir_dm::codes;
use usir_dm::delivery::{OutgoingState, Path};
use usir_dm::engine::{ChatState, HIDE_IP, Progress, WaitsFor};
use usir_types::error::codes as client_codes;
use usir_types::{ConversationId, ErrorKind, MessageId, UsirError};

use crate::channels::{SECOND, apps_open, clear, connected, is_connected, no_address_shows, over, signals};
use crate::network::{Call, Fault};
use crate::world::{Phone, World, said, start, talking, through_server, waiting};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

const LEAVING: Progress = Progress::Leaving;
const SENT: Progress = Progress::Sent;
const ASKS: Progress = Progress::AsksForServer;
const NETWORK: Progress = Progress::Waits(WaitsFor::Network);
const MY_CHOICE: Progress = Progress::Waits(WaitsFor::MyChoice);
const PEER_CHOICE: Progress = Progress::Waits(WaitsFor::PeerChoice);
const BOTH_CHOICES: Progress = Progress::Waits(WaitsFor::BothChoices);
const UNKNOWN: Progress = Progress::Waits(WaitsFor::PeerChoiceUnknown);
const IDENTITY: Progress = Progress::Waits(WaitsFor::PeerIdentity);

/// Alice and Bob in a chat. Each of them keeps messages off the server or
/// not, as both phones know. Alice's app is open, and Bob's is not.
fn chosen(never: [bool; 2]) -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = talking();
    for (phone, never) in [&alice, &bob].into_iter().zip(never) {
        world.set_never_server(phone, &chat, Some(never)).unwrap();
    }
    world.sync_all(&[&alice, &bob]);
    world.show_app(&alice, true);
    clear(&[&alice, &bob]);
    (world, alice, bob, chat)
}

fn refused() -> UsirError {
    UsirError::new(ErrorKind::Forbidden, client_codes::M_FORBIDDEN, "no")
}

/// The code that a message failed with.
fn failure(progress: &[Progress]) -> Vec<&str> {
    let code = |progress: &'_ Progress| match progress {
        Progress::Failed(error) => error.code.clone(),
        other => panic!("{other:?}"),
    };
    progress.iter().map(code).map(|code| &*code.leak()).collect()
}

// --- The four combinations --------------------------------------------------

#[test]
fn while_the_peer_is_away_the_choices_of_both_decide() {
    let cases = [
        ([false, false], SENT),
        ([true, false], ASKS),
        ([false, true], PEER_CHOICE),
        ([true, true], BOTH_CHOICES),
    ];
    for (never, progress) in cases {
        let (mut world, alice, bob, chat) = chosen(never);
        let mut followed = world.follow(&alice, &chat);
        assert_eq!(followed.now(), []);
        let first = world.send(&alice, &chat, "1").unwrap();
        assert_eq!(followed.now(), [LEAVING], "Bob may answer");
        world.pass(SECOND * 2);
        assert_eq!(followed.now(), from_ref(&progress));
        let second = world.send(&alice, &chat, "2").unwrap();
        assert_eq!(followed.now(), [progress.clone(), progress.clone()], "at once");
        world.pass(HOUR);
        assert_eq!(followed.now(), [progress.clone(), progress.clone()]);

        // Bob's phone is there, but his app is not open.
        world.sync_all(&[&alice, &bob]);
        let both = said(&[("alice", "1"), ("alice", "2")]);
        let status = if progress == SENT {
            assert_eq!(alice.network.take_posts().len(), 2);
            through_server(OutgoingState::Delivered)
        } else {
            assert_eq!(followed.now(), [progress.clone(), progress]);
            assert_eq!(world.messages(&bob, &chat), []);
            // Alice does nothing more.
            world.show_app(&bob, true);
            world.sync_all(&[&alice, &bob]);
            assert_eq!(alice.network.take_posts(), []);
            over(Path::Direct, OutgoingState::Delivered)
        };
        assert_eq!(world.messages(&bob, &chat), both);
        assert_eq!(followed.now(), []);
        for id in [first, second] {
            assert_eq!(world.outgoing(&alice, &chat, &id), status);
        }
    }
}

#[test]
fn while_both_apps_are_open_no_choice_matters() {
    for never in [[false, false], [true, false], [false, true], [true, true]] {
        let (mut world, alice, bob, chat) = chosen(never);
        world.show_app(&bob, true);
        let first = world.send(&alice, &chat, "1").unwrap();
        world.sync_all(&[&alice, &bob]);
        let second = world.send(&bob, &chat, "2").unwrap();
        for (phone, id) in [(&alice, &first), (&bob, &second)] {
            let status = over(Path::Direct, OutgoingState::Delivered);
            assert_eq!(world.outgoing(phone, &chat, id), status, "{never:?}");
            assert_eq!(world.progress(phone, &chat), []);
            assert_eq!(phone.network.take_posts(), []);
            assert_eq!(world.messages(phone, &chat), said(&[("alice", "1"), ("bob", "2")]));
        }
    }
}

// --- Exceptions -------------------------------------------------------------

#[test]
fn the_user_decides_for_each_message() {
    let (mut world, alice, bob, chat) = chosen([true, false]);
    let mut followed = world.follow(&alice, &chat);
    let ids = ["1", "2", "3"].map(|body| world.send(&alice, &chat, body).unwrap());
    world.pass(SECOND * 2);
    assert_eq!(followed.now(), [ASKS; 3]);
    world.allow(&alice, &chat, &ids[1], true).unwrap();
    world.allow(&alice, &chat, &ids[2], false).unwrap();
    assert_eq!(followed.now(), [ASKS, SENT, MY_CHOICE]);
    let states = followed.messages().iter().map(|message| message.paths.len());
    assert_eq!(states.collect::<Vec<_>>(), [0, 1, 0]);
    world.pass(HOUR);
    assert_eq!(alice.network.take_posts().len(), 1);

    // The receipt comes back the same way: otherwise Alice's phone would take
    // the message for one that the server deleted.
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "2")]));
    assert_eq!(followed.now(), [ASKS, MY_CHOICE]);
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &ids[1]), delivered);

    // It is never too late to allow one, and the rest goes to the peer alone.
    world.allow(&alice, &chat, &ids[2], true).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "2"), ("alice", "3")]));
    assert_eq!(world.outgoing(&alice, &chat, &ids[2]), delivered);
    assert_eq!(alice.network.take_posts().len(), 1);
    world.show_app(&bob, true);
    world.sync_all(&[&alice, &bob]);
    let all = said(&[("alice", "1"), ("alice", "2"), ("alice", "3")]);
    assert_eq!(world.messages(&bob, &chat), all);
    let direct = over(Path::Direct, OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &ids[0]), direct);
    assert_eq!(alice.network.take_posts(), []);
    assert_eq!(followed.now(), []);
}

#[test]
fn nobody_makes_an_exception_from_the_choice_of_the_peer() {
    for (own, waits) in [(false, PEER_CHOICE), (true, BOTH_CHOICES)] {
        let (mut world, alice, bob, chat) = chosen([own, true]);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.pass(SECOND * 2);
        let error = world.allow(&alice, &chat, &id, true).unwrap_err();
        assert_eq!(error.code, codes::WRONG_STATE);
        world.allow(&alice, &chat, &id, false).unwrap();
        world.pass(DAY);
        assert_eq!(world.progress(&alice, &chat), [waits]);
        assert_eq!(alice.network.take_posts(), []);
        assert_eq!(world.outgoing(&alice, &chat, &id), waiting());

        // Not even when the user made it before the peer chose so.
        world.set_never_server(&alice, &chat, Some(true)).unwrap();
        world.set_never_server(&bob, &chat, None).unwrap();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.progress(&alice, &chat), [MY_CHOICE]);
        let down = Fault::Refused(UsirError::network("down"));
        alice.network.fault(Call::SendMessage, down);
        world.allow(&alice, &chat, &id, true).unwrap();
        world.set_never_server(&bob, &chat, Some(true)).unwrap();
        world.sync(&alice);
        alice.network.take_calls();
        world.pass(DAY);
        assert!(!alice.network.take_calls().contains(&Call::SendMessage));
        assert_eq!(world.progress(&alice, &chat), [BOTH_CHOICES]);
        world.set_never_server(&bob, &chat, None).unwrap();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    }
}

#[test]
fn an_exception_lasts_until_the_peer_has_the_message() {
    let (mut world, mut alice, bob, chat) = chosen([true, false]);
    world.set_online(&alice, false);
    let ids = ["1", "2"].map(|body| world.send(&alice, &chat, body).unwrap());
    assert_eq!(world.progress(&alice, &chat), [NETWORK, NETWORK]);
    world.allow(&alice, &chat, &ids[0], true).unwrap();
    world.restart(&mut alice);
    world.set_online(&alice, true);
    world.show_app(&alice, true);
    world.pass(SECOND * 2);
    assert_eq!(world.progress(&alice, &chat), [SENT, ASKS]);

    // The server deletes it before Bob's phone comes.
    bob.network.expire_messages(true);
    world.pass(3 * DAY + MINUTE);
    world.sync(&bob);
    bob.network.expire_messages(false);
    world.restart(&mut alice);
    world.sync(&alice);
    world.pass(SECOND * 2);
    let progress = [Progress::NotReceived, ASKS];
    assert_eq!(world.progress(&alice, &chat), progress);
    assert_eq!(world.messages(&bob, &chat), []);
    // His next message says that his phone is there. It comes over a channel
    // that breaks at once, as Alice wants nothing through the server.
    clear(&[&alice]);
    world.set_default(&bob, HIDE_IP, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "1")]));
    assert_eq!(alice.network.take_posts().len(), 1);
    assert_eq!(world.progress(&alice, &chat), [ASKS]);
}

#[test]
fn an_exception_that_the_user_takes_back_in_time_counts_for_nothing() {
    let (mut world, alice, bob, chat) = chosen([true, false]);
    world.set_online(&alice, false);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.allow(&alice, &chat, &id, true).unwrap();
    world.allow(&alice, &chat, &id, false).unwrap();
    // It was tried, but nothing left the phone.
    assert_eq!(alice.network.take_posts().len(), 1);
    world.set_online(&alice, true);
    world.pass(HOUR);
    assert_eq!(world.progress(&alice, &chat), [MY_CHOICE]);
    assert_eq!(alice.network.take_posts(), []);

    // One that is on its way ends as it does.
    let gate = alice.network.hold(Call::SendMessage);
    world.allow(&alice, &chat, &id, true).unwrap();
    world.allow(&alice, &chat, &id, false).unwrap();
    assert_eq!(world.progress(&alice, &chat), [MY_CHOICE]);
    gate.open();
    world.run();
    assert_eq!(world.progress(&alice, &chat), [SENT]);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert_eq!(world.progress(&alice, &chat), []);
}

#[test]
fn nobody_has_to_wait_for_the_peer_with_a_message_that_may_go() {
    let (mut world, alice, bob, chat) = chosen([true, false]);
    world.set_online(&alice, false);
    for body in ["1", "2"] {
        let id = world.send(&alice, &chat, body).unwrap();
        world.allow(&alice, &chat, &id, true).unwrap();
    }
    clear(&[&alice]);
    let gate = alice.network.hold(Call::SendMessage);
    world.set_online(&alice, true);
    world.pass(SECOND * 2);
    assert_eq!(world.progress(&alice, &chat), [LEAVING, LEAVING]);
    gate.open();
    world.run();
    assert_eq!(world.progress(&alice, &chat), [SENT, SENT]);
    assert!(
        !signals(&alice).contains(&"watch".to_owned()),
        "his app may stay closed"
    );
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "1"), ("alice", "2")]));
}

#[test]
fn an_answer_is_about_a_message_of_this_side() {
    let (mut world, alice, bob, chat) = chosen([true, false]);
    world.show_app(&bob, true);
    let own = world.send(&alice, &chat, "1").unwrap();
    world.sync_all(&[&alice, &bob]);
    let theirs = world.send(&bob, &chat, "2").unwrap();
    let nothing = MessageId::new("01a2814c-7000-7000-8000-000000000000");
    let elsewhere = ConversationId::new("dm/!elsewhere:hs1.usir.test");
    for allow in [true, false] {
        // It went meanwhile.
        world.allow(&alice, &chat, &own, allow).unwrap();
        for (chat, id) in [(&chat, &theirs), (&chat, &nothing), (&elsewhere, &own)] {
            let error = world.allow(&alice, chat, id, allow).unwrap_err();
            assert_eq!(error.code, client_codes::NOT_FOUND);
        }
    }
    world.send_now(&alice, &chat, &own).unwrap();
    let error = world.send_now(&alice, &chat, &theirs).unwrap_err();
    assert_eq!(error.code, client_codes::NOT_FOUND);
    assert_eq!(alice.network.take_posts(), []);
    // What went is no matter of who may write to whom now.
    world.block(&alice, &bob.user).unwrap();
    world.allow(&alice, &chat, &own, true).unwrap();
    world.send_now(&alice, &chat, &own).unwrap();

    // Without a chat there is nothing to follow, and it ends with the chat.
    assert!(world.follow(&alice, &elsewhere).is_over());
    let mut followed = world.follow(&alice, &chat);
    assert!(!followed.is_over());
    world.delete(&alice, &chat).unwrap();
    assert!(followed.is_over());
}

// --- What keeps a message on the phone --------------------------------------

#[test]
fn a_message_waits_for_the_network() {
    let (mut world, alice, bob, chat) = talking();
    let mut followed = world.follow(&alice, &chat);
    world.set_online(&alice, false);
    let id = world.send(&alice, &chat, "1").unwrap();
    assert_eq!(followed.now(), [NETWORK]);
    world.set_online(&alice, true);
    assert_eq!(followed.now(), [SENT]);

    // The phone has a network, but its server does not answer.
    let down = || Fault::Refused(UsirError::network("down"));
    alice.network.fault(Call::SendMessage, down());
    let next = world.send(&alice, &chat, "2").unwrap();
    assert_eq!(followed.now(), [SENT, NETWORK]);
    alice.network.fault(Call::SendMessage, down());
    world.send_now(&alice, &chat, &next).unwrap();
    assert_eq!(followed.now(), [SENT, NETWORK]);
    world.pass(MINUTE);
    assert_eq!(followed.now(), [SENT, SENT]);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(followed.now(), []);
    world.send_now(&alice, &chat, &id).unwrap();
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "1"), ("alice", "2")]));
}

#[test]
fn a_message_that_the_server_refuses_goes_when_the_user_says_so() {
    let (mut world, alice, bob, chat) = talking();
    for _ in 0..6 {
        alice.network.fault(Call::SendMessage, Fault::Refused(refused()));
    }
    let mut followed = world.follow(&alice, &chat);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let next = world.send(&alice, &chat, "Are you there?").unwrap();
    assert_eq!(followed.now(), [LEAVING; 2], "one refusal can be a mistake");
    world.pass(30 * MINUTE);
    assert_eq!(failure(&followed.now()), [client_codes::M_FORBIDDEN; 2]);
    assert_eq!(alice.network.take_posts().len(), 5);
    world.send_now(&alice, &chat, &next).unwrap();
    assert_eq!(alice.network.take_posts().len(), 1, "at once");
    assert_eq!(followed.now(), [LEAVING; 2]);
    world.pass(MINUTE);
    assert_eq!(followed.now(), [SENT; 2]);
    world.sync_all(&[&alice, &bob]);
    let both = said(&[("alice", "Hello"), ("alice", "Are you there?")]);
    assert_eq!(world.messages(&bob, &chat), both);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_on_its_way_does_not_go_twice() {
    let (mut world, alice, _, chat) = talking();
    let gate = alice.network.hold(Call::SendMessage);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.progress(&alice, &chat), [LEAVING]);
    world.send_now(&alice, &chat, &id).unwrap();
    gate.open();
    world.run();
    assert_eq!(world.progress(&alice, &chat), [SENT]);
    assert_eq!(alice.network.take_posts().len(), 1);
}

#[test]
fn a_message_waits_until_the_identity_of_the_peer_is_certain() {
    let (mut world, alice, bob, chat) = talking();
    let mut followed = world.follow(&alice, &chat);
    world.reset_identity(&bob.client());
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(followed.now(), [IDENTITY]);
    world.send_now(&alice, &chat, &id).unwrap();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    // The user may say that beforehand.
    world.allow(&alice, &chat, &id, true).unwrap();
    world.pass(DAY);
    assert_eq!(followed.now(), [IDENTITY]);
    world.confirm(&alice, &bob.user);
    assert_eq!(followed.now(), [SENT]);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_message_to_a_blocked_peer_waits_until_it_is_unblocked() {
    let (mut world, alice, bob, chat) = talking();
    world.set_online(&alice, false);
    let mut followed = world.follow(&alice, &chat);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.block(&alice, &bob.user).unwrap();
    assert_eq!(failure(&followed.now()), [codes::PEER_BLOCKED]);
    for error in [
        world.send_now(&alice, &chat, &id).unwrap_err(),
        world.allow(&alice, &chat, &id, true).unwrap_err(),
    ] {
        assert_eq!(error.code, codes::PEER_BLOCKED);
    }
    world.allow(&alice, &chat, &id, false).unwrap();
    world.set_online(&alice, true);
    alice.network.take_posts();
    world.pass(HOUR);
    assert_eq!(failure(&followed.now()), [codes::PEER_BLOCKED]);
    assert_eq!(alice.network.take_posts(), []);
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(followed.now(), [SENT], "nothing here keeps it off the server");
}

#[test]
fn a_message_fails_once_the_peer_has_left() {
    let (mut world, alice, bob, chat) = chosen([true, false]);
    let mut followed = world.follow(&alice, &chat);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(failure(&followed.now()), [codes::WRONG_STATE]);
    assert_eq!(world.send_now(&alice, &chat, &id).unwrap_err().code, codes::WRONG_STATE);
    let error = world.allow(&alice, &chat, &id, true).unwrap_err();
    assert_eq!(error.code, codes::WRONG_STATE);
    world.pass(DAY);
    assert_eq!(alice.network.take_posts(), []);
}

#[test]
fn a_message_waits_for_what_the_peer_has_not_told() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    // Bob's settings do not come through for now.
    for _ in 0..3 {
        bob.network
            .fault(Call::SendToDevice, Fault::Refused(UsirError::network("down")));
    }
    world.accept(&bob, &chat).unwrap();
    world.sync(&alice);
    let mut followed = world.follow(&alice, &chat);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(followed.now(), [UNKNOWN]);
    // The exception is about Alice's own choice.
    world.allow(&alice, &chat, &id, true).unwrap();
    assert_eq!(followed.now(), [UNKNOWN]);
    assert_eq!(alice.network.take_posts(), []);
    world.pass(HOUR);
    world.sync_all(&[&bob, &alice]);
    assert_eq!(followed.now(), []);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), delivered);
}

#[test]
fn a_message_waits_for_a_phone_of_the_peer() {
    let (mut world, mut alice, bob, chat) = talking();
    // An app that opened just now does not know the phones of its peers, and
    // the server does not answer.
    alice.network.set_online(false);
    world.restart(&mut alice);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let mut followed = world.follow(&alice, &chat);
    assert_eq!(followed.now(), [NETWORK]);
    world.log_out(&bob.client());
    alice.network.set_online(true);
    world.pass(MINUTE);
    assert_eq!(followed.now(), [UNKNOWN], "the next one tells what he wants");
    let new = world.second_device(&bob.client());
    world.send_now(&alice, &chat, &id).unwrap();
    assert_eq!(followed.now(), [SENT], "the user need not wait an hour");
    drop(new);
}

// --- Hide IP ----------------------------------------------------------------

/// The chats of `phone` that the user has "hide IP" chosen for, and whether
/// it is on.
fn hides(phone: &Phone, chat: &ConversationId) -> (Option<bool>, bool) {
    let settings = phone.view(chat).unwrap().settings;
    (settings.hide_ip, settings.hide_ip_on)
}

/// The way of the next message from `phone`, which arrives.
fn way(world: &mut World, phone: &Phone, chat: &ConversationId) -> Path {
    let id = world.send(phone, chat, "Which way?").unwrap();
    let status = world.outgoing(phone, chat, &id);
    assert_eq!(status.state, OutgoingState::Delivered);
    let mut paths = status.paths.into_iter();
    let (path, other) = (paths.next(), paths.next());
    assert_eq!(other, None);
    path.expect("it went somewhere")
}

#[test]
fn the_address_can_be_hidden_in_one_chat_alone() {
    let (mut world, mut alice, bob, with_bob, _bobs) = connected();
    let carol = world.phone("carol");
    let with_carol = world.chat(&alice, &carol);
    world.show_app(&carol, true);
    let _carols = world.show(&alice, &with_carol);
    world.sync_all(&[&alice, &carol]);
    assert_eq!(world.channels(&alice).len(), 2);
    clear(&[&alice, &bob, &carol]);

    world.set_hide_ip(&alice, &with_bob, Some(true)).unwrap();
    assert_eq!(hides(&alice, &with_bob), (Some(true), true));
    assert_eq!(hides(&alice, &with_carol), (None, false));
    assert_eq!(world.channels(&alice).len(), 1, "the direct one is over at once");
    assert_eq!(way(&mut world, &alice, &with_carol), Path::Direct);
    world.sync_all(&[&alice, &bob]);
    no_address_shows(&[&alice, &bob]);
    assert_eq!(way(&mut world, &alice, &with_bob), Path::Relayed);

    // Bob's phone knows it as well, and so does this one when it starts anew.
    world.restart(&mut alice);
    assert_eq!(hides(&alice, &with_bob), (Some(true), true));
    world.sync_all(&[&alice, &bob]);
    clear(&[&alice, &bob]);
    let _shown = world.show(&bob, &with_bob);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    no_address_shows(&[&alice, &bob]);
    assert_eq!(way(&mut world, &bob, &with_bob), Path::Relayed);
}

#[test]
fn a_chat_can_do_without_hiding_the_address() {
    let (mut world, alice, bob, chat) = apps_open();
    world.set_default(&alice, HIDE_IP, true);
    world.set_hide_ip(&alice, &chat, Some(false)).unwrap();
    assert_eq!(hides(&alice, &chat), (Some(false), false));
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(way(&mut world, &alice, &chat), Path::Direct);
    world.set_hide_ip(&alice, &chat, None).unwrap();
    assert_eq!(hides(&alice, &chat), (None, true));
    assert!(!is_connected(&world, &alice));
    world.sync_all(&[&alice, &bob]);
    assert_eq!(way(&mut world, &alice, &chat), Path::Relayed);
}

#[test]
fn who_accepts_can_hide_the_address_from_the_beginning() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    for phone in [&alice, &bob] {
        world.show_app(phone, true);
    }
    let _shown = world.show(&alice, &chat);
    clear(&[&alice, &bob]);
    world.accept_hidden(&bob, &chat).unwrap();
    assert_eq!(hides(&bob, &chat), (Some(true), true));
    world.sync_all(&[&alice, &bob]);
    no_address_shows(&[&alice, &bob]);
    assert_eq!(way(&mut world, &alice, &chat), Path::Relayed);

    // Later it is a setting like any other.
    world.set_hide_ip(&bob, &chat, Some(false)).unwrap();
    world.accept_hidden(&bob, &chat).unwrap();
    assert_eq!(hides(&bob, &chat), (Some(false), false), "it was accepted before");
}

#[test]
fn the_address_is_hidden_from_a_person_in_every_chat() {
    // Both ask before they hear of the other's request.
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let asked = world.start(&alice, start(&bob.user)).unwrap();
    let also_asked = world.start(&bob, start(&alice.user)).unwrap();
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        world.show_app(phone, true);
    }
    world.accept_hidden(&bob, &asked).unwrap();
    assert_eq!(hides(&bob, &also_asked), (Some(true), true), "in his own request too");
    clear(&[&alice, &bob]);
    world.accept(&alice, &also_asked).unwrap();
    let _shown = [&asked, &also_asked].map(|chat| world.show(&alice, chat));
    world.sync_all(&[&alice, &bob]);
    for chat in [&asked, &also_asked] {
        assert_eq!(way(&mut world, &alice, chat), Path::Relayed);
    }
    assert_eq!(world.channels_between(&alice, &bob).len(), 2);
    no_address_shows(&[&alice, &bob]);

    // What he chooses later is about her as well.
    world.set_hide_ip(&bob, &also_asked, Some(false)).unwrap();
    assert_eq!(hides(&bob, &asked), (Some(false), false));
    world.set_hide_ip(&bob, &asked, Some(true)).unwrap();
    assert_eq!(hides(&bob, &also_asked), (Some(true), true));

    // So it is in the next chat, when she left these.
    for chat in [&asked, &also_asked] {
        world.delete(&alice, chat).unwrap();
    }
    world.sync_all(&[&alice, &bob]);
    clear(&[&alice, &bob]);
    let again = world.start(&bob, start(&alice.user)).unwrap();
    assert_eq!(hides(&bob, &again), (Some(true), true));
    let mut told = bob.network.take_to_devices().into_iter();
    let (_, request) = told.find(|(kind, _)| kind == "org.usir.dm.request").unwrap();
    assert_eq!(request["policy"]["hide_ip"], true);
}

#[test]
fn an_address_cannot_be_hidden_without_a_relay() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.set_relay(&bob, false);
    let error = world.accept_hidden(&bob, &chat).unwrap_err();
    assert_eq!((error.kind, &*error.code), (ErrorKind::Forbidden, codes::NO_RELAY));
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming), "the user decides again");
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    world.accept(&bob, &chat).unwrap();
    let error = world.set_hide_ip(&bob, &chat, Some(true)).unwrap_err();
    assert_eq!(error.code, codes::NO_RELAY);
    assert_eq!(hides(&bob, &chat), (None, false));
    world.set_hide_ip(&bob, &chat, Some(false)).unwrap();
    world.set_relay(&bob, true);
    world.set_hide_ip(&bob, &chat, Some(true)).unwrap();
    // It can be turned off when the relay is gone.
    world.set_relay(&bob, false);
    world.set_hide_ip(&bob, &chat, None).unwrap();
    assert_eq!(hides(&bob, &chat), (None, false));

    let nowhere = ConversationId::new("dm/!nowhere:hs1.usir.test");
    let error = world.set_hide_ip(&bob, &nowhere, None).unwrap_err();
    assert_eq!(error.code, client_codes::NOT_FOUND);
}

/// Alice and Bob in a chat with both apps open. One of them hides the
/// address, as both phones know, and the server of one has no relay.
fn without_relay(hides_alice: bool, lacks_alice: bool, never: [bool; 2]) -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = chosen(never);
    world.show_app(&bob, true);
    let hides = if hides_alice { &alice } else { &bob };
    world.set_hide_ip(hides, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    let lacks = if lacks_alice { &alice } else { &bob };
    world.set_relay(lacks, false);
    clear(&[&alice, &bob]);
    (world, alice, bob, chat)
}

#[test]
fn without_a_relay_for_who_wants_one_the_peer_counts_as_away() {
    for hides_alice in [true, false] {
        for lacks_alice in [true, false] {
            let (mut world, alice, bob, chat) = without_relay(hides_alice, lacks_alice, [false; 2]);
            let id = world.send(&alice, &chat, "Hello").unwrap();
            if lacks_alice {
                // Her phone knows by itself that there is no way.
                assert_eq!(world.progress(&alice, &chat), [SENT], "nothing to wait for");
                assert!(signals(&alice).is_empty());
            }
            world.sync_all(&[&alice, &bob]);
            let status = through_server(OutgoingState::Delivered);
            assert_eq!(world.outgoing(&alice, &chat, &id), status);
            assert!(!is_connected(&world, &alice));
            no_address_goes(&[&alice, &bob]);
        }
    }
}

/// Checks that the phones told each other no address since the last time.
fn no_address_goes(phones: &[&Phone]) {
    for phone in phones {
        assert!(!signals(phone).contains(&"candidates".to_owned()));
    }
}

#[test]
fn nothing_but_the_server_is_left_when_there_is_no_relay() {
    let cases = [
        ([true, false], ASKS),
        ([false, true], PEER_CHOICE),
        ([true, true], BOTH_CHOICES),
    ];
    for (never, progress) in cases {
        for (hides_alice, lacks_alice) in [(false, true), (false, false), (true, true), (true, false)] {
            let (mut world, alice, bob, chat) = without_relay(hides_alice, lacks_alice, never);
            let id = world.send(&alice, &chat, "Hello").unwrap();
            world.sync_all(&[&alice, &bob]);
            assert_eq!(world.progress(&alice, &chat), from_ref(&progress), "{lacks_alice}");
            world.pass(HOUR);
            world.sync_all(&[&alice, &bob]);
            assert_eq!(world.progress(&alice, &chat), from_ref(&progress));
            assert_eq!(alice.network.take_posts(), []);
            no_address_goes(&[&alice, &bob]);
            if progress == ASKS {
                world.allow(&alice, &chat, &id, true).unwrap();
                world.sync_all(&[&alice, &bob]);
                let status = through_server(OutgoingState::Delivered);
                assert_eq!(world.outgoing(&alice, &chat, &id), status);
                continue;
            }
            // Who hid the address shows it after all.
            let hides = if hides_alice { &alice } else { &bob };
            world.set_hide_ip(hides, &chat, None).unwrap();
            world.sync_all(&[&alice, &bob]);
            let status = over(Path::Direct, OutgoingState::Delivered);
            assert_eq!(
                world.outgoing(&alice, &chat, &id),
                status,
                "at once: {hides_alice} {lacks_alice}"
            );
            assert_eq!(alice.network.take_posts(), []);
        }
    }
}

#[test]
fn a_peer_that_turns_out_to_hide_its_address_gets_none_of_a_phone_without_a_relay() {
    let (mut world, alice, bob, chat) = apps_open();
    world.set_relay(&alice, false);
    // Alice's phone does not know it yet.
    let down = Fault::Refused(UsirError::network("down"));
    bob.network.fault(Call::SendToDevice, down);
    world.set_hide_ip(&bob, &chat, Some(true)).unwrap();
    clear(&[&alice, &bob]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.progress(&alice, &chat), [LEAVING]);
    world.sync(&bob);
    world.sync(&alice);
    let mut signals = signals(&alice);
    assert_eq!(signals.remove(0), "offer");
    assert_eq!(signals, ["bye"], "no address, but a word that nothing comes");
    assert_eq!(world.progress(&alice, &chat), [SENT], "at once");
    world.sync_all(&[&alice, &bob]);
    let status = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), status);
    no_address_shows(&[&bob]);
}
