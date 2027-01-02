// SPDX-License-Identifier: AGPL-3.0-only

//! Asking a peer to come online, and what the server wakes a phone for.

use std::time::Duration;

use futures::{FutureExt, StreamExt};
use serde_json::json;
use usir_dm::codes;
use usir_dm::engine::{ACCEPT_NUDGES, ChatState, NEVER_SERVER};
use usir_types::error::codes as client_codes;
use usir_types::error_codes::USIR_DM_NUDGE_LIMIT_EXCEEDED;
use usir_types::matrix::{NUDGE, SyncItem, codes as matrix_codes};
use usir_types::push::{PushRule, PushRuleKind, PushRules};
use usir_types::{Archive, Clock, ConversationId, ErrorKind, MatrixGateway, Result, UsirError};

use crate::network::{Call, Fault};
use crate::world::{Phone, World, start};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);

/// Why there was no nudge, and when there can be one.
fn refusal(result: Result<()>) -> (ErrorKind, String, Option<u64>) {
    let error = result.expect_err("no nudge");
    (error.kind, error.code, error.retry_after_ms)
}

fn too_many(wait: Duration) -> (ErrorKind, String, Option<u64>) {
    let millis = wait.as_millis() as u64;
    (
        ErrorKind::RateLimited,
        USIR_DM_NUDGE_LIMIT_EXCEEDED.to_owned(),
        Some(millis),
    )
}

/// The nudges that the next syncs of `phone` bring.
fn nudges_to(world: &mut World, phone: &Phone) -> usize {
    let mut items = MatrixGateway::subscribe(&*phone.network);
    world.sync_all(&[phone]);
    let mut nudges = 0;
    while let Some(Some(item)) = items.next().now_or_never() {
        if let SyncItem::Timeline(event) = item
            && event.event_type == NUDGE
        {
            assert_eq!(event.content, json!({ "v": 1 }), "it says nothing");
            nudges += 1;
        }
    }
    nudges
}

/// Whether the app of `phone` asked its server to nudge somebody since the last
/// time.
fn nudged(phone: &Phone) -> bool {
    phone.network.take_calls().contains(&Call::Nudge)
}

/// Whether the server wakes the phone of `phone`'s user for nudges.
fn wakes(world: &World, phone: &Phone) -> bool {
    let rules = world.server.push_rules_of(&phone.user);
    assert!(rules.len() <= 1, "no other rule: {rules:?}");
    rules.first().is_some_and(|rule| {
        assert_eq!(*rule, expected_rule());
        true
    })
}

fn expected_rule() -> PushRule {
    PushRule {
        kind: PushRuleKind::Underride,
        id: "org.usir.dm.nudge".to_owned(),
        conditions: vec![
            json!({ "kind": "event_match", "key": "type", "pattern": "org.usir.dm.nudge" }),
            // A whole community cannot be woken with one.
            json!({ "kind": "room_member_count", "is": "2" }),
        ],
        actions: vec![json!("notify"), json!({ "set_tweak": "sound", "value": "default" })],
    }
}

#[test]
fn a_nudge_asks_the_peer_and_changes_nothing_else() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    // It says nothing that has to stay off the server.
    world.set_default(&alice, NEVER_SERVER, true);
    world.set_never_server(&bob, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    let before = [alice.view(&chat), bob.view(&chat)];
    world.pass(MINUTE);
    for phone in [&alice, &bob] {
        phone.network.take_calls();
    }

    assert_eq!(world.nudge(&alice, &chat), Ok(()));
    assert_eq!(alice.network.take_calls(), [Call::Nudge]);
    // It comes to both phones, and nothing follows from it.
    for phone in [&alice, &bob] {
        assert_eq!(nudges_to(&mut world, phone), 1);
        world.pass(MINUTE);
        assert_eq!(phone.network.take_calls(), []);
        assert_eq!(world.messages(phone, &chat), []);
        assert_eq!(world.unread(phone, &chat), 0);
    }
    assert_eq!([alice.view(&chat), bob.view(&chat)], before);
}

