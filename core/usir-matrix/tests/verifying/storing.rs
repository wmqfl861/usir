// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of messages that a phone cannot store, as when it has no space
//! left, and of those in an answer that it does not wait for. They wait on the
//! server until a sync goes on from a later token, and each of them opens only
//! once.

use std::future::poll_fn;
use std::pin::pin;
use std::task::Poll;

use futures::future::{Either, select};
use rusqlite::Connection;
use usir_types::matrix::{DeviceTarget, SyncItem};
use usir_types::{ErrorKind, MasterKey};

use super::*;

const PING: &str = "org.usir.test.ping";
const THIRD: &str = "THIRDPHONE";

/// Something that makes a phone's crypto store fail, until this is dropped.
struct Failure {
    store: Connection,
    ends_with: String,
}

impl Failure {
    /// There is no space for what goes into `table`.
    fn full(phone: &Phone, table: &str) -> Self {
        let begins = format!("CREATE TRIGGER full BEFORE INSERT ON {table} BEGIN SELECT RAISE(FAIL, 'full'); END");
        Self::new(phone, &begins, "DROP TRIGGER full".to_owned())
    }

    /// Nobody can read `table`.
    fn unreadable(phone: &Phone, table: &str) -> Self {
        let begins = format!("ALTER TABLE {table} RENAME TO hidden");
        Self::new(phone, &begins, format!("ALTER TABLE hidden RENAME TO {table}"))
    }

    fn new(phone: &Phone, begins_with: &str, ends_with: String) -> Self {
        let store = phone.crypto_store();
        store.execute_batch(begins_with).expect("the table is there");
        Self { store, ends_with }
    }
}

impl Drop for Failure {
    fn drop(&mut self) {
        self.store
            .execute_batch(&self.ends_with)
            .expect("nothing else is wrong");
    }
}

impl Phone {
    /// Another connection to it. What the SDK writes there is encrypted.
    fn crypto_store(&self) -> Connection {
        Connection::open(self.dir.path().join("matrix-sdk-crypto.sqlite3")).expect("open the store")
    }
}

/// `from` sends `text` to `to`, whom `identity` vouches for.
async fn ping(from: &Phone, to: &Phone, identity: &MasterKey, text: &str) {
    let to = DeviceTarget {
        user_id: UserId::new(ALICE),
        device_id: DeviceId::new(&to.id),
    };
    let content = json!({ "text": text });
    let report = from.client.send_to_device(PING, &[to], identity, content).await;
    let report = report.expect("send it");
    assert!(report.failed.is_empty(), "{report:?}");
}

/// What a sync of `phone` brings of these.
async fn pings(phone: &Phone) -> Result<Vec<Value>, UsirError> {
    let items = phone.client.sync_once(Duration::ZERO).await?;
    let pings = items.into_iter().filter_map(|item| match item {
        SyncItem::ToDevice(event) if event.event_type == PING => {
            assert!(event.sender_key.is_some(), "it was encrypted");
            Some(event.content["text"].clone())
        }
        _ => None,
    });
    Ok(pings.collect())
}

/// The old phone takes the new one into the account's identity: this.
async fn verify(old: &Phone, new: &Phone) -> MasterKey {
    let both = compare(old, new).await;
    both.confirm().await;
    sync_until([new, old], "the end", || both.states() == (DONE, DONE)).await;
    let own = old.client.own_cross_signing().await.expect("the identity");
    own.master_key.expect("a master key")
}

/// The first message of the third phone begins an Olm session, and the others
/// come with that. The SDK stores the session, then what comes of the message,
/// and how far the syncs have come at the end.
#[test]
fn messages_come_until_they_are_stored() {
    let failures: [fn(&Phone) -> Failure; 5] = [
        |phone| Failure::full(phone, "session"),
        |phone| Failure::full(phone, "olm_hash"),
        |phone| Failure::full(phone, "kv"),
        |phone| Failure::unreadable(phone, "session"),
        |phone| Failure::unreadable(phone, "device"),
    ];
    usir_testkit::block_on(async {
        for (number, failure) in failures.into_iter().enumerate() {
            let server = Server::start();
            let (old, new) = phones(&server).await;
            verify(&old, &new).await;
            let third = Phone::new(&server, THIRD).await;
            old.sync().await;
            let identity = verify(&old, &third).await;
            for text in ["one", "two"] {
                ping(&third, &new, &identity, text).await;
                let failure = failure(&new);
                for _ in 0..2 {
                    let brought = pings(&new).await;
                    assert!(brought.is_err(), "{number}: {brought:?}");
                }
                drop(failure);
                assert_eq!(pings(&new).await.expect("sync"), [text], "{number}");
            }
            assert!(pings(&new).await.expect("sync").is_empty(), "{number}");
            // The session is stored as well. What nobody has written down
            // comes once more after a start.
            let new = new.restarted(&server).await;
            ping(&third, &new, &identity, "three").await;
            let brought = pings(&new).await.expect("sync");
            assert_eq!(brought, ["one", "two", "three"], "{number}");
        }
    });
}

