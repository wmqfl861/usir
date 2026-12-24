// SPDX-License-Identifier: AGPL-3.0-only

//! What the phones go by: how long they wait, which messages count, and what
//! becomes of a verification when something else comes in between.

use usir_types::ErrorKind;
use usir_types::crypto::CrossSigningReset;

use super::*;

/// Another new phone of the account.
const SECOND: &str = "SECONDPHONE";

const REQUEST: &str = "m.key.verification.request";
const CANCEL: &str = "m.key.verification.cancel";
const SECRET_REQUEST: &str = "m.secret.request";
/// Where a phone sends the signatures that it makes.
const SIGNATURES: &str = "signatures/upload";

const MOMENT: Duration = Duration::from_millis(1);
const MINUTE: Duration = Duration::from_secs(60);

/// `time` goes by for `phone`, which hears nothing. `verification` is as before
/// until then, and over after it.
async fn is_over_after(time: Duration, phone: &Phone, verification: &dyn DeviceVerification) {
    let before = verification.state();
    for (time, state) in [(time - MOMENT, before), (MOMENT, ENDED)] {
        phone.clock.advance(time);
        phone.sync().await;
        assert_eq!(verification.state(), state);
    }
}

/// Both have confirmed. The private keys do not come before the server lets
/// them go.
async fn without_the_keys(server: &Server, old: &Phone, new: &Phone) -> Both {
    let both = compare(old, new).await;
    let sent = server.readers().len();
    server.hold_the_keys_back();
    both.confirm().await;
    sync_until([new, old], "the keys", || server.readers().len() == sent + 4).await;
    assert_eq!(both.states(), (WAITS, WAITS));
    both
}

async fn is_done(old: &Phone, new: &Phone, both: &Both) {
    sync_until([new, old], "the end", || both.states() == (DONE, DONE)).await;
    assert!(new.holds_the_identity().await);
}

fn cancel(id: &str) -> Value {
    json!({ "transaction_id": id, "code": "m.user", "reason": "enough" })
}

/// The phone `of` asks for a private key, or takes that back.
fn about_a_key(action: &str, of: &str) -> Value {
    json!({
        "action": action, "name": "m.cross_signing.master",
        "requesting_device_id": of, "request_id": "made up",
    })
}

/// Somebody has ten minutes to accept, and then each phone a minute from one
/// message of the other to the next. Whoever has waited for too long tells the
/// other phone.
#[test]
fn a_phone_waits_ten_minutes_and_then_one() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let asking = new.client.request_verification().await.expect("ask");
        old.sync().await;
        old.request().await;
        is_over_after(10 * MINUTE, &new, &*asking).await;
        old.sync().await;
        assert_eq!(old.requests().await, []);

        let both = accept(&old, &new).await;
        new.sync().await;
        is_over_after(MINUTE, &new, &*both.new).await;
        old.sync().await;
        assert_eq!(both.old.state(), ENDED);

        let both = accept(&old, &new).await;
        is_over_after(MINUTE, &old, &*both.old).await;
        new.sync().await;
        assert_eq!(both.new.state(), ENDED);

        // A message of the other phone begins the minute anew.
        let both = accept(&old, &new).await;
        old.clock.advance(MINUTE - MOMENT);
        new.sync().await;
        old.sync().await;
        is_over_after(MINUTE, &old, &*both.old).await;
    });
}

/// The old phone hears of the new one together with its request, and cannot
/// make anything of that yet. So the request goes out again after a while, as
/// another message, for the server passes on the same one only once. When it
/// is accepted, that has an end.
#[test]
fn a_request_goes_out_again_until_it_is_accepted() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let old = Phone::first(&server).await;
        let new = Phone::new(&server, NEW).await;
        let asking = new.client.request_verification().await.expect("ask");
        old.sync().await;
        assert_eq!(old.requests().await, []);
        let a_while = Duration::from_secs(15);
        for (time, sent) in [(a_while - MOMENT, 1), (MOMENT, 2)] {
            new.clock.advance(time);
            new.sync().await;
            assert_eq!(server.asked(REQUEST), sent);
        }
        old.sync().await;
        let request = old.request().await;
        let giving = old.client.accept_verification(&request.id).await.expect("accept");
        new.sync().await;
        new.clock.advance(a_while);
        new.sync().await;
        assert_eq!(server.asked(REQUEST), 2);
        for verification in [&asking, &giving] {
            assert!(!verification.state().is_final());
        }
    });
}

/// With nothing new a sync takes half a minute. So what a phone could not send
/// goes out before it.
#[test]
fn what_waits_goes_out_before_a_sync() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_old, new) = phones(&server).await;
        server.state().lost = Some(REQUEST);
        new.client.request_verification().await.expect("ask");
        {
            let mut state = server.state();
            state.lost = None;
            state.asked.clear();
        }
        new.sync().await;
        assert_eq!(server.state().asked[0].what, REQUEST);
    });
}

