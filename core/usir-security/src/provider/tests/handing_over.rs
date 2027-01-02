// SPDX-License-Identifier: AGPL-3.0-only

//! With the record key one phone of a regular account hands another by what it
//! knows the recovery keys and passwords again that the account has had
//! ([`HandOver`]). The other one refuses what may open an earlier identity as
//! the first one does. What it is told of the present identity can also speak
//! for a password, so it listens to phones of that identity only.
//!
//! [`HandOver`]: crate::record_key::HandOver

use super::super::record_key::{MAX_OFFER_BYTES, offered_record, record_key_record};
use super::moving::{backup_of, front_of};
use super::recovering::{OTHER_PASSWORD, PASSWORD, Real, TYPED, alices_phone, new_phone};
use super::resetting::{reused, start_over};
use super::storage_keys::{private_keys_of, remembered, used};
use super::*;
use crate::storage_keys::STORAGE_KEYS_SECRET;

/// What Alice takes later.
const NEXT: &str = "what Alice takes after that";

/// Any other item of a sync.
const OTHER: SyncItem = SyncItem::OwnDevices;

/// A message in which a device that `signed_by` signed hands `storage_keys` to
/// a phone of `user`, together with `key`.
fn message(user: &UserId, signed_by: &MasterKey, key: &RecordKey, storage_keys: Json) -> SyncItem {
    let mut content = handing_over(key, signed_by);
    content["storage_keys"] = storage_keys;
    SyncItem::ToDevice(ToDeviceEvent {
        sender: user.clone(),
        sender_device: None,
        sender_key: None,
        sender_master_key: Some(signed_by.clone()),
        event_type: RECORD_KEY_MESSAGE.into(),
        content,
    })
}

/// What `phone` would hand over with `key`.
async fn from(phone: &Real<'_>, key: &RecordKey) -> SyncItem {
    let known = remembered(&phone.identity).await;
    message(&phone.user_id(), &phone.master_key().await, key, known)
}

fn record_key(seed: u64) -> (RecordKey, Json) {
    let key = RecordKey::generate(&SeededRng::new(seed));
    let kid = json!(b64::encode(&key.key_id()));
    (key, kid)
}

/// The private keys of `from` reach `phone`, as when that one verifies it.
async fn gets_the_keys(phone: &Real<'_>, from: &Real<'_>) {
    let keys = private_keys_of(from).await;
    phone.client.import_private_keys(&keys).await.unwrap();
}

/// How much waits at `phone` for it to hold an identity.
async fn waiting(phone: &DeviceIdentity) -> usize {
    phone.offered(&phone.session_user().unwrap()).await.unwrap().len()
}

async fn is_refused(phone: &DeviceIdentity, secret: &str, what: &str) {
    let refused = phone.set_recovery(secret).await.expect_err(what);
    assert_eq!(code(refused), reused(), "{what}: {secret}");
}

/// What comes with the first thing that asks once the phone holds the
/// identity.
#[derive(Clone, Copy, Debug)]
enum First {
    /// The next item of a sync.
    Item,
    /// Something is sealed.
    Seal,
    /// The user types the password. The server hides what the account has under
    /// that, so the message is all that tells of the one before.
    Password,
    /// The message comes again.
    Message,
}

/// The message and the private keys come in any order. When it is early, it
/// waits, also when the app is closed meanwhile, and nothing that comes first
/// then leaves it behind.
#[test]
fn what_comes_too_early_waits_for_the_identity() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2300).await;
        for secret in [PASSWORD, OTHER_PASSWORD] {
            alice.identity.set_recovery(secret).await.unwrap();
        }
        let known = used(&alice.identity).await;
        assert_eq!(known.len(), 2);
        let (key, kid) = record_key(2301);
        let genuine = from(&alice, &key).await;
        let user = alice.user_id();
        let hidden = setup.server.set_account_data(&user, STORAGE_KEYS_SECRET, None);
        hidden.unwrap();
        for (seed, first) in [First::Item, First::Seal, First::Password, First::Message]
            .into_iter()
            .enumerate()
        {
            let new = new_phone(&setup, &alice, 2310 + seed as u64).await;
            for item in [&OTHER, &genuine, &OTHER] {
                new.identity.handle(item).await.unwrap();
            }
            assert_eq!(waiting(&new.identity).await, 1);
            assert!(used(&new.identity).await.is_empty(), "{first:?}");
            let phone = restarted(&new.identity);
            let mut events = phone.subscribe();
            if !matches!(first, First::Password) {
                gets_the_keys(&new, &alice).await;
            }
            match first {
                First::Item => phone.handle(&OTHER).await.unwrap(),
                First::Seal => assert_eq!(sealed_with(&phone).await, kid),
                First::Password => drop(phone.restore_keys(Some(OTHER_PASSWORD)).await.unwrap()),
                First::Message => phone.handle(&genuine).await.unwrap(),
            }
            assert_eq!(waiting(&phone).await, 0, "{first:?}");
            assert!(
                drain(&mut events).contains(&IdentityEvent::RecordKeyChanged),
                "{first:?}"
            );
            assert!(used(&phone).await.is_superset(&known), "{first:?}");
            for secret in [PASSWORD, OTHER_PASSWORD] {
                let refused = phone.start_reset(Some(secret)).await.unwrap_err();
                assert_eq!(code(refused), reused(), "{first:?}: {secret}");
            }
        }
    });
}

