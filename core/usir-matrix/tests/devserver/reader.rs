// SPDX-License-Identifier: AGPL-3.0-only

//! `MatrixReader` on a real server: a notification shows what the app shows
//! later, and the app does not notice that it was read before, whether the
//! app had ended or runs at the same time in another process.

use std::process::{Command, Stdio};

use usir_matrix::MatrixReader;
use usir_types::matrix::{DeviceTarget, EventReader, RoomProfile, Session};

use super::*;

const PING: &str = "org.usir.test.ping";

/// A direct chat of two phones that have written to each other.
struct Chat {
    harness: SynapseHarness,
    alice: TestAccount,
    bob: TestAccount,
    room: RoomId,
    /// Bob's rule for the room.
    rule: KeyRule,
}

impl Chat {
    async fn new() -> Self {
        let harness = SynapseHarness::new();
        let alice = harness.new_account().await;
        let bob = harness.new_account().await;
        for account in [&alice, &bob] {
            let made = account.crypto.bootstrap_cross_signing().await;
            made.expect("set up cross-signing");
        }
        let request = CreateRoom {
            invite: vec![bob.user_id.clone()],
            ..CreateRoom::default()
        };
        let room = alice.matrix.create_room(request).await.expect("create the room");
        sync_until(&harness, &bob, "the invite", |item| {
            matches!(item, SyncItem::Invited { room_id, .. } if *room_id == room).then_some(())
        })
        .await;
        bob.matrix.join(&room).await.expect("join");
        for account in [&alice, &bob] {
            sync_until(&harness, account, "bob in the room", |item| match item {
                SyncItem::Timeline(event) => {
                    (event.sender == bob.user_id && event.content["membership"] == "join").then_some(())
                }
                _ => None,
            })
            .await;
        }
        let rule = direct(&bob, &alice).await;
        let set = bob.matrix.set_key_rule(&room, rule.clone()).await;
        set.expect("set bob's rule");
        let set = alice.matrix.set_key_rule(&room, direct(&alice, &bob).await).await;
        set.expect("set alice's rule");
        let chat = Self {
            harness,
            alice,
            bob,
            room,
            rule,
        };
        let first = send_text(&chat.alice, &chat.room, "the first one").await;
        chat.bob_sees(&[first]).await;
        chat
    }

    /// What another process needs to read bob's messages.
    fn bobs_phone(&self) -> Phone {
        let (dir, key) = self.harness.store_of(&self.bob);
        Phone {
            homeserver_url: self.harness.homeserver_of(&self.bob.user_id),
            dir,
            key,
            session: self.bob.matrix.session().expect("a session"),
            room: self.room.clone(),
            rule: self.rule.clone(),
        }
    }

    /// Bob's app syncs until it has seen all of `events`, and returns them.
    async fn bob_sees(&self, events: &[EventId]) -> Vec<RoomEvent> {
        let mut seen: HashMap<EventId, RoomEvent> = HashMap::new();
        sync_until(&self.harness, &self.bob, "the messages", |item| {
            if let SyncItem::Timeline(event) = item {
                seen.insert(event.event_id.clone(), event.clone());
            }
            events.iter().all(|event| seen.contains_key(event)).then_some(())
        })
        .await;
        events.iter().map(|event| seen[event].clone()).collect()
    }
}

/// The rule of `me` for a direct chat with `peer`.
async fn direct(me: &TestAccount, peer: &TestAccount) -> KeyRule {
    let shown = me.crypto.peer_cross_signing(&peer.user_id).await;
    KeyRule::Direct {
        peer: peer.user_id.clone(),
        master_key: shown.expect("the peer's identity").master_key.expect("a master key"),
    }
}

/// Where a phone keeps what it reads messages with.
#[derive(serde::Serialize, serde::Deserialize)]
struct Phone {
    homeserver_url: String,
    dir: PathBuf,
    key: [u8; 32],
    session: Session,
    room: RoomId,
    rule: KeyRule,
}

impl Phone {
    /// Reads `event` as a new process does for each notification on iOS.
    async fn read(&self, event: &EventId) -> RoomEvent {
        let read = self.reader().await.event(&self.room, event, &self.rule).await;
        read.expect("read the message")
    }

    async fn reader(&self) -> MatrixReader {
        let config = MatrixConfig::new(&self.homeserver_url, &self.dir);
        let reader = MatrixReader::open(&config, &self.key, &self.session).await;
        reader.expect("open the reader")
    }
}