/// The user has declined a request, or the new phone has taken it back. A copy
/// of it that comes only now is not listed.
#[test]
fn a_request_that_is_over_does_not_come_back() {
    usir_testkit::block_on(async {
        for declined in [true, false] {
            let server = Server::start();
            let (old, new) = phones(&server).await;
            let asking = new.client.request_verification().await.expect("ask");
            old.sync().await;
            let request = old.request().await;
            if declined {
                old.client.decline_verification(&request.id).await.expect("decline");
                assert_eq!(old.requests().await, []);
                new.sync().await;
            } else {
                asking.cancel().await.expect("take it back");
            }
            assert_eq!(asking.state(), ENDED);
            // After the second one matrix-sdk has forgotten it.
            for _ in 0..2 {
                old.sync().await;
                assert_eq!(old.requests().await, []);
            }
            server.deliver_again(REQUEST);
            old.sync().await;
            assert_eq!(old.requests().await, [], "declined: {declined}");

            let both = compare(&old, &new).await;
            both.confirm().await;
            is_done(&old, &new, &both).await;
        }
    });
}

/// The app of the new phone was closed while its request waited. The old one
/// drops that after ten minutes, and it does not get in the way of the next.
#[test]
fn a_request_that_nobody_waits_for_is_dropped() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let asking = new.client.request_verification().await.expect("ask");
        old.sync().await;
        old.request().await;
        let new = new.restarted(&server).await;
        assert_eq!(asking.state(), ENDED);
        old.clock.advance(10 * MINUTE);
        old.sync().await;
        assert_eq!(old.requests().await, []);
        let both = compare(&old, &new).await;
        both.confirm().await;
        is_done(&old, &new, &both).await;
    });
}

/// Another app of the account asks to be verified by a QR code only. This one
/// compares emoji and nothing else, so it does not list what it cannot do.
#[test]
fn a_request_for_another_way_is_not_listed() {
    usir_testkit::block_on(async {
        for (method, listed) in [("m.qr_code.scan.v1", 0), ("m.sas.v1", 1)] {
            let server = Server::start();
            let (old, new) = phones(&server).await;
            server.state().held = Some(REQUEST);
            new.client.request_verification().await.expect("ask");
            {
                let mut state = server.state();
                state.held = None;
                let mut request = state.sent.last().expect("a request").clone();
                assert_eq!((&*request.event_type, &*request.to), (REQUEST, OLD));
                request.content["methods"] = json!([method]);
                state.deliver(request);
            }
            old.sync().await;
            assert_eq!(old.requests().await.len(), listed, "{method}");
        }
    });
}

/// Messages about another verification, of another device or of another
/// account do not count. The two phones go on as if they had not come.
#[test]
fn messages_of_others_do_not_count() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = compare(&old, &new).await;
        both.confirm().await;
        sync_until([&new, &old], "the signature", || server.signed(NEW)).await;
        // The new phone takes back what it has not asked for: it has nothing.
        server.make_up(OLD, SECRET_REQUEST, about_a_key("request_cancellation", NEW));
        old.sync().await;
        assert_eq!(both.old.state(), WAITS);
        // Somebody else asks, and does not take it back.
        server.make_up(OLD, SECRET_REQUEST, about_a_key("request", SECOND));
        for to in [OLD, NEW] {
            server.make_up(to, CANCEL, cancel("another verification"));
            server.pass_on("@mallory:example.org", to, CANCEL, cancel(&both.id));
        }
        is_done(&old, &new, &both).await;
    });
}

/// The server does not say that the keys of the account have changed. The
/// phones look for the signature of the new one themselves.
#[test]
fn a_server_that_does_not_tell_of_the_signature_is_asked() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = compare(&old, &new).await;
        server.state().quiet = true;
        both.confirm().await;
        is_done(&old, &new, &both).await;
    });
}

/// The server makes up that the new phone has everything, before it has the
/// signature of the old one. That one is not done before it sees it there.
#[test]
fn the_old_phone_does_not_take_the_servers_word() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = compare(&old, &new).await;
        server.state().lost = Some(SIGNATURES);
        both.confirm().await;
        sync_until([&new, &old], "the signature", || server.asked(SIGNATURES) > 1).await;
        for action in ["request", "request_cancellation"] {
            server.make_up(OLD, SECRET_REQUEST, about_a_key(action, NEW));
        }
        for _ in 0..2 {
            old.sync().await;
        }
        assert_eq!(both.old.state(), WAITS);
        server.state().lost = None;
        is_done(&old, &new, &both).await;
    });
}