/// What another phone has handed over waits for the identity as the backup's
/// does, and goes first: the backup may be from before the account got that one.
#[test]
fn a_backup_leaves_alone_what_waits() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2320).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let front = front_of(&backup_of(&alice).await);
        assert!(front.secrets.record_key.is_some());
        let (key, kid) = record_key(2321);
        let genuine = from(&alice, &key).await;
        for (seed, breaks) in (2322..).zip([false, true]) {
            let new = new_phone(&setup, &alice, seed).await;
            new.identity.handle(&genuine).await.unwrap();
            if breaks {
                harness.network.break_at("import_private_keys", true);
                assert!(new.identity.import_keys(&front).await.unwrap_err().is_retryable());
            } else {
                new.identity.import_keys(&front).await.unwrap();
            }
            assert_eq!(sealed_with(&new.identity).await, kid, "breaks: {breaks}");
            assert_eq!(waiting(&new.identity).await, 0, "breaks: {breaks}");
        }
    });
}

/// A phone that holds the identity gets to know at its next sync what the user
/// has set on the other one, and minds it once it is of an identity before.
#[test]
fn a_phone_of_the_identity_hears_of_the_next_one() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2320).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let other = new_phone(&setup, &alice, 2321).await;
        other.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        let sealed = sealed_with(&other.identity).await;
        sync(&harness, &other).await;
        for secret in [OTHER_PASSWORD, NEXT] {
            alice.identity.set_recovery(secret).await.unwrap();
        }
        alice.identity.restore_keys(Some(TYPED)).await.unwrap_err();
        // Only the messages can have told it.
        assert_eq!(used(&other.identity).await.len(), 1);
        sync(&harness, &other).await;
        assert_eq!(used(&other.identity).await, used(&alice.identity).await);
        // The record key is the one that it has. What the user has only typed
        // stays where that was.
        assert_eq!(sealed_with(&other.identity).await, sealed);
        assert_eq!(other.identity.archive.record(MODULE, "typed_keys").await.unwrap(), None);
        for secret in [PASSWORD, OTHER_PASSWORD] {
            other.identity.set_recovery(secret).await.unwrap();
        }
        start_over(&setup, &other, Some("a password after the reset"))
            .await
            .unwrap();
        for secret in [PASSWORD, OTHER_PASSWORD, NEXT] {
            is_refused(&other.identity, secret, "of the identity before").await;
        }
    });
}

/// The password of the identity before a reset: the server would like the user
/// to take it again, and says that it has recovered the present one. It can
/// make up an identity with a device that says so, but not a phone of the
/// present one, whether or not the new phone holds that yet.
#[test]
fn a_server_cannot_speak_for_a_password() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2330).await;
        let user = alice.user_id();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let mut lie = remembered(&alice.identity).await;
        start_over(&setup, &alice, Some(NEXT)).await.unwrap();
        let present = alice.master_key().await;
        for key in lie["keys"].as_array_mut().unwrap() {
            key["identity"] = json!(present);
        }
        let (key, _) = record_key(2331);
        let made_up = setup.master_key("made-up");
        let of_another = message(&user, &made_up, &key, lie.clone());
        // One that says the identity of the user, and none that it signed.
        let mut unsigned = message(&user, &present, &key, lie.clone());
        let SyncItem::ToDevice(event) = &mut unsigned else {
            unreachable!()
        };
        event.sender_master_key = None;
        let mut signed_by_another = unsigned.clone();
        let SyncItem::ToDevice(event) = &mut signed_by_another else {
            unreachable!()
        };
        event.sender_master_key = Some(made_up);
        let bob = setup.regular_account("bob", 2334).await.user_id();
        let of_bob = message(&bob, &present, &key, lie.clone());
        let lies = [of_another, unsigned, signed_by_another, of_bob];

        let new = new_phone(&setup, &alice, 2332).await;
        // The user has tried it there, so that it may be from before.
        new.identity.restore_keys(Some(PASSWORD)).await.unwrap_err();
        for item in &lies {
            new.identity.handle(item).await.unwrap();
        }
        assert_eq!(waiting(&new.identity).await, 1);
        gets_the_keys(&new, &alice).await;
        for item in [&OTHER].into_iter().chain(&lies).chain([&OTHER]) {
            new.identity.handle(item).await.unwrap();
            assert_eq!(waiting(&new.identity).await, 0);
            assert!(used(&new.identity).await.is_empty(), "{item:?}");
            is_refused(&new.identity, PASSWORD, "whatever the server says").await;
        }
        // It does not even write for them.
        harness.network.fail_to_write_after(0, false);
        for item in &lies {
            new.identity.handle(item).await.unwrap();
        }
        assert!(harness.network.can_write());
        harness.network.fail_to_write_after(usize::MAX, false);

        // A phone of the user knows it better. This is the same message.
        let of_a_phone = message(&user, &present, &key, lie);
        new.identity.handle(&of_a_phone).await.unwrap();
        new.identity.set_recovery(PASSWORD).await.unwrap();
        // And what Alice's really says speaks against it.
        let other = new_phone(&setup, &alice, 2333).await;
        gets_the_keys(&other, &alice).await;
        other.identity.handle(&from(&alice, &key).await).await.unwrap();
        is_refused(&other.identity, PASSWORD, "as on the phone of Alice").await;
    });
}

