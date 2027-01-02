// SPDX-License-Identifier: AGPL-3.0-only

//! The text with the contacts and communities of the account, and what a scan
//! in person does to a chat.

use std::fs;

use tempfile::TempDir;
use usir_dm::engine::{ChatAlert, ChatState, StartChat};
use usir_security::links::Site;
use usir_security::provider::SetUp;
use usir_types::archive::{self, ConversationKind, ConversationRecord, Mutation};
use usir_types::clock::timeout;
use usir_types::error::codes;
use usir_types::identity::{self, ScannedIdentity};
use usir_types::{Archive, ConversationId, IdentityProvider, MasterKey, RoomId, Timestamp};

use super::modules::{SECOND, Spot, in_time, request_to, start_chat, time_goes_by, waiting};
use super::*;
use crate::SystemClock;
use crate::test_phone::{BOB, keys_phone};

fn words() -> ContactsWords {
    ContactsWords {
        title: "2026-12-24".to_owned(),
        contacts: "联系人".to_owned(),
        communities: "社群".to_owned(),
    }
}

impl App {
    /// The text, and how many there are in it.
    async fn writes_contacts(&self) -> (String, ContactsListed) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("contacts.txt");
        let listed = self.online.write_contacts(path.clone(), words()).await.unwrap();
        (fs::read_to_string(path).unwrap(), listed)
    }

    /// The link that the user hands on themselves.
    async fn own_link(&self) -> String {
        let identity = self.modules().await.identity;
        identity.own_link().await.unwrap().unwrap()
    }
}

/// Each contact has the link that they would hand on themselves, and the user
/// gets the same text once the account and its server are gone.
#[tokio::test]
async fn the_contacts_and_communities_are_written_down() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let carol = App::open(&world, phone).await;
    carol.has_set_up(SetUp::Ready).await;
    bob.online.set_name(Some("小本")).await.unwrap();
    start_chat(&alice, &bob).await;
    world.clock.advance(Duration::from_secs(60));
    start_chat(&alice, &carol).await;
    let community = alice.create_community().await;

    let (bobs, carols) = (bob.own_link().await, carol.own_link().await);
    let books = Site::OFFICIAL.community_link(&community.server_name, community.space_id.as_str());
    let text = format!(
        "usir-contacts-v1\n\n2026-12-24\n\n联系人\n\n{carols}\n\n小本\n{bobs}\n\n社群\n\nBook club\n{}\n",
        books.unwrap()
    );
    let listed = ContactsListed {
        contacts: 2,
        communities: 1,
    };
    let is_all = || async { alice.writes_contacts().await == (text.clone(), listed) };
    in_time(&world, is_all).await;

    world.server.set_reachable(false);
    alice.account.log_out(true).await.unwrap();
    assert_eq!(alice.writes_contacts().await, (text, listed));
}

/// Nobody is on it whom the user does not want to hear from, or whose account
/// ID the app does not show them.
#[tokio::test]
async fn only_whom_the_user_wants_is_a_contact() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let nobody = (
        "usir-contacts-v1\n\n2026-12-24\n".to_owned(),
        ContactsListed {
            contacts: 0,
            communities: 0,
        },
    );
    assert_eq!(alice.writes_contacts().await, nobody);

    // Somebody has asked, whom the user has not answered.
    let bob = App::set_up(&world, BOB).await;
    let chat = bob.ask(&alice).await;
    alice.chats().await.is(&chat, ChatState::Incoming).await;
    assert_eq!(alice.writes_contacts().await, nobody);

    // The user has found somebody in a community, who has not answered.
    let community = alice.create_community().await;
    let carol = App::set_up(&world, "carol@mail.test").await;
    let request = StartChat {
        name: Some("阿丁".to_owned()),
        source: Some(community),
        ..request_to(&carol)
    };
    let asked = alice
        .online
        .with(|modules| async move { modules.chats.start_chat(request).await });
    let chat = asked.await.unwrap();
    alice.chats().await.is(&chat, ChatState::Requested).await;
    assert_eq!(alice.writes_contacts().await.1.contacts, 0);
    let accepted = carol.online.with(|modules| {
        let chat = chat.clone();
        async move { modules.chats.accept(&chat, false).await }
    });
    carol.chats().await.is(&chat, ChatState::Incoming).await;
    accepted.await.unwrap();
    alice.chats().await.is(&chat, ChatState::Active).await;
    let (text, listed) = alice.writes_contacts().await;
    assert_eq!(listed.contacts, 1);
    assert!(text.contains(&carol.own_link().await), "{text}");

    // And one whom they have asked with a link, until they block them.
    let dora = App::set_up(&world, "dora@mail.test").await;
    let chat = alice.ask(&dora).await;
    alice.chats().await.is(&chat, ChatState::Requested).await;
    assert_eq!(alice.writes_contacts().await.1.contacts, 2);
    let user = dora.modules().await.user_id;
    let blocked = alice
        .online
        .with(|modules| async move { modules.chats.block(user, None, true).await });
    blocked.await.unwrap();
    assert_eq!(alice.writes_contacts().await, (text, listed));
}