/// The new phone gets the keys, and the server does not show its signature any
/// more. It is not done before it sees that again.
#[test]
fn the_keys_alone_are_not_enough() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = without_the_keys(&server, &old, &new).await;
        server.show(NEW, |keys| {
            let own = format!("ed25519:{NEW}");
            let signatures = keys.devices[NEW]["signatures"][ALICE].as_object_mut();
            signatures.expect("signatures").retain(|name, _| *name == own);
        });
        server.let_go();
        for _ in 0..3 {
            new.sync().await;
        }
        assert!(new.holds_private_keys().await);
        assert_eq!(both.new.state(), WAITS);
        server.show(NEW, |_| {});
        is_done(&old, &new, &both).await;
    });
}

/// The new phone has the private keys and waits for the key of the backup. It
/// is done as soon as nothing more can come: the account has no backup, or the
/// user of the old phone has had enough.
#[test]
fn a_phone_does_not_wait_for_what_cannot_come() {
    usir_testkit::block_on(async {
        for has_backup in [false, true] {
            let server = Server::start();
            let (old, new) = phones(&server).await;
            match has_backup {
                true => begin_another_backup(&server),
                false => server.state().backup = None,
            }
            let both = without_the_keys(&server, &old, &new).await;
            server.let_go();
            new.sync().await;
            assert!(new.holds_the_identity().await);
            if has_backup {
                assert_eq!(both.new.state(), WAITS);
                both.old.cancel().await.expect("give up");
                new.sync().await;
            }
            assert_eq!(both.new.state(), DONE, "with a backup: {has_backup}");
        }
    });
}

/// The old phone has signed the new one, which got no keys, and is gone. The
/// new one does not take itself for a phone that could help.
#[test]
fn a_phone_does_not_ask_itself() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = without_the_keys(&server, &old, &new).await;
        both.new.cancel().await.expect("give up");
        server.show(NEW, |keys| drop(keys.devices.remove(OLD)));
        new.sync().await;
        assert!(server.signed(NEW) && !new.holds_private_keys().await);
        let refused = new.client.request_verification().await.err();
        assert_eq!(refused.expect("nobody is there").kind, ErrorKind::NotFound);
    });
}

/// The old phone loses the private keys while it verifies the new one: the
/// server shows it another identity. That ends it on both.
#[test]
fn a_phone_that_loses_the_keys_gives_up() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = compare(&old, &new).await;
        let impostor = Impostor::new();
        server.show(OLD, move |keys| keys.cross_signing = impostor.keys.clone());
        // The one brings the other identity, the next one finds it there.
        for _ in 0..2 {
            old.sync().await;
        }
        assert_eq!(both.old.state(), ENDED);
        new.sync().await;
        assert_eq!(both.new.state(), ENDED);
        assert_eq!(server.readers(), [""; 0]);
    });
}

/// The user begins again when the app was closed while the keys were on their
/// way. What was asked for before does not come any more.
#[test]
fn a_new_verification_does_not_take_what_an_earlier_one_asked_for() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        without_the_keys(&server, &old, &new).await;
        let new = new.restarted(&server).await;
        let asking = new.client.request_verification().await.expect("ask again");
        server.let_go();
        new.sync().await;
        assert!(!new.holds_private_keys().await);
        assert_eq!(asking.state(), VerificationState::Waiting);
    });
}

/// The user gives up while the keys are on their way and begins again at once.
/// The first verification is done for matrix-sdk just then, which forgets it
/// with the next sync.
#[test]
fn whoever_gives_up_can_begin_again_at_once() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = compare(&old, &new).await;
        server.hold_the_keys_back();
        both.confirm().await;
        let is_done = |sent: &Sent| sent.event_type == "m.key.verification.done" && sent.to == NEW;
        sync_until([&new, &old], "the old phone", || {
            server.state().sent.iter().any(is_done)
        })
        .await;
        new.sync().await;
        both.new.cancel().await.expect("give up");
        let asking = new.client.request_verification().await.expect("ask again");
        for phone in [&old, &new, &new, &old] {
            phone.sync().await;
        }
        let request = old.request().await;
        assert_ne!(request.id, both.id);
        assert_eq!(asking.state(), VerificationState::Waiting);
    });
}

/// The user gives up when the new phone has asked for the keys, and resets the
/// identity on the old one. Then they begin again. The new phone does not ask
/// before the new identity has signed it: the old one would not answer.
#[test]
fn an_earlier_try_does_not_make_it_ask_too_early() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = without_the_keys(&server, &old, &new).await;
        both.new.cancel().await.expect("give up");
        old.client.start_cross_signing_reset().await.expect("new keys");
        let reset = old.client.submit_cross_signing_reset().await.expect("reset");
        assert_eq!(reset, CrossSigningReset::Done);
        server.state().held = None;
        for phone in [&new, &old] {
            phone.sync().await;
        }

        let both = compare(&old, &new).await;
        server.state().lost = Some(SIGNATURES);
        let (asked, signed) = (server.asked(SECRET_REQUEST), server.asked(SIGNATURES));
        both.confirm().await;
        sync_until([&new, &old], "the signature", || server.asked(SIGNATURES) > signed + 1).await;
        assert_eq!(server.asked(SECRET_REQUEST), asked);
        server.state().lost = None;
        is_done(&old, &new, &both).await;
    });
}

