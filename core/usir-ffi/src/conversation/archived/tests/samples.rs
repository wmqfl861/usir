// SPDX-License-Identifier: AGPL-3.0-only

//! Backup files that the app wrote once (`contracts/testvectors/backup/app/`).
//! Whoever has such a file can read it with every later version of the app and
//! take it into the account, and so does this one.
//!
//! [`write_samples`] writes new ones. The old ones stay as they are: people
//! have files like them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::to_string_pretty;
use usir_types::archive::{ArchiveRow, record_kind};
use usir_types::identity::IdentityPublicKey;
use usir_types::{Archive, RoomId};

use super::*;
use crate::api::app::NetworkKind;
use crate::api::backup::{ArchivedKind, BackupOrigin, MissingParts, TransferReport};
use crate::api::chats::{ChatState, ChatSummary};
use crate::api::communities::CommunitiesApi;
use crate::api::conversation::{NewContent, NewMessage, SendState};
use crate::api::reports::{ChannelMessage, ReportReason, ReportTarget};
use crate::api::security::{ContactRef, SecurityApi};
use crate::api::settings::SettingsApi;
use crate::conversation::tests::{Copies, plain};
use crate::session::tests::Screen;
use crate::session::tests::chats::{by_id, request};

/// Longer than anything that the engine does by itself while an app is open.
const STEP: Duration = Duration::from_millis(100);

/// What the page of a conversation shows, a line for each item of it.
async fn lines(page: &(impl Backend + ?Sized)) -> Vec<String> {
    let mut pane = Pane::of(page, WindowStart::Latest).await;
    let items = pane.items.shows(|_| true).await;
    items.iter().map(line).collect()
}

/// The words stay as they are in the samples, whatever the types are called.
fn line(item: &TimelineItem) -> String {
    let message = match item {
        TimelineItem::Message { message } => message,
        TimelineItem::Note { note, .. } => {
            return match note {
                TimelineNote::ChatStarted => "(the chat started)".to_owned(),
                TimelineNote::PeerLeft => "(the other one left)".to_owned(),
                TimelineNote::PeerConfirmed => "(a new identity was confirmed)".to_owned(),
                TimelineNote::Member { name, others, .. } => format!("(members: {name:?} and {others} more)"),
                TimelineNote::ChannelRenamed { name } => format!("(now called {name})"),
                TimelineNote::Encrypted => "(encrypted from here on)".to_owned(),
                other => panic!("{other:?}"),
            };
        }
        TimelineItem::Gap { .. } => return "(messages are missing)".to_owned(),
    };
    let sender = message.sender.as_ref().and_then(|sender| sender.name.as_deref());
    let who = if message.outgoing { "I" } else { sender.unwrap_or("?") };
    let what = match &message.content {
        MessageContent::Text { text, .. } => text.clone(),
        MessageContent::Image { file, .. } => format!("[picture, {}]", size(file)),
        MessageContent::Voice { file, .. } => format!("[voice message, {}]", size(file)),
        MessageContent::File { file } => format!("[{}, {}]", file.name.as_deref().unwrap_or("?"), size(file)),
        MessageContent::Recalled { by } => format!("[taken back: {by:?}]"),
        other => format!("[{other:?}]"),
    };
    let quoted = message.quote.as_ref().and_then(|quote| quote.quoted.as_ref());
    let quoted = quoted.and_then(|quoted| quoted.text.as_ref());
    let to = quoted.map_or(String::new(), |text| format!(" (to: {text})"));
    format!("{who}: {what}{to}")
}

fn size(file: &crate::api::conversation::AttachmentInfo) -> String {
    let is_here = if file.state == AttachmentState::Local {
        "here"
    } else {
        "gone"
    };
    format!("{} bytes, {is_here}", file.size.unwrap_or(0))
}

impl Phone {
    async fn its_archive(&self) -> Arc<dyn Archive> {
        let present = self.core.online.present().await.unwrap();
        present.archive().unwrap().clone()
    }

    fn communities(&self) -> CommunitiesApi {
        CommunitiesApi::new(self.core.clone())
    }

    /// The page of a private chat.
    async fn page(&self, chat: &str) -> Arc<dyn Backend> {
        let open = crate::conversation::chat::Chat::open(self.core.clone(), chat.to_owned());
        Arc::new(open.await.unwrap())
    }