/// After a restore from the server alone, the user has yet to say whether they
/// know the peer of a chat, or even which account it is.
#[tokio::test]
async fn a_contact_that_the_user_has_to_confirm_has_no_link() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let chat = |room: &str, peer: &str| {
        let data = json!({
            "v": 1,
            "room_id": room,
            "peer": peer,
            "state": "active",
            "room_checked": true,
            "checked": 0,
            "policy": { "never_server": false, "hide_ip": false, "clock": 0 },
            "last_activity": 0,
        });
        let room = RoomId::new(room);
        Mutation::PutConversation(ConversationRecord {
            id: ConversationId::of_direct_chat(&room),
            kind: ConversationKind::Direct,
            room_id: Some(room),
            last_activity: Timestamp::from_millis(0),
            data,
        })
    };
    let chats = vec![chat("!one", "@ben:example.org"), chat("!two", "")];
    alice.modules().await.archive.commit(chats).await.unwrap();
    let (text, listed) = alice.writes_contacts().await;
    assert_eq!(text, "usir-contacts-v1\n\n2026-12-24\n\n联系人\n\n@ben:example.org\n");
    assert_eq!(listed.contacts, 1);
}

/// The user hears of it at once, rather than getting some of them as if that
/// were all.
#[tokio::test]
async fn what_cannot_be_read_is_not_left_out() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let chat = Mutation::PutConversation(ConversationRecord {
        id: ConversationId::new("a chat"),
        kind: ConversationKind::Direct,
        room_id: None,
        last_activity: Timestamp::from_millis(1),
        data: "x".repeat(200_000).into(),
    });
    app.modules().await.archive.commit(vec![chat]).await.unwrap();
    let phone = app.close().await;
    Spot::at_the_end(&phone).flip();

    let app = App::open(&world, phone).await;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("contacts.txt");
    let answer = app.online.write_contacts(path.clone(), words());
    let answer = timeout(&SystemClock, Duration::from_secs(60), answer).await;
    let refused = answer.expect("it does not wait for better times").unwrap_err();
    assert_eq!(refused.code, archive::codes::UNREADABLE);
    assert!(!path.exists());
}

#[tokio::test]
async fn nothing_is_written_over() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("contacts.txt");
    let refused = app.online.write_contacts(path.clone(), words()).await.unwrap_err();
    assert_eq!(refused.code, codes::NO_SESSION);
    assert!(!path.exists());

    world.log_in(&app.account, ALICE).await.unwrap();
    fs::write(&path, "mine").unwrap();
    app.online.write_contacts(path.clone(), words()).await.unwrap_err();
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
}

/// The user meets a contact and scans their code, which is not of the identity
/// that the server shows. Until the user decides, nothing goes out to that one
/// any more, also from the next app.
#[tokio::test]
async fn a_chat_waits_when_a_scan_did_not_fit() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let (chat, user) = (start_chat(&alice, &bob).await, bob.user_id());
    let scanned = ScannedIdentity {
        master_key: MasterKey::new("another"),
        current_key: None,
    };
    let contacts = alice.modules().await.identity;
    let mismatch = contacts.verify_in_person(&user, &scanned).await.unwrap_err();
    assert_eq!(mismatch.code, identity::codes::IN_PERSON_MISMATCH);
    alice.chats().await.warns(&chat, ChatAlert::IdentityChanged).await;
    alice.send(&chat, "one").await;
    drop(contacts);

    let alice = App::open(&world, alice.close().await).await;
    alice.chats().await.warns(&chat, ChatAlert::IdentityChanged).await;
    for _ in 0..60 {
        time_goes_by(&world, SECOND).await;
    }
    assert_eq!(waiting(&alice, &chat).await.len(), 1);
    assert_eq!(bob.says(&chat).await, [""; 0]);

    let contacts = alice.modules().await.identity;
    let asks = contacts.last_check(&user).await.unwrap().unwrap();
    contacts.confirm_contact(&user, &asks.shown().unwrap()).await.unwrap();
    in_time(&world, || async { bob.says(&chat).await == ["one"] }).await;
}

/// The phone hears that a contact has another identity, and its network goes
/// before it has asked for that one. The user leaves the app for a while, so
/// that the system suspends it. When they are back, the phone asks once more:
/// nothing that the contact writes shows until the user has confirmed them.
#[tokio::test]
async fn a_new_identity_shows_after_a_suspension() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let (chat, chats) = (start_chat(&alice, &bob).await, alice.chats().await);
    chats.is(&chat, ChatState::Active).await;

    // The last sync before the network goes.
    alice.host.set_lifecycle(LifecycleState::Background);
    alice.shows(Connection::Connecting).await;
    world.server.matrix().replace_identity(&bob.user_id()).unwrap();
    let last = alice.login().device.matrix.sync_once(Duration::ZERO).await.unwrap();
    assert!(
        last.iter().any(|item| matches!(item, SyncItem::KeyRuleAlert(_))),
        "{last:?}"
    );
    world.server.set_reachable(false);

    alice
        .is_suspended_for_a_while(&world, || world.server.set_reachable(true))
        .await;
    chats.warns(&chat, ChatAlert::IdentityChanged).await;
}