/// Two new phones. A phone asks only those that the identity signed, but the
/// server can pass its request on to the other new one. That one cannot
/// verify it and does not say that it could. When it asks itself, the first
/// request is over, and its own is not.
#[test]
fn a_new_phone_takes_the_place_of_another_one() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (_old, first) = phones(&server).await;
        let second = Phone::new(&server, SECOND).await;
        second.sync().await;
        let asks_first = first.client.request_verification().await.expect("ask");
        let request = server.state().sent.last().expect("the request").content.clone();
        server.make_up(SECOND, REQUEST, request);
        second.sync().await;
        assert_eq!(second.requests().await, []);
        let asks_second = second.client.request_verification().await.expect("ask as well");
        for phone in [&second, &first] {
            phone.sync().await;
        }
        assert_eq!(asks_first.state(), ENDED);
        assert_eq!(asks_second.state(), VerificationState::Waiting);
    });
}

/// The user accepts the request of a second new phone while the first one
/// still waits for the keys. The first one hears that it is over, and whoever
/// still has the first verification can do nothing to the second.
#[test]
fn accepting_another_phone_ends_the_first_verification() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, first) = phones(&server).await;
        let earlier = without_the_keys(&server, &old, &first).await;
        let second = Phone::new(&server, SECOND).await;
        old.sync().await;
        let both = accept(&old, &second).await;
        assert_eq!(earlier.old.state(), ENDED);
        first.sync().await;
        assert_eq!(earlier.new.state(), ENDED);
        earlier.old.cancel().await.expect("it is over");
        server.state().held = None;
        assert_eq!(both.old.state(), VerificationState::Waiting);
        let is_shown = |of: &Arc<dyn DeviceVerification>| matches!(of.state(), VerificationState::Compare(_));
        sync_until([&second, &old], "the emoji", || {
            is_shown(&both.old) && is_shown(&both.new)
        })
        .await;
        both.confirm().await;
        is_done(&old, &second, &both).await;
        assert!(!first.holds_private_keys().await);
    });
}

/// The server refuses a message. It is dropped, and does not hold up those
/// that come after it.
#[test]
fn a_message_that_the_server_refuses_is_dropped() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, first) = phones(&server).await;
        first.client.request_verification().await.expect("ask");
        old.sync().await;
        let request = old.request().await;
        server.state().refused = Some(CANCEL);
        old.client.decline_verification(&request.id).await.expect("decline");
        let second = Phone::new(&server, SECOND).await;
        old.sync().await;
        let both = compare(&old, &second).await;
        both.confirm().await;
        is_done(&old, &second, &both).await;
    });
}

/// The keys come while the app of the new phone is closed, and as soon as it
/// has taken them the server shows it another identity. It knows which one it
/// held.
#[test]
fn an_identity_that_came_after_a_restart_is_known() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        without_the_keys(&server, &old, &new).await;
        let new = new.restarted(&server).await;
        server.let_go();
        new.sync().await;
        let impostor = Impostor::new();
        server.show(NEW, move |keys| keys.cross_signing = impostor.keys.clone());
        new.sync().await;
        assert_eq!(new.client.held_master_key().await.expect("the identity"), None);
        let held = new.client.last_held_master_key().await.expect("a list");
        let master_key = old.client.held_master_key().await.expect("the identity");
        assert!(master_key.is_some());
        assert_eq!(held, master_key);
    });
}

/// The user resets the identity on the old phone while the app of the new one
/// is closed. The private keys that were on their way are those of the
/// identity before, and the new phone does not take them.
#[test]
fn keys_from_before_a_reset_are_not_taken_after_a_restart() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        without_the_keys(&server, &old, &new).await;
        let new = new.restarted(&server).await;
        old.client.start_cross_signing_reset().await.expect("new keys");
        let reset = old.client.submit_cross_signing_reset().await.expect("reset");
        assert_eq!(reset, CrossSigningReset::Done);
        server.let_go();
        for _ in 0..2 {
            new.sync().await;
        }
        let keys = new.client.export_private_keys().await.expect("private keys");
        assert!(keys.cross_signing.is_none());
        assert_eq!(new.client.last_held_master_key().await.expect("a list"), None);
    });
}