#[test]
fn an_hour_has_three_nudges_for_each_peer() {
    let mut world = World::new();
    let (mut alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let chat = world.chat(&alice, &bob);
    let other = world.chat(&alice, &carol);
    for _ in 0..3 {
        assert_eq!(world.nudge(&alice, &chat), Ok(()));
        world.pass(10 * MINUTE);
    }
    alice.network.take_calls();
    assert_eq!(refusal(world.nudge(&alice, &chat)), too_many(30 * MINUTE));
    world.restart(&mut alice);
    world.pass(30 * MINUTE - SECOND);
    assert_eq!(refusal(world.nudge(&alice, &chat)), too_many(SECOND));
    assert!(!nudged(&alice), "the server need not refuse it");
    assert_eq!(world.nudge(&alice, &other), Ok(()), "carol was asked for nothing yet");
    assert_eq!(world.nudge(&bob, &chat), Ok(()), "nor was alice");

    // Each goes out of the count after its hour.
    world.pass(SECOND);
    assert_eq!(world.nudge(&alice, &chat), Ok(()));
    assert_eq!(refusal(world.nudge(&alice, &chat)), too_many(10 * MINUTE));
    world.pass(10 * MINUTE);
    assert_eq!(world.nudge(&alice, &chat), Ok(()));
    assert_eq!(nudges_to(&mut world, &bob), 6, "with his own");
    let disk = alice.disk.clone();
    let kept = world.call(async move { disk.conversation(&chat).await.unwrap() });
    let kept = kept.unwrap().data["nudged"].as_array().unwrap().len();
    assert_eq!(kept, 3, "those that do not count any more are forgotten");
}

/// Both asked each other at the same time and accepted: two chats, in the
/// order in which the phones keep them.
fn two_chats(world: &mut World, alice: &Phone, bob: &Phone) -> [ConversationId; 2] {
    let of_alice = world.start(alice, start(&bob.user)).unwrap();
    let of_bob = world.start(bob, start(&alice.user)).unwrap();
    world.sync_all(&[alice, bob]);
    world.accept(alice, &of_bob).unwrap();
    world.accept(bob, &of_alice).unwrap();
    world.sync_all(&[alice, bob]);
    let mut chats = [of_alice, of_bob];
    chats.sort();
    chats
}

#[test]
fn both_chats_with_a_peer_share_the_count() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let [first, second] = two_chats(&mut world, &alice, &bob);
    for chat in [&second, &first, &second] {
        assert_eq!(world.nudge(&alice, chat), Ok(()));
        world.pass(MINUTE);
    }
    alice.network.take_calls();
    for chat in [&first, &second] {
        assert_eq!(refusal(world.nudge(&alice, chat)), too_many(57 * MINUTE));
    }
    assert!(!nudged(&alice), "the server need not refuse it");
}

#[test]
fn a_nudge_that_the_server_does_not_have_does_not_count() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    world.set_online(&alice, false);
    for _ in 0..4 {
        let error = world.nudge(&alice, &chat).unwrap_err();
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Network, matrix_codes::NOT_SENT)
        );
    }
    world.set_online(&alice, true);
    // The server allows new accounts fewer.
    let limited = UsirError::new(ErrorKind::RateLimited, USIR_DM_NUDGE_LIMIT_EXCEEDED, "too many");
    let limited = limited.with_retry_after_ms(5_000);
    for _ in 0..3 {
        alice.network.fault(Call::Nudge, Fault::Refused(limited.clone()));
        assert_eq!(world.nudge(&alice, &chat), Err(limited.clone()));
    }
    world.pass(HOUR);
    assert_eq!(nudges_to(&mut world, &bob), 0, "none is tried again");

    // Without an answer nobody can tell, nor with one that nobody understands.
    alice.network.fault(Call::Nudge, Fault::AnswerLost);
    assert_eq!(world.nudge(&alice, &chat).unwrap_err().kind, ErrorKind::Network);
    let down = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "502");
    for error in [down, UsirError::internal("418")] {
        alice.network.fault(Call::Nudge, Fault::Refused(error.clone()));
        assert_eq!(world.nudge(&alice, &chat), Err(error));
    }
    assert_eq!(refusal(world.nudge(&alice, &chat)), too_many(HOUR));
    assert_eq!(nudges_to(&mut world, &bob), 1);
}

#[test]
fn a_nudge_that_failed_is_forgotten_and_no_other() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    assert_eq!(world.nudge(&alice, &chat), Ok(()));
    world.pass(30 * MINUTE);
    world.set_online(&alice, false);
    world.nudge(&alice, &chat).unwrap_err();
    world.restart(&mut alice);
    world.set_online(&alice, true);
    for _ in 0..2 {
        assert_eq!(world.nudge(&alice, &chat), Ok(()));
    }
    assert_eq!(refusal(world.nudge(&alice, &chat)), too_many(30 * MINUTE));
}

#[test]
fn nudges_on_their_way_count() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    let (engine, id) = (alice.engine(), chat.clone());
    let nudge = move || {
        let (engine, id) = (engine.clone(), id.clone());
        async move { engine.nudge(&id).await }
    };
    let gates = [(); 3].map(|()| alice.network.hold(Call::Nudge));
    let begun = [(); 3].map(|()| world.begin(nudge()));
    assert_eq!(refusal(world.nudge(&alice, &chat)), too_many(HOUR));
    for (gate, begun) in gates.iter().zip(&begun) {
        assert_eq!(begun.answer(), None);
        gate.open();
        world.run();
        assert_eq!(begun.answer(), Some(Ok(())));
    }

    // The chat is gone before the server refuses.
    world.pass(HOUR);
    let gate = alice.network.hold_answer(Call::Nudge);
    let begun = world.begin(nudge());
    world.delete(&alice, &chat).unwrap();
    gate.open();
    world.run();
    assert_eq!(begun.answer(), Some(Ok(())));
}