    /// The page of the channel `general`, once the user is in there.
    async fn channel(&self, community: &str) -> Arc<dyn Backend> {
        let community = crate::communities::named(community).unwrap();
        for _ in 0..2000 {
            let open = Channel::open(self.core.clone(), community.clone(), "general".to_owned());
            if let Ok(page) = open.await
                && page.state().next().await.is_some_and(|state| state.no_send.is_none())
            {
                return Arc::new(page);
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the user does not get in");
    }

    async fn loses_its_network(&self) {
        self.core.set_network(NetworkKind::None);
        let mut connection = self.core.online.connection();
        connection.wait_for(|now| *now == Connection::NoNetwork).await.unwrap();
    }
}

fn says(text: &str) -> NewMessage {
    plain(NewContent::Text {
        text: text.to_owned(),
        mentions: Vec::new(),
    })
}

/// Waits until the page shows this line.
async fn shows(world: &World, page: &Arc<dyn Backend>, expected: &str) {
    let shown = async {
        loop {
            let lines = lines(&**page).await;
            if lines.iter().any(|line| line == expected) {
                return;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
    };
    let shown = world.meanwhile(STEP, shown);
    let in_time = tokio::time::timeout(Duration::from_secs(20), shown).await;
    if in_time.is_err() {
        panic!("{expected} is not in {:?}", lines(&**page).await);
    }
}

/// Alice, who has a key identity, and Bob, who has an email address, after
/// they have done what people do with the app. They write everything down in
/// backups.
async fn scene(world: &World) -> [Phone; 2] {
    let [alice, bob] = [world.phone().await, world.phone().await];
    alice.sign_up().await;
    let set_up = alice
        .core
        .online
        .with(|modules| async move { modules.identity.set_up().await });
    set_up.await.unwrap();
    let alice_id = alice.core.user_id().unwrap();
    let bob_id = bob.chats_as(world, "bob@mail.test").await;
    for (user, name) in [(&alice_id, "Alice"), (&bob_id, "小波")] {
        world
            .matrix
            .set_global_name(&UserId::new(user.clone()), Some(name))
            .unwrap();
    }
    let recovery = SecurityApi::new(bob.core.clone());
    recovery.set_recovery(recovery.generate_recovery_key()).await.unwrap();

    // They have met, and talk.
    let chat = alice
        .chats()
        .start_chat(request(by_id(&bob_id), "Hello"))
        .await
        .unwrap();
    bob.list().shows(|list| !list.is_empty()).await;
    bob.chats().accept_request(chat.clone(), false).await.unwrap();
    for phone in [&alice, &bob] {
        phone.list().shows(|list| list[0].state == ChatState::Active).await;
    }
    let contact = |chat: &String| ContactRef::Chat { chat_id: chat.clone() };
    alice.scans(Some(&contact(&chat)), &bob.link().await).await.unwrap();
    bob.scans(Some(&contact(&chat)), &alice.link().await).await.unwrap();
    let (hers, his) = (alice.page(&chat).await, bob.page(&chat).await);
    shows(world, &his, "Alice: Hello").await;
    let note = first_message(&*his).await;
    let answer = NewMessage {
        reply_to: Some(note),
        ..says("你好，Alice 🙂")
    };
    his.send(answer).await.unwrap();
    shows(world, &hers, "小波: 你好，Alice 🙂 (to: Hello)").await;
    let (pictures, files) = (Copies::new(), Copies::new());
    let picture = NewContent::Image {
        path: pictures.of(&png(300, 200)),
        original: true,
        name: None,
    };
    hers.send(plain(picture)).await.unwrap();
    his.send(files.file("计划.txt", "周日下午三点".as_bytes()))
        .await
        .unwrap();
    let gone = his.send(says("Oops")).await.unwrap();
    shows(world, &hers, "小波: Oops").await;
    his.recall(gone).await.unwrap();
    shows(world, &hers, "小波: [taken back: Sender]").await;
    for (page, line) in [
        (&his, format!("Alice: [picture, {} bytes, here]", png(300, 200).len())),
        (&hers, "小波: [计划.txt, 18 bytes, here]".to_owned()),
    ] {
        shows(world, page, &line).await;
    }

    // Others of whom she hears, and one of whom she does not want to.
    for (name, note) in [("carol", "I am Alice"), ("erin", "Hi"), ("grace", "Hey")] {
        let phone = world.phone().await;
        let user = phone.chats_as(world, &format!("{name}@mail.test")).await;
        world
            .matrix
            .set_global_name(&UserId::new(user.clone()), Some(name))
            .unwrap();
        let chat = alice.chats().start_chat(request(by_id(&user), note)).await.unwrap();
        if name == "carol" {
            continue;
        }
        phone.list().shows(|list| !list.is_empty()).await;
        phone.chats().accept_request(chat.clone(), false).await.unwrap();
        let is_active = |list: &Vec<ChatSummary>| {
            let mut chats = list.iter();
            chats.any(|one| one.chat_id == chat && one.state == ChatState::Active)
        };
        alice.list().shows(is_active).await;
        if name == "erin" {
            alice.chats().block_peer(chat).await.unwrap();
        } else {
            phone.chats().delete_chat(chat.clone()).await.unwrap();
            shows(world, &alice.page(&chat).await, "(the other one left)").await;
        }
    }
    let dan = world.phone().await;
    dan.chats_as(world, "dan@mail.test").await;
    dan.chats()
        .start_chat(request(by_id(&alice_id), "May I?"))
        .await
        .unwrap();
    alice
        .list()
        .shows(|list| list.iter().any(|one| one.state == ChatState::Incoming))
        .await;

    // Her community, which he gets into.
    let (community, _) = alice.creates_a_community().await;
    let community = community.id();
    bob.communities()
        .apply_to_community(community.clone(), None)
        .await
        .unwrap();
    let hers_to_run = alice.communities().open_community(community.clone()).await.unwrap();
    Screen::of(hers_to_run.shown())
        .shows(|page| page.applications > 0)
        .await;
    hers_to_run
        .approve_application(bob_id.clone())
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();
    let in_there = bob.communities().open_community(community.clone()).await.unwrap();
    let (at_hers, at_his) = (alice.channel(&community).await, bob.channel(&community).await);
    in_there.set_nickname(Some("小本".to_owned())).await.unwrap();
    at_hers.send(says("欢迎！")).await.unwrap();
    shows(world, &at_his, "Alice: 欢迎！").await;
    for text in ["谢谢", "买一送一"] {
        at_his.send(says(text)).await.unwrap();
        shows(world, &at_hers, &format!("小本: {text}")).await;
    }
    let advert = find(&*at_hers, "买一送一").await;
    at_hers.delete(advert).await.unwrap();
    shows(world, &at_his, "I: [taken back: Admin]").await;
    let target = ReportTarget::Message {
        message: ChannelMessage {
            channel: "general".to_owned(),
            message_id: find(&*at_his, "欢迎！").await,
        },
    };
    in_there
        .report(target, ReportReason::Spam, Some("试一下".to_owned()))
        .await
        .unwrap();

    // What she has set, and what has not gone yet when she writes it down.
    let settings = SettingsApi::new(alice.core.clone());
    settings.set_requests_from_communities(false).await.unwrap();
    settings.set_hide_ip(true).await.unwrap();
    bob.loses_its_network().await;
    alice.chats().set_never_server(chat.clone(), Some(true)).await.unwrap();
    hers.send(says("Only from phone to phone")).await.unwrap();
    shows(world, &hers, "I: Only from phone to phone").await;
    alice.loses_its_network().await;
    [alice, bob]
}

async fn first_message(page: &dyn Backend) -> String {
    let mut pane = Pane::of(page, WindowStart::Latest).await;
    let items = pane.items.shows(|_| true).await;
    let mut messages = items.iter().filter_map(|item| match item {
        TimelineItem::Message { message } => Some(message.message_id.clone()),
        _ => None,
    });
    messages.next().unwrap()
}

/// The message that says `text`.
async fn find(page: &dyn Backend, text: &str) -> String {
    let mut pane = Pane::of(page, WindowStart::Latest).await;
    let items = pane.items.shows(|_| true).await;
    let is_it =
        |message: &&MessageView| matches!(&message.content, MessageContent::Text { text: it, .. } if it == text);
    let messages = items.iter().filter_map(|item| match item {
        TimelineItem::Message { message } => Some(message),
        _ => None,
    });
    messages.into_iter().find(is_it).unwrap().message_id.clone()
}

/// How many rows a backup of `phone` has of each kind.
async fn rows(phone: &Phone) -> BTreeMap<String, usize> {
    let archive = phone.its_archive().await;
    let (mut rows, mut after) = (BTreeMap::new(), None);
    loop {
        let some = archive.export(after.as_ref(), 100).await.unwrap();
        let Some(last) = some.last() else {
            return rows;
        };
        after = Some(last.clone());
        for row in some {
            let kind = match &row {
                ArchiveRow::Setting { key, .. } => format!("setting {key}"),
                ArchiveRow::Record { module, key, .. } => {
                    format!("record {module} {}", record_kind(module, key).unwrap().prefix)
                }
                ArchiveRow::Conversation(_) => "conversation".to_owned(),
                ArchiveRow::Unread { .. } => "unread".to_owned(),
                ArchiveRow::Message(_) => "message".to_owned(),
            };
            *rows.entry(kind).or_default() += 1;
        }
    }
}

#[tokio::test]
#[ignore = "writes new samples"]
async fn write_samples() {
    let world = World::new();
    let [alice, bob] = scene(&world).await;
    for phone in [&alice, &bob] {
        println!("{}", to_string_pretty(&rows(phone).await).unwrap());
        for chat in phone.list().shows(|_| true).await {
            let page = phone.page(&chat.chat_id).await;
            println!(
                "{:?} {:?} {:?} {:#?}",
                chat.peer_name,
                chat.state,
                chat.blocked,
                lines(&*page).await
            );
        }
    }
}