/// However much the other phone says, a phone forgets nothing of what the user
/// has done on it.
#[test]
fn what_the_phone_knows_itself_stays() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2335).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let known = used(&alice.identity).await;
        let present = alice.master_key().await;
        let many: Vec<Json> = (0..40)
            .map(|n| json!({ "iv": format!("iv {n}"), "mac": format!("mac {n}"), "from": "used", "identity": present }))
            .collect();
        let (key, _) = record_key(2336);
        let item = message(&alice.user_id(), &present, &key, json!({ "v": 1, "keys": many }));
        alice.identity.handle(&item).await.unwrap();
        let all = used(&alice.identity).await;
        assert!(all.len() == 32 && all.is_superset(&known), "{all:?}");
    });
}

/// The server shows another identity for a while, so that the phone lets go of
/// the private keys. What the other phone hands over meanwhile is newer than
/// what this one still has.
#[test]
fn what_came_while_the_identity_was_away_counts() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2337).await;
        let user = alice.user_id();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let new = new_phone(&setup, &alice, 2338).await;
        new.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        let before = sealed_with(&new.identity).await;
        alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
        let (key, kid) = record_key(2339);
        let handed = from(&alice, &key).await;
        let shown = setup.server.shown_identity(&user).unwrap();

        setup.server.replace_identity(&user).unwrap();
        sync(&harness, &new).await;
        assert_eq!(new.client.held_master_key().await.unwrap(), None);
        new.identity.handle(&handed).await.unwrap();
        assert_eq!(waiting(&new.identity).await, 1);
        setup.server.show_identity(&user, &shown).unwrap();
        new.client.recover(&passphrase(OTHER_PASSWORD)).await.unwrap();
        new.identity.handle(&OTHER).await.unwrap();
        assert_ne!(kid, before);
        assert_eq!(sealed_with(&new.identity).await, kid);
        assert_eq!(used(&new.identity).await, used(&alice.identity).await);
    });
}

/// A record key comes whatever stands next to it: also from a phone that has
/// nothing to say, and from a later version of the app.
#[test]
fn a_record_key_does_not_depend_on_the_rest() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2340).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let (user, present) = (alice.user_id(), alice.master_key().await);
        let good = remembered(&alice.identity).await;
        let mut unknown = good.clone();
        unknown["keys"][0]["from"] = json!("heard");
        for (n, what) in [json!({ "v": 2 }), json!([]), json!(null), json!("used"), unknown]
            .into_iter()
            .enumerate()
        {
            for is_early in [true, false] {
                let new = new_phone(&setup, &alice, 2341).await;
                let (key, kid) = record_key(2350 + n as u64);
                let item = message(&user, &present, &key, what.clone());
                if is_early {
                    new.identity.handle(&item).await.unwrap();
                }
                gets_the_keys(&new, &alice).await;
                let next = if is_early { &OTHER } else { &item };
                new.identity.handle(next).await.unwrap();
                assert_eq!(sealed_with(&new.identity).await, kid, "{what}");
                assert!(used(&new.identity).await.is_empty(), "{what}");
                assert_eq!(waiting(&new.identity).await, 0, "{what}");
            }
        }
    });
}