#[test]
fn a_clock_that_was_wrong_does_not_hold_nudges_up() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    let now = world.clock.now();
    world.clock.set(now.saturating_add(1_000 * HOUR));
    for _ in 0..3 {
        world.nudge(&alice, &chat).unwrap();
    }
    world.clock.set(now);
    alice.network.take_calls();
    let _ = world.nudge(&alice, &chat);
    assert!(nudged(&alice));

    // Those from later count when their time comes, and the last three say
    // how long to wait.
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let [first, second] = two_chats(&mut world, &alice, &bob);
    let now = world.clock.now();
    for (chat, at) in [(&second, 30 * MINUTE), (&first, Duration::ZERO)] {
        world.clock.set(now.saturating_add(at));
        for _ in 0..3 {
            let down = UsirError::network("nobody knows whether the server has it");
            alice.network.fault(Call::Nudge, Fault::Refused(down));
            world.nudge(&alice, chat).unwrap_err();
        }
    }
    world.clock.set(now.saturating_add(40 * MINUTE));
    assert_eq!(refusal(world.nudge(&alice, &first)), too_many(50 * MINUTE));
}

#[test]
fn only_the_peer_of_an_active_chat_can_be_nudged() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let unknown = ConversationId::new("dm/!nowhere:hs1.usir.test");
    assert_eq!(world.nudge(&alice, &unknown).unwrap_err().code, client_codes::NOT_FOUND);
    let chat = world.request(&alice, &bob);
    let asked = [&alice, &bob].map(|phone| world.nudge(phone, &chat).unwrap_err().code);
    assert_eq!(asked, [codes::WRONG_STATE; 2], "before he answered");
    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    alice.network.take_calls();

    world.block(&alice, &bob.user).unwrap();
    assert_eq!(world.nudge(&alice, &chat).unwrap_err().code, codes::PEER_BLOCKED);
    world.unblock(&alice, &bob.user).unwrap();
    world.server.replace_identity(&bob.user).unwrap();
    world.sync(&alice);
    let error = world.nudge(&alice, &chat).unwrap_err();
    assert_eq!(
        (error.kind, error.code.as_str()),
        (ErrorKind::Conflict, codes::IDENTITY_UNCONFIRMED)
    );
    assert!(!alice.network.take_calls().contains(&Call::Nudge));
    world.confirm(&alice, &bob.user);
    assert_eq!(world.nudge(&alice, &chat), Ok(()));
    assert!(nudged(&alice));

    world.delete(&bob, &chat).unwrap();
    world.sync_all(&[&bob, &alice]);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    assert_eq!(world.nudge(&alice, &chat).unwrap_err().code, codes::WRONG_STATE);
    assert!(!nudged(&alice));
}

#[test]
fn nobody_is_nudged_in_a_chat_that_has_just_ended() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.accept(&bob, &chat).unwrap();
    // Alice takes her request back before she hears that he accepted it.
    world.delete(&alice, &chat).unwrap();
    for _ in 0..4 {
        assert_eq!(bob.state(&chat), Some(ChatState::Active));
        assert_eq!(world.nudge(&bob, &chat).unwrap_err().code, codes::WRONG_STATE);
        assert!(nudged(&bob));
    }
    let chat = world.chat(&alice, &bob);
    let unknown = UsirError::not_found("no such room");
    bob.network.fault(Call::Nudge, Fault::Refused(unknown));
    assert_eq!(world.nudge(&bob, &chat).unwrap_err().code, codes::WRONG_STATE);
    // Other refusals stay what they are.
    let refused = UsirError::new(ErrorKind::Forbidden, "M_USER_SUSPENDED", "suspended");
    bob.network.fault(Call::Nudge, Fault::Refused(refused.clone()));
    assert_eq!(world.nudge(&bob, &chat), Err(refused));
}

#[test]
fn a_blocked_account_nudges_in_vain() {
    // Once the server knows, it does not even pass that on.
    for knows in [true, false] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.chat(&alice, &bob);
        let _write = (!knows).then(|| bob.network.hold(Call::WriteIgnoreList));
        world.block(&bob, &alice.user).unwrap();
        world.sync_all(&[&alice, &bob]);
        bob.network.take_calls();
        assert_eq!(world.nudge(&alice, &chat), Ok(()), "she is not told");
        assert_eq!(nudges_to(&mut world, &bob), usize::from(!knows));
        world.pass(HOUR);
        assert_eq!(bob.network.take_calls(), []);
    }
}