/// Whoever sends with a session stores it.
#[test]
fn a_message_to_the_same_phone_in_between_does_no_harm() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let identity = verify(&old, &new).await;
        ping(&new, &old, &identity, "one").await;
        let full = Failure::full(&old, "olm_hash");
        pings(&old).await.expect_err("it cannot be stored");
        ping(&old, &new, &identity, "two").await;
        drop(full);
        assert_eq!(pings(&old).await.expect("sync"), ["one"]);
        assert_eq!(pings(&new).await.expect("sync"), ["two"]);
    });
}

/// Only the messages of the phone whose session nobody can read are missing.
#[test]
fn what_can_never_be_read_does_not_hold_up_the_rest() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        verify(&old, &new).await;
        let third = Phone::new(&server, THIRD).await;
        old.sync().await;
        let identity = verify(&old, &third).await;
        pings(&new).await.expect("sync");
        let broken = new.crypto_store().execute("UPDATE session SET data = x'00'", ());
        assert_eq!(broken.expect("the table is there"), 1);
        let new = new.restarted(&server).await;
        for text in ["one", "two"] {
            ping(&old, &new, &identity, "lost").await;
            ping(&third, &new, &identity, text).await;
            for _ in 0..4 {
                pings(&new).await.expect_err("it might pass");
            }
            assert_eq!(pings(&new).await.expect("sync"), [text]);
        }
    });
}

/// When it has taken in an answer, the SDK asks for the keys of whose have
/// changed, and only then the sync ends. An app that ends meanwhile gets what
/// has come after the next start, and one that goes on with the next sync.
#[test]
fn what_has_come_is_there_although_the_sync_did_not_end() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, mut new) = phones(&server).await;
        let identity = verify(&old, &new).await;
        pings(&new).await.expect("sync");
        for (text, starts_again) in [("one", false), ("two", true), ("three", false)] {
            ping(&old, &new, &identity, text).await;
            {
                let mut state = server.state();
                state.keys_changed = state.moved();
                state.stuck = Some("keys/query");
            }
            let before = server.asked("keys/query");
            let asks = async {
                while server.asked("keys/query") == before {
                    tokio::task::yield_now().await;
                }
            };
            match select(pin!(pings(&new)), pin!(asks)).await {
                Either::Left((brought, _)) => panic!("the sync has come to its end: {brought:?}"),
                Either::Right(_) => server.state().stuck = None,
            }
            if starts_again {
                new = new.restarted(&server).await;
            }
            assert_eq!(pings(&new).await.expect("sync"), [text]);
            new.client.taken(new.client.position()).await.expect("note it");
            assert!(pings(&new).await.expect("sync").is_empty());
        }
    });
}

/// Whoever breaks off a sync does not know how far it is. Each message comes
/// once all the same: with that sync, which then goes on to its end, or with
/// the next one.
#[test]
fn a_sync_can_be_broken_off_at_any_moment() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let identity = verify(&old, &new).await;
        pings(&new).await.expect("sync");
        let (mut ended, mut went_on) = (0, 0);
        for steps in 0.. {
            let text = steps.to_string();
            ping(&old, &new, &identity, &text).await;
            let mut sync = pin!(pings(&new));
            let mut left = steps;
            let is_over = poll_fn(|cx| match left {
                0 => Poll::Ready(false),
                _ => {
                    left -= 1;
                    sync.as_mut().poll(cx).map(|brought| {
                        assert_eq!(brought.expect("sync"), [&*text]);
                        true
                    })
                }
            });
            if is_over.await {
                break;
            }
            new.client.break_off_sync();
            match sync.await {
                Ok(brought) => {
                    assert_eq!(brought, [&*text], "after {steps} steps");
                    went_on += 1;
                }
                Err(e) => {
                    assert_eq!(e.kind, ErrorKind::Cancelled, "{e:?}");
                    assert_eq!(pings(&new).await.expect("sync"), [&*text], "after {steps} steps");
                    ended += 1;
                }
            }
        }
        assert!(ended > 1 && went_on > 1, "{ended} {went_on}");
    });
}