/// The app has ended. One message comes with a room key that the phone has,
/// the next with one that waits on the server, behind a message for the app
/// alone. The reader reads both, twice, and the app gets all three.
#[test]
fn the_app_receives_everything_after_a_notification() {
    usir_testkit::block_on(async {
        let mut chat = Chat::new().await;
        let phone = chat.bobs_phone();
        let bobs_device = [DeviceTarget {
            user_id: chat.bob.user_id.clone(),
            device_id: chat.bob.device_id(),
        }];
        let KeyRule::Direct { master_key, .. } = direct(&chat.alice, &chat.bob).await else {
            panic!("a direct chat");
        };

        let known = send_text(&chat.alice, &chat.room, "with the known room key").await;
        let ping = json!({ "n": 1 });
        let report = chat
            .alice
            .matrix
            .send_to_device(PING, &bobs_device, &master_key, ping.clone())
            .await
            .expect("send to bob's phone");
        assert!(report.failed.is_empty());
        let discarded = chat.alice.crypto.discard_outbound_room_keys().await;
        discarded.expect("a new room key");
        let new = send_text(&chat.alice, &chat.room, "with a new room key").await;
        let waiting = chat.harness.waiting_to_device(&chat.bob).await;

        chat.bob = chat.harness.restart(chat.bob).await;
        let mut read = Vec::new();
        for event in [&known, &new, &known, &new] {
            read.push(phone.read(event).await);
        }
        assert_eq!(read[0].content["body"], "with the known room key");
        assert_eq!(read[1].content["body"], "with a new room key");
        assert_eq!(read[..2], read[2..]);
        assert_eq!(chat.harness.waiting_to_device(&chat.bob).await, waiting);

        let mut pinged = None;
        let mut seen = HashMap::new();
        sync_until(&chat.harness, &chat.bob, "everything", |item| {
            match item {
                SyncItem::Timeline(event) => {
                    seen.insert(event.event_id.clone(), event.clone());
                }
                SyncItem::ToDevice(event) if event.event_type == PING => pinged = Some(event.clone()),
                _ => {}
            }
            let all = pinged.is_some() && seen.contains_key(&known) && seen.contains_key(&new);
            all.then_some(())
        })
        .await;
        assert_eq!([&seen[&known], &seen[&new]], [&read[0], &read[1]]);
        assert_eq!(pinged.expect("the ping").content, ping);
    });
}

/// A notification names whoever wrote the message, as the room knows them.
#[test]
fn a_notification_learns_the_name_of_a_member() {
    usir_testkit::block_on(async {
        let chat = Chat::new().await;
        let reader = chat.bobs_phone().reader().await;
        let name = |user: UserId| {
            let (reader, room) = (&reader, &chat.room);
            async move { reader.member_name(room, &user).await.expect("ask for the member") }
        };
        let profile = RoomProfile {
            displayname: Some("Alice from the garden".to_owned()),
            ..RoomProfile::default()
        };
        let set = chat.alice.matrix.set_own_room_profile(&chat.room, &profile).await;
        set.expect("set a name in the room");
        assert_eq!(name(chat.alice.user_id.clone()).await, profile.displayname);
        assert_eq!(name(chat.harness.new_account().await.user_id).await, None);
    });
}

/// The app syncs while another process reads each message as it comes, some
/// with a new room key. Both read all of them, and the app reads them again
/// after it was started anew.
#[test]
fn the_app_and_notifications_read_at_the_same_time() {
    usir_testkit::block_on(async {
        let mut chat = Chat::new().await;
        let this_test = std::env::current_exe().expect("this program");
        let mut other = Command::new(this_test)
            .args(["--exact", "reader::another_process", "--ignored", "--nocapture"])
            .env(PHONE, serde_json::to_string(&chat.bobs_phone()).expect("JSON"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start another process");
        let mut push = other.stdin.take().expect("its input");

        let mut sent = Vec::new();
        for n in 0..24 {
            if n % 3 == 0 {
                let discarded = chat.alice.crypto.discard_outbound_room_keys().await;
                discarded.expect("a new room key");
            }
            let send = send_text(&chat.alice, &chat.room, "one of many");
            let sync = chat.bob.matrix.sync_once(Duration::from_millis(50));
            let (event, synced) = futures::join!(send, sync);
            synced.expect("sync");
            writeln!(push, "{}", event.as_str()).expect("tell the other process");
            sent.push(event);
        }
        drop(push);
        // It may still have some to read.
        let output = tokio::task::spawn_blocking(move || other.wait_with_output());
        let (output, synced) = futures::join!(output, chat.bob.matrix.sync_once(Duration::from_secs(1)));
        synced.expect("sync");
        let output = output.expect("wait").expect("the other process");
        let output_text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{output_text}");
        let read: Vec<RoomEvent> = output_text
            .lines()
            .filter_map(|line| serde_json::from_str(line.strip_prefix(READ)?).ok())
            .collect();

        chat.bob = chat.harness.restart(chat.bob).await;
        assert_eq!(read.len(), sent.len());
        for (event, read) in sent.iter().zip(&read) {
            let shown = chat.bob.matrix.event(&chat.room, event).await;
            assert_eq!(&shown.expect("the app has the message"), read);
            assert_eq!(read.content["body"], "one of many");
        }
    });
}

/// The variable with the [`Phone`] of [`another_process`].
const PHONE: &str = "USIR_READER_PHONE";
/// What its lines with a message begin with.
const READ: &str = "read: ";

/// The most memory that reading may take, in kilobytes. iOS ends a
/// notification extension that takes more than about 24 MB for everything it
/// does. On 2026-12-23 the 24 messages here took 2,900 KB in all.
const MOST_MEMORY: u64 = 8 * 1024;

/// Not a test of its own: reads the messages whose IDs come in, one on each
/// line, for [`the_app_and_notifications_read_at_the_same_time`].
#[test]
#[ignore = "started by another test"]
fn another_process() {
    let phone = std::env::var(PHONE).expect("the test that starts this one");
    let phone: Phone = serde_json::from_str(&phone).expect("a phone");
    let before = private_memory();
    usir_testkit::block_on(async {
        for event in io::stdin().lines() {
            let read = phone.read(&EventId::new(event.expect("a line"))).await;
            println!("\n{READ}{}", serde_json::to_string(&read).expect("JSON"));
        }
    });
    let taken = private_memory().saturating_sub(before);
    assert!(taken < MOST_MEMORY, "reading took {taken} KB");
}

/// What this process has allocated and touched, in kilobytes, which is what
/// iOS limits an extension by; 0 where the system does not say.
fn private_memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("RssAnon:"));
    let number = line.and_then(|line| line.split_whitespace().next()?.parse().ok());
    number.unwrap_or_default()
}