#[test]
fn a_nudge_goes_while_the_disk_is_full() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    alice.disk.set_full(true);
    for _ in 0..3 {
        assert_eq!(world.nudge(&alice, &chat), Ok(()));
    }
    assert_eq!(refusal(world.nudge(&alice, &chat)), too_many(HOUR));
}

#[test]
fn the_server_wakes_the_phone_for_nudges_while_the_user_wants_it() {
    let mut world = World::new();
    let mut bob = world.phone("bob");
    world.sync(&bob);
    assert!(wakes(&world, &bob), "until the user says otherwise");
    let calls = [Call::ReadPushRule, Call::WritePushRule];
    assert_eq!(bob.network.take_push_rule_calls(), calls);
    for (wanted, calls) in [(false, &[Call::RemovePushRule][..]), (true, &calls)] {
        world.set_default(&bob, ACCEPT_NUDGES, wanted);
        assert_eq!(wakes(&world, &bob), wanted);
        assert_eq!(bob.network.take_push_rule_calls(), calls);
        // The syncs say how it is, so that nobody has to ask for it whenever
        // the app opens.
        world.sync(&bob);
        world.restart(&mut bob);
        world.sync(&bob);
        assert_eq!(wakes(&world, &bob), wanted);
        assert_eq!(bob.network.take_push_rule_calls(), []);
    }
    // Other settings have nothing to do with it.
    world.set_default(&bob, NEVER_SERVER, true);
    assert_eq!(bob.network.take_push_rule_calls(), []);
}

/// Another phone, another app of the account or a backup can leave the rule
/// otherwise than the user wants it here.
#[test]
fn the_first_sync_shows_what_others_did_to_the_rule() {
    let mut world = World::new();
    let mut bob = world.phone("bob");
    world.sync_all(&[&bob]);
    let rule = expected_rule();
    let switch_off = |world: &World, bob: &Phone| {
        assert!(world.server.switch_push_rule_off(&bob.user, rule.kind, &rule.id));
        assert!(!wakes(world, bob));
    };
    switch_off(&world, &bob);
    world.restart(&mut bob);
    assert!(!wakes(&world, &bob), "what the phone has of the last sync is old");
    world.sync(&bob);
    assert!(wakes(&world, &bob));

    let (network, mut other) = (bob.network.clone(), rule.clone());
    other.conditions.pop();
    world.call(async move { network.set_push_rule(&other).await }).unwrap();
    world.restart(&mut bob);
    world.sync(&bob);
    assert!(wakes(&world, &bob));

    // Two apps that want it otherwise do not write it in turns.
    world.sync_all(&[&bob]);
    bob.network.take_push_rule_calls();
    switch_off(&world, &bob);
    world.sync_all(&[&bob]);
    assert_eq!(bob.network.take_push_rule_calls(), []);

    world.restart(&mut bob);
    world.set_default(&bob, ACCEPT_NUDGES, false);
    let (network, rule) = (bob.network.clone(), rule.clone());
    world.call(async move { network.set_push_rule(&rule).await }).unwrap();
    world.sync(&bob);
    assert!(!wakes(&world, &bob));
}

#[test]
fn the_server_hears_of_the_setting_as_soon_as_it_can() {
    let mut world = World::new();
    let mut bob = world.phone("bob");
    world.sync(&bob);
    world.set_online(&bob, false);
    world.set_default(&bob, ACCEPT_NUDGES, false);
    world.pass(HOUR);
    assert!(wakes(&world, &bob));
    world.set_online(&bob, true);
    assert!(!wakes(&world, &bob));

    // Also when the app was closed in between.
    world.set_online(&bob, false);
    world.set_default(&bob, ACCEPT_NUDGES, true);
    world.restart(&mut bob);
    world.set_online(&bob, true);
    world.sync(&bob);
    assert!(wakes(&world, &bob));

    // The user changes it back before the server hears of it.
    let gate = bob.network.hold(Call::RemovePushRule);
    world.set_default(&bob, ACCEPT_NUDGES, false);
    world.set_default(&bob, ACCEPT_NUDGES, true);
    gate.open();
    world.run();
    assert!(wakes(&world, &bob));

    // A server that refuses is asked again, for as long as it takes.
    let refused = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no");
    for _ in 0..6 {
        bob.network.fault(Call::RemovePushRule, Fault::Refused(refused.clone()));
    }
    world.set_default(&bob, ACCEPT_NUDGES, false);
    world.pass(2 * HOUR);
    assert!(wakes(&world, &bob));
    world.pass(HOUR);
    assert!(!wakes(&world, &bob));
}