/// Wherever the phone cannot write, nothing is lost: the next item brings both.
/// With the record key the phone counts as verified, so that one comes last.
#[test]
fn it_is_taken_wherever_writing_broke_off() {
    let mut broke = 0;
    for (written, is_done) in (0..6).flat_map(|written| [(written, false), (written, true)]) {
        let harness = RealIdentityHarness::new();
        let setup = Setup::new(&harness);
        block_on(async {
            let alice = alices_phone(&setup, 2360).await;
            alice.identity.set_recovery(PASSWORD).await.unwrap();
            let (key, kid) = record_key(2361);
            let new = new_phone(&setup, &alice, 2362).await;
            new.identity.handle(&from(&alice, &key).await).await.unwrap();
            gets_the_keys(&new, &alice).await;
            harness.network.fail_to_write_after(written, is_done);
            let taken = new.identity.handle(&OTHER).await;
            assert_eq!(taken.is_err(), !harness.network.can_write(), "{written} {is_done}");
            broke += usize::from(taken.is_err());
            let (key, known) = (record_key_record(&alice.user_id()), used(&alice.identity).await);
            let has_key = new.identity.archive.record(MODULE, &key).await.unwrap().is_some();
            assert!(!has_key || used(&new.identity).await == known, "{written} {is_done}");
            harness.network.fail_to_write_after(usize::MAX, false);
            let phone = if is_done {
                restarted(&new.identity)
            } else {
                new.identity
            };
            phone.handle(&OTHER).await.unwrap();
            assert_eq!(waiting(&phone).await, 0);
            assert_eq!(sealed_with(&phone).await, kid);
            assert_eq!(used(&phone).await, used(&alice.identity).await);
        });
    }
    // What is remembered, the record key, and that nothing waits any more.
    assert_eq!(broke, 2 * 3);
}

/// What waits and cannot be read any more counts as nothing. It does not keep
/// the phone from sealing, and the next message waits in its place.
#[test]
fn what_waits_and_cannot_be_read_is_in_nobodys_way() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2365).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let (key, kid) = record_key(2366);
        let genuine = from(&alice, &key).await;
        for value in [&b"damaged"[..], b"{}", b"[1, {}]"] {
            for comes_again in [true, false] {
                let new = new_phone(&setup, &alice, 2367).await;
                let damaged = Mutation::SetRecord {
                    module: MODULE.to_owned(),
                    key: offered_record(&alice.user_id()),
                    value: Some(value.to_vec()),
                };
                new.identity.archive.commit(vec![damaged]).await.unwrap();
                if comes_again {
                    new.identity.handle(&genuine).await.unwrap();
                }
                gets_the_keys(&new, &alice).await;
                new.identity.handle(&OTHER).await.unwrap();
                if comes_again {
                    assert_eq!(sealed_with(&new.identity).await, kid);
                } else {
                    assert_eq!(cannot_seal(&new.identity).await, has_none());
                }
                assert_eq!(!used(&new.identity).await.is_empty(), comes_again);
            }
        }
    });
}

/// A server can make up a message that no server would take from a phone. It
/// does not fill the archive with it.
#[test]
fn a_message_that_is_too_long_does_not_wait() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2370).await;
        let new = new_phone(&setup, &alice, 2371).await;
        let (key, _) = record_key(2372);
        let made_up = setup.master_key("made-up");
        let sized = |bytes: usize| {
            let short = message(&alice.user_id(), &made_up, &key, json!(""));
            let SyncItem::ToDevice(event) = short else {
                unreachable!()
            };
            let rest = event.content.to_string().len();
            let item = message(&alice.user_id(), &made_up, &key, json!("x".repeat(bytes - rest)));
            assert!(matches!(&item, SyncItem::ToDevice(event) if event.content.to_string().len() == bytes));
            item
        };
        for (bytes, waits) in [(MAX_OFFER_BYTES + 1, 0), (MAX_OFFER_BYTES, 1)] {
            new.identity.handle(&sized(bytes)).await.unwrap();
            assert_eq!(waiting(&new.identity).await, waits, "{bytes}");
        }
    });
}

/// The phone of a key identity needs none of it: its seed makes what opens its
/// storage. Nothing waits there either before the phone holds the identity.
#[test]
fn the_phone_of_a_key_identity_takes_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2380).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let known = remembered(&alice.identity).await;
        let carol = setup.key_account(2381).await;
        carol.identity.set_up_record_key(None).await.unwrap();
        let kept = sealed_with(&carol.identity).await;
        let (key, _) = record_key(2382);
        let item = message(&carol.user_id(), &carol.master_key().await, &key, known);
        let new = setup.on_a_new_phone(&carol, 2383).await;
        for phone in [&carol.identity, &new.identity] {
            phone.handle(&item).await.unwrap();
            assert_eq!(waiting(phone).await, 0);
            for record in ["storage_keys", "typed_keys"] {
                assert_eq!(phone.archive.record(MODULE, record).await.unwrap(), None);
            }
        }
        assert_eq!(sealed_with(&carol.identity).await, kept);
    });
}
